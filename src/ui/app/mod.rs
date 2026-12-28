mod pages;

use eframe::egui::{
    self, Align, Align2, Color32, FontData, FontDefinitions, FontFamily, Frame, Id, Layout, Margin,
    Order, RichText, Sense, Stroke, Vec2,
};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use crate::ai::BatchResult;
use crate::db::{Database, GlossaryStats};
use crate::exporter::ExportReport;
use crate::external_pack::{
    self, CfpaAsset, CfpaRelease, ExternalImportReport, ExternalPackSummary, ImportOptions,
};
use crate::model::{
    AppSettings, ContentKind, GlossaryEntry, NewGlossaryEntry, ProviderKind, ScanResult, Skill,
    Toast, ToastKind, TranslationStatus, TranslationUnit, APP_NAME, APP_VERSION,
};
use crate::scanner::{self, ScanOptions};
use crate::skills::SkillStore;
use crate::themes::{theme_by_id, theme_index, ThemeDef, THEMES};
use crate::ui::picker::PathPicker;
use crate::ui::theme;
use crate::ui::widgets::{self, pill};
use crate::writer::{WriteBackPlan, WriteBackReport};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Page {
    Overview,
    Workbench,
    Glossary,
    Prompts,
    Skills,
    AiSettings,
    About,
}

impl Page {
    pub(super) const ALL: [Page; 7] = [
        Page::Overview,
        Page::Workbench,
        Page::Glossary,
        Page::Prompts,
        Page::Skills,
        Page::AiSettings,
        Page::About,
    ];

    pub(super) fn label(self) -> &'static str {
        match self {
            Page::Overview => "概览",
            Page::Workbench => "翻译工作台",
            Page::Glossary => "术语库",
            Page::Prompts => "提示词",
            Page::Skills => "AI Skills",
            Page::AiSettings => "AI 与设置",
            Page::About => "关于",
        }
    }

    pub(super) fn subtitle(self) -> &'static str {
        match self {
            Page::Overview => "选择整合包或目录，开始一次可审核、可回滚的本地化流程",
            Page::Workbench => "对照原文、审核译文，并将结果合并导出为整体汉化资源包或写回任务书",
            Page::Glossary => "翻译前复用本地术语与外部汉化资源包；按分类筛选并维护本地 SQLite 术语",
            Page::Prompts => "为每类内容定制 AI 的角色、语气与领域规则",
            Page::Skills => "启用、编辑、导入或重置可复用的翻译技能",
            Page::AiSettings => "配置云端或本地模型、目标语言、批处理参数与界面主题",
            Page::About => "版本信息、数据位置与功能说明",
        }
    }

    pub(super) fn glyph(self) -> &'static str {
        match self {
            Page::Overview => "◈",
            Page::Workbench => "✎",
            Page::Glossary => "▦",
            Page::Prompts => "⌁",
            Page::Skills => "✦",
            Page::AiSettings => "⚙",
            Page::About => "ⓘ",
        }
    }
}

pub(super) struct GlossaryEditor {
    pub(super) original: Option<GlossaryEntry>,
    pub(super) source: String,
    pub(super) target: String,
    pub(super) category: String,
    pub(super) note: String,
    pub(super) approved: bool,
}

impl GlossaryEditor {
    pub(super) fn new() -> Self {
        Self {
            original: None,
            source: String::new(),
            target: String::new(),
            category: "通用".to_string(),
            note: String::new(),
            approved: true,
        }
    }

    pub(super) fn from_entry(entry: &GlossaryEntry) -> Self {
        Self {
            original: Some(entry.clone()),
            source: entry.source.clone(),
            target: entry.target.clone(),
            category: entry.category.clone(),
            note: entry.note.clone(),
            approved: entry.approved,
        }
    }
}

pub(super) struct CsvPreview {
    pub(super) file_name: String,
    pub(super) entries: Vec<NewGlossaryEntry>,
    pub(super) warnings: Vec<String>,
    pub(super) total_rows: usize,
    pub(super) skipped_rows: usize,
    pub(super) delimiter: char,
    pub(super) has_header: bool,
}

pub(super) struct SkillEditor {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) description: String,
    pub(super) category: ContentKind,
    pub(super) content: String,
    pub(super) built_in: bool,
    pub(super) enabled: bool,
    pub(super) path: String,
}

impl SkillEditor {
    pub(super) fn from_skill(skill: &Skill) -> Self {
        Self {
            id: skill.id.clone(),
            name: skill.name.clone(),
            description: skill.description.clone(),
            category: skill.category,
            content: skill.content.clone(),
            built_in: skill.built_in,
            enabled: skill.enabled,
            path: skill.path.clone(),
        }
    }

    pub(super) fn to_skill(&self) -> Skill {
        Skill {
            id: self.id.clone(),
            name: self.name.trim().to_string(),
            description: self.description.trim().to_string(),
            category: self.category,
            content: self.content.clone(),
            built_in: self.built_in,
            enabled: self.enabled,
            path: self.path.clone(),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) enum EditorAction {
    None,
    Approve { add_to_glossary: bool },
    Skip,
    Reuse,
    Translate,
}

struct AiJob {
    package_id: String,
    package_name: String,
    kind: ContentKind,
    units: Vec<TranslationUnit>,
}

pub(super) enum AiMsg {
    Progress {
        package_name: String,
        kind: ContentKind,
        count: usize,
    },
    Batch {
        package_id: String,
        kind: ContentKind,
        count: usize,
        replace_existing: bool,
        result: Result<BatchResult, String>,
    },
    Finished,
}

pub struct WorkshopApp {
    pub(super) db: Database,
    pub(super) skills: SkillStore,
    pub(super) settings: AppSettings,
    pub(super) theme: ThemeDef,
    pub(super) page: Page,
    pub(super) settings_dirty: bool,
    pub(super) root_input: String,
    pub(super) scanning: bool,
    pub(super) scan_rx: Option<Receiver<Result<ScanResult, String>>>,
    pub(super) scan: Option<ScanResult>,
    pub(super) selected_package: Option<String>,
    pub(super) selected_unit: Option<String>,
    pub(super) review_baseline: Option<(String, String)>,
    pub(super) package_kind_filter: Option<ContentKind>,
    pub(super) package_search: String,
    pub(super) unit_status_filter: Option<TranslationStatus>,
    pub(super) unit_search: String,
    pub(super) glossary: Vec<GlossaryEntry>,
    pub(super) glossary_stats: GlossaryStats,
    pub(super) glossary_search: String,
    pub(super) glossary_only_approved: bool,
    pub(super) glossary_category: Option<String>,
    pub(super) glossary_dirty: bool,
    pub(super) glossary_editor: Option<GlossaryEditor>,
    pub(super) glossary_delete: Option<GlossaryEntry>,
    pub(super) csv_preview: Option<CsvPreview>,
    pub(super) prompt_kind: ContentKind,
    pub(super) selected_skill: Option<String>,
    pub(super) skill_editor: Option<SkillEditor>,
    pub(super) new_skill_name: String,
    pub(super) new_skill_kind: ContentKind,
    pub(super) picker: Option<PathPicker>,
    pub(super) ai_rx: Option<Receiver<AiMsg>>,
    pub(super) ai_cancel: Arc<AtomicBool>,
    pub(super) ai_active: bool,
    pub(super) ai_total: usize,
    pub(super) ai_done: usize,
    pub(super) ai_failed: usize,
    pub(super) ai_current: String,
    pub(super) ai_warnings: Vec<String>,
    pub(super) test_rx: Option<Receiver<Result<String, String>>>,
    pub(super) testing: bool,
    pub(super) models_rx: Option<Receiver<(ProviderKind, Result<Vec<String>, String>)>>,
    pub(super) fetching_models: bool,
    pub(super) fetched_models: Vec<String>,
    pub(super) fetched_models_for: Option<ProviderKind>,
    pub(super) models_error: Option<String>,
    pub(super) external_summary: ExternalPackSummary,
    pub(super) external_rx: Option<Receiver<Result<ExternalImportReport, String>>>,
    pub(super) external_busy: bool,
    pub(super) external_clear_confirm: bool,
    pub(super) cfpa_rx: Option<Receiver<Result<CfpaRelease, String>>>,
    pub(super) cfpa_fetching: bool,
    pub(super) cfpa_release: Option<CfpaRelease>,
    pub(super) cfpa_selected_asset: Option<String>,
    pub(super) cfpa_error: Option<String>,
    pub(super) pending_writeback: Option<WriteBackPlan>,
    pub(super) writeback_report: Option<WriteBackReport>,
    pub(super) export_report: Option<ExportReport>,
    pub(super) toasts: Vec<Toast>,
    pub(super) last_scan_summary: Option<String>,
}

impl WorkshopApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        install_fonts(&cc.egui_ctx);
        let db = Database::open_default().map_err(boxed_err)?;
        let settings: AppSettings = db
            .load_setting("app_settings")
            .map_err(boxed_err)?
            .unwrap_or_default();
        let mut skills = SkillStore::load_or_init(db.data_dir()).map_err(boxed_err)?;
        skills.apply_enabled(&settings.enabled_skills);
        let theme = theme_by_id(&settings.theme);
        theme::apply(&cc.egui_ctx, &theme);

        let glossary = db.list_glossary("", false).unwrap_or_default();
        let glossary_stats = db.glossary_stats().unwrap_or(GlossaryStats {
            total: 0,
            approved: 0,
            categories: Vec::new(),
        });
        let selected_skill = skills.skills().first().map(|s| s.id.clone());
        let skill_editor = skills.skills().first().map(SkillEditor::from_skill);
        let root_input = settings.recent_root.clone().unwrap_or_default();
        let external_summary = db.external_pack_summary().unwrap_or_default();

        Ok(Self {
            db,
            skills,
            settings,
            theme,
            page: Page::Overview,
            settings_dirty: false,
            root_input,
            scanning: false,
            scan_rx: None,
            scan: None,
            selected_package: None,
            selected_unit: None,
            review_baseline: None,
            package_kind_filter: None,
            package_search: String::new(),
            unit_status_filter: None,
            unit_search: String::new(),
            glossary,
            glossary_stats,
            glossary_search: String::new(),
            glossary_only_approved: false,
            glossary_category: None,
            glossary_dirty: false,
            glossary_editor: None,
            glossary_delete: None,
            csv_preview: None,
            prompt_kind: ContentKind::Mod,
            selected_skill,
            skill_editor,
            new_skill_name: String::new(),
            new_skill_kind: ContentKind::Mod,
            picker: None,
            ai_rx: None,
            ai_cancel: Arc::new(AtomicBool::new(false)),
            ai_active: false,
            ai_total: 0,
            ai_done: 0,
            ai_failed: 0,
            ai_current: String::new(),
            ai_warnings: Vec::new(),
            test_rx: None,
            testing: false,
            models_rx: None,
            fetching_models: false,
            fetched_models: Vec::new(),
            fetched_models_for: None,
            models_error: None,
            external_summary,
            external_rx: None,
            external_busy: false,
            external_clear_confirm: false,
            cfpa_rx: None,
            cfpa_fetching: false,
            cfpa_release: None,
            cfpa_selected_asset: None,
            cfpa_error: None,
            pending_writeback: None,
            writeback_report: None,
            export_report: None,
            toasts: Vec::new(),
            last_scan_summary: None,
        })
    }

    pub(super) fn toast(&mut self, text: impl Into<String>, kind: ToastKind) {
        self.toasts.push(Toast {
            text: text.into(),
            kind,
            created: std::time::Instant::now(),
        });
        if self.toasts.len() > 8 {
            self.toasts.remove(0);
        }
    }

    fn persist_settings(&mut self) {
        self.settings.enabled_skills = self.skills.enabled_ids();
        self.settings.save_active_provider();
        self.settings.theme = self.theme.id.to_string();
        let result = self.db.save_setting("app_settings", &self.settings);
        self.settings_dirty = false;
        if let Err(err) = result {
            self.toast(format!("保存设置失败：{err:#}"), ToastKind::Error);
        }
    }

    fn set_theme(&mut self, ctx: &egui::Context, id: &str) {
        self.theme = theme_by_id(id);
        self.settings.theme = self.theme.id.to_string();
        theme::apply(ctx, &self.theme);
        self.settings_dirty = true;
    }

    fn cycle_theme(&mut self, ctx: &egui::Context) {
        let next = (theme_index(self.theme.id) + 1) % THEMES.len();
        let id = THEMES[next].id;
        self.set_theme(ctx, id);
    }

    pub(super) fn refresh_glossary(&mut self) {
        if let Ok(stats) = self.db.glossary_stats() {
            if let Some(selected) = &self.glossary_category {
                if !stats.categories.iter().any(|(category, _)| category == selected) {
                    self.glossary_category = None;
                }
            }
            self.glossary_stats = stats;
        }
        match self
            .db
            .list_glossary(&self.glossary_search, self.glossary_only_approved)
        {
            Ok(mut entries) => {
                if let Some(selected) = &self.glossary_category {
                    entries.retain(|entry| &entry.category == selected);
                }
                self.glossary = entries;
            }
            Err(err) => self.toast(format!("读取术语库失败：{err:#}"), ToastKind::Error),
        }
        self.glossary_dirty = false;
    }

    fn refresh_external_summary(&mut self) {
        match self.db.external_pack_summary() {
            Ok(summary) => self.external_summary = summary,
            Err(err) => self.toast(format!("读取外部资源包索引失败：{err:#}"), ToastKind::Error),
        }
    }

    fn apply_external_to_current_scan(&mut self) -> usize {
        let entries = match self.db.external_entries_for_reuse(&self.settings.source_lang) {
            Ok(entries) => entries,
            Err(err) => {
                self.toast(format!("读取外部汉化索引失败：{err:#}"), ToastKind::Error);
                return 0;
            }
        };
        let Some(scan) = &mut self.scan else {
            return 0;
        };
        external_pack::apply_external_reuse(scan, &entries)
    }

    fn start_external_import(&mut self, path: PathBuf) {
        if self.external_busy || self.cfpa_fetching {
            self.toast("外部资源包正在处理中，请稍候", ToastKind::Warning);
            return;
        }
        let data_dir = self.db.data_dir().to_path_buf();
        let options = ImportOptions::local(&self.settings.source_lang, &self.settings.target_lang);
        let display = path.display().to_string();
        let (tx, rx) = mpsc::channel();
        self.external_rx = Some(rx);
        self.external_busy = true;
        self.cfpa_error = None;
        thread::spawn(move || {
            let result = external_pack::import_into_data_dir(&data_dir, &path, &options)
                .map_err(|err| format!("{err:#}"));
            let _ = tx.send(result);
        });
        self.toast(format!("正在解析外部汉化资源包：{display}"), ToastKind::Info);
    }

    fn start_cfpa_fetch(&mut self) {
        if self.external_busy || self.cfpa_fetching {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.cfpa_rx = Some(rx);
        self.cfpa_fetching = true;
        self.cfpa_error = None;
        self.cfpa_release = None;
        thread::spawn(move || {
            let result = external_pack::fetch_cfpa_latest_release()
                .map_err(|err| format!("{err:#}"));
            let _ = tx.send(result);
        });
        self.toast("正在获取 CFPA 开源汉化资源包的最新 Release…", ToastKind::Info);
    }

    fn start_cfpa_download(&mut self, release: &CfpaRelease, asset: &CfpaAsset) {
        if self.external_busy {
            return;
        }
        let data_dir = self.db.data_dir().to_path_buf();
        let destination = data_dir
            .join("external_packs")
            .join(safe_external_asset_name(&asset.name));
        let options = ImportOptions::cfpa(
            &self.settings.source_lang,
            &self.settings.target_lang,
            &release.tag,
            &asset.name,
        );
        let url = asset.download_url.clone();
        let label = asset.name.clone();
        let (tx, rx) = mpsc::channel();
        self.external_rx = Some(rx);
        self.external_busy = true;
        self.cfpa_release = None;
        self.cfpa_selected_asset = None;
        thread::spawn(move || {
            let result = external_pack::download_file(&url, &destination)
                .and_then(|_| {
                    external_pack::import_into_data_dir(&data_dir, &destination, &options)
                })
                .map_err(|err| format!("{err:#}"));
            let _ = tx.send(result);
        });
        self.toast(
            format!("正在下载并导入 CFPA 资源包「{label}」…"),
            ToastKind::Info,
        );
    }

    fn start_scan(&mut self) {
        if self.scanning {
            return;
        }
        if self.ai_active {
            self.toast("AI 翻译进行中，请等待完成或先取消", ToastKind::Warning);
            return;
        }
        let raw = self.root_input.trim().trim_matches('"').to_string();
        if raw.is_empty() {
            self.toast("请先输入或选择整合包 / 游戏目录 / 文件", ToastKind::Warning);
            return;
        }
        let path = PathBuf::from(&raw);
        let options = ScanOptions {
            source_lang: self.settings.source_lang.clone(),
            target_lang: self.settings.target_lang.clone(),
            mc_version: self.settings.mc_version.clone(),
        };
        let (tx, rx) = mpsc::channel();
        self.scanning = true;
        self.last_scan_summary = None;
        self.scan_rx = Some(rx);
        thread::spawn(move || {
            let result = scanner::scan_path(&path, &options).map_err(|e| format!("{e:#}"));
            let _ = tx.send(result);
        });
        self.toast(
            "已开始扫描，正在识别语言文件、任务书与脚本…",
            ToastKind::Info,
        );
    }

    fn finish_scan(&mut self, mut result: ScanResult) {
        let glossary = self.db.glossary_for_reuse().unwrap_or_default();
        let reused = inject_glossary(&mut result, &glossary);
        let external_entries = self
            .db
            .external_entries_for_reuse(&self.settings.source_lang)
            .unwrap_or_default();
        let external_reused = external_pack::apply_external_reuse(&mut result, &external_entries);
        let packages = result.packages.len();
        let units = result.total_units();
        let warnings = result.warnings.len();
        self.selected_package = result.packages.first().map(|p| p.id.clone());
        self.selected_unit = result
            .packages
            .first()
            .and_then(|p| p.units.first())
            .map(|u| u.id.clone());
        self.package_kind_filter = None;
        self.package_search.clear();
        self.unit_status_filter = None;
        self.unit_search.clear();
        if !result.root.is_empty() {
            self.settings.recent_root = Some(result.root.clone());
            self.root_input = result.root.clone();
            self.settings_dirty = true;
        }
        let summary = format!(
            "扫描完成：{packages} 个内容包，{units} 条文本，直接复用 {reused} 条术语、{external_reused} 条外部汉化"
        );
        self.last_scan_summary = Some(summary.clone());
        self.scan = Some(result);
        self.page = Page::Workbench;
        if units == 0 {
            self.toast(
                format!("扫描完成，但未发现可翻译文本（{warnings} 条提示）"),
                ToastKind::Warning,
            );
        } else {
            self.toast(summary, ToastKind::Success);
        }
    }

    fn poll_background(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.scan_rx {
            if let Ok(result) = rx.try_recv() {
                self.scan_rx = None;
                self.scanning = false;
                match result {
                    Ok(scan) => self.finish_scan(scan),
                    Err(err) => self.toast(format!("扫描失败：{err}"), ToastKind::Error),
                }
            }
        }

        let mut finished = false;
        if let Some(rx) = &self.ai_rx {
            while let Ok(msg) = rx.try_recv() {
                match msg {
                    AiMsg::Progress {
                        package_name,
                        kind,
                        count,
                    } => {
                        self.ai_current = format!(
                            "正在翻译「{package_name}」· {}（本批 {count} 条）",
                            kind.label()
                        );
                    }
                    AiMsg::Batch {
                        package_id,
                        kind,
                        count,
                        replace_existing,
                        result,
                    } => match result {
                        Ok(batch) => {
                            let mut applied = 0usize;
                            if let Some(scan) = &mut self.scan {
                                for item in &batch.translations {
                                    if let Some(unit) = scan
                                        .packages
                                        .iter_mut()
                                        .filter(|p| p.id == package_id)
                                        .flat_map(|p| p.units.iter_mut())
                                        .find(|u| u.id == item.id)
                                    {
                                        if replace_existing
                                            || unit.target.trim().is_empty()
                                            || unit.status == TranslationStatus::Pending
                                        {
                                            unit.target = item.target.clone();
                                            unit.status = TranslationStatus::AiDraft;
                                            unit.glossary_reused = false;
                                            applied += 1;
                                        }
                                    }
                                }
                            }
                            self.ai_done += count;
                            self.ai_failed += count.saturating_sub(applied);
                            for warning in batch.warnings {
                                if self.ai_warnings.len() < 30 {
                                    self.ai_warnings.push(warning);
                                }
                            }
                        }
                        Err(err) => {
                            self.ai_done += count;
                            self.ai_failed += count;
                            if self.ai_warnings.len() < 30 {
                                self.ai_warnings.push(format!("{}：{err}", kind.label()));
                            }
                        }
                    },
                    AiMsg::Finished => finished = true,
                }
            }
        }
        if finished {
            self.ai_rx = None;
            self.ai_active = false;
            let cancelled = self.ai_cancel.load(Ordering::SeqCst);
            if cancelled {
                self.toast(
                    format!(
                        "AI 翻译已取消：已处理 {}/{} 条",
                        self.ai_done, self.ai_total
                    ),
                    ToastKind::Warning,
                );
            } else if self.ai_failed > 0 {
                self.toast(
                    format!(
                        "AI 翻译结束：成功 {} 条，未完成 {} 条，请查看提示",
                        self.ai_total.saturating_sub(self.ai_failed),
                        self.ai_failed
                    ),
                    ToastKind::Warning,
                );
            } else {
                self.toast(
                    format!("AI 翻译完成：{} 条草稿已写入工作台", self.ai_done),
                    ToastKind::Success,
                );
            }
        }

        let mut test_result = None;
        let mut external_result = None;
        if let Some(rx) = &self.external_rx {
            if let Ok(result) = rx.try_recv() {
                external_result = Some(result);
            }
        }
        if let Some(result) = external_result {
            self.external_rx = None;
            self.external_busy = false;
            match result {
                Ok(report) => {
                    self.refresh_external_summary();
                    let extra = self.apply_external_to_current_scan();
                    let mut message = format!(
                        "已导入外部汉化资源包「{}」：{} 个语言文件，索引 {} 条译文",
                        report.source.name, report.files, report.source.entries
                    );
                    if extra > 0 {
                        message.push_str(&format!("；当前扫描结果补充复用 {extra} 条"));
                    }
                    self.toast(message, ToastKind::Success);
                    if report.skipped_files > 0 || !report.warnings.is_empty() {
                        let warning = if let Some(first) = report.warnings.first() {
                            format!(
                                "外部资源包有 {} 个文件未导入：{}",
                                report.skipped_files, first
                            )
                        } else {
                            format!("外部资源包有 {} 个文件未导入", report.skipped_files)
                        };
                        self.toast(warning, ToastKind::Warning);
                    }
                }
                Err(err) => self.toast(format!("外部资源包导入失败：{err}"), ToastKind::Error),
            }
        }

        let mut cfpa_result = None;
        if let Some(rx) = &self.cfpa_rx {
            if let Ok(result) = rx.try_recv() {
                cfpa_result = Some(result);
            }
        }
        if let Some(result) = cfpa_result {
            self.cfpa_rx = None;
            self.cfpa_fetching = false;
            match result {
                Ok(release) => {
                    self.cfpa_selected_asset =
                        preferred_cfpa_asset(&release.assets, &self.settings.mc_version);
                    self.cfpa_release = Some(release);
                    self.cfpa_error = None;
                }
                Err(err) => {
                    self.cfpa_error = Some(err.clone());
                    self.toast(format!("获取 CFPA Release 失败：{err}"), ToastKind::Error);
                }
            }
        }

        if let Some(rx) = &self.test_rx {
            if let Ok(result) = rx.try_recv() {
                test_result = Some(result);
            }
        }
        if let Some(result) = test_result {
            self.test_rx = None;
            self.testing = false;
            match result {
                Ok(message) => self.toast(message, ToastKind::Success),
                Err(err) => self.toast(format!("连接测试失败：{err}"), ToastKind::Error),
            }
        }

        let mut models_result = None;
        if let Some(rx) = &self.models_rx {
            if let Ok(result) = rx.try_recv() {
                models_result = Some(result);
            }
        }
        if let Some((kind, result)) = models_result {
            self.models_rx = None;
            self.fetching_models = false;
            if kind == self.settings.active_provider {
                match result {
                    Ok(models) => {
                        self.fetched_models = models;
                        self.fetched_models_for = Some(kind);
                        self.models_error = None;
                        let current = self.settings.provider.model.trim().to_string();
                        let needs_auto_pick = current.is_empty()
                            || current == kind.default_model()
                            || current == "your-model"
                            || current == "local-model";
                        let mut auto_selected = None;
                        if needs_auto_pick
                            && !self.fetched_models.iter().any(|model| model == &current)
                        {
                            if let Some(first) = self.fetched_models.first().cloned() {
                                self.settings.provider.model = first.clone();
                                self.settings_dirty = true;
                                auto_selected = Some(first);
                            }
                        }
                        let message = if let Some(model) = auto_selected {
                            format!(
                                "已获取 {} 个模型，并自动选择 {}；可在模型下拉框中切换",
                                self.fetched_models.len(),
                                model
                            )
                        } else {
                            format!(
                                "已获取 {} 个模型，可在模型下拉框中选择或继续手动填写",
                                self.fetched_models.len()
                            )
                        };
                        self.toast(message, ToastKind::Success);
                    }
                    Err(err) => {
                        self.fetched_models.clear();
                        self.fetched_models_for = None;
                        self.models_error = Some(err.clone());
                        self.toast(format!("获取模型列表失败：{err}"), ToastKind::Error);
                    }
                }
            }
        }

        if self.ai_active
            || self.scanning
            || self.testing
            || self.fetching_models
            || self.external_busy
            || self.cfpa_fetching
        {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if let Some(path) = dropped.first() {
            self.root_input = path.to_string_lossy().to_string();
            self.toast(
                format!("已载入拖入路径：{}", path.display()),
                ToastKind::Info,
            );
        }
    }

    fn show_sidebar(&mut self, ctx: &egui::Context) {
        let t = self.theme;
        let p = t.p();
        egui::SidePanel::left("caimeng_sidebar")
            .exact_width(222.0)
            .resizable(false)
            .frame(
                Frame::none()
                    .fill(p.sidebar)
                    .inner_margin(Margin::symmetric(14.0, 18.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(Vec2::new(44.0, 44.0), Sense::hover());
                    theme::paint_logo(ui.painter(), rect.center(), 20.0, &t);
                    ui.vertical(|ui| {
                        ui.label(RichText::new(APP_NAME).size(18.0).strong().color(p.text));
                        ui.label(
                            RichText::new(format!("{APP_VERSION} · 本地工作台"))
                                .size(11.0)
                                .color(p.text_faint),
                        );
                    });
                });
                ui.add_space(20.0);
                ui.label(
                    RichText::new("工作区")
                        .size(11.0)
                        .strong()
                        .color(p.text_faint),
                );
                ui.add_space(4.0);
                let mut go_page = None;
                for page in Page::ALL {
                    let selected = self.page == page;
                    let text_color = if selected {
                        p.accent_hover
                    } else {
                        p.text_muted
                    };
                    let button = egui::Button::new(
                        RichText::new(format!("{}   {}", page.glyph(), page.label()))
                            .size(14.0)
                            .color(text_color),
                    )
                    .fill(if selected {
                        p.accent_soft
                    } else {
                        Color32::TRANSPARENT
                    })
                    .stroke(Stroke::new(
                        1.0_f32,
                        if selected {
                            p.accent
                        } else {
                            Color32::TRANSPARENT
                        },
                    ))
                    .rounding(egui::Rounding::same(t.radius * 0.55))
                    .min_size(Vec2::new(ui.available_width(), 40.0));
                    if ui.add(button).clicked() {
                        go_page = Some(page);
                    }
                }
                if let Some(page) = go_page {
                    self.page = page;
                }

                ui.add_space((ui.available_height() - 196.0).max(14.0));

                widgets::card(ui, &t, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("当前主题").size(11.5).color(p.text_faint));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                RichText::new(t.name)
                                    .size(12.0)
                                    .strong()
                                    .color(p.accent_hover),
                            );
                        });
                    });
                    ui.add_space(2.0);
                    ui.label(RichText::new(t.tagline).size(11.0).color(p.text_muted));
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        for theme_def in THEMES {
                            let tp = theme_def.p();
                            let dot = if theme_def.id == t.id { "●" } else { "○" };
                            ui.label(RichText::new(dot).size(12.0).color(tp.accent));
                        }
                    });
                });
                ui.add_space(8.0);
                widgets::card(ui, &t, |ui| {
                    if self.scanning {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(RichText::new("正在扫描…").size(12.5).color(p.text));
                        });
                    } else if self.ai_active {
                        ui.label(
                            RichText::new(format!("AI 翻译 {} / {}", self.ai_done, self.ai_total))
                                .size(12.5)
                                .color(p.text),
                        );
                        ui.add_space(4.0);
                        let frac = if self.ai_total > 0 {
                            self.ai_done as f32 / self.ai_total as f32
                        } else {
                            0.0
                        };
                        widgets::progress_bar(ui, &t, frac, 5.0);
                    } else {
                        ui.label(
                            RichText::new("本地优先")
                                .size(12.0)
                                .strong()
                                .color(p.success),
                        );
                        ui.label(
                            RichText::new("术语、技能与审核记录均保存在运行目录")
                                .size(11.0)
                                .color(p.text_muted),
                        );
                    }
                });
            });
    }

    fn show_topbar(&mut self, ctx: &egui::Context) {
        let t = self.theme;
        let p = t.p();
        let mut cycle = false;
        egui::TopBottomPanel::top("caimeng_topbar")
            .exact_height(72.0)
            .frame(
                Frame::none()
                    .fill(p.bg)
                    .inner_margin(Margin::symmetric(24.0, 12.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(self.page.label())
                                .size(21.0)
                                .strong()
                                .color(p.text),
                        );
                        ui.label(
                            RichText::new(self.page.subtitle())
                                .size(12.0)
                                .color(p.text_muted),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::theme_chip(ui, &t, false).clicked() {
                            cycle = true;
                        }
                        let provider = self.settings.active_provider;
                        let badge_color = if provider.is_local() {
                            p.success
                        } else {
                            p.secondary
                        };
                        pill(
                            ui,
                            &t,
                            &format!("{} {}", provider.badge(), provider.label()),
                            badge_color,
                        );
                        if self.scanning
                            || self.ai_active
                            || self.testing
                            || self.external_busy
                            || self.cfpa_fetching
                        {
                            ui.spinner();
                        }
                    });
                });
            });
        if cycle {
            self.cycle_theme(ctx);
        }
    }

    fn show_statusbar(&mut self, ctx: &egui::Context) {
        let t = self.theme;
        let p = t.p();
        egui::TopBottomPanel::bottom("caimeng_statusbar")
            .exact_height(34.0)
            .frame(
                Frame::none()
                    .fill(p.bg_alt)
                    .inner_margin(Margin::symmetric(16.0, 5.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let status = if self.scanning {
                        "正在扫描内容…".to_string()
                    } else if self.ai_active {
                        format!("AI 翻译中 {}/{}", self.ai_done, self.ai_total)
                    } else if self.external_busy || self.cfpa_fetching {
                        "正在处理外部汉化资源包…".to_string()
                    } else if self.testing {
                        "正在测试 AI 连接…".to_string()
                    } else {
                        format!(
                            "就绪 · 术语 {} 条 · 外部索引 {} 条",
                            self.glossary_stats.total,
                            self.external_summary.entry_count
                        )
                    };
                    ui.label(RichText::new(status).size(11.0).color(p.text_muted));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(
                                "开源致谢：CFPAOrg/Minecraft-Mod-Language-Package · CC BY-NC-SA 4.0",
                            )
                            .size(10.5)
                            .color(p.text_faint),
                        );
                    });
                });
            });
    }

    fn show_toasts(&mut self, ctx: &egui::Context) {
        self.toasts
            .retain(|toast| toast.created.elapsed().as_secs_f32() < 5.5);
        if self.toasts.is_empty() {
            return;
        }
        let t = self.theme;
        let p = t.p();
        egui::Area::new(Id::new("caimeng_toasts"))
            .anchor(Align2::RIGHT_BOTTOM, Vec2::new(-22.0, -42.0))
            .order(Order::Foreground)
            .show(ctx, |ui| {
                ui.set_max_width(440.0);
                for toast in &self.toasts {
                    let color = match toast.kind {
                        ToastKind::Info => p.secondary,
                        ToastKind::Success => p.success,
                        ToastKind::Warning => p.warning,
                        ToastKind::Error => p.danger,
                    };
                    Frame::none()
                        .fill(p.panel)
                        .stroke(Stroke::new(1.2_f32, color))
                        .rounding(egui::Rounding::same(t.radius * 0.7))
                        .inner_margin(Margin::symmetric(14.0, 10.0))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("●").color(color).size(11.0));
                                ui.label(RichText::new(&toast.text).size(13.0).color(p.text));
                            });
                        });
                    ui.add_space(6.0);
                }
            });
    }
}

impl eframe::App for WorkshopApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_background(ctx);
        self.handle_dropped_files(ctx);
        if self.settings_dirty {
            self.persist_settings();
        }

        self.show_sidebar(ctx);
        self.show_topbar(ctx);
        self.show_statusbar(ctx);

        let t = self.theme;
        let p = t.p();
        egui::CentralPanel::default()
            .frame(Frame::none().fill(p.bg))
            .show(ctx, |ui| {
                theme::paint_backdrop(ui, &t);
                Frame::none()
                    .inner_margin(Margin {
                        left: 24.0,
                        right: 24.0,
                        top: 16.0,
                        bottom: 12.0,
                    })
                    .show(ui, |ui| match self.page {
                        Page::Overview => self.page_overview(ui),
                        Page::Workbench => self.page_workbench(ui),
                        Page::Glossary => self.page_glossary(ui),
                        Page::Prompts => self.page_prompts(ui),
                        Page::Skills => self.page_skills(ui),
                        Page::AiSettings => self.page_ai_settings(ui),
                        Page::About => self.page_about(ui),
                    });
            });

        self.show_picker(ctx);
        self.show_modals(ctx);
        self.show_toasts(ctx);
    }
}

fn inject_glossary(result: &mut ScanResult, glossary: &[GlossaryEntry]) -> usize {
    let mut reused = 0usize;
    for package in &mut result.packages {
        for unit in &mut package.units {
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
                reused += 1;
            }
        }
    }
    reused
}

fn preferred_cfpa_asset(assets: &[CfpaAsset], mc_version: &str) -> Option<String> {
    let parts: Vec<&str> = mc_version.trim().split('.').collect();
    if parts.len() >= 2 && parts[0] == "1" {
        let suffix = format!("-1-{}.zip", parts[1]);
        if let Some(asset) = assets.iter().find(|asset| {
            let lower = asset.name.to_ascii_lowercase();
            lower.ends_with(&suffix) && !lower.contains("fabric")
        }) {
            return Some(asset.name.clone());
        }
    }
    assets
        .iter()
        .find(|asset| asset.name.eq_ignore_ascii_case("Minecraft-Mod-Language-Modpack.zip"))
        .or_else(|| {
            assets
                .iter()
                .find(|asset| !asset.name.to_ascii_lowercase().contains("fabric"))
        })
        .or_else(|| assets.first())
        .map(|asset| asset.name.clone())
}

fn safe_external_asset_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|ch| {
            if ch.is_control() || matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
                '_'
            } else {
                ch
            }
        })
        .collect();
    let cleaned = cleaned.trim().trim_matches('.').to_string();
    if cleaned.is_empty() {
        "cfpa-language-pack.zip".to_string()
    } else {
        cleaned
    }
}

fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        "caimeng_noto_cjk".to_string(),
        FontData::from_static(include_bytes!(
            "../../../assets/fonts/NotoSansCJKsc-Regular.otf"
        )),
    );
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        fonts
            .families
            .entry(family)
            .or_default()
            .insert(0, "caimeng_noto_cjk".to_string());
    }
    ctx.set_fonts(fonts);
}

fn boxed_err(err: impl std::fmt::Display) -> Box<dyn std::error::Error + Send + Sync> {
    Box::new(std::io::Error::other(err.to_string()))
}
