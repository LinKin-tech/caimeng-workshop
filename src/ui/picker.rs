use crate::themes::ThemeDef;
use crate::ui::widgets::{field_label, primary_button, secondary_button};
use eframe::egui::{self, Align, Color32, Layout, RichText, ScrollArea};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickerMode {
    ScanRoot,
    CsvFile,
    SkillFile,
    ExternalPack,
}

#[derive(Clone, Debug)]
struct PickerEntry {
    path: PathBuf,
    name: String,
    is_dir: bool,
    size: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PickerResult {
    None,
    Cancelled,
    Selected(PathBuf),
}

pub struct PathPicker {
    pub mode: PickerMode,
    pub current_dir: PathBuf,
    pub input: String,
    entries: Vec<PickerEntry>,
    selected_file: Option<PathBuf>,
    pub show_hidden: bool,
    error: Option<String>,
}

impl PathPicker {
    pub fn new(mode: PickerMode, start: &str) -> Self {
        let raw = PathBuf::from(start.trim());
        let initial = if raw.is_dir() {
            raw
        } else if raw.is_file() {
            raw.parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(default_dir)
        } else {
            default_dir()
        };
        let mut picker = Self {
            mode,
            current_dir: initial,
            input: String::new(),
            entries: Vec::new(),
            selected_file: None,
            show_hidden: false,
            error: None,
        };
        picker.refresh();
        picker
    }

    fn refresh(&mut self) {
        self.input = self.current_dir.to_string_lossy().to_string();
        self.selected_file = None;
        self.entries.clear();
        self.error = None;
        match fs::read_dir(&self.current_dir) {
            Ok(iter) => {
                for item in iter.flatten() {
                    let path = item.path();
                    let name = item.file_name().to_string_lossy().to_string();
                    if !self.show_hidden && name.starts_with('.') {
                        continue;
                    }
                    let meta = item.metadata().ok();
                    let is_dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or(false);
                    if !is_dir && !self.file_allowed(&path) {
                        continue;
                    }
                    self.entries.push(PickerEntry {
                        path,
                        name,
                        is_dir,
                        size: meta.map(|m| m.len()).unwrap_or(0),
                    });
                }
                self.entries.sort_by(|a, b| {
                    b.is_dir
                        .cmp(&a.is_dir)
                        .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
                });
            }
            Err(err) => self.error = Some(format!("无法读取目录：{err}")),
        }
    }

    fn file_allowed(&self, path: &Path) -> bool {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        match self.mode {
            PickerMode::ScanRoot => true,
            PickerMode::CsvFile => matches!(ext.as_str(), "csv" | "tsv"),
            PickerMode::SkillFile => matches!(ext.as_str(), "md" | "txt" | "skill" | "json"),
            PickerMode::ExternalPack => matches!(ext.as_str(), "zip"),
        }
    }

    fn enter(&mut self, path: PathBuf) {
        if path.is_dir() {
            self.current_dir = path;
            self.refresh();
        }
    }

    fn go_up(&mut self) {
        if let Some(parent) = self.current_dir.parent() {
            let parent = parent.to_path_buf();
            self.enter(parent);
        }
    }

    fn go_input(&mut self) {
        let path = PathBuf::from(self.input.trim());
        if path.is_dir() {
            self.enter(path);
        } else if path.is_file() {
            if let Some(parent) = path.parent() {
                self.current_dir = parent.to_path_buf();
                self.refresh();
                if self.file_allowed(&path) {
                    self.selected_file = Some(path);
                } else {
                    self.error = Some("该文件类型不符合当前选择器要求".to_string());
                }
            }
        } else {
            self.error = Some("路径不存在或不是目录".to_string());
        }
    }

    pub fn title(&self) -> &'static str {
        match self.mode {
            PickerMode::ScanRoot => "选择整合包、游戏目录或待扫描文件",
            PickerMode::CsvFile => "导入 CSV 术语表",
            PickerMode::SkillFile => "导入 AI Skill 文件",
            PickerMode::ExternalPack => "导入外部汉化资源包（ZIP 或已解压目录）",
        }
    }

    pub fn show(&mut self, ctx: &egui::Context, t: &ThemeDef) -> PickerResult {
        let p = t.p();
        let mut open = true;
        let mut result = PickerResult::None;
        let title = self.title();
        egui::Window::new(title)
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size([780.0, 590.0])
            .min_size([620.0, 460.0])
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if secondary_button(ui, t, "↑ 上一级", self.current_dir.parent().is_some())
                        .clicked()
                    {
                        self.go_up();
                    }
                    if secondary_button(ui, t, "⌂ 主目录", true).clicked() {
                        let home = default_dir();
                        self.enter(home);
                    }
                    if secondary_button(ui, t, "⟳ 刷新", true).clicked() {
                        self.refresh();
                    }
                    ui.checkbox(&mut self.show_hidden, "显示隐藏项");
                });
                ui.add_space(6.0);
                field_label(ui, t, "路径（可直接输入后回车）");
                ui.horizontal(|ui| {
                    let width = (ui.available_width() - 86.0).max(160.0);
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut self.input)
                            .desired_width(width)
                            .hint_text("输入目录或文件路径"),
                    );
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        self.go_input();
                    }
                    if primary_button(ui, t, "前往", true).clicked() {
                        self.go_input();
                    }
                });
                if let Some(err) = &self.error {
                    ui.add_space(4.0);
                    ui.label(RichText::new(err).size(12.5).color(p.danger));
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("快捷位置").size(12.0).color(p.text_faint));
                    if let Ok(cwd) = std::env::current_dir() {
                        if ui.small_button("运行目录").clicked() {
                            self.enter(cwd);
                        }
                    }
                    #[cfg(windows)]
                    {
                        for drive in ['C', 'D', 'E', 'F', 'G'] {
                            let root = PathBuf::from(format!("{drive}:\\"));
                            if root.exists() && ui.small_button(format!("{drive}:")).clicked() {
                                self.enter(root);
                            }
                        }
                    }
                    #[cfg(not(windows))]
                    {
                        if ui.small_button("/").clicked() {
                            self.enter(PathBuf::from("/"));
                        }
                        if ui.small_button("/mnt").clicked() && Path::new("/mnt").exists() {
                            self.enter(PathBuf::from("/mnt"));
                        }
                    }
                });
                ui.separator();
                let entries = self.entries.clone();
                let selected = self.selected_file.clone();
                let mut click_dir: Option<PathBuf> = None;
                let mut click_file: Option<PathBuf> = None;
                let mut confirm_file: Option<PathBuf> = None;
                let avail_h = (ui.available_height() - 96.0).max(160.0);
                ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .max_height(avail_h)
                    .show(ui, |ui| {
                        if entries.is_empty() {
                            ui.add_space(24.0);
                            ui.vertical_centered(|ui| {
                                ui.label(
                                    RichText::new("此目录没有可显示的匹配项").color(p.text_muted),
                                );
                            });
                        }
                        for entry in &entries {
                            let is_sel = selected.as_ref() == Some(&entry.path);
                            let icon = if entry.is_dir { "▸" } else { "·" };
                            let meta = if entry.is_dir {
                                "文件夹".to_string()
                            } else {
                                human_size(entry.size)
                            };
                            let fill = if is_sel {
                                p.accent_soft
                            } else {
                                Color32::TRANSPARENT
                            };
                            let resp = egui::Frame::none()
                                .fill(fill)
                                .rounding(egui::Rounding::same(8.0))
                                .inner_margin(egui::Margin::symmetric(10.0, 6.0))
                                .show(ui, |ui| {
                                    ui.set_min_width((ui.available_width() - 2.0).max(10.0));
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(icon)
                                                .color(if entry.is_dir {
                                                    p.accent
                                                } else {
                                                    p.text_faint
                                                })
                                                .strong(),
                                        );
                                        let name_color =
                                            if entry.is_dir { p.text } else { p.text_muted };
                                        ui.label(RichText::new(&entry.name).color(name_color));
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                ui.label(
                                                    RichText::new(meta)
                                                        .size(11.5)
                                                        .color(p.text_faint),
                                                );
                                            },
                                        );
                                    });
                                })
                                .response
                                .interact(egui::Sense::click());
                            if resp.clicked() {
                                if entry.is_dir {
                                    click_dir = Some(entry.path.clone());
                                } else {
                                    click_file = Some(entry.path.clone());
                                }
                            }
                            if resp.double_clicked() && !entry.is_dir {
                                confirm_file = Some(entry.path.clone());
                            }
                        }
                    });
                if let Some(dir) = click_dir {
                    self.enter(dir);
                }
                if let Some(file) = click_file {
                    self.selected_file = Some(file);
                }
                if let Some(file) = confirm_file {
                    result = PickerResult::Selected(file);
                }
                ui.separator();
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(RichText::new("当前目录").size(11.0).color(p.text_faint));
                        ui.label(
                            RichText::new(self.current_dir.to_string_lossy())
                                .size(12.0)
                                .color(p.text_muted),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if matches!(self.mode, PickerMode::ScanRoot | PickerMode::ExternalPack) {
                            if primary_button(ui, t, "选择当前文件夹", true).clicked() {
                                result = PickerResult::Selected(self.current_dir.clone());
                            }
                        }
                        if let Some(file) = &self.selected_file {
                            let label = if self.mode == PickerMode::ScanRoot {
                                "选择此文件"
                            } else {
                                "导入所选文件"
                            };
                            if primary_button(ui, t, label, true).clicked() {
                                result = PickerResult::Selected(file.clone());
                            }
                        } else if self.mode != PickerMode::ScanRoot {
                            let label = match self.mode {
                                PickerMode::CsvFile => "请选择 .csv / .tsv 文件",
                                PickerMode::ExternalPack => "请选择 .zip 资源包，或选择当前文件夹",
                                _ => "请选择 .md / .txt / .skill / .json 文件",
                            };
                            let _ = primary_button(ui, t, label, false);
                        }
                    });
                });
            });
        if !open {
            return PickerResult::Cancelled;
        }
        result
    }
}

fn default_dir() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."))
}

fn human_size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 * 1024 {
        format!("{:.2} GB", bytes as f64 / 1024.0 / 1024.0 / 1024.0)
    } else if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / 1024.0 / 1024.0)
    } else if bytes >= 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}
