use super::{
    AiJob, AiMsg, CsvPreview, EditorAction, GlossaryEditor, Page, SkillEditor, WorkshopApp,
};
use crate::ai;
use crate::csv_import;
use crate::exporter;
use crate::external_pack::{
    CfpaAsset, CFPA_ATTRIBUTION, CFPA_CONTRIBUTORS_URL, CFPA_LICENSE, CFPA_LICENSE_FILE,
    CFPA_LICENSE_URL, CFPA_REPO_URL, LOCAL_ATTRIBUTION,
};
use crate::model::{
    ApiProtocol, ContentKind, GlossaryEntry, NewGlossaryEntry, ProviderConfig, ProviderKind, Skill,
    ToastKind, TranslationStatus, TranslationUnit, APP_NAME, APP_TAGLINE, APP_VERSION, MC_VERSIONS,
};
use crate::prompts;
use crate::themes::THEMES;
use crate::ui::picker::{PickerMode, PickerResult};
use crate::ui::theme::{contrast_text, kind_color, paint_logo};
use crate::ui::widgets::{
    self, danger_button, empty_state, field_label, inset_card, kind_pill, kv_row, pill,
    primary_button, progress_bar, secondary_button, section_header, soft_button, stat_tile,
    status_color, status_pill,
};
use crate::util::{missing_format_tokens, truncate_chars};
use crate::writer;
use eframe::egui::{
    self, Align, Align2, ComboBox, Grid, Layout, Margin, RichText, ScrollArea, Sense, Stroke,
    TextEdit, Vec2,
};
use std::collections::HashMap;
use std::fs;
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

impl WorkshopApp {
    pub(super) fn page_overview(&mut self, ui: &mut egui::Ui) {
        let t = self.theme;
        let p = t.p();
        let mut browse = false;
        let mut scan_now = false;
        let mut use_recent = false;

        ScrollArea::vertical()
            .id_salt("caimeng_page_overview")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                widgets::card(ui, &t, |ui| {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new("把语言的门槛，变成彩色的桥。")
                                    .size(25.0)
                                    .strong()
                                    .color(p.text),
                            );
                            ui.add_space(3.0);
                            ui.label(
                                RichText::new(format!(
                                    "{APP_NAME} {APP_VERSION} · {APP_TAGLINE}"
                                ))
                                .size(13.0)
                                .color(p.text_muted),
                            );
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            pill(ui, &t, "Rust · 本地优先 · 可回滚", p.secondary);
                        });
                    });
                    ui.add_space(14.0);
                    ui.label(
                        RichText::new("扫描目标")
                            .size(12.0)
                            .strong()
                            .color(p.text_muted),
                    );
                    ui.horizontal(|ui| {
                        let button_w = 170.0;
                        let input_w = (ui.available_width() - button_w).max(220.0);
                        ui.add(
                            TextEdit::singleline(&mut self.root_input)
                                .desired_width(input_w)
                                .hint_text("输入整合包 / 游戏目录 / 模组 jar / 任务书文件夹路径"),
                        );
                        if secondary_button(ui, &t, "浏览路径…", !self.scanning).clicked() {
                            browse = true;
                        }
                        if primary_button(
                            ui,
                            &t,
                            if self.scanning { "扫描中…" } else { "开始扫描" },
                            !self.scanning && !self.ai_active,
                        )
                        .clicked()
                        {
                            scan_now = true;
                        }
                    });
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new("支持把整合包、jar、zip 或任务书目录直接拖入窗口")
                                .size(11.5)
                                .color(p.text_faint),
                        );
                        if let Some(recent) = &self.settings.recent_root {
                            if !recent.trim().is_empty() && recent != &self.root_input {
                                if ui.small_button("使用最近路径").clicked() {
                                    use_recent = true;
                                }
                                ui.label(
                                    RichText::new(truncate_chars(recent, 58))
                                        .size(11.0)
                                        .color(p.text_faint),
                                );
                            }
                        }
                    });
                    if self.scanning {
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(
                                RichText::new("正在递归扫描并识别语言文件、任务书与脚本…")
                                    .size(12.0)
                                    .color(p.accent_hover),
                            );
                        });
                    }
                });

                ui.add_space(12.0);
                let (
                    package_count,
                    unit_count,
                    translated,
                    approved,
                    reused,
                    pending,
                    mc_version,
                    loader,
                ) = if let Some(scan) = &self.scan {
                    (
                        scan.packages.len(),
                        scan.total_units(),
                        scan.translated_units(),
                        scan.approved_units(),
                        scan.reused_units(),
                        scan.pending_units(),
                        scan.detected_mc_version
                            .clone()
                            .unwrap_or_else(|| "未检测".to_string()),
                        scan.detected_loader
                            .clone()
                            .unwrap_or_else(|| "未知 / 原版".to_string()),
                    )
                } else {
                    (
                        0,
                        0,
                        0,
                        0,
                        0,
                        0,
                        "未检测".to_string(),
                        "未知 / 原版".to_string(),
                    )
                };
                ui.horizontal_wrapped(|ui| {
                    stat_tile(ui, &t, "内容包", &package_count.to_string(), "已识别", p.accent);
                    stat_tile(ui, &t, "待译文本", &unit_count.to_string(), "扫描单元", p.secondary);
                    stat_tile(ui, &t, "已翻译", &translated.to_string(), "含术语复用", p.accent_hover);
                    stat_tile(ui, &t, "已审核", &approved.to_string(), "可放心导出", p.success);
                    stat_tile(ui, &t, "术语复用", &reused.to_string(), "翻译前命中", p.warning);
                    stat_tile(ui, &t, "待处理", &pending.to_string(), "仍需翻译", p.danger);
                });
                ui.add_space(12.0);

                widgets::card(ui, &t, |ui| {
                    ui.horizontal(|ui| {
                        section_header(ui, &t, "已识别环境", "版本与加载器来自整合包元数据、jar 清单与 pack.mcmeta");
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            pill(ui, &t, &mc_version, p.secondary);
                            pill(ui, &t, &loader, p.accent);
                        });
                    });
                    if let Some(summary) = &self.last_scan_summary {
                        ui.add_space(4.0);
                        ui.label(RichText::new(summary).size(12.5).color(p.success));
                    }
                    if let Some(scan) = &self.scan {
                        if !scan.warnings.is_empty() {
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(format!("扫描提示（{} 条）", scan.warnings.len()))
                                    .size(12.0)
                                    .strong()
                                    .color(p.warning),
                            );
                            for warning in scan.warnings.iter().take(4) {
                                ui.label(
                                    RichText::new(format!("· {}", truncate_chars(warning, 140)))
                                        .size(11.5)
                                        .color(p.text_muted),
                                );
                            }
                        }
                    }
                });

                ui.add_space(12.0);
                section_header(
                    ui,
                    &t,
                    "一套工作流，覆盖整合包的每种文本",
                    "从 1.12.2 的旧版 .lang 到最新版 JSON、FTB Quests / Better Questing 任务书、KubeJS 脚本与服务端插件",
                );
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    let kinds = [
                        (ContentKind::Mod, "Forge / Fabric / NeoForge / Quilt · 1.12.2 至最新版"),
                        (ContentKind::ResourcePack, "原版与整合包语言资源，导出全部时合并为整体资源包"),
                        (ContentKind::ShaderPack, "光影包配置与说明文本识别"),
                        (ContentKind::QuestBook, "FTB Quests / Better Questing · 确认后备份并写回"),
                        (ContentKind::KubeJs, "脚本字面量中的玩家可见文本"),
                        (ContentKind::Plugin, "服务端插件语言文件与消息文本"),
                        (ContentKind::Other, "SNBT / YAML / 纯文本等补充内容"),
                    ];
                    for (kind, desc) in kinds {
                        let color = kind_color(&t, kind);
                        ui.push_id(kind.prompt_key(), |ui| {
                            let resp = egui::Frame::none()
                                .fill(p.card)
                                .stroke(Stroke::new(1.0_f32, p.border))
                                .rounding(egui::Rounding::same(t.radius))
                                .inner_margin(Margin::same(13.0))
                                .show(ui, |ui| {
                                    ui.set_min_width(226.0);
                                    ui.set_max_width(226.0);
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new(kind.glyph()).size(18.0).color(color));
                                        ui.label(
                                            RichText::new(kind.label())
                                                .size(14.0)
                                                .strong()
                                                .color(p.text),
                                        );
                                    });
                                    ui.add_space(3.0);
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(desc).size(11.5).color(p.text_muted),
                                        )
                                        .wrap(),
                                    );
                                })
                                .response;
                            let _ = resp;
                        });
                    }
                });
                ui.add_space(14.0);
                widgets::card(ui, &t, |ui| {
                    section_header(ui, &t, "四步完成一次可控汉化", "每个环节都保留人工把关，不把译文直接覆盖到未经确认的源文件");
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        for (idx, title, desc) in [
                            ("01", "扫描与术语复用", "识别内容包与文本格式，先用本地术语库直接匹配"),
                            ("02", "AI 草稿与人工审核", "云端或本地模型批量翻译，再在工作台逐条修改"),
                            ("03", "术语沉淀", "审核通过的译文可一键进入 SQLite 术语库"),
                            ("04", "导出或写回", "导出全部时合并为单个整体汉化资源包；任务书确认后先备份再写回"),
                        ] {
                            ui.allocate_ui_with_layout(
                                Vec2::new(255.0, 72.0),
                                Layout::top_down(Align::Min),
                                |ui| {
                                    ui.horizontal(|ui| {
                                        pill(ui, &t, idx, p.accent);
                                        ui.label(RichText::new(title).size(13.5).strong().color(p.text));
                                    });
                                    ui.add_space(2.0);
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(desc).size(11.5).color(p.text_muted),
                                        )
                                        .wrap(),
                                    );
                                },
                            );
                        }
                    });
                });
                ui.add_space(8.0);
            });

        if use_recent {
            if let Some(recent) = &self.settings.recent_root {
                self.root_input = recent.clone();
            }
        }
        if browse {
            self.picker = Some(super::PathPicker::new(
                PickerMode::ScanRoot,
                &self.root_input,
            ));
        }
        if scan_now {
            self.start_scan();
        }
    }

    pub(super) fn page_workbench(&mut self, ui: &mut egui::Ui) {
        let t = self.theme;
        let p = t.p();
        if self.scan.is_none() {
            widgets::card(ui, &t, |ui| {
                empty_state(
                    ui,
                    &t,
                    "✎",
                    "还没有可审核的文本",
                    "先到概览页选择整合包、游戏目录或任务书文件夹并开始扫描。",
                );
                ui.vertical_centered(|ui| {
                    if primary_button(ui, &t, "前往概览选择路径", true).clicked() {
                        self.page = Page::Overview;
                    }
                });
            });
            return;
        }

        let counts: Vec<(Option<ContentKind>, usize)> = {
            let scan = self.scan.as_ref().expect("scan checked above");
            let mut result = vec![(None, scan.packages.len())];
            for kind in ContentKind::ALL {
                result.push((Some(kind), scan.packages_of(kind)));
            }
            result
        };
        let mut new_filter: Option<Option<ContentKind>> = None;
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("内容包类型").size(12.0).color(p.text_muted));
            for (filter, count) in &counts {
                let selected = self.package_kind_filter == *filter;
                let label = match filter {
                    None => format!("全部 {count}"),
                    Some(kind) => format!("{} {} {count}", kind.glyph(), kind.label()),
                };
                let color = filter.map(|k| kind_color(&t, k)).unwrap_or(p.accent);
                let btn = egui::Button::new(RichText::new(label).size(12.0).color(if selected {
                    contrast_text(p.accent)
                } else {
                    color
                }))
                .fill(if selected { p.accent } else { p.card })
                .stroke(Stroke::new(
                    1.0_f32,
                    if selected { p.accent } else { p.border },
                ))
                .rounding(egui::Rounding::same(99.0));
                if ui.add(btn).clicked() {
                    new_filter = Some(*filter);
                }
            }
        });
        if let Some(filter) = new_filter {
            self.package_kind_filter = filter;
        }
        ui.add_space(6.0);

        let avail_h = ui.available_height().max(300.0);
        let avail_w = ui.available_width();
        let list_w = (avail_w * 0.24).clamp(245.0, 310.0);
        ui.horizontal(|ui| {
            ui.allocate_ui_with_layout(
                Vec2::new(list_w, avail_h),
                Layout::top_down(Align::Min),
                |ui| {
                    self.render_package_list(ui);
                },
            );
            ui.add_space(2.0);
            ui.allocate_ui_with_layout(
                Vec2::new((avail_w - list_w - 12.0).max(360.0), avail_h),
                Layout::top_down(Align::Min),
                |ui| {
                    self.render_workspace(ui);
                },
            );
        });
    }

    fn render_package_list(&mut self, ui: &mut egui::Ui) {
        let t = self.theme;
        let p = t.p();
        let query = self.package_search.trim().to_lowercase();
        let filter = self.package_kind_filter;
        struct PackageRow {
            id: String,
            name: String,
            kind: ContentKind,
            loader: String,
            version: String,
            units: usize,
            translated: usize,
            approved: usize,
            first_unit: Option<String>,
        }
        let rows: Vec<PackageRow> = self
            .scan
            .as_ref()
            .map(|scan| {
                scan.packages
                    .iter()
                    .filter(|pkg| filter.map(|k| pkg.kind == k).unwrap_or(true))
                    .filter(|pkg| {
                        query.is_empty()
                            || pkg.name.to_lowercase().contains(&query)
                            || pkg.file_name.to_lowercase().contains(&query)
                    })
                    .map(|pkg| PackageRow {
                        id: pkg.id.clone(),
                        name: pkg.name.clone(),
                        kind: pkg.kind,
                        loader: pkg
                            .loader
                            .clone()
                            .unwrap_or_else(|| "未识别加载器".to_string()),
                        version: pkg.mc_version.clone().unwrap_or_else(|| "MC ?".to_string()),
                        units: pkg.units.len(),
                        translated: pkg.translated_count(),
                        approved: pkg.approved_count(),
                        first_unit: pkg.units.first().map(|u| u.id.clone()),
                    })
                    .collect()
            })
            .unwrap_or_default();

        widgets::card(ui, &t, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("内容包").size(15.0).strong().color(p.text));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    pill(ui, &t, &format!("{} 个", rows.len()), p.text_muted);
                });
            });
            ui.add(
                TextEdit::singleline(&mut self.package_search)
                    .desired_width(f32::INFINITY)
                    .hint_text("搜索内容包…"),
            );
            ui.add_space(4.0);
            let mut clicked: Option<(String, Option<String>)> = None;
            ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if rows.is_empty() {
                        ui.add_space(18.0);
                        ui.vertical_centered(|ui| {
                            ui.label(
                                RichText::new("当前筛选下没有内容包")
                                    .size(12.5)
                                    .color(p.text_muted),
                            );
                        });
                    }
                    for row in &rows {
                        let selected = self.selected_package.as_deref() == Some(row.id.as_str());
                        let color = kind_color(&t, row.kind);
                        let fill = if selected { p.accent_soft } else { p.input_bg };
                        let stroke = if selected { p.accent } else { p.border };
                        let resp = ui
                            .push_id(&row.id, |ui| {
                                egui::Frame::none()
                                    .fill(fill)
                                    .stroke(Stroke::new(1.0_f32, stroke))
                                    .rounding(egui::Rounding::same(t.radius * 0.72))
                                    .inner_margin(Margin::same(11.0))
                                    .show(ui, |ui| {
                                        ui.set_min_width((ui.available_width() - 2.0).max(10.0));
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(row.kind.glyph())
                                                    .size(15.0)
                                                    .color(color),
                                            );
                                            ui.vertical(|ui| {
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(truncate_chars(
                                                            &row.name, 34,
                                                        ))
                                                        .size(13.0)
                                                        .strong()
                                                        .color(p.text),
                                                    )
                                                    .truncate(),
                                                );
                                                ui.label(
                                                    RichText::new(format!(
                                                        "{} · {}",
                                                        row.version, row.loader
                                                    ))
                                                    .size(10.5)
                                                    .color(p.text_faint),
                                                );
                                            });
                                            ui.with_layout(
                                                Layout::right_to_left(Align::Center),
                                                |ui| {
                                                    ui.label(
                                                        RichText::new(format!(
                                                            "{}/{}",
                                                            row.translated, row.units
                                                        ))
                                                        .size(11.0)
                                                        .color(p.text_muted),
                                                    );
                                                },
                                            );
                                        });
                                        ui.add_space(5.0);
                                        progress_bar(
                                            ui,
                                            &t,
                                            if row.units > 0 {
                                                row.translated as f32 / row.units as f32
                                            } else {
                                                0.0
                                            },
                                            4.0,
                                        );
                                        if row.approved > 0 {
                                            ui.label(
                                                RichText::new(format!(
                                                    "已审核 {} 条 · {}",
                                                    row.approved,
                                                    row.kind.plural_label()
                                                ))
                                                .size(10.5)
                                                .color(p.success),
                                            );
                                        }
                                    })
                                    .response
                                    .interact(Sense::click())
                            })
                            .inner;
                        if resp.clicked() {
                            clicked = Some((row.id.clone(), row.first_unit.clone()));
                        }
                        ui.add_space(6.0);
                    }
                });
            if let Some((id, first_unit)) = clicked {
                self.selected_package = Some(id);
                self.selected_unit = first_unit;
            }
        });
    }

    fn render_workspace(&mut self, ui: &mut egui::Ui) {
        let t = self.theme;
        let p = t.p();
        let selected_id = self.selected_package.clone();
        let meta = self.scan.as_ref().and_then(|scan| {
            let pkg = scan
                .packages
                .iter()
                .find(|p| selected_id.as_deref() == Some(p.id.as_str()))?;
            let pending_pkg = pkg
                .units
                .iter()
                .filter(|u| !u.has_translation() && u.status != TranslationStatus::Skipped)
                .count();
            let writable = pkg
                .units
                .iter()
                .filter(|u| {
                    u.is_disk_writable()
                        && u.has_translation()
                        && u.status != TranslationStatus::Skipped
                })
                .count();
            Some((
                pkg.id.clone(),
                pkg.name.clone(),
                pkg.kind,
                pkg.units.len(),
                pending_pkg,
                writable,
                pkg.units.first().map(|u| u.id.clone()),
            ))
        });
        let Some((pkg_id, pkg_name, kind, total_units, pending_pkg, writable, first_unit)) = meta
        else {
            widgets::card(ui, &t, |ui| {
                empty_state(
                    ui,
                    &t,
                    "◇",
                    "请选择一个内容包",
                    "在左侧列表选择内容包后，这里会显示可审核的文本条目。",
                );
            });
            return;
        };
        let pending_all = self
            .scan
            .as_ref()
            .map(|scan| scan.pending_units())
            .unwrap_or(0);
        let busy = self.ai_active || self.scanning;
        let mut do_reuse = false;
        let mut do_ai_pkg = false;
        let mut do_ai_all = false;
        let mut do_export_pkg = false;
        let mut do_export_all = false;
        let mut do_writeback = false;

        widgets::card(ui, &t, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(truncate_chars(&pkg_name, 42))
                        .size(16.0)
                        .strong()
                        .color(p.text),
                );
                kind_pill(ui, &t, kind);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    pill(
                        ui,
                        &t,
                        &format!("{total_units} 条 · 待译 {pending_pkg}"),
                        p.text_muted,
                    );
                });
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    TextEdit::singleline(&mut self.unit_search)
                        .desired_width(170.0)
                        .hint_text("搜索原文 / 译文 / key"),
                );
                ComboBox::from_id_salt("unit_status_filter")
                    .width(122.0)
                    .selected_text(match self.unit_status_filter {
                        None => "全部状态",
                        Some(s) => s.label(),
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.unit_status_filter, None, "全部状态");
                        for status in [
                            TranslationStatus::Pending,
                            TranslationStatus::GlossaryReused,
                            TranslationStatus::ExternalReused,
                            TranslationStatus::AiDraft,
                            TranslationStatus::Edited,
                            TranslationStatus::Approved,
                            TranslationStatus::Skipped,
                        ] {
                            ui.selectable_value(
                                &mut self.unit_status_filter,
                                Some(status),
                                status.label(),
                            );
                        }
                    });
                if secondary_button(ui, &t, "术语复用", !busy).clicked() {
                    do_reuse = true;
                }
                if primary_button(ui, &t, "AI 翻译当前包", !busy && pending_pkg > 0).clicked()
                {
                    do_ai_pkg = true;
                }
                if soft_button(ui, &t, "翻译全部待译", !busy && pending_all > 0).clicked() {
                    do_ai_all = true;
                }
                if secondary_button(ui, &t, "导出当前包", !busy && total_units > 0).clicked() {
                    do_export_pkg = true;
                }
                if secondary_button(ui, &t, "导出全部", !busy).clicked() {
                    do_export_all = true;
                }
                if secondary_button(ui, &t, "写回原文件…", !busy && writable > 0).clicked() {
                    do_writeback = true;
                }
            });
        });
        ui.add_space(6.0);

        if self.ai_active {
            let mut cancel = false;
            widgets::card(ui, &t, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new(&self.ai_current).size(12.5).color(p.text));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if danger_button(ui, &t, "取消翻译", true).clicked() {
                            cancel = true;
                        }
                        ui.label(
                            RichText::new(format!("{}/{}", self.ai_done, self.ai_total))
                                .size(12.0)
                                .color(p.text_muted),
                        );
                    });
                });
                ui.add_space(4.0);
                let frac = if self.ai_total > 0 {
                    self.ai_done as f32 / self.ai_total as f32
                } else {
                    0.0
                };
                progress_bar(ui, &t, frac, 6.0);
                if let Some(warning) = self.ai_warnings.last() {
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new(format!("最近提示：{}", truncate_chars(warning, 130)))
                            .size(11.0)
                            .color(p.warning),
                    );
                }
            });
            if cancel {
                self.ai_cancel.store(true, Ordering::SeqCst);
                self.ai_current = "正在取消，等待当前请求结束…".to_string();
                self.toast("已请求取消 AI 翻译", ToastKind::Warning);
            }
            ui.add_space(6.0);
        }

        if do_reuse {
            self.apply_glossary_reuse_current();
        }
        if do_ai_pkg {
            self.start_ai_translation(Some(pkg_id.clone()));
        }
        if do_ai_all {
            self.start_ai_translation(None);
        }
        if do_export_pkg {
            self.export_packages(vec![pkg_id.clone()]);
        }
        if do_export_all {
            self.export_all_merged();
        }
        if do_writeback {
            self.open_writeback_plan();
        }

        let avail_h = ui.available_height().max(220.0);
        let avail_w = ui.available_width();
        let list_w = (avail_w * 0.44).clamp(310.0, 470.0);
        let selected_valid = self
            .selected_unit
            .as_ref()
            .map(|id| {
                self.scan.as_ref().is_some_and(|scan| {
                    scan.packages
                        .iter()
                        .flat_map(|p| p.units.iter())
                        .any(|u| &u.id == id)
                })
            })
            .unwrap_or(false);
        if !selected_valid {
            self.selected_unit = first_unit;
        }
        ui.horizontal(|ui| {
            ui.allocate_ui_with_layout(
                Vec2::new(list_w, avail_h),
                Layout::top_down(Align::Min),
                |ui| {
                    self.render_unit_list(ui);
                },
            );
            ui.add_space(2.0);
            ui.allocate_ui_with_layout(
                Vec2::new((avail_w - list_w - 12.0).max(300.0), avail_h),
                Layout::top_down(Align::Min),
                |ui| {
                    self.render_editor(ui);
                },
            );
        });
    }

    fn render_unit_list(&mut self, ui: &mut egui::Ui) {
        let t = self.theme;
        let p = t.p();
        let Some(pkg_id) = self.selected_package.clone() else {
            return;
        };
        let status_filter = self.unit_status_filter;
        let query = self.unit_search.trim().to_lowercase();
        let selected_unit = self.selected_unit.clone();
        let mut clicked: Option<String> = None;
        widgets::card(ui, &t, |ui| {
            let filtered_count = self
                .scan
                .as_ref()
                .and_then(|scan| scan.packages.iter().find(|p| p.id == pkg_id))
                .map(|pkg| {
                    pkg.units
                        .iter()
                        .filter(|u| {
                            status_filter.map(|s| u.status == s).unwrap_or(true)
                                && (query.is_empty()
                                    || u.source.to_lowercase().contains(&query)
                                    || u.target.to_lowercase().contains(&query)
                                    || u.key.to_lowercase().contains(&query)
                                    || u.context.to_lowercase().contains(&query))
                        })
                        .count()
                })
                .unwrap_or(0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("文本条目").size(14.5).strong().color(p.text));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    pill(ui, &t, &format!("{filtered_count} 条"), p.text_muted);
                });
            });
            ui.add_space(2.0);
            ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let mut shown = 0usize;
                    if let Some(scan) = &self.scan {
                        if let Some(pkg) = scan.packages.iter().find(|p| p.id == pkg_id) {
                            for unit in &pkg.units {
                                if let Some(status) = status_filter {
                                    if unit.status != status {
                                        continue;
                                    }
                                }
                                if !query.is_empty()
                                    && !unit.source.to_lowercase().contains(&query)
                                    && !unit.target.to_lowercase().contains(&query)
                                    && !unit.key.to_lowercase().contains(&query)
                                    && !unit.context.to_lowercase().contains(&query)
                                {
                                    continue;
                                }
                                shown += 1;
                                let selected = selected_unit.as_deref() == Some(unit.id.as_str());
                                let fill = if selected { p.accent_soft } else { p.input_bg };
                                let stroke = if selected { p.accent } else { p.border };
                                let color = status_color(&t, unit.status);
                                let resp = ui
                                    .push_id(&unit.id, |ui| {
                                        egui::Frame::none()
                                            .fill(fill)
                                            .stroke(Stroke::new(1.0_f32, stroke))
                                            .rounding(egui::Rounding::same(t.radius * 0.65))
                                            .inner_margin(Margin::symmetric(10.0, 8.0))
                                            .show(ui, |ui| {
                                                ui.set_min_width((ui.available_width() - 2.0).max(10.0));
                                                ui.horizontal(|ui| {
                                                    ui.label(RichText::new("●").size(10.0).color(color));
                                                    ui.vertical(|ui| {
                                                        ui.add(
                                                            egui::Label::new(
                                                                RichText::new(truncate_chars(
                                                                    &unit.source, 56,
                                                                ))
                                                                .size(12.5)
                                                                .color(p.text),
                                                            )
                                                            .truncate(),
                                                        );
                                                        if unit.has_translation() {
                                                            ui.add(
                                                                egui::Label::new(
                                                                    RichText::new(format!(
                                                                        "→ {}",
                                                                        truncate_chars(
                                                                            &unit.target, 48
                                                                        )
                                                                    ))
                                                                    .size(11.0)
                                                                    .color(if unit.status
                                                                        == TranslationStatus::Approved
                                                                    {
                                                                        p.success
                                                                    } else {
                                                                        p.text_muted
                                                                    }),
                                                                )
                                                                .truncate(),
                                                            );
                                                        } else {
                                                            ui.label(
                                                                RichText::new(truncate_chars(
                                                                    &unit.context, 44,
                                                                ))
                                                                .size(10.5)
                                                                .color(p.text_faint),
                                                            );
                                                        }
                                                    });
                                                    ui.with_layout(
                                                        Layout::right_to_left(Align::Center),
                                                        |ui| {
                                                            ui.label(
                                                                RichText::new(unit.status.label())
                                                                    .size(10.5)
                                                                    .color(color),
                                                            );
                                                        },
                                                    );
                                                });
                                            })
                                            .response
                                            .interact(Sense::click())
                                    })
                                    .inner;
                                if resp.clicked() {
                                    clicked = Some(unit.id.clone());
                                }
                                ui.add_space(5.0);
                            }
                        }
                    }
                    if shown == 0 {
                        ui.add_space(20.0);
                        ui.vertical_centered(|ui| {
                            ui.label(
                                RichText::new("没有符合筛选条件的条目")
                                    .size(12.5)
                                    .color(p.text_muted),
                            );
                        });
                    }
                });
        });
        if let Some(id) = clicked {
            self.selected_unit = Some(id);
        }
    }

    fn render_editor(&mut self, ui: &mut egui::Ui) {
        let t = self.theme;
        let p = t.p();
        let pkg_id = self.selected_package.clone();
        let unit_id = self.selected_unit.clone();
        let loc = self.scan.as_ref().and_then(|scan| {
            let pkg_idx = scan
                .packages
                .iter()
                .position(|p| pkg_id.as_deref() == Some(p.id.as_str()))?;
            let unit_idx = scan.packages[pkg_idx]
                .units
                .iter()
                .position(|u| unit_id.as_deref() == Some(u.id.as_str()))?;
            Some((pkg_idx, unit_idx))
        });
        let Some((pkg_idx, unit_idx)) = loc else {
            widgets::card(ui, &t, |ui| {
                empty_state(
                    ui,
                    &t,
                    "◇",
                    "选择一条文本开始审核",
                    "左侧列表中的每一条原文都可以单独修改、重译、通过审核或加入术语库。",
                );
            });
            return;
        };
        let busy = self.ai_active || self.scanning;
        let mut action = EditorAction::None;
        let baseline_id = unit_id.clone().unwrap_or_default();
        let baseline_matches = self
            .review_baseline
            .as_ref()
            .is_some_and(|(id, _)| id == &baseline_id);
        if !baseline_matches {
            let current_target = self
                .scan
                .as_ref()
                .map(|scan| scan.packages[pkg_idx].units[unit_idx].target.clone())
                .unwrap_or_default();
            self.review_baseline = Some((baseline_id, current_target));
        }
        let unit = &mut self.scan.as_mut().expect("scan exists").packages[pkg_idx].units[unit_idx];
        widgets::card(ui, &t, |ui| {
            ui.horizontal_wrapped(|ui| {
                pill(ui, &t, &unit.context, p.secondary);
                pill(ui, &t, unit.format.label(), p.accent);
                status_pill(ui, &t, unit.status);
                if unit.glossary_reused {
                    pill(ui, &t, "术语复用", p.success);
                }
                if unit.is_disk_writable() {
                    pill(ui, &t, "可备份写回", p.warning);
                } else {
                    pill(ui, &t, "资源包导出", p.text_muted);
                }
            });
            ui.add_space(4.0);
            ui.add(
                egui::Label::new(
                    RichText::new(format!("KEY  {}", unit.key))
                        .monospace()
                        .size(11.5)
                        .color(p.text_faint),
                )
                .truncate(),
            );
            ui.add(
                egui::Label::new(
                    RichText::new(format!(
                        "{}  ·  {}",
                        truncate_chars(&unit.source_path, 50),
                        truncate_chars(&unit.entry_path, 54)
                    ))
                    .size(11.0)
                    .color(p.text_faint),
                )
                .truncate(),
            );
            ui.add_space(6.0);
            field_label(ui, &t, "原文");
            inset_card(ui, &t, |ui| {
                ui.add(
                    egui::Label::new(RichText::new(&unit.source).size(14.0).color(p.text))
                        .wrap()
                        .selectable(true),
                );
            });
            ui.add_space(6.0);
            field_label(ui, &t, "译文（可直接编辑，修改后自动标记为“已修改”）");
            let resp = ui.add(
                TextEdit::multiline(&mut unit.target)
                    .desired_rows(6)
                    .desired_width(f32::INFINITY)
                    .hint_text("在此输入译文，或使用 AI 生成草稿…"),
            );
            if resp.changed() {
                if unit.target.trim().is_empty() {
                    unit.status = TranslationStatus::Pending;
                } else {
                    unit.status = TranslationStatus::Edited;
                }
                unit.glossary_reused = false;
            }
            let missing = missing_format_tokens(&unit.source, &unit.target);
            if !missing.is_empty() {
                ui.label(
                    RichText::new(format!(
                        "格式提示：译文缺少占位符或颜色代码 {}",
                        missing.join(" ")
                    ))
                    .size(11.5)
                    .color(p.warning),
                );
            }
            ui.add_space(4.0);
            ui.add(
                TextEdit::singleline(&mut unit.note)
                    .desired_width(f32::INFINITY)
                    .hint_text("审核备注（可选）"),
            );
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                let has_target = !unit.target.trim().is_empty();
                if primary_button(ui, &t, "通过审核", has_target).clicked() {
                    action = EditorAction::Approve {
                        add_to_glossary: false,
                    };
                }
                if soft_button(ui, &t, "通过并入库", has_target).clicked() {
                    action = EditorAction::Approve {
                        add_to_glossary: true,
                    };
                }
                if secondary_button(ui, &t, "跳过", true).clicked() {
                    action = EditorAction::Skip;
                }
                if secondary_button(ui, &t, "术语复用", !busy).clicked() {
                    action = EditorAction::Reuse;
                }
                if soft_button(ui, &t, "单条 AI 翻译", !busy).clicked() {
                    action = EditorAction::Translate;
                }
                if secondary_button(ui, &t, "复制原文", true).clicked() {
                    ui.ctx().copy_text(unit.source.clone());
                }
            });
            ui.add_space(2.0);
            ui.label(
                RichText::new(format!(
                    "状态：{} · 译文 {} 字符 · 原文 {} 字符",
                    unit.status.label(),
                    unit.target.chars().count(),
                    unit.source.chars().count()
                ))
                .size(11.0)
                .color(p.text_faint),
            );
        });

        match action {
            EditorAction::None => {}
            EditorAction::Approve { add_to_glossary } => {
                self.approve_selected(add_to_glossary);
            }
            EditorAction::Skip => self.skip_selected(),
            EditorAction::Reuse => self.reuse_selected(),
            EditorAction::Translate => self.translate_selected(),
        }
    }

    pub(super) fn show_picker(&mut self, ctx: &egui::Context) {
        let Some(picker) = self.picker.as_mut() else {
            return;
        };
        let mode = picker.mode;
        let result = picker.show(ctx, &self.theme);
        if matches!(&result, PickerResult::None) {
            return;
        }
        self.picker = None;
        match result {
            PickerResult::None => {}
            PickerResult::Cancelled => {}
            PickerResult::Selected(path) => match mode {
                PickerMode::ScanRoot => {
                    self.root_input = path.to_string_lossy().to_string();
                    self.toast(
                        format!("已选择扫描路径：{}", path.display()),
                        ToastKind::Info,
                    );
                }
                PickerMode::CsvFile => match fs::read(&path) {
                    Ok(bytes) => {
                        let file_name = path
                            .file_name()
                            .and_then(|name| name.to_str())
                            .unwrap_or("glossary.csv")
                            .to_string();
                        let parsed = csv_import::decode_csv_bytes(&bytes)
                            .and_then(|text| csv_import::import_csv_glossary(&text));
                        match parsed {
                            Ok(result) => {
                                self.csv_preview = Some(CsvPreview {
                                    file_name,
                                    entries: result.entries,
                                    warnings: result.warnings,
                                    total_rows: result.total_rows,
                                    skipped_rows: result.skipped_rows,
                                    delimiter: result.delimiter,
                                    has_header: result.has_header,
                                });
                            }
                            Err(err) => {
                                self.toast(format!("CSV 解析失败：{err:#}"), ToastKind::Error)
                            }
                        }
                    }
                    Err(err) => self.toast(
                        format!("无法读取 CSV 文件 {}：{err}", path.display()),
                        ToastKind::Error,
                    ),
                },
                PickerMode::SkillFile => match self.skills.import_file(&path) {
                    Ok(skill) => {
                        self.settings.enabled_skills = self.skills.enabled_ids();
                        self.settings_dirty = true;
                        self.selected_skill = Some(skill.id.clone());
                        self.skill_editor = Some(SkillEditor::from_skill(&skill));
                        self.toast(
                            format!("已导入技能「{}」并自动启用", skill.name),
                            ToastKind::Success,
                        );
                    }
                    Err(err) => self.toast(format!("技能导入失败：{err:#}"), ToastKind::Error),
                },
                PickerMode::ExternalPack => self.start_external_import(path),
            },
        }
    }

    fn apply_glossary_reuse_current(&mut self) {
        let Some(pkg_id) = self.selected_package.clone() else {
            self.toast("请先选择一个内容包", ToastKind::Warning);
            return;
        };
        let glossary = match self.db.glossary_for_reuse() {
            Ok(entries) => entries,
            Err(err) => {
                self.toast(format!("读取术语库失败：{err:#}"), ToastKind::Error);
                return;
            }
        };
        let mut matched = 0usize;
        if let Some(scan) = &mut self.scan {
            if let Some(pkg) = scan.packages.iter_mut().find(|pkg| pkg.id == pkg_id) {
                for unit in &mut pkg.units {
                    if !unit.target.trim().is_empty() || unit.status == TranslationStatus::Skipped {
                        continue;
                    }
                    let source = unit.source.trim();
                    if source.is_empty() {
                        continue;
                    }
                    if let Some(entry) = glossary.iter().find(|entry| {
                        entry.approved
                            && !entry.target.trim().is_empty()
                            && entry.source.trim().eq_ignore_ascii_case(source)
                    }) {
                        unit.target = entry.target.clone();
                        unit.status = TranslationStatus::GlossaryReused;
                        unit.glossary_reused = true;
                        matched += 1;
                    }
                }
            }
        }
        if matched > 0 {
            self.toast(
                format!("当前内容包已从术语库复用 {matched} 条译文"),
                ToastKind::Success,
            );
        } else {
            self.toast("当前内容包的待译条目没有命中已批准术语", ToastKind::Info);
        }
    }

    fn reuse_selected(&mut self) {
        let Some(unit_id) = self.selected_unit.clone() else {
            return;
        };
        let snapshot = self
            .scan
            .as_ref()
            .and_then(|scan| {
                scan.packages
                    .iter()
                    .flat_map(|pkg| pkg.units.iter())
                    .find(|unit| unit.id == unit_id)
            })
            .map(|unit| unit.source.clone());
        let Some(source) = snapshot else {
            return;
        };
        if source.trim().is_empty() {
            self.toast("原文为空，无法匹配术语", ToastKind::Warning);
            return;
        }
        let glossary = match self.db.glossary_for_reuse() {
            Ok(entries) => entries,
            Err(err) => {
                self.toast(format!("读取术语库失败：{err:#}"), ToastKind::Error);
                return;
            }
        };
        let Some(entry) = glossary.iter().find(|entry| {
            entry.approved
                && !entry.target.trim().is_empty()
                && entry.source.trim().eq_ignore_ascii_case(source.trim())
        }) else {
            self.toast("术语库中没有与该原文匹配的已批准条目", ToastKind::Info);
            return;
        };
        let target = entry.target.clone();
        if let Some(scan) = &mut self.scan {
            if let Some(unit) = scan
                .packages
                .iter_mut()
                .flat_map(|pkg| pkg.units.iter_mut())
                .find(|unit| unit.id == unit_id)
            {
                unit.target = target;
                unit.status = TranslationStatus::GlossaryReused;
                unit.glossary_reused = true;
            }
        }
        self.toast("已复用术语库译文", ToastKind::Success);
    }

    fn approve_selected(&mut self, add_to_glossary: bool) {
        let Some(unit_id) = self.selected_unit.clone() else {
            return;
        };
        let snapshot = self.scan.as_ref().and_then(|scan| {
            scan.packages.iter().find_map(|pkg| {
                pkg.units
                    .iter()
                    .find(|unit| unit.id == unit_id)
                    .map(|unit| {
                        (
                            pkg.kind,
                            unit.source.clone(),
                            unit.target.clone(),
                            unit.note.clone(),
                        )
                    })
            })
        });
        let Some((kind, source, target, note)) = snapshot else {
            return;
        };
        if target.trim().is_empty() {
            self.toast("译文为空，无法通过审核", ToastKind::Warning);
            return;
        }
        let mut glossary_added = false;
        if add_to_glossary {
            let entry = NewGlossaryEntry {
                source: source.trim().to_string(),
                target: target.trim().to_string(),
                category: kind.label().to_string(),
                note: note.trim().to_string(),
                approved: true,
                origin: "review".to_string(),
            };
            match self.db.upsert_glossary(&entry) {
                Ok(_) => glossary_added = true,
                Err(err) => self.toast(
                    format!("译文已通过，但写入术语库失败：{err:#}"),
                    ToastKind::Warning,
                ),
            }
        }
        if let Some(scan) = &mut self.scan {
            if let Some(unit) = scan
                .packages
                .iter_mut()
                .flat_map(|pkg| pkg.units.iter_mut())
                .find(|unit| unit.id == unit_id)
            {
                unit.status = TranslationStatus::Approved;
                unit.glossary_reused = false;
            }
        }
        let old_target = self
            .review_baseline
            .as_ref()
            .filter(|(id, _)| id == &unit_id)
            .map(|(_, old)| old.clone())
            .unwrap_or_else(|| target.clone());
        if let Err(err) = self.db.record_review(
            &unit_id,
            &source,
            &old_target,
            &target,
            if add_to_glossary {
                "approved+glossary"
            } else {
                "approved"
            },
        ) {
            self.toast(format!("审核记录写入失败：{err:#}"), ToastKind::Warning);
        }
        if glossary_added {
            self.refresh_glossary();
            self.toast("已通过审核，并将该条译文加入术语库", ToastKind::Success);
        } else {
            self.toast("已通过审核", ToastKind::Success);
        }
        self.advance_to_next_unreviewed(&unit_id);
    }

    fn skip_selected(&mut self) {
        let Some(unit_id) = self.selected_unit.clone() else {
            return;
        };
        let snapshot = self.scan.as_ref().and_then(|scan| {
            scan.packages
                .iter()
                .flat_map(|pkg| pkg.units.iter())
                .find(|unit| unit.id == unit_id)
                .map(|unit| (unit.source.clone(), unit.target.clone()))
        });
        let Some((source, target)) = snapshot else {
            return;
        };
        if let Some(scan) = &mut self.scan {
            if let Some(unit) = scan
                .packages
                .iter_mut()
                .flat_map(|pkg| pkg.units.iter_mut())
                .find(|unit| unit.id == unit_id)
            {
                unit.status = TranslationStatus::Skipped;
            }
        }
        let _ = self
            .db
            .record_review(&unit_id, &source, &target, &target, "skipped");
        self.toast("已跳过该条文本", ToastKind::Info);
        self.advance_to_next_unreviewed(&unit_id);
    }

    fn advance_to_next_unreviewed(&mut self, current_id: &str) {
        let Some(pkg_id) = self.selected_package.clone() else {
            return;
        };
        let next = self.scan.as_ref().and_then(|scan| {
            let pkg = scan.packages.iter().find(|pkg| pkg.id == pkg_id)?;
            let current = pkg.units.iter().position(|unit| unit.id == current_id)?;
            pkg.units
                .iter()
                .skip(current + 1)
                .chain(pkg.units.iter().take(current))
                .find(|unit| {
                    unit.status != TranslationStatus::Approved
                        && unit.status != TranslationStatus::Skipped
                })
                .map(|unit| unit.id.clone())
        });
        if let Some(id) = next {
            self.selected_unit = Some(id);
        }
    }

    fn translate_selected(&mut self) {
        if self.ai_active || self.scanning {
            self.toast("当前有后台任务正在运行", ToastKind::Warning);
            return;
        }
        if let Err(err) = self
            .settings
            .provider
            .validate(self.settings.active_provider)
        {
            self.toast(format!("请先完善 AI 配置：{err}"), ToastKind::Warning);
            return;
        }
        let Some(unit_id) = self.selected_unit.clone() else {
            return;
        };
        let snapshot = self.scan.as_ref().and_then(|scan| {
            scan.packages.iter().find_map(|pkg| {
                pkg.units
                    .iter()
                    .find(|unit| unit.id == unit_id)
                    .map(|unit| (pkg.id.clone(), pkg.name.clone(), pkg.kind, unit.clone()))
            })
        });
        let Some((package_id, package_name, kind, unit)) = snapshot else {
            return;
        };
        let settings = self.settings.clone();
        let skills = self.skills.relevant_enabled(kind);
        let glossary = self.db.glossary_for_reuse().unwrap_or_default();
        let (tx, rx) = mpsc::channel();
        self.ai_cancel.store(false, Ordering::SeqCst);
        self.ai_rx = Some(rx);
        self.ai_active = true;
        self.ai_total = 1;
        self.ai_done = 0;
        self.ai_failed = 0;
        self.ai_warnings.clear();
        self.ai_current = format!("正在单条翻译「{package_name}」· {}", kind.label());
        thread::spawn(move || {
            let _ = tx.send(AiMsg::Progress {
                package_name,
                kind,
                count: 1,
            });
            let result = ai::translate_batch(&settings, kind, &skills, &glossary, &[unit])
                .map_err(|err| format!("{err:#}"));
            let _ = tx.send(AiMsg::Batch {
                package_id,
                kind,
                count: 1,
                replace_existing: true,
                result,
            });
            let _ = tx.send(AiMsg::Finished);
        });
    }

    fn start_ai_translation(&mut self, package_filter: Option<String>) {
        if self.ai_active || self.scanning {
            self.toast("当前有后台任务正在运行，请稍候", ToastKind::Warning);
            return;
        }
        if let Err(err) = self
            .settings
            .provider
            .validate(self.settings.active_provider)
        {
            self.toast(
                format!("请先在“AI 与设置”中完善配置：{err}"),
                ToastKind::Warning,
            );
            return;
        }
        let mut jobs: Vec<AiJob> = Vec::new();
        if let Some(scan) = &self.scan {
            for package in &scan.packages {
                if package_filter.as_deref().is_some_and(|id| id != package.id) {
                    continue;
                }
                for kind in ContentKind::ALL {
                    if package.kind != kind {
                        continue;
                    }
                    let units: Vec<TranslationUnit> = package
                        .units
                        .iter()
                        .filter(|unit| {
                            !unit.has_translation() && unit.status != TranslationStatus::Skipped
                        })
                        .cloned()
                        .collect();
                    if !units.is_empty() {
                        jobs.push(AiJob {
                            package_id: package.id.clone(),
                            package_name: package.name.clone(),
                            kind,
                            units,
                        });
                    }
                }
            }
        }
        let total: usize = jobs.iter().map(|job| job.units.len()).sum();
        if total == 0 {
            self.toast("没有待翻译的文本", ToastKind::Info);
            return;
        }
        let batch_size = self.settings.batch_size.clamp(1, 64);
        let interval_ms = self.settings.request_interval_ms.min(10_000);
        let settings = self.settings.clone();
        let mut skill_sets: HashMap<ContentKind, Vec<Skill>> = HashMap::new();
        for kind in ContentKind::ALL {
            skill_sets.insert(kind, self.skills.relevant_enabled(kind));
        }
        let glossary = self.db.glossary_for_reuse().unwrap_or_default();
        let (tx, rx) = mpsc::channel();
        self.ai_cancel.store(false, Ordering::SeqCst);
        self.ai_rx = Some(rx);
        self.ai_active = true;
        self.ai_total = total;
        self.ai_done = 0;
        self.ai_failed = 0;
        self.ai_warnings.clear();
        self.ai_current = format!("准备翻译 {total} 条待译文本…");
        let cancel = self.ai_cancel.clone();
        thread::spawn(move || {
            'jobs: for job in jobs {
                for chunk in job.units.chunks(batch_size) {
                    if cancel.load(Ordering::SeqCst) {
                        break 'jobs;
                    }
                    let _ = tx.send(AiMsg::Progress {
                        package_name: job.package_name.clone(),
                        kind: job.kind,
                        count: chunk.len(),
                    });
                    let skills = skill_sets.get(&job.kind).map(Vec::as_slice).unwrap_or(&[]);
                    let result = ai::translate_batch(&settings, job.kind, skills, &glossary, chunk)
                        .map_err(|err| format!("{err:#}"));
                    let _ = tx.send(AiMsg::Batch {
                        package_id: job.package_id.clone(),
                        kind: job.kind,
                        count: chunk.len(),
                        replace_existing: false,
                        result,
                    });
                    let mut left = interval_ms;
                    while left > 0 && !cancel.load(Ordering::SeqCst) {
                        let step = left.min(100);
                        thread::sleep(Duration::from_millis(step));
                        left -= step;
                    }
                }
            }
            let _ = tx.send(AiMsg::Finished);
        });
    }

    fn open_writeback_plan(&mut self) {
        let Some(pkg_id) = self.selected_package.clone() else {
            self.toast("请先选择要写回的内容包", ToastKind::Warning);
            return;
        };
        let result = match self.scan.as_ref() {
            Some(scan) => writer::plan_writeback(scan, &self.db, Some(&pkg_id)),
            None => {
                self.toast("请先扫描整合包或目录", ToastKind::Warning);
                return;
            }
        };
        match result {
            Ok(plan) => {
                let files = plan.files.len();
                let units = plan.total_units;
                self.pending_writeback = Some(plan);
                self.toast(
                    format!("已生成写回计划：{files} 个文件、{units} 条文本，等待确认"),
                    ToastKind::Info,
                );
            }
            Err(err) => self.toast(format!("无法生成写回计划：{err:#}"), ToastKind::Error),
        }
    }

    fn export_packages(&mut self, package_ids: Vec<String>) {
        let Some(scan) = self.scan.as_ref() else {
            self.toast("请先扫描整合包或目录", ToastKind::Warning);
            return;
        };
        let out_dir = self.db.exports_dir();
        match exporter::export_packages(scan, &package_ids, &self.settings, &out_dir) {
            Ok(report) => {
                if report.archives.is_empty() {
                    self.toast(
                        "没有可导出的译文；模组内容需要先翻译或复用术语",
                        ToastKind::Warning,
                    );
                } else {
                    self.toast(
                        format!(
                            "已导出 {} 个汉化资源包，共 {} 个条目",
                            report.archives.len(),
                            report.total_entries
                        ),
                        ToastKind::Success,
                    );
                }
                self.export_report = Some(report);
            }
            Err(err) => self.toast(format!("导出失败：{err:#}"), ToastKind::Error),
        }
    }

    /// 「导出全部」：把整合包内所有已汉化词条合并导出为一个对应当前整合包版本的整体汉化资源包 zip。
    fn export_all_merged(&mut self) {
        let Some(scan) = self.scan.as_ref() else {
            self.toast("请先扫描整合包或目录", ToastKind::Warning);
            return;
        };
        let out_dir = self.db.exports_dir();
        match exporter::export_merged_pack(scan, &[], &self.settings, &out_dir) {
            Ok(report) => {
                if report.archives.is_empty() {
                    self.toast(
                        "没有可导出的译文；模组内容需要先翻译或复用术语",
                        ToastKind::Warning,
                    );
                } else if let Some(archive) = report.archives.first() {
                    let version = archive.mc_version.as_deref().unwrap_or("未知版本");
                    self.toast(
                        format!(
                            "已导出整合包整体汉化资源包（Minecraft {}，合并 {} 个内容包），共 {} 个条目",
                            version, archive.merged_packages, report.total_entries
                        ),
                        ToastKind::Success,
                    );
                }
                self.export_report = Some(report);
            }
            Err(err) => self.toast(format!("导出失败：{err:#}"), ToastKind::Error),
        }
    }

    pub(super) fn show_modals(&mut self, ctx: &egui::Context) {
        self.modal_glossary_editor(ctx);
        self.modal_csv_preview(ctx);
        self.modal_glossary_delete(ctx);
        self.modal_cfpa_release(ctx);
        self.modal_external_clear(ctx);
        self.modal_writeback_plan(ctx);
        self.modal_writeback_report(ctx);
        self.modal_export_report(ctx);
    }

    fn modal_glossary_editor(&mut self, ctx: &egui::Context) {
        let Some(mut editor) = self.glossary_editor.take() else {
            return;
        };
        let t = self.theme;
        let p = t.p();
        let mut open = true;
        let mut action = 0u8;
        let title = if editor.original.is_some() {
            "编辑术语"
        } else {
            "新增术语"
        };
        egui::Window::new(title)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(580.0)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new("术语会在扫描结束后、调用 AI 之前自动匹配并直接复用。")
                        .size(12.0)
                        .color(p.text_muted),
                );
                ui.add_space(8.0);
                Grid::new("glossary_editor_grid")
                    .num_columns(2)
                    .spacing([12.0, 10.0])
                    .show(ui, |ui| {
                        ui.label(RichText::new("原文").color(p.text_muted));
                        ui.add(
                            TextEdit::multiline(&mut editor.source)
                                .desired_rows(2)
                                .desired_width(420.0)
                                .hint_text("英文原文或需要统一的术语"),
                        );
                        ui.end_row();
                        ui.label(RichText::new("译文").color(p.text_muted));
                        ui.add(
                            TextEdit::multiline(&mut editor.target)
                                .desired_rows(2)
                                .desired_width(420.0)
                                .hint_text("目标语言译文"),
                        );
                        ui.end_row();
                        ui.label(RichText::new("分类").color(p.text_muted));
                        ui.add(
                            TextEdit::singleline(&mut editor.category)
                                .desired_width(220.0)
                                .hint_text("例如：模组 / 任务书 / 渲染术语"),
                        );
                        ui.end_row();
                        ui.label(RichText::new("备注").color(p.text_muted));
                        ui.add(
                            TextEdit::singleline(&mut editor.note)
                                .desired_width(420.0)
                                .hint_text("适用语境或来源说明（可选）"),
                        );
                        ui.end_row();
                        ui.label(RichText::new("状态").color(p.text_muted));
                        ui.checkbox(&mut editor.approved, "批准并允许在翻译前自动复用");
                        ui.end_row();
                    });
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if secondary_button(ui, &t, "取消", true).clicked() {
                        action = 1;
                    }
                    if primary_button(ui, &t, "保存术语", true).clicked() {
                        action = 2;
                    }
                });
            });
        if action == 1 || !open {
            self.glossary_editor = None;
            return;
        }
        if action != 2 {
            self.glossary_editor = Some(editor);
            return;
        }
        let source = editor.source.trim().to_string();
        let target = editor.target.trim().to_string();
        if source.is_empty() || target.is_empty() {
            self.toast("术语的原文和译文都不能为空", ToastKind::Warning);
            self.glossary_editor = Some(editor);
            return;
        }
        let category = if editor.category.trim().is_empty() {
            "通用".to_string()
        } else {
            editor.category.trim().to_string()
        };
        let note = editor.note.trim().to_string();
        let original = editor.original.clone();
        let result = if let Some(orig) = original {
            self.db.update_glossary(&GlossaryEntry {
                id: orig.id,
                source,
                target,
                category,
                note,
                approved: editor.approved,
                origin: orig.origin,
                created_at: orig.created_at,
                updated_at: orig.updated_at,
            })
        } else {
            self.db
                .upsert_glossary(&NewGlossaryEntry {
                    source,
                    target,
                    category,
                    note,
                    approved: editor.approved,
                    origin: "manual".to_string(),
                })
                .map(|_| ())
        };
        match result {
            Ok(()) => {
                self.glossary_editor = None;
                self.refresh_glossary();
                self.toast("术语已保存到本地 SQLite 术语库", ToastKind::Success);
            }
            Err(err) => {
                self.toast(format!("保存术语失败：{err:#}"), ToastKind::Error);
                self.glossary_editor = Some(editor);
            }
        }
    }

    fn modal_csv_preview(&mut self, ctx: &egui::Context) {
        let Some(preview) = self.csv_preview.take() else {
            return;
        };
        let t = self.theme;
        let p = t.p();
        let mut open = true;
        let mut close_requested = false;
        let mut confirm = false;
        let delimiter_label = match preview.delimiter {
            ',' => "逗号",
            ';' => "分号",
            '\t' => "Tab",
            _ => "自定义",
        };
        egui::Window::new("导入 CSV 术语表")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(660.0)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(format!("文件：{}", preview.file_name))
                        .size(13.0)
                        .strong()
                        .color(p.text),
                );
                ui.label(
                    RichText::new(format!(
                        "共读取 {} 行，可导入 {} 条术语，跳过 {} 行 · 分隔符：{} · {}",
                        preview.total_rows,
                        preview.entries.len(),
                        preview.skipped_rows,
                        delimiter_label,
                        if preview.has_header {
                            "已识别表头"
                        } else {
                            "未检测到表头，按列顺序读取"
                        }
                    ))
                    .size(12.5)
                    .color(p.text_muted),
                );
                if !preview.warnings.is_empty() {
                    ui.add_space(6.0);
                    for warning in preview.warnings.iter().take(4) {
                        ui.label(
                            RichText::new(format!("提示：{}", truncate_chars(warning, 120)))
                                .size(11.5)
                                .color(p.warning),
                        );
                    }
                    if preview.warnings.len() > 4 {
                        ui.label(
                            RichText::new(format!(
                                "另有 {} 条提示未显示",
                                preview.warnings.len() - 4
                            ))
                            .size(11.5)
                            .color(p.text_faint),
                        );
                    }
                }
                ui.add_space(8.0);
                field_label(ui, &t, "导入预览（最多显示 12 条）");
                ScrollArea::vertical()
                    .max_height(270.0)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if preview.entries.is_empty() {
                            ui.label(
                                RichText::new(
                                    "没有识别到可用的原文/译文对，请检查 CSV 列名与内容。",
                                )
                                .color(p.text_muted),
                            );
                        }
                        for (index, entry) in preview.entries.iter().take(12).enumerate() {
                            inset_card(ui, &t, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        RichText::new(format!("{:02}", index + 1))
                                            .monospace()
                                            .size(11.0)
                                            .color(p.text_faint),
                                    );
                                    ui.label(
                                        RichText::new(truncate_chars(&entry.source, 46))
                                            .size(12.5)
                                            .color(p.text),
                                    );
                                    ui.label(RichText::new("→").color(p.accent));
                                    ui.label(
                                        RichText::new(truncate_chars(&entry.target, 46))
                                            .size(12.5)
                                            .color(p.secondary),
                                    );
                                });
                                ui.horizontal_wrapped(|ui| {
                                    let status = if entry.approved {
                                        "已审核"
                                    } else {
                                        "待审核"
                                    };
                                    let status_color =
                                        if entry.approved { p.success } else { p.warning };
                                    ui.label(
                                        RichText::new(format!("分类：{}", entry.category))
                                            .size(11.0)
                                            .color(p.text_muted),
                                    );
                                    ui.label(RichText::new("·").size(11.0).color(p.text_faint));
                                    ui.label(RichText::new(status).size(11.0).color(status_color));
                                    if !entry.note.trim().is_empty() {
                                        ui.label(RichText::new("·").size(11.0).color(p.text_faint));
                                        ui.label(
                                            RichText::new(format!(
                                                "备注：{}",
                                                truncate_chars(&entry.note, 60)
                                            ))
                                            .size(11.0)
                                            .color(p.text_faint),
                                        );
                                    }
                                });
                            });
                            ui.add_space(4.0);
                        }
                    });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if secondary_button(ui, &t, "取消", true).clicked() {
                        close_requested = true;
                    }
                    if primary_button(
                        ui,
                        &t,
                        &format!("确认导入 {} 条", preview.entries.len()),
                        !preview.entries.is_empty(),
                    )
                    .clicked()
                    {
                        confirm = true;
                    }
                });
            });
        let still_open = open && !close_requested;
        if confirm {
            match self.db.import_glossary(&preview.entries) {
                Ok(imported) => {
                    self.refresh_glossary();
                    self.toast(
                        format!("CSV 术语已导入：新增或更新 {imported} 条"),
                        ToastKind::Success,
                    );
                }
                Err(err) => self.toast(format!("CSV 术语导入失败：{err:#}"), ToastKind::Error),
            }
        } else if still_open {
            self.csv_preview = Some(preview);
        }
    }

    fn modal_glossary_delete(&mut self, ctx: &egui::Context) {
        let Some(entry) = self.glossary_delete.take() else {
            return;
        };
        let t = self.theme;
        let p = t.p();
        let mut open = true;
        let mut close_requested = false;
        let mut confirm = false;
        egui::Window::new("删除术语")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(480.0)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new("确定要从本地 SQLite 术语库删除这条术语吗？")
                        .size(13.5)
                        .color(p.text),
                );
                ui.add_space(8.0);
                inset_card(ui, &t, |ui| {
                    ui.label(RichText::new(truncate_chars(&entry.source, 70)).color(p.text));
                    ui.label(
                        RichText::new(format!("→ {}", truncate_chars(&entry.target, 70)))
                            .color(p.secondary),
                    );
                });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if secondary_button(ui, &t, "取消", true).clicked() {
                        close_requested = true;
                    }
                    if danger_button(ui, &t, "确认删除", true).clicked() {
                        confirm = true;
                    }
                });
            });
        let still_open = open && !close_requested;
        if confirm {
            match self.db.delete_glossary(entry.id) {
                Ok(()) => {
                    self.refresh_glossary();
                    self.toast("术语已删除", ToastKind::Info);
                }
                Err(err) => self.toast(format!("删除术语失败：{err:#}"), ToastKind::Error),
            }
        } else if still_open {
            self.glossary_delete = Some(entry);
        }
    }

    fn modal_cfpa_release(&mut self, ctx: &egui::Context) {
        let Some(release) = self.cfpa_release.clone() else {
            return;
        };
        let t = self.theme;
        let p = t.p();
        let mut open = true;
        let mut close_requested = false;
        let mut download: Option<CfpaAsset> = None;
        egui::Window::new("从 CFPA 获取开源汉化资源包")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(640.0)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(format!(
                        "已获取最新 Release：{}（{}）",
                        release.name, release.tag
                    ))
                    .size(13.5)
                    .strong()
                    .color(p.text),
                );
                ui.horizontal_wrapped(|ui| {
                    pill(ui, &t, &release.tag, p.secondary);
                    if !release.published_at.is_empty() {
                        pill(ui, &t, &release.published_at, p.text_muted);
                    }
                    ui.hyperlink_to("在 GitHub 查看 Release", release.html_url.as_str());
                });
                ui.add_space(8.0);
                field_label(ui, &t, "选择适配 Minecraft 版本 / 加载器的资源包");
                let selected_text = self
                    .cfpa_selected_asset
                    .clone()
                    .unwrap_or_else(|| "请选择资源包".to_string());
                ComboBox::from_id_salt("cfpa_asset_combo")
                    .width(ui.available_width().min(590.0))
                    .selected_text(selected_text)
                    .show_ui(ui, |ui| {
                        for asset in &release.assets {
                            let selected =
                                self.cfpa_selected_asset.as_deref() == Some(asset.name.as_str());
                            let label = format!(
                                "{} · {}",
                                asset.name,
                                cfpa_human_size(asset.size)
                            );
                            if ui.selectable_label(selected, label).clicked() {
                                self.cfpa_selected_asset = Some(asset.name.clone());
                            }
                        }
                    });
                ui.add_space(4.0);
                ui.label(
                    RichText::new(format!(
                        "当前语言设置：{} → {}。导入后按“命名空间 + 语言键”自动匹配，原文校验一致才复用，命中内容不会提交给 AI。",
                        self.settings.source_lang, self.settings.target_lang
                    ))
                    .size(11.5)
                    .color(p.text_muted),
                );
                ui.add_space(8.0);
                inset_card(ui, &t, |ui| {
                    ui.label(
                        RichText::new(CFPA_ATTRIBUTION)
                            .size(11.5)
                            .color(p.text_muted),
                    );
                    ui.horizontal_wrapped(|ui| {
                        ui.hyperlink_to("CFPAOrg/Minecraft-Mod-Language-Package", CFPA_REPO_URL);
                        ui.hyperlink_to("贡献者名单", CFPA_CONTRIBUTORS_URL);
                        ui.label(RichText::new(format!("· {CFPA_LICENSE}")).color(p.secondary));
                        ui.hyperlink_to("许可说明", CFPA_LICENSE_URL);
                    });
                    ui.label(
                        RichText::new(format!(
                            "导出含 CFPA 译文的资源包时将附带 CREDITS.txt 与 {CFPA_LICENSE_FILE} 许可全文，并按署名、非商业与相同方式共享要求再分发。"
                        ))
                        .size(11.0)
                        .color(p.text_faint),
                    );
                });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if secondary_button(ui, &t, "取消", true).clicked() {
                        close_requested = true;
                    }
                    let selected_asset = self.cfpa_selected_asset.as_ref().and_then(|name| {
                        release.assets.iter().find(|asset| &asset.name == name).cloned()
                    });
                    if primary_button(ui, &t, "下载并导入", selected_asset.is_some()).clicked() {
                        download = selected_asset;
                    }
                });
            });
        if let Some(asset) = download {
            self.start_cfpa_download(&release, &asset);
            return;
        }
        if !open || close_requested {
            self.cfpa_release = None;
            self.cfpa_selected_asset = None;
        }
    }

    fn modal_external_clear(&mut self, ctx: &egui::Context) {
        if !self.external_clear_confirm {
            return;
        }
        let t = self.theme;
        let p = t.p();
        let mut open = true;
        let mut close_requested = false;
        let mut confirm = false;
        egui::Window::new("清除外部汉化索引")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(500.0)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(
                        "确定要清除程序 SQLite 中已导入的全部外部汉化资源包索引吗？",
                    )
                    .size(13.5)
                    .color(p.text),
                );
                ui.add_space(6.0);
                ui.label(
                    RichText::new(
                        "只会清除外部索引，不会删除已下载的 zip 文件，也不会改动当前扫描结果中已经复用的译文。之后可以重新导入或再次获取 CFPA 资源包。",
                    )
                    .size(11.5)
                    .color(p.text_muted),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if secondary_button(ui, &t, "取消", true).clicked() {
                        close_requested = true;
                    }
                    if danger_button(ui, &t, "确认清除", true).clicked() {
                        confirm = true;
                    }
                });
            });
        if confirm {
            match self.db.clear_external_packs() {
                Ok(()) => {
                    self.external_clear_confirm = false;
                    self.refresh_external_summary();
                    self.toast("已清除外部汉化索引", ToastKind::Info);
                }
                Err(err) => self.toast(format!("清除外部索引失败：{err:#}"), ToastKind::Error),
            }
        } else if !open || close_requested {
            self.external_clear_confirm = false;
        }
    }

    fn modal_writeback_plan(&mut self, ctx: &egui::Context) {
        let Some(plan) = self.pending_writeback.take() else {
            return;
        };
        let t = self.theme;
        let p = t.p();
        let mut open = true;
        let mut close_requested = false;
        let mut confirm = false;
        egui::Window::new("确认写回原文件")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(650.0)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new("写回前将先完整备份原文件")
                        .size(17.0)
                        .strong()
                        .color(p.warning),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new(
                        "即将修改以下磁盘源文件。程序会先创建备份，再按扫描区间写回译文；请确认这些文件确实需要修改。",
                    )
                    .size(12.5)
                    .color(p.text_muted),
                );
                ui.add_space(10.0);
                inset_card(ui, &t, |ui| {
                    kv_row(ui, &t, "计划创建时间", &plan.created_at);
                    kv_row(
                        ui,
                        &t,
                        "将写回文件",
                        &format!("{} 个", plan.files.len()),
                    );
                    kv_row(ui, &t, "将写入文本", &format!("{} 条", plan.total_units));
                    kv_row(
                        ui,
                        &t,
                        "备份目录",
                        &plan.backup_root.to_string_lossy(),
                    );
                });
                if !plan.warnings.is_empty() {
                    ui.add_space(6.0);
                    for warning in plan.warnings.iter().take(4) {
                        ui.label(
                            RichText::new(format!("注意：{}", truncate_chars(warning, 130)))
                                .size(11.5)
                                .color(p.warning),
                        );
                    }
                }
                ui.add_space(8.0);
                field_label(ui, &t, "文件列表");
                ScrollArea::vertical()
                    .max_height(190.0)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for file in plan.files.iter().take(20) {
                            ui.horizontal(|ui| {
                                pill(ui, &t, &format!("{} 条", file.units.len()), p.accent);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(file.source_path.to_string_lossy())
                                            .size(12.0)
                                            .color(p.text_muted),
                                    )
                                    .truncate(),
                                );
                            });
                        }
                        if plan.files.len() > 20 {
                            ui.label(
                                RichText::new(format!(
                                    "……另有 {} 个文件",
                                    plan.files.len() - 20
                                ))
                                .size(11.5)
                                .color(p.text_faint),
                            );
                        }
                    });
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if secondary_button(ui, &t, "取消，不修改任何文件", true).clicked() {
                        close_requested = true;
                    }
                    if danger_button(ui, &t, "确认备份并写回", true).clicked() {
                        confirm = true;
                    }
                });
            });
        let still_open = open && !close_requested;
        if confirm {
            match writer::execute_writeback(&plan) {
                Ok(report) => {
                    self.toast(
                        format!(
                            "写回完成：{} 个文件，{} 条文本；备份位于 {}",
                            report.files_written,
                            report.units_written,
                            report.backup_root.display()
                        ),
                        ToastKind::Success,
                    );
                    self.writeback_report = Some(report);
                }
                Err(err) => self.toast(format!("写回失败：{err:#}"), ToastKind::Error),
            }
        } else if still_open {
            self.pending_writeback = Some(plan);
        }
    }

    fn modal_writeback_report(&mut self, ctx: &egui::Context) {
        let Some(report) = self.writeback_report.take() else {
            return;
        };
        let t = self.theme;
        let p = t.p();
        let mut open = true;
        let mut close_requested = false;
        egui::Window::new("写回完成")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(620.0)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new("原文件已完成备份并写入译文")
                        .size(16.0)
                        .strong()
                        .color(p.success),
                );
                ui.add_space(8.0);
                inset_card(ui, &t, |ui| {
                    kv_row(
                        ui,
                        &t,
                        "已写入文件",
                        &format!("{} 个", report.files_written),
                    );
                    kv_row(
                        ui,
                        &t,
                        "已写入文本",
                        &format!("{} 条", report.units_written),
                    );
                    kv_row(ui, &t, "备份目录", &report.backup_root.to_string_lossy());
                    kv_row(ui, &t, "备份清单", &report.manifest_path.to_string_lossy());
                });
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if secondary_button(ui, &t, "复制备份目录", true).clicked() {
                        ui.ctx()
                            .copy_text(report.backup_root.to_string_lossy().to_string());
                    }
                    if primary_button(ui, &t, "关闭", true).clicked() {
                        close_requested = true;
                    }
                });
            });
        if open && !close_requested {
            self.writeback_report = Some(report);
        }
    }

    fn modal_export_report(&mut self, ctx: &egui::Context) {
        let Some(report) = self.export_report.take() else {
            return;
        };
        let t = self.theme;
        let p = t.p();
        let mut open = true;
        let mut close_requested = false;
        egui::Window::new("导出结果")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(680.0)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                let merged_archive = report
                    .archives
                    .iter()
                    .find(|archive| archive.mc_version.is_some());
                if report.archives.is_empty() {
                    ui.label(
                        RichText::new("本次没有生成汉化资源包")
                            .size(15.0)
                            .strong()
                            .color(p.warning),
                    );
                } else if let Some(merged) = merged_archive {
                    ui.label(
                        RichText::new(format!(
                            "已生成 1 个整合包整体汉化资源包（Minecraft {}，合并 {} 个内容包），共 {} 个语言条目",
                            merged.mc_version.as_deref().unwrap_or("未知版本"),
                            merged.merged_packages,
                            report.total_entries
                        ))
                        .size(13.5)
                        .color(p.text),
                    );
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new(
                            "把所有已汉化词条合并进同一个 zip，pack_format 已按整合包 Minecraft 版本生成；放入 resourcepacks 目录并在游戏中启用即可。任务书、KubeJS 等非语言文件请使用「写回原文件」。",
                        )
                        .size(11.5)
                        .color(p.text_muted),
                    );
                } else {
                    ui.label(
                        RichText::new(format!(
                            "已生成 {} 个可直接加载的汉化资源包，共 {} 个语言条目",
                            report.archives.len(),
                            report.total_entries
                        ))
                        .size(13.5)
                        .color(p.text),
                    );
                }
                ui.add_space(8.0);
                ScrollArea::vertical()
                    .max_height(280.0)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for archive in &report.archives {
                            inset_card(ui, &t, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        RichText::new(format!(
                                            "{} {}",
                                            archive.kind.glyph(),
                                            archive.name
                                        ))
                                        .size(13.0)
                                        .strong()
                                        .color(p.text),
                                    );
                                    if let Some(version) = archive.mc_version.as_deref() {
                                        pill(ui, &t, &format!("Minecraft {}", version), p.secondary);
                                        pill(
                                            ui,
                                            &t,
                                            &format!("合并 {} 个内容包", archive.merged_packages),
                                            p.accent_hover,
                                        );
                                    }
                                    pill(ui, &t, &format!("{} 条", archive.entries), p.success);
                                });
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(archive.path.to_string_lossy())
                                            .monospace()
                                            .size(11.0)
                                            .color(p.text_muted),
                                    )
                                    .wrap()
                                    .selectable(true),
                                );
                                if ui.small_button("复制资源包路径").clicked() {
                                    ui.ctx()
                                        .copy_text(archive.path.to_string_lossy().to_string());
                                }
                            });
                            ui.add_space(5.0);
                        }
                        if !report.warnings.is_empty() {
                            ui.add_space(4.0);
                            field_label(ui, &t, "提示");
                            for warning in report.warnings.iter().take(8) {
                                ui.label(
                                    RichText::new(format!("· {}", truncate_chars(warning, 130)))
                                        .size(11.5)
                                        .color(p.warning),
                                );
                            }
                        }
                    });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if secondary_button(ui, &t, "复制导出目录", true).clicked() {
                        ui.ctx()
                            .copy_text(self.db.exports_dir().to_string_lossy().to_string());
                    }
                    if primary_button(ui, &t, "关闭", true).clicked() {
                        close_requested = true;
                    }
                });
            });
        if open && !close_requested {
            self.export_report = Some(report);
        }
    }

    // ============================ 术语库 ============================

    pub(super) fn page_glossary(&mut self, ui: &mut egui::Ui) {
        let t = self.theme;
        let p = t.p();
        let stats = self.glossary_stats.clone();

        enum GlossaryRowAction {
            Edit(GlossaryEntry),
            Delete(GlossaryEntry),
            Toggle(GlossaryEntry),
        }

        ScrollArea::vertical()
            .id_salt("caimeng_page_glossary")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                widgets::card(ui, &t, |ui| {
                    ui.horizontal(|ui| {
                        section_header(
                            ui,
                            &t,
                            "本地术语库",
                            "翻译开始前自动命中已批准术语并直接复用；审核通过的译文可沉淀到这里。全部保存在运行目录下的 SQLite 中。",
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            pill(ui, &t, &format!("SQLite · {} 条", stats.total), p.secondary);
                        });
                    });
                    ui.add_space(10.0);
                    ui.horizontal_wrapped(|ui| {
                        stat_tile(ui, &t, "术语总数", &stats.total.to_string(), "全部条目", p.accent);
                        stat_tile(ui, &t, "已批准", &stats.approved.to_string(), "可自动复用", p.success);
                        stat_tile(
                            ui,
                            &t,
                            "分类数",
                            &stats.categories.len().to_string(),
                            "按领域归类",
                            p.secondary,
                        );
                    });
                });

                ui.add_space(10.0);
                widgets::card(ui, &t, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("搜索").size(12.5).color(p.text_muted));
                        if ui
                            .add(
                                TextEdit::singleline(&mut self.glossary_search)
                                    .desired_width(250.0)
                                    .hint_text("按原文 / 译文 / 备注筛选"),
                            )
                            .changed()
                        {
                            self.glossary_dirty = true;
                        }
                        if ui
                            .checkbox(&mut self.glossary_only_approved, "仅显示已批准")
                            .changed()
                        {
                            self.glossary_dirty = true;
                        }
                        if secondary_button(ui, &t, "刷新", true).clicked() {
                            self.glossary_dirty = true;
                        }
                        ui.label(RichText::new("分类").size(12.5).color(p.text_muted));
                        let selected_category = self
                            .glossary_category
                            .clone()
                            .unwrap_or_else(|| "全部分类".to_string());
                        ComboBox::from_id_salt("glossary_category_combo")
                            .width(188.0)
                            .height(360.0)
                            .selected_text(selected_category)
                            .show_ui(ui, |ui| {
                                if ui
                                    .selectable_label(
                                        self.glossary_category.is_none(),
                                        format!("全部分类 · {}", stats.total),
                                    )
                                    .clicked()
                                {
                                    self.glossary_category = None;
                                    self.glossary_dirty = true;
                                }
                                for (category, count) in &stats.categories {
                                    let selected = self.glossary_category.as_deref()
                                        == Some(category.as_str());
                                    if ui
                                        .selectable_label(selected, format!("{category} · {count}"))
                                        .clicked()
                                    {
                                        self.glossary_category = Some(category.clone());
                                        self.glossary_dirty = true;
                                    }
                                }
                            });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if primary_button(ui, &t, "＋ 新增术语", true).clicked() {
                                self.glossary_editor = Some(GlossaryEditor::new());
                            }
                            if soft_button(ui, &t, "导入 CSV 术语表", true).clicked() {
                                self.picker = Some(super::PathPicker::new(PickerMode::CsvFile, ""));
                            }
                        });
                    });
                    ui.add_space(5.0);
                    ui.label(
                        RichText::new(
                            "CSV 格式：表头支持 source,target 或 原文,译文，可选 category,note,approved（分类,备注,已审核）；支持逗号、分号或 Tab 分隔。",
                        )
                        .size(11.0)
                        .color(p.text_faint),
                    );
                    if self.glossary_dirty {
                        self.refresh_glossary();
                    }
                });

                ui.add_space(10.0);
                {
                    let ext_entry_count = self.external_summary.entry_count;
                    let ext_namespace_count = self.external_summary.namespace_count;
                    let ext_packs: Vec<_> = self.external_summary.packs.clone();
                    let busy = self.external_busy || self.cfpa_fetching;
                    let cfpa_fetching = self.cfpa_fetching;
                    let cfpa_error = self.cfpa_error.clone();
                    widgets::card(ui, &t, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("外部汉化资源包复用")
                                    .size(18.0)
                                    .strong()
                                    .color(p.text),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                pill(
                                    ui,
                                    &t,
                                    &format!("外部索引 · {ext_entry_count} 条"),
                                    p.secondary,
                                );
                            });
                        });
                        ui.add_space(1.0);
                        ui.label(
                            RichText::new(
                                "导入开源汉化资源包（如 CFPA 的 Minecraft 模组汉化万用包）或已解压目录；扫描时按「命名空间 + 语言键」直接复用命中译文，命中内容不会提交给 AI。",
                            )
                            .size(12.5)
                            .color(p.text_muted),
                        );
                        ui.add_space(10.0);
                        ui.horizontal_wrapped(|ui| {
                            stat_tile(
                                ui,
                                &t,
                                "外部译文",
                                &ext_entry_count.to_string(),
                                "命中即复用",
                                p.accent,
                            );
                            stat_tile(
                                ui,
                                &t,
                                "覆盖命名空间",
                                &ext_namespace_count.to_string(),
                                "模组 / 资源包",
                                p.secondary,
                            );
                            stat_tile(
                                ui,
                                &t,
                                "已导入资源包",
                                &ext_packs.len().to_string(),
                                "保存在 SQLite",
                                p.success,
                            );
                        });
                        ui.add_space(8.0);
                        ui.horizontal_wrapped(|ui| {
                            if soft_button(ui, &t, "导入本地资源包 / 目录", !busy).clicked() {
                                self.picker =
                                    Some(super::PathPicker::new(PickerMode::ExternalPack, ""));
                            }
                            if secondary_button(ui, &t, "从 CFPA 获取最新资源包…", !busy).clicked()
                            {
                                self.start_cfpa_fetch();
                            }
                            if danger_button(
                                ui,
                                &t,
                                "清除外部索引",
                                !busy && ext_entry_count > 0,
                            )
                            .clicked()
                            {
                                self.external_clear_confirm = true;
                            }
                            if busy {
                                ui.spinner();
                                ui.label(
                                    RichText::new(if cfpa_fetching {
                                        "正在获取 CFPA 最新 Release…"
                                    } else {
                                        "正在导入外部汉化资源包…"
                                    })
                                    .size(12.0)
                                    .color(p.text_muted),
                                );
                            }
                        });
                        if let Some(err) = &cfpa_error {
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(format!("获取 CFPA Release 失败：{err}"))
                                    .size(11.5)
                                    .color(p.danger),
                            );
                        }
                        ui.add_space(6.0);
                        if ext_packs.is_empty() {
                            ui.label(
                                RichText::new(
                                    "尚未导入外部资源包。可点击上方按钮导入本地 ZIP / 已解压目录，或直接从 CFPA 最新 Release 下载；导入后对当前扫描结果立即生效。",
                                )
                                .size(11.5)
                                .color(p.text_faint),
                            );
                        } else {
                            for pack in &ext_packs {
                                inset_card(ui, &t, |ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(
                                            RichText::new(&pack.name)
                                                .size(12.5)
                                                .strong()
                                                .color(p.text),
                                        );
                                        pill(ui, &t, &pack.kind, p.secondary);
                                        if let Some(tag) = &pack.release_tag {
                                            if !tag.trim().is_empty() {
                                                pill(ui, &t, tag, p.accent);
                                            }
                                        }
                                        pill(ui, &t, &pack.license, p.success);
                                    });
                                    ui.label(
                                        RichText::new(format!(
                                            "{} 条译文 · {} 个命名空间 · 导入于 {}",
                                            pack.entries, pack.namespaces, pack.imported_at
                                        ))
                                        .size(11.0)
                                        .color(p.text_faint),
                                    );
                                    if !pack.attribution.trim().is_empty() {
                                        ui.label(
                                            RichText::new(truncate_chars(&pack.attribution, 140))
                                                .size(10.5)
                                                .color(p.text_faint),
                                        );
                                    }
                                });
                                ui.add_space(4.0);
                            }
                        }
                        ui.add_space(6.0);
                        inset_card(ui, &t, |ui| {
                            ui.label(
                                RichText::new("开源致谢")
                                    .size(12.5)
                                    .strong()
                                    .color(p.text),
                            );
                            ui.add_space(2.0);
                            ui.label(
                                RichText::new(CFPA_ATTRIBUTION)
                                    .size(11.5)
                                    .color(p.text_muted),
                            );
                            ui.horizontal_wrapped(|ui| {
                                ui.hyperlink_to(
                                    "CFPAOrg/Minecraft-Mod-Language-Package",
                                    CFPA_REPO_URL,
                                );
                                ui.hyperlink_to("贡献者名单", CFPA_CONTRIBUTORS_URL);
                                pill(ui, &t, CFPA_LICENSE, p.secondary);
                                ui.hyperlink_to("查看许可说明", CFPA_LICENSE_URL);
                            });
                            ui.label(
                                RichText::new(format!(
                                    "含 CFPA 译文的导出资源包会附带 CREDITS.txt 与 {CFPA_LICENSE_FILE}；再分发须署名、非商业、注明修改并相同方式共享。"
                                ))
                                .size(11.0)
                                .color(p.text_faint),
                            );
                            ui.add_space(2.0);
                            ui.label(
                                RichText::new(LOCAL_ATTRIBUTION)
                                    .size(11.0)
                                    .color(p.text_faint),
                            );
                        });
                    });
                }

                ui.add_space(10.0);
                let entries = self.glossary.clone();
                if entries.is_empty() {
                    widgets::card(ui, &t, |ui| {
                        empty_state(
                            ui,
                            &t,
                            "▦",
                            "术语库还是空的",
                            "可以手动新增术语、导入 CSV 术语表，或在审核译文时一键加入术语库。",
                        );
                    });
                    return;
                }

                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(format!("共 {} 条匹配结果", entries.len()))
                            .size(12.0)
                            .color(p.text_muted),
                    );
                    if let Some(category) = &self.glossary_category {
                        pill(ui, &t, &format!("分类：{category}"), p.secondary);
                    }
                    ui.label(
                        RichText::new("· 已批准的术语会在扫描结束与开始翻译前自动复用")
                            .size(11.5)
                            .color(p.text_faint),
                    );
                });
                ui.add_space(4.0);

                let mut action: Option<GlossaryRowAction> = None;
                for entry in entries.iter().take(400) {
                    ui.push_id(entry.id, |ui| {
                        inset_card(ui, &t, |ui| {
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.label(
                                        RichText::new(truncate_chars(&entry.source, 96))
                                            .size(13.5)
                                            .strong()
                                            .color(p.text),
                                    );
                                    ui.label(
                                        RichText::new(format!(
                                            "→ {}",
                                            truncate_chars(&entry.target, 110)
                                        ))
                                        .size(12.5)
                                        .color(p.accent_hover),
                                    );
                                    ui.add_space(2.0);
                                    ui.horizontal_wrapped(|ui| {
                                        pill(ui, &t, &entry.category, p.secondary);
                                        if entry.approved {
                                            pill(ui, &t, "已批准", p.success);
                                        } else {
                                            pill(ui, &t, "待审核", p.warning);
                                        }
                                        ui.label(
                                            RichText::new(format!(
                                                "来源 {} · 更新 {}",
                                                entry.origin, entry.updated_at
                                            ))
                                            .size(11.0)
                                            .color(p.text_faint),
                                        );
                                        if !entry.note.trim().is_empty() {
                                            ui.label(
                                                RichText::new(format!(
                                                    "备注：{}",
                                                    truncate_chars(&entry.note, 48)
                                                ))
                                                .size(11.0)
                                                .color(p.text_faint),
                                            );
                                        }
                                    });
                                });
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if danger_button(ui, &t, "删除", true).clicked() {
                                        action = Some(GlossaryRowAction::Delete(entry.clone()));
                                    }
                                    if secondary_button(ui, &t, "编辑", true).clicked() {
                                        action = Some(GlossaryRowAction::Edit(entry.clone()));
                                    }
                                    let toggle_label = if entry.approved {
                                        "撤回批准"
                                    } else {
                                        "批准复用"
                                    };
                                    if soft_button(ui, &t, toggle_label, true).clicked() {
                                        action = Some(GlossaryRowAction::Toggle(entry.clone()));
                                    }
                                });
                            });
                        });
                    });
                }
                if entries.len() > 400 {
                    ui.label(
                        RichText::new(format!(
                            "仅显示前 400 条，当前共有 {} 条；可使用搜索缩小范围。",
                            entries.len()
                        ))
                        .size(11.5)
                        .color(p.text_faint),
                    );
                }

                if let Some(action) = action {
                    match action {
                        GlossaryRowAction::Edit(entry) => {
                            self.glossary_editor = Some(GlossaryEditor::from_entry(&entry));
                        }
                        GlossaryRowAction::Delete(entry) => {
                            self.glossary_delete = Some(entry);
                        }
                        GlossaryRowAction::Toggle(mut entry) => {
                            entry.approved = !entry.approved;
                            match self.db.update_glossary(&entry) {
                                Ok(()) => {
                                    let message = if entry.approved {
                                        "已批准，该术语将参与翻译前自动复用"
                                    } else {
                                        "已撤回批准，该术语不再自动复用"
                                    };
                                    self.refresh_glossary();
                                    self.toast(message, ToastKind::Info);
                                }
                                Err(err) => self.toast(
                                    format!("更新术语失败：{err:#}"),
                                    ToastKind::Error,
                                ),
                            }
                        }
                    }
                }
                ui.add_space(8.0);
            });
    }

    // ============================ 提示词 ============================

    pub(super) fn page_prompts(&mut self, ui: &mut egui::Ui) {
        let t = self.theme;
        let p = t.p();
        let kind = self.prompt_kind;
        let mut switch_kind: Option<ContentKind> = None;
        let mut reset_prompt = false;

        ScrollArea::vertical()
            .id_salt("caimeng_page_prompts")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("内容类型").size(12.0).color(p.text_muted));
                    for k in ContentKind::ALL {
                        let selected = k == kind;
                        let color = kind_color(&t, k);
                        let btn = egui::Button::new(
                            RichText::new(format!("{} {}", k.glyph(), k.label()))
                                .size(12.5)
                                .color(if selected {
                                    contrast_text(p.accent)
                                } else {
                                    color
                                }),
                        )
                        .fill(if selected { p.accent } else { p.card })
                        .stroke(Stroke::new(
                            1.0_f32,
                            if selected { p.accent } else { p.border },
                        ))
                        .rounding(egui::Rounding::same(99.0));
                        if ui.add(btn).clicked() {
                            switch_kind = Some(k);
                        }
                    }
                });

                ui.add_space(10.0);
                widgets::card(ui, &t, |ui| {
                    ui.horizontal(|ui| {
                        section_header(
                            ui,
                            &t,
                            &format!("{} · {}提示词", kind.glyph(), kind.label()),
                            "只对当前内容类型生效；AI 每次请求都会同时收到系统保留规则与已启用的 Skills。",
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if secondary_button(ui, &t, "恢复默认", true).clicked() {
                                reset_prompt = true;
                            }
                        });
                    });
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(format!(
                            "领域提示：{}",
                            prompts::kind_context_hint(kind)
                        ))
                        .size(12.0)
                        .color(p.accent_hover),
                    );
                    ui.add_space(6.0);
                    let mut text = self.settings.prompt_for(kind);
                    let response = ui.add(
                        TextEdit::multiline(&mut text)
                            .desired_width(f32::INFINITY)
                            .desired_rows(15)
                            .font(egui::TextStyle::Monospace)
                            .hint_text("描述该内容类型的翻译要求、语气、格式与注意事项…"),
                    );
                    if response.changed() {
                        self.settings
                            .prompt_templates
                            .insert(kind.prompt_key().to_string(), text.clone());
                        self.settings_dirty = true;
                    }
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "{} 字符 · 修改后自动保存到本地 SQLite 设置",
                                text.chars().count()
                            ))
                            .size(11.0)
                            .color(p.text_faint),
                        );
                        ui.label(
                            RichText::new("· 提示词只影响 AI 草稿，最终译文仍需人工审核")
                                .size(11.0)
                                .color(p.text_faint),
                        );
                    });
                });

                ui.add_space(10.0);
                widgets::card(ui, &t, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("系统保留规则（只读）")
                                .size(14.5)
                                .strong()
                                .color(p.text),
                        );
                        pill(ui, &t, "每次请求自动附加", p.warning);
                    });
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(
                            "以下规则由程序在每次请求时自动附加，用于约束输出格式、占位符、颜色代码与术语一致性，无法被自定义提示词覆盖。",
                        )
                        .size(12.0)
                        .color(p.text_muted),
                    );
                    ui.add_space(6.0);
                    inset_card(ui, &t, |ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(prompts::system_contract(
                                    self.settings.target_language_name(),
                                ))
                                .size(12.0)
                                .monospace()
                                .color(p.text_muted),
                            )
                            .wrap(),
                        );
                    });
                });
                ui.add_space(8.0);
            });

        if let Some(k) = switch_kind {
            self.prompt_kind = k;
        }
        if reset_prompt {
            self.settings.reset_prompt(kind);
            self.settings_dirty = true;
            self.toast(
                format!("已恢复「{}」的默认提示词", kind.label()),
                ToastKind::Info,
            );
        }
    }

    // ============================ AI Skills ============================

    pub(super) fn page_skills(&mut self, ui: &mut egui::Ui) {
        let t = self.theme;
        let p = t.p();

        struct SkillRow {
            id: String,
            name: String,
            description: String,
            built_in: bool,
            enabled: bool,
            category: ContentKind,
        }

        let rows: Vec<SkillRow> = self
            .skills
            .skills()
            .iter()
            .map(|s| SkillRow {
                id: s.id.clone(),
                name: s.name.clone(),
                description: s.description.clone(),
                built_in: s.built_in,
                enabled: s.enabled,
                category: s.category,
            })
            .collect();
        let selected = self.selected_skill.clone();
        let enabled_count = rows.iter().filter(|r| r.enabled).count();
        let builtin_count = rows.iter().filter(|r| r.built_in).count();

        let mut editor_opt = self.skill_editor.take();
        let mut editor_action = 0u8;
        let mut pick_skill: Option<String> = None;
        let mut create_now = false;
        let mut import_now = false;

        ScrollArea::vertical()
            .id_salt("caimeng_page_skills")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                widgets::card(ui, &t, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("新建技能").size(12.5).color(p.text_muted));
                        ui.add(
                            TextEdit::singleline(&mut self.new_skill_name)
                                .desired_width(190.0)
                                .hint_text("技能名称"),
                        );
                        ComboBox::from_id_salt("new_skill_kind")
                            .selected_text(format!(
                                "{} {}",
                                self.new_skill_kind.glyph(),
                                self.new_skill_kind.label()
                            ))
                            .show_ui(ui, |ui| {
                                for k in ContentKind::ALL {
                                    ui.selectable_value(
                                        &mut self.new_skill_kind,
                                        k,
                                        format!("{} {}", k.glyph(), k.label()),
                                    );
                                }
                            });
                        if primary_button(ui, &t, "＋ 新建技能", true).clicked() {
                            create_now = true;
                        }
                        if soft_button(ui, &t, "导入技能文件…", true).clicked() {
                            import_now = true;
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            pill(
                                ui,
                                &t,
                                &format!(
                                    "{} 个技能 · {} 个已启用 · {} 个内置",
                                    rows.len(),
                                    enabled_count,
                                    builtin_count
                                ),
                                p.secondary,
                            );
                        });
                    });
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new(
                            "内置技能可以修改内容后保存，也可以随时重置；导入的技能文件会复制到运行目录的 skills 文件夹。",
                        )
                        .size(11.5)
                        .color(p.text_faint),
                    );
                });

                ui.add_space(10.0);
                let avail_h = ui.available_height().max(420.0);
                let avail_w = ui.available_width();
                let list_w = (avail_w * 0.27).clamp(250.0, 320.0);
                ui.horizontal(|ui| {
                    ui.allocate_ui_with_layout(
                        Vec2::new(list_w, avail_h),
                        Layout::top_down(Align::Min),
                        |ui| {
                            widgets::card(ui, &t, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new("技能列表").size(13.5).strong().color(p.text),
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.label(
                                            RichText::new("◆ 内置  ◇ 自定义")
                                                .size(10.5)
                                                .color(p.text_faint),
                                        );
                                    });
                                });
                                ui.add_space(4.0);
                                ScrollArea::vertical()
                                    .id_salt("caimeng_skills_list")
                                    .max_height((avail_h - 84.0).max(200.0))
                                    .auto_shrink([false, false])
                                    .show(ui, |ui| {
                                        if rows.is_empty() {
                                            ui.label(
                                                RichText::new("还没有任何技能")
                                                    .size(12.0)
                                                    .color(p.text_faint),
                                            );
                                        }
                                        for row in &rows {
                                            let is_selected =
                                                selected.as_deref() == Some(row.id.as_str());
                                            let fill =
                                                if is_selected { p.accent_soft } else { p.card };
                                            let stroke = Stroke::new(
                                                1.0_f32,
                                                if is_selected { p.accent } else { p.border },
                                            );
                                            let response = egui::Frame::none()
                                                .fill(fill)
                                                .stroke(stroke)
                                                .rounding(egui::Rounding::same(t.radius * 0.7))
                                                .inner_margin(Margin::same(10.0))
                                                .show(ui, |ui| {
                                                    ui.set_min_width(ui.available_width());
                                                    ui.horizontal(|ui| {
                                                        ui.label(
                                                            RichText::new(if row.built_in {
                                                                "◆"
                                                            } else {
                                                                "◇"
                                                            })
                                                            .size(12.0)
                                                            .color(if row.built_in {
                                                                p.secondary
                                                            } else {
                                                                p.accent
                                                            }),
                                                        );
                                                        ui.label(
                                                            RichText::new(truncate_chars(
                                                                &row.name, 20,
                                                            ))
                                                            .size(13.0)
                                                            .strong()
                                                            .color(if is_selected {
                                                                p.accent_hover
                                                            } else {
                                                                p.text
                                                            }),
                                                        );
                                                        ui.with_layout(
                                                            Layout::right_to_left(Align::Center),
                                                            |ui| {
                                                                ui.label(
                                                                    RichText::new(if row.enabled {
                                                                        "已启用"
                                                                    } else {
                                                                        "已停用"
                                                                    })
                                                                    .size(10.5)
                                                                    .color(if row.enabled {
                                                                        p.success
                                                                    } else {
                                                                        p.text_faint
                                                                    }),
                                                                );
                                                            },
                                                        );
                                                    });
                                                    ui.add_space(2.0);
                                                    ui.label(
                                                        RichText::new(format!(
                                                            "{} · {}",
                                                            row.category.label(),
                                                            if row.built_in {
                                                                "内置"
                                                            } else {
                                                                "自定义"
                                                            }
                                                        ))
                                                        .size(11.0)
                                                        .color(p.text_faint),
                                                    );
                                                    ui.add(
                                                        egui::Label::new(
                                                            RichText::new(truncate_chars(
                                                                &row.description,
                                                                42,
                                                            ))
                                                            .size(11.0)
                                                            .color(p.text_muted),
                                                        )
                                                        .wrap(),
                                                    );
                                                })
                                                .response;
                                            let response = ui.interact(
                                                response.rect,
                                                ui.make_persistent_id(("caimeng_skill_row", &row.id)),
                                                Sense::click(),
                                            );
                                            if response.hovered() {
                                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                            }
                                            if response.clicked() {
                                                pick_skill = Some(row.id.clone());
                                            }
                                            ui.add_space(4.0);
                                        }
                                    });
                            });
                        },
                    );
                    ui.add_space(2.0);
                    ui.allocate_ui_with_layout(
                        Vec2::new((avail_w - list_w - 12.0).max(380.0), avail_h),
                        Layout::top_down(Align::Min),
                        |ui| {
                            widgets::card(ui, &t, |ui| {
                                let Some(editor) = editor_opt.as_mut() else {
                                    empty_state(
                                        ui,
                                        &t,
                                        "✦",
                                        "还没有选中技能",
                                        "在左侧选择一个技能，或在上方新建 / 导入技能。",
                                    );
                                    return;
                                };
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(if editor.built_in {
                                            "◆ 内置技能"
                                        } else {
                                            "◇ 自定义技能"
                                        })
                                        .size(12.5)
                                        .strong()
                                        .color(if editor.built_in {
                                            p.secondary
                                        } else {
                                            p.accent
                                        }),
                                    );
                                    pill(
                                        ui,
                                        &t,
                                        editor.category.label(),
                                        kind_color(&t, editor.category),
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if editor.built_in {
                                            if secondary_button(ui, &t, "重置内置", true).clicked()
                                            {
                                                editor_action = 2;
                                            }
                                        } else if danger_button(ui, &t, "删除技能", true).clicked() {
                                            editor_action = 3;
                                        }
                                    });
                                });
                                ui.add_space(8.0);
                                Grid::new("skill_editor_grid")
                                    .num_columns(2)
                                    .spacing([12.0, 8.0])
                                    .show(ui, |ui| {
                                        ui.label(RichText::new("名称").color(p.text_muted));
                                        ui.add(
                                            TextEdit::singleline(&mut editor.name)
                                                .desired_width(420.0)
                                                .hint_text("技能名称"),
                                        );
                                        ui.end_row();
                                        ui.label(RichText::new("描述").color(p.text_muted));
                                        ui.add(
                                            TextEdit::singleline(&mut editor.description)
                                                .desired_width(420.0)
                                                .hint_text("一句话说明这个技能做什么"),
                                        );
                                        ui.end_row();
                                        ui.label(RichText::new("适用类型").color(p.text_muted));
                                        let mut category = editor.category;
                                        ComboBox::from_id_salt("skill_editor_kind")
                                            .selected_text(format!(
                                                "{} {}",
                                                category.glyph(),
                                                category.label()
                                            ))
                                            .show_ui(ui, |ui| {
                                                for k in ContentKind::ALL {
                                                    ui.selectable_value(
                                                        &mut category,
                                                        k,
                                                        format!("{} {}", k.glyph(), k.label()),
                                                    );
                                                }
                                            });
                                        editor.category = category;
                                        ui.end_row();
                                        ui.label(RichText::new("启用").color(p.text_muted));
                                        ui.checkbox(
                                            &mut editor.enabled,
                                            "启用该技能（翻译时随提示词一起发送给 AI）",
                                        );
                                        ui.end_row();
                                    });
                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new("技能内容").size(12.5).strong().color(p.text),
                                    );
                                    ui.label(
                                        RichText::new(format!(
                                            "{} 字符 · 将作为附加规则注入 AI",
                                            editor.content.chars().count()
                                        ))
                                        .size(11.0)
                                        .color(p.text_faint),
                                    );
                                });
                                ui.add_space(2.0);
                                ui.add(
                                    TextEdit::multiline(&mut editor.content)
                                        .desired_width(f32::INFINITY)
                                        .desired_rows(15)
                                        .font(egui::TextStyle::Monospace)
                                        .hint_text("描述该技能希望 AI 遵循的翻译规则、术语偏好与输出要求…"),
                                );
                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    if primary_button(ui, &t, "保存技能", true).clicked() {
                                        editor_action = 1;
                                    }
                                    if secondary_button(ui, &t, "还原本次修改", true).clicked() {
                                        editor_action = 4;
                                    }
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.label(
                                            RichText::new(format!(
                                                "文件：{}",
                                                truncate_chars(&editor.path, 46)
                                            ))
                                            .size(11.0)
                                            .color(p.text_faint),
                                        );
                                    });
                                });
                            });
                        },
                    );
                });
                ui.add_space(8.0);
            });

        self.skill_editor = editor_opt;

        if let Some(id) = pick_skill {
            self.selected_skill = Some(id.clone());
            self.skill_editor = self.skills.get(&id).map(SkillEditor::from_skill);
        }
        if import_now {
            self.picker = Some(super::PathPicker::new(PickerMode::SkillFile, ""));
        }
        if create_now {
            let name = self.new_skill_name.trim().to_string();
            if name.is_empty() {
                self.toast("请先填写新技能的名称", ToastKind::Warning);
            } else {
                let category = self.new_skill_kind;
                match self.skills.create_custom(&name, category) {
                    Ok(skill) => {
                        self.new_skill_name.clear();
                        self.selected_skill = Some(skill.id.clone());
                        self.skill_editor = Some(SkillEditor::from_skill(&skill));
                        self.settings.enabled_skills = self.skills.enabled_ids();
                        self.settings_dirty = true;
                        self.toast(
                            format!("已创建自定义技能「{}」，可在右侧编辑内容", skill.name),
                            ToastKind::Success,
                        );
                    }
                    Err(err) => self.toast(format!("创建技能失败：{err:#}"), ToastKind::Error),
                }
            }
        }

        match editor_action {
            1 => {
                if let Some(editor) = self.skill_editor.take() {
                    if editor.name.trim().is_empty() {
                        self.toast("技能名称不能为空", ToastKind::Warning);
                        self.skill_editor = Some(editor);
                    } else if editor.content.trim().is_empty() {
                        self.toast("技能内容不能为空", ToastKind::Warning);
                        self.skill_editor = Some(editor);
                    } else {
                        let mut skill = editor.to_skill();
                        match self.skills.save(&mut skill) {
                            Ok(()) => {
                                self.selected_skill = Some(skill.id.clone());
                                self.skill_editor = Some(SkillEditor::from_skill(&skill));
                                self.settings.enabled_skills = self.skills.enabled_ids();
                                self.settings_dirty = true;
                                self.toast(
                                    format!("技能「{}」已保存", skill.name),
                                    ToastKind::Success,
                                );
                            }
                            Err(err) => {
                                self.toast(format!("保存技能失败：{err:#}"), ToastKind::Error);
                                self.skill_editor = Some(editor);
                            }
                        }
                    }
                }
            }
            2 => {
                if let Some(editor) = self.skill_editor.take() {
                    let id = editor.id.clone();
                    match self.skills.reset_builtin(&id) {
                        Ok(()) => {
                            self.skill_editor = self.skills.get(&id).map(SkillEditor::from_skill);
                            self.selected_skill = Some(id);
                            self.settings.enabled_skills = self.skills.enabled_ids();
                            self.settings_dirty = true;
                            self.toast("内置技能已恢复为默认内容", ToastKind::Success);
                        }
                        Err(err) => {
                            self.skill_editor = Some(editor);
                            self.toast(format!("重置内置技能失败：{err:#}"), ToastKind::Error);
                        }
                    }
                }
            }
            3 => {
                if let Some(editor) = self.skill_editor.take() {
                    let id = editor.id.clone();
                    if editor.built_in {
                        self.skill_editor = Some(editor);
                        self.toast("内置技能不可删除，可以停用或重置内容", ToastKind::Warning);
                    } else {
                        match self.skills.delete_custom(&id) {
                            Ok(()) => {
                                self.selected_skill =
                                    self.skills.skills().first().map(|s| s.id.clone());
                                self.skill_editor =
                                    self.skills.skills().first().map(SkillEditor::from_skill);
                                self.settings.enabled_skills = self.skills.enabled_ids();
                                self.settings_dirty = true;
                                self.toast("自定义技能已删除", ToastKind::Success);
                            }
                            Err(err) => {
                                self.skill_editor = Some(editor);
                                self.toast(format!("删除技能失败：{err:#}"), ToastKind::Error);
                            }
                        }
                    }
                }
            }
            4 => {
                if let Some(editor) = self.skill_editor.take() {
                    let reloaded = self.skills.get(&editor.id).map(SkillEditor::from_skill);
                    if reloaded.is_some() {
                        self.skill_editor = reloaded;
                        self.toast("已还原为上次保存的内容", ToastKind::Info);
                    } else {
                        self.skill_editor = Some(editor);
                    }
                }
            }
            _ => {}
        }
    }

    // ============================ AI 与设置 ============================

    pub(super) fn page_ai_settings(&mut self, ui: &mut egui::Ui) {
        let t = self.theme;
        let p = t.p();
        let active = self.settings.active_provider;
        let ctx = ui.ctx().clone();

        let mut switch_to: Option<ProviderKind> = None;
        let mut test_now = false;
        let mut fetch_models_now = false;
        let mut reset_provider = false;
        let mut switch_theme: Option<&'static str> = None;
        let mut copy_text: Option<String> = None;

        const SOURCE_LANGS: [(&str, &str); 7] = [
            ("en_us", "English (en_us)"),
            ("en_gb", "English (en_gb)"),
            ("ja_jp", "日本語 (ja_jp)"),
            ("ko_kr", "한국어 (ko_kr)"),
            ("ru_ru", "Русский (ru_ru)"),
            ("zh_cn", "简体中文 (zh_cn)"),
            ("zh_tw", "繁體中文 (zh_tw)"),
        ];
        const TARGET_LANGS: [(&str, &str); 3] = [
            ("zh_cn", "简体中文 (zh_cn)"),
            ("zh_tw", "繁體中文 · 台灣 (zh_tw)"),
            ("zh_hk", "繁體中文 · 香港 (zh_hk)"),
        ];

        ScrollArea::vertical()
            .id_salt("caimeng_page_ai_settings")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                // ---------- AI 平台选择 ----------
                widgets::card(ui, &t, |ui| {
                    ui.horizontal(|ui| {
                        section_header(
                            ui,
                            &t,
                            "AI 平台",
                            "支持主流云端平台与本地部署；每个平台独立保存 API Key、模型与请求参数，点击「获取模型列表」即可下拉选择，无需逐项手动填写。",
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            pill(ui, &t, &format!("当前：{}", active.label()), p.accent);
                        });
                    });
                    ui.add_space(10.0);
                    ui.horizontal_wrapped(|ui| {
                        for kind in ProviderKind::ALL {
                            let is_active = kind == active;
                            let (rect, response) =
                                ui.allocate_exact_size(Vec2::new(212.0, 80.0), Sense::click());
                            let hovered = response.hovered();
                            let fill = if is_active {
                                p.accent_soft
                            } else if hovered {
                                p.card_hover
                            } else {
                                p.card
                            };
                            let stroke_color = if is_active {
                                p.accent
                            } else if hovered {
                                p.border_strong
                            } else {
                                p.border
                            };
                            let painter = ui.painter();
                            painter.rect(
                                rect,
                                egui::Rounding::same(t.radius),
                                fill,
                                Stroke::new(if is_active { 1.6 } else { 1.0_f32 }, stroke_color),
                            );
                            let left = rect.left() + 14.0;
                            let top = rect.top() + 12.0;
                            painter.text(
                                egui::pos2(left, top),
                                Align2::LEFT_TOP,
                                format!("{}  {}", kind.badge(), kind.label()),
                                egui::FontId::proportional(13.0),
                                if is_active { p.accent_hover } else { p.text },
                            );
                            painter.text(
                                egui::pos2(left, top + 22.0),
                                Align2::LEFT_TOP,
                                kind.subtitle(),
                                egui::FontId::proportional(10.5),
                                p.text_muted,
                            );
                            let tag = if kind.is_local() {
                                "本地部署 · 数据不出本机"
                            } else {
                                "云端 API"
                            };
                            painter.text(
                                egui::pos2(left, top + 44.0),
                                Align2::LEFT_TOP,
                                tag,
                                egui::FontId::proportional(10.5),
                                if kind.is_local() { p.success } else { p.secondary },
                            );
                            if is_active {
                                painter.text(
                                    rect.right_top() + Vec2::new(-12.0, 12.0),
                                    Align2::RIGHT_TOP,
                                    "● 使用中",
                                    egui::FontId::proportional(10.5),
                                    p.accent_hover,
                                );
                            }
                            if hovered {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            if response.clicked() {
                                switch_to = Some(kind);
                            }
                        }
                    });
                });

                // ---------- 当前平台配置 ----------
                ui.add_space(10.0);
                widgets::card(ui, &t, |ui| {
                    ui.horizontal(|ui| {
                        section_header(
                            ui,
                            &t,
                            &format!("{} 配置", active.label()),
                            "密钥仅保存在本机运行目录的 SQLite 设置中，只会发送到当前选择的平台地址。",
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if self.testing {
                                ui.spinner();
                            }
                            if primary_button(
                                ui,
                                &t,
                                if self.testing { "测试中…" } else { "测试连接" },
                                !self.testing && !self.fetching_models,
                            )
                            .clicked()
                            {
                                test_now = true;
                            }
                            if self.fetching_models {
                                ui.spinner();
                            }
                            if soft_button(
                                ui,
                                &t,
                                if self.fetching_models {
                                    "获取中…"
                                } else {
                                    "获取模型列表"
                                },
                                !self.testing && !self.fetching_models,
                            )
                            .clicked()
                            {
                                fetch_models_now = true;
                            }
                            if secondary_button(
                                ui,
                                &t,
                                "恢复默认",
                                !self.testing && !self.fetching_models,
                            )
                            .clicked()
                            {
                                reset_provider = true;
                            }
                        });
                    });
                    ui.add_space(8.0);
                    let field_w = 500.0;
                    Grid::new("ai_provider_grid")
                        .num_columns(2)
                        .spacing([14.0, 9.0])
                        .show(ui, |ui| {
                            ui.label(RichText::new("API 地址").color(p.text_muted));
                            if ui
                                .add(
                                    TextEdit::singleline(&mut self.settings.provider.base_url)
                                        .desired_width(field_w)
                                        .hint_text("https://…/v1"),
                                )
                                .changed()
                            {
                                self.settings_dirty = true;
                            }
                            ui.end_row();

                            ui.label(RichText::new("API Key").color(p.text_muted));
                            let key_hint = if active.is_local() {
                                "本地模型通常无需密钥，可留空"
                            } else {
                                "sk-…（仅保存在本机）"
                            };
                            if ui
                                .add(
                                    TextEdit::singleline(&mut self.settings.provider.api_key)
                                        .password(true)
                                        .desired_width(field_w)
                                        .hint_text(key_hint),
                                )
                                .changed()
                            {
                                self.settings_dirty = true;
                            }
                            ui.end_row();

                            ui.label(RichText::new("模型").color(p.text_muted));
                            ui.vertical(|ui| {
                                let available_models = if self.fetched_models_for == Some(active) {
                                    self.fetched_models.clone()
                                } else {
                                    Vec::new()
                                };
                                let list_ready = !available_models.is_empty();
                                let mut model_value = self.settings.provider.model.clone();
                                ui.horizontal(|ui| {
                                    if list_ready {
                                        let selected_text = if model_value.trim().is_empty() {
                                            "请选择模型".to_string()
                                        } else {
                                            truncate_chars(&model_value, 40)
                                        };
                                        let mut picked: Option<String> = None;
                                        ComboBox::from_id_salt("ai_model_combo")
                                            .width(300.0)
                                            .selected_text(selected_text)
                                            .show_ui(ui, |ui| {
                                                for name in &available_models {
                                                    if ui
                                                        .selectable_label(
                                                            model_value == *name,
                                                            name,
                                                        )
                                                        .clicked()
                                                    {
                                                        picked = Some(name.clone());
                                                    }
                                                }
                                            });
                                        if let Some(name) = picked {
                                            model_value = name;
                                        }
                                    }
                                    let manual_width = if list_ready { 190.0 } else { field_w };
                                    ui.add(
                                        TextEdit::singleline(&mut model_value)
                                            .desired_width(manual_width)
                                            .hint_text(
                                                "可手动填写，例如 gpt-4.1-mini / deepseek-chat / qwen2.5:7b",
                                            ),
                                    );
                                });
                                if model_value != self.settings.provider.model {
                                    self.settings.provider.model = model_value;
                                    self.settings_dirty = true;
                                }
                                if self.fetching_models {
                                    ui.horizontal(|ui| {
                                        ui.spinner();
                                        ui.label(
                                            RichText::new("正在请求平台模型列表…")
                                                .size(11.5)
                                                .color(p.text_muted),
                                        );
                                    });
                                } else if let Some(err) = &self.models_error {
                                    ui.label(
                                        RichText::new(format!(
                                            "获取模型列表失败：{}",
                                            truncate_chars(err, 140)
                                        ))
                                        .size(11.5)
                                        .color(p.warning),
                                    );
                                } else if list_ready {
                                    ui.label(
                                        RichText::new(format!(
                                            "已获取 {} 个模型，可直接选择；也可继续手动填写。",
                                            available_models.len()
                                        ))
                                        .size(11.5)
                                        .color(p.success),
                                    );
                                } else {
                                    ui.label(
                                        RichText::new(
                                            "先填写 API 地址与 API Key，再点击右上角「获取模型列表」；本地模型 Key 可留空，也可以直接手动填写模型名称。",
                                        )
                                        .size(11.5)
                                        .color(p.text_faint),
                                    );
                                }
                            });
                            ui.end_row();

                            ui.label(RichText::new("接口协议").color(p.text_muted));
                            let mut protocol = self.settings.provider.protocol;
                            ComboBox::from_id_salt("ai_protocol_combo")
                                .selected_text(protocol.label())
                                .show_ui(ui, |ui| {
                                    for proto in [
                                        ApiProtocol::OpenAi,
                                        ApiProtocol::Anthropic,
                                        ApiProtocol::Gemini,
                                    ] {
                                        ui.selectable_value(&mut protocol, proto, proto.label());
                                    }
                                });
                            if protocol != self.settings.provider.protocol {
                                self.settings.provider.protocol = protocol;
                                self.settings_dirty = true;
                            }
                            ui.end_row();

                            ui.label(RichText::new("温度").color(p.text_muted));
                            ui.horizontal(|ui| {
                                if ui
                                    .add(
                                        egui::Slider::new(
                                            &mut self.settings.provider.temperature,
                                            0.0..=1.5,
                                        )
                                        .step_by(0.05),
                                    )
                                    .changed()
                                {
                                    self.settings_dirty = true;
                                }
                                ui.label(
                                    RichText::new("越低越稳定，汉化推荐 0.1 – 0.3")
                                        .size(11.0)
                                        .color(p.text_faint),
                                );
                            });
                            ui.end_row();

                            ui.label(RichText::new("超时时间").color(p.text_muted));
                            ui.horizontal(|ui| {
                                if ui
                                    .add(
                                        egui::DragValue::new(
                                            &mut self.settings.provider.timeout_secs,
                                        )
                                        .range(10..=600)
                                        .speed(5)
                                        .suffix(" 秒"),
                                    )
                                    .changed()
                                {
                                    self.settings_dirty = true;
                                }
                                ui.label(
                                    RichText::new("单次请求超时，本地大模型可适当调大")
                                        .size(11.0)
                                        .color(p.text_faint),
                                );
                            });
                            ui.end_row();

                            ui.label(RichText::new("最大输出").color(p.text_muted));
                            ui.horizontal(|ui| {
                                if ui
                                    .add(
                                        egui::DragValue::new(
                                            &mut self.settings.provider.max_tokens,
                                        )
                                        .range(256..=32768)
                                        .speed(64)
                                        .suffix(" tokens"),
                                    )
                                    .changed()
                                {
                                    self.settings_dirty = true;
                                }
                                ui.label(
                                    RichText::new("单次回复的 token 上限")
                                        .size(11.0)
                                        .color(p.text_faint),
                                );
                            });
                            ui.end_row();
                        });
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(
                            "提示：可先「获取模型列表」直接选择模型，也可手动填写；修改配置后请先「测试连接」，确认可用后再回到工作台开始 AI 翻译。",
                        )
                        .size(11.5)
                        .color(p.text_faint),
                    );
                });

                // ---------- 语言与 Minecraft 版本 ----------
                ui.add_space(10.0);
                widgets::card(ui, &t, |ui| {
                    section_header(
                        ui,
                        &t,
                        "语言与 Minecraft 版本",
                        "源语言用于识别待译文本，目标语言会写入提示词与导出的资源包；版本用于匹配 pack_format。",
                    );
                    ui.add_space(8.0);
                    Grid::new("lang_grid")
                        .num_columns(2)
                        .spacing([14.0, 9.0])
                        .show(ui, |ui| {
                            ui.label(RichText::new("源语言").color(p.text_muted));
                            let mut source = self.settings.source_lang.clone();
                            ComboBox::from_id_salt("source_lang_combo")
                                .width(260.0)
                                .selected_text(lang_label(&source))
                                .show_ui(ui, |ui| {
                                    for (code, label) in SOURCE_LANGS {
                                        ui.selectable_value(&mut source, code.to_string(), label);
                                    }
                                });
                            if source != self.settings.source_lang {
                                self.settings.source_lang = source;
                                self.settings_dirty = true;
                            }
                            ui.end_row();

                            ui.label(RichText::new("目标语言").color(p.text_muted));
                            let mut target = self.settings.target_lang.clone();
                            ComboBox::from_id_salt("target_lang_combo")
                                .width(260.0)
                                .selected_text(lang_label(&target))
                                .show_ui(ui, |ui| {
                                    for (code, label) in TARGET_LANGS {
                                        ui.selectable_value(&mut target, code.to_string(), label);
                                    }
                                });
                            if target != self.settings.target_lang {
                                self.settings.target_lang = target;
                                self.settings_dirty = true;
                            }
                            ui.end_row();

                            ui.label(RichText::new("Minecraft 版本").color(p.text_muted));
                            let mut version = self.settings.mc_version.clone();
                            ComboBox::from_id_salt("mc_version_combo")
                                .width(260.0)
                                .selected_text(version.clone())
                                .show_ui(ui, |ui| {
                                    for candidate in MC_VERSIONS {
                                        ui.selectable_value(
                                            &mut version,
                                            candidate.to_string(),
                                            *candidate,
                                        );
                                    }
                                });
                            if version != self.settings.mc_version {
                                self.settings.mc_version = version;
                                self.settings_dirty = true;
                            }
                            ui.end_row();
                        });
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new("支持范围：Minecraft 1.12.2 至最新版本（含 1.16.5 / 1.18.2 / 1.19.x / 1.20.x / 1.21.x）。")
                            .size(11.5)
                            .color(p.text_faint),
                    );
                });

                // ---------- 翻译行为 ----------
                ui.add_space(10.0);
                widgets::card(ui, &t, |ui| {
                    section_header(
                        ui,
                        &t,
                        "翻译行为",
                        "控制批量大小、请求节奏与导出策略。",
                    );
                    ui.add_space(8.0);
                    Grid::new("behavior_grid")
                        .num_columns(2)
                        .spacing([14.0, 9.0])
                        .show(ui, |ui| {
                            ui.label(RichText::new("每批条数").color(p.text_muted));
                            ui.horizontal(|ui| {
                                if ui
                                    .add(egui::Slider::new(&mut self.settings.batch_size, 1..=64))
                                    .changed()
                                {
                                    self.settings_dirty = true;
                                }
                                ui.label(
                                    RichText::new("一次请求发送给 AI 的文本条数，过大可能被截断")
                                        .size(11.0)
                                        .color(p.text_faint),
                                );
                            });
                            ui.end_row();

                            ui.label(RichText::new("请求间隔").color(p.text_muted));
                            ui.horizontal(|ui| {
                                if ui
                                    .add(
                                        egui::DragValue::new(
                                            &mut self.settings.request_interval_ms,
                                        )
                                        .range(0..=10_000)
                                        .speed(25)
                                        .suffix(" ms"),
                                    )
                                    .changed()
                                {
                                    self.settings_dirty = true;
                                }
                                ui.label(
                                    RichText::new("避免触发平台限流的等待时间")
                                        .size(11.0)
                                        .color(p.text_faint),
                                );
                            });
                            ui.end_row();
                        });
                    ui.add_space(6.0);
                    if ui
                        .checkbox(
                            &mut self.settings.auto_glossary,
                            "扫描结束后立即用术语库自动复用（翻译前先匹配已批准术语）",
                        )
                        .changed()
                    {
                        self.settings_dirty = true;
                    }
                    if ui
                        .checkbox(
                            &mut self.settings.export_approved_only,
                            "导出当前包时只包含已通过审核的译文；「导出全部」始终包含全部已汉化词条",
                        )
                        .changed()
                    {
                        self.settings_dirty = true;
                    }
                });

                // ---------- 主题 ----------
                ui.add_space(10.0);
                widgets::card(ui, &t, |ui| {
                    ui.horizontal(|ui| {
                        section_header(
                            ui,
                            &t,
                            "界面主题",
                            "6 套原创主题，可在右上角快速切换；主题偏好会随设置一起保存。",
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            pill(ui, &t, &format!("当前：{}", t.name), p.accent);
                        });
                    });
                    ui.add_space(10.0);
                    ui.horizontal_wrapped(|ui| {
                        for def in THEMES {
                            let tp = def.p();
                            let is_active = def.id == self.theme.id;
                            let (rect, response) =
                                ui.allocate_exact_size(Vec2::new(248.0, 104.0), Sense::click());
                            let hovered = response.hovered();
                            let stroke = Stroke::new(
                                if is_active {
                                    2.0
                                } else if hovered {
                                    1.4
                                } else {
                                    1.0_f32
                                },
                                if is_active {
                                    tp.accent
                                } else if hovered {
                                    tp.border_strong
                                } else {
                                    tp.border
                                },
                            );
                            let painter = ui.painter();
                            painter.rect(rect, egui::Rounding::same(12.0), tp.bg, stroke);
                            let inner = egui::Rect::from_min_size(
                                rect.min + Vec2::new(12.0, 12.0),
                                Vec2::new(rect.width() - 24.0, 38.0),
                            );
                            painter.rect(
                                inner,
                                egui::Rounding::same(8.0),
                                tp.card,
                                Stroke::new(1.0_f32, tp.border),
                            );
                            painter.text(
                                inner.left_center() + Vec2::new(10.0, 0.0),
                                Align2::LEFT_CENTER,
                                def.name,
                                egui::FontId::proportional(13.5),
                                tp.text,
                            );
                            painter.text(
                                rect.left_top() + Vec2::new(14.0, 58.0),
                                Align2::LEFT_TOP,
                                truncate_chars(def.tagline, 21),
                                egui::FontId::proportional(10.5),
                                tp.text_muted,
                            );
                            let mut sx = rect.left() + 16.0;
                            let sy = rect.bottom() - 14.0;
                            for color in [tp.accent, tp.secondary, tp.success, tp.warning, tp.danger] {
                                painter.circle_filled(egui::pos2(sx, sy), 5.0, color);
                                sx += 16.0;
                            }
                            if is_active {
                                painter.text(
                                    rect.right_bottom() + Vec2::new(-14.0, -14.0),
                                    Align2::RIGHT_BOTTOM,
                                    "● 当前主题",
                                    egui::FontId::proportional(10.5),
                                    tp.accent_hover,
                                );
                            }
                            if hovered {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            if response.clicked() {
                                switch_theme = Some(def.id);
                            }
                        }
                    });
                });

                // ---------- 数据位置 ----------
                ui.add_space(10.0);
                widgets::card(ui, &t, |ui| {
                    ui.horizontal(|ui| {
                        section_header(
                            ui,
                            &t,
                            "数据位置",
                            "所有数据都保存在程序运行目录下，便于整体迁移与备份。",
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if soft_button(ui, &t, "复制数据目录", true).clicked() {
                                copy_text =
                                    Some(self.db.data_dir().to_string_lossy().to_string());
                            }
                        });
                    });
                    ui.add_space(6.0);
                    kv_row(
                        ui,
                        &t,
                        "数据目录",
                        self.db.data_dir().to_string_lossy().as_ref(),
                    );
                    kv_row(ui, &t, "术语库 SQLite", self.db.path().to_string_lossy().as_ref());
                    kv_row(
                        ui,
                        &t,
                        "备份目录",
                        self.db.backup_dir().to_string_lossy().as_ref(),
                    );
                    kv_row(
                        ui,
                        &t,
                        "导出目录",
                        self.db.exports_dir().to_string_lossy().as_ref(),
                    );
                    kv_row(
                        ui,
                        &t,
                        "Skills 目录",
                        self.skills.dir().to_string_lossy().as_ref(),
                    );
                });
                ui.add_space(8.0);
            });

        if let Some(text) = copy_text {
            ctx.copy_text(text);
            self.toast("已复制数据目录到剪贴板", ToastKind::Info);
        }
        if let Some(kind) = switch_to {
            self.settings.switch_provider(kind);
            self.settings_dirty = true;
            self.fetched_models.clear();
            self.fetched_models_for = None;
            self.models_error = None;
            self.models_rx = None;
            self.fetching_models = false;
            self.toast(
                format!("已切换到 {}，该平台使用独立保存的配置", kind.label()),
                ToastKind::Info,
            );
        }
        if reset_provider {
            let def = ProviderConfig::for_kind(active);
            self.settings.provider.base_url = def.base_url;
            self.settings.provider.model = def.model;
            self.settings.provider.protocol = def.protocol;
            self.settings.provider.temperature = def.temperature;
            self.settings.provider.timeout_secs = def.timeout_secs;
            self.settings.provider.max_tokens = def.max_tokens;
            self.settings_dirty = true;
            self.fetched_models.clear();
            self.fetched_models_for = None;
            self.models_error = None;
            self.toast(
                "已恢复默认地址、模型与请求参数（API Key 保持不变）",
                ToastKind::Info,
            );
        }
        if let Some(id) = switch_theme {
            self.set_theme(&ctx, id);
            self.toast(format!("已切换主题：{}", self.theme.name), ToastKind::Info);
        }
        if fetch_models_now {
            let cfg = self.settings.provider.clone();
            let base = cfg.base_url.trim().to_string();
            let key = cfg.api_key.trim().to_string();
            let validation = if base.is_empty() {
                Err("请先填写 API 地址".to_string())
            } else if !(base.starts_with("http://") || base.starts_with("https://")) {
                Err("API 地址需要以 http:// 或 https:// 开头".to_string())
            } else if !active.is_local() && key.is_empty() {
                Err(format!("{} 需要 API Key 才能获取模型列表", active.label()))
            } else {
                Ok(())
            };
            match validation {
                Ok(()) => {
                    let kind = active;
                    let (tx, rx) = mpsc::channel();
                    self.models_rx = Some(rx);
                    self.fetching_models = true;
                    self.models_error = None;
                    self.fetched_models.clear();
                    self.fetched_models_for = None;
                    thread::spawn(move || {
                        let result = ai::fetch_models(&cfg, kind).map_err(|e| format!("{e:#}"));
                        let _ = tx.send((kind, result));
                    });
                    self.toast(
                        format!("正在获取 {} 模型列表…", active.label()),
                        ToastKind::Info,
                    );
                }
                Err(err) => {
                    self.models_error = Some(err.clone());
                    self.toast(err, ToastKind::Warning);
                }
            }
        }
        if test_now {
            match self.settings.provider.validate(active) {
                Ok(()) => {
                    let settings = self.settings.clone();
                    let (tx, rx) = mpsc::channel();
                    self.test_rx = Some(rx);
                    self.testing = true;
                    thread::spawn(move || {
                        let result = ai::test_connection(&settings).map_err(|e| format!("{e:#}"));
                        let _ = tx.send(result);
                    });
                    self.toast(
                        format!("正在测试 {} 连接…", active.label()),
                        ToastKind::Info,
                    );
                }
                Err(err) => self.toast(format!("配置不完整：{err}"), ToastKind::Warning),
            }
        }
    }

    // ============================ 关于 ============================

    pub(super) fn page_about(&mut self, ui: &mut egui::Ui) {
        let t = self.theme;
        let p = t.p();

        ScrollArea::vertical()
            .id_salt("caimeng_page_about")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                widgets::card(ui, &t, |ui| {
                    ui.horizontal(|ui| {
                        let (rect, _) =
                            ui.allocate_exact_size(Vec2::new(76.0, 76.0), Sense::hover());
                        paint_logo(ui.painter(), rect.center(), 32.0, &t);
                        ui.add_space(8.0);
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(APP_NAME).size(24.0).strong().color(p.text));
                                pill(ui, &t, APP_VERSION, p.accent);
                            });
                            ui.add_space(2.0);
                            ui.label(RichText::new(APP_TAGLINE).size(13.5).color(p.text_muted));
                            ui.add_space(2.0);
                            ui.label(
                                RichText::new(
                                    "用 Rust 编写的本地优先汉化工作台：可审核、可回滚、可迁移。",
                                )
                                .size(12.0)
                                .color(p.text_faint),
                            );
                        });
                    });
                    ui.add_space(12.0);
                    ui.horizontal_wrapped(|ui| {
                        pill(ui, &t, "Rust + eframe", p.accent);
                        pill(ui, &t, "SQLite 本地术语库", p.secondary);
                        pill(ui, &t, "云端 / 本地多平台 AI", p.success);
                        pill(ui, &t, "外部汉化资源包复用", p.accent_hover);
                        pill(ui, &t, "Minecraft 1.12.2 → 最新版本", p.warning);
                        pill(ui, &t, &format!("{} 套原创主题", THEMES.len()), p.danger);
                    });
                });

                ui.add_space(10.0);
                widgets::card(ui, &t, |ui| {
                    section_header(
                        ui,
                        &t,
                        "能做什么",
                        "覆盖整合包中几乎所有玩家可见文本，并在写回与导出前保留人工确认。",
                    );
                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        for (title, desc) in [
                            (
                                "模组与资源包",
                                "扫描 Forge / Fabric / NeoForge / Quilt 模组与资源包的语言文件，支持 1.12.2 旧版 .lang 与新版 JSON。",
                            ),
                            (
                                "光影包",
                                "识别光影包配置与说明文本，作为独立内容包管理。",
                            ),
                            (
                                "任务书",
                                "支持 FTB Quests 与 Better Questing 任务书；写回原文件前必须确认，并自动创建备份。",
                            ),
                            (
                                "KubeJS 脚本",
                                "提取脚本字面量中的玩家可见文本，翻译后导出或回写。",
                            ),
                            (
                                "服务端插件",
                                "识别插件语言文件与消息文本，统一纳入审核流程。",
                            ),
                            (
                                "术语与 Skills",
                                "翻译前直接复用已批准术语；支持 CSV 术语表导入、审核入库与自定义 / 内置 Skills。",
                            ),
                            (
                                "外部汉化复用",
                                "导入 CFPA 等开源汉化资源包，按命名空间 + 键复用已有译文，命中内容不提交 AI；导出时附带 CREDITS.txt、LICENSE-CFPA.txt 与完整署名许可。",
                            ),
                            (
                                "整体汉化资源包",
                                "「导出全部」把整合包内所有已汉化词条合并为单个资源包 zip，pack_format 依据整合包 Minecraft 版本自动匹配，不再每个模组各导出一份。",
                            ),
                        ] {
                            ui.allocate_ui_with_layout(
                                Vec2::new(300.0, 86.0),
                                Layout::top_down(Align::Min),
                                |ui| {
                                    ui.label(
                                        RichText::new(title)
                                            .size(13.5)
                                            .strong()
                                            .color(p.accent_hover),
                                    );
                                    ui.add_space(2.0);
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(desc).size(11.5).color(p.text_muted),
                                        )
                                        .wrap(),
                                    );
                                },
                            );
                        }
                    });
                });

                ui.add_space(10.0);
                widgets::card(ui, &t, |ui| {
                    section_header(
                        ui,
                        &t,
                        "数据与安全",
                        "程序不会在未经确认的情况下修改任何源文件。",
                    );
                    ui.add_space(6.0);
                    kv_row(
                        ui,
                        &t,
                        "数据目录",
                        self.db.data_dir().to_string_lossy().as_ref(),
                    );
                    kv_row(ui, &t, "SQLite 术语库", self.db.path().to_string_lossy().as_ref());
                    kv_row(
                        ui,
                        &t,
                        "备份目录",
                        self.db.backup_dir().to_string_lossy().as_ref(),
                    );
                    kv_row(
                        ui,
                        &t,
                        "导出目录",
                        self.db.exports_dir().to_string_lossy().as_ref(),
                    );
                    kv_row(
                        ui,
                        &t,
                        "Skills 目录",
                        self.skills.dir().to_string_lossy().as_ref(),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(
                            "· 术语库、设置、审核记录与技能文件全部保存在程序运行目录下的 caimeng_data 中（可用环境变量 CAIMENG_DATA_DIR 覆盖）。",
                        )
                        .size(11.5)
                        .color(p.text_muted),
                    );
                    ui.label(
                        RichText::new(
                            "· 任务书写回前会生成带时间戳的备份，并校验写回后的结构；「导出全部」把整合包内所有已汉化语言词条合并为单个整体汉化资源包 zip，文件名与 pack.mcmeta 的 pack_format 均按整合包 Minecraft 版本生成（如 1.19.2 → pack_format 9）；「导出当前包」仍可单独导出某个内容包。",
                        )
                        .size(11.5)
                        .color(p.text_muted),
                    );
                    ui.label(
                        RichText::new(
                            "· 导入的外部汉化资源包索引保存在 SQLite 的 external_packs / external_entries 表；从 CFPA 下载的资源包 zip 存放在 caimeng_data/external_packs。",
                        )
                        .size(11.5)
                        .color(p.text_muted),
                    );
                });

                ui.add_space(10.0);
                widgets::card(ui, &t, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("源码仓库")
                                .size(14.5)
                                .strong()
                                .color(p.text),
                        );
                        pill(ui, &t, "GitHub 托管", p.success);
                    });
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new("源码与版本记录：")
                                .size(12.0)
                                .color(p.text_muted),
                        );
                        ui.hyperlink_to(
                            "LinKin-tech/caimeng-workshop",
                            "https://github.com/LinKin-tech/caimeng-workshop",
                        );
                    });
                    ui.label(
                        RichText::new(
                            "程序本身不包含任何远程仓库操作；源码已按授权托管在 GitHub，方便后续版本迭代与维护。",
                        )
                        .size(12.0)
                        .color(p.text_muted),
                    );
                });

                ui.add_space(10.0);
                widgets::card(ui, &t, |ui| {
                    section_header(
                        ui,
                        &t,
                        "开源致谢与许可",
                        "外部汉化复用能力离不开开源社区长期的无私奉献。",
                    );
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(CFPA_ATTRIBUTION)
                            .size(12.0)
                            .color(p.text_muted),
                    );
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.hyperlink_to(
                            "CFPAOrg/Minecraft-Mod-Language-Package",
                            CFPA_REPO_URL,
                        );
                        ui.hyperlink_to("贡献者名单", CFPA_CONTRIBUTORS_URL);
                        pill(ui, &t, CFPA_LICENSE, p.secondary);
                        ui.hyperlink_to("查看许可全文", CFPA_LICENSE_URL);
                    });
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(
                            "· 复用自 CFPA 的译文，以及对其筛选、按命名空间与语言键合并、格式转换形成的改编部分，按 CC BY-NC-SA 4.0 提供；如导出资源包整体构成改编，则整体适用同一许可。复用译文文本未由本程序 AI 改写。",
                        )
                        .size(11.5)
                        .color(p.text_muted),
                    );
                    ui.label(
                        RichText::new(
                            "· CC BY-NC-SA 4.0 要求署名、注明修改、非商业性使用与相同方式共享；不得附加法律条款或技术措施限制他人行使许可权利。",
                        )
                        .size(11.5)
                        .color(p.text_muted),
                    );
                    ui.label(
                        RichText::new(
                            format!(
                                "· 导出的资源包（包括合并后的整体资源包或单个内容包）若包含外部复用译文，zip 内会附带 CREDITS.txt；含 CFPA 译文时另附 {CFPA_LICENSE_FILE} 完整许可全文，caimeng_manifest.json 同步记录署名、贡献者页面、修改说明、非商业与相同方式共享声明；复用内容不提交给 AI，且不会覆盖已有译文。"
                            ),
                        )
                        .size(11.5)
                        .color(p.text_muted),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(LOCAL_ATTRIBUTION)
                            .size(11.5)
                            .color(p.text_faint),
                    );
                });
                ui.add_space(8.0);
            });
    }
}

fn cfpa_human_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = bytes as f64;
    let mut unit = 0usize;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

fn lang_label(code: &str) -> &'static str {
    match code {
        "en_us" => "English (en_us)",
        "en_gb" => "English (en_gb)",
        "ja_jp" => "日本語 (ja_jp)",
        "ko_kr" => "한국어 (ko_kr)",
        "ru_ru" => "Русский (ru_ru)",
        "zh_cn" => "简体中文 (zh_cn)",
        "zh_tw" => "繁體中文 · 台灣 (zh_tw)",
        "zh_hk" => "繁體中文 · 香港 (zh_hk)",
        _ => "自定义语言",
    }
}
