use crate::model::{
    ContentKind, ContentPackage, ScanResult, TextFormat, TranslationStatus, TranslationUnit,
};
use crate::text_scan::{extract_js_strings, extract_json_strings, extract_snbt_strings};
use crate::util::{
    clean_inline, decode_text_bytes, is_probably_translatable, normalize_rel_path,
    parse_version_from_text, stable_id,
};
use anyhow::{anyhow, Context, Result};
use regex::Regex;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Instant;
use walkdir::{DirEntry, WalkDir};
use zip::ZipArchive;

#[derive(Clone, Debug)]
pub struct ScanOptions {
    pub source_lang: String,
    pub target_lang: String,
    pub mc_version: String,
}

impl Default for ScanOptions {
    fn default() -> Self {
        Self {
            source_lang: "en_us".to_string(),
            target_lang: "zh_cn".to_string(),
            mc_version: "自动检测".to_string(),
        }
    }
}

#[derive(Clone, Debug)]
struct LangRow {
    key: String,
    source: String,
}

#[derive(Clone, Debug, Default)]
struct PackageMeta {
    name: Option<String>,
    mod_id: Option<String>,
    version: Option<String>,
    loader: Option<String>,
    mc_version: Option<String>,
}

struct ScanContext<'a> {
    options: &'a ScanOptions,
    root: String,
    packages: Vec<ContentPackage>,
    warnings: Vec<String>,
    scanned_files: usize,
    seen_packages: HashSet<String>,
    detected_mc: Option<String>,
    loader_counts: HashMap<String, usize>,
}

impl<'a> ScanContext<'a> {
    fn new(options: &'a ScanOptions, root: String) -> Self {
        Self {
            options,
            root,
            packages: Vec::new(),
            warnings: Vec::new(),
            scanned_files: 0,
            seen_packages: HashSet::new(),
            detected_mc: None,
            loader_counts: HashMap::new(),
        }
    }

    fn warn(&mut self, message: impl Into<String>) {
        let msg = message.into();
        if !self.warnings.contains(&msg) && self.warnings.len() < 80 {
            self.warnings.push(msg);
        }
    }

    fn push_package(&mut self, mut package: ContentPackage) {
        package.units.retain(|u| !u.source.trim().is_empty());
        if package.units.is_empty() {
            return;
        }
        if !self.seen_packages.insert(package.root.clone()) {
            return;
        }
        if let Some(mc) = &package.mc_version {
            if self.detected_mc.is_none() && !mc.trim().is_empty() {
                self.detected_mc = Some(mc.clone());
            }
        }
        if let Some(loader) = &package.loader {
            *self.loader_counts.entry(loader.clone()).or_insert(0) += 1;
        }
        package.units.sort_by(|a, b| {
            a.entry_path
                .cmp(&b.entry_path)
                .then(a.key.cmp(&b.key))
                .then(a.id.cmp(&b.id))
        });
        self.packages.push(package);
    }
}

pub fn scan_path(input: &Path, options: &ScanOptions) -> Result<ScanResult> {
    let start = Instant::now();
    let path = absolute_path(input)?;
    if !path.exists() {
        return Err(anyhow!("路径不存在：{}", path.display()));
    }
    let root_display = path.to_string_lossy().to_string();
    let mut ctx = ScanContext::new(options, root_display.clone());
    if path.is_file() {
        scan_single_file(&path, &mut ctx)?;
    } else if path.is_dir() {
        scan_directory(&path, &mut ctx)?;
    } else {
        return Err(anyhow!("不支持的路径类型：{}", path.display()));
    }

    ctx.packages.sort_by(|a, b| {
        a.kind
            .cmp(&b.kind)
            .then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then(a.root.cmp(&b.root))
    });
    let detected_loader = ctx
        .loader_counts
        .iter()
        .max_by_key(|(_, count)| *count)
        .map(|(loader, _)| loader.clone());
    let detected_mc_version = if options.mc_version != "自动检测" {
        Some(options.mc_version.clone())
    } else {
        ctx.detected_mc.clone()
    };
    Ok(ScanResult {
        root: root_display,
        packages: ctx.packages,
        scanned_files: ctx.scanned_files,
        elapsed_ms: start.elapsed().as_millis(),
        warnings: ctx.warnings,
        detected_mc_version,
        detected_loader,
    })
}

fn absolute_path(input: &Path) -> Result<PathBuf> {
    let joined = if input.is_absolute() {
        input.to_path_buf()
    } else {
        std::env::current_dir()?.join(input)
    };
    let canon =
        fs::canonicalize(&joined).with_context(|| format!("无法访问路径 {}", joined.display()))?;
    #[cfg(windows)]
    {
        let s = canon.to_string_lossy();
        if let Some(stripped) = s.strip_prefix(r"\\?\") {
            return Ok(PathBuf::from(stripped));
        }
    }
    Ok(canon)
}

fn scan_directory(root: &Path, ctx: &mut ScanContext<'_>) -> Result<()> {
    let root_name = root
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    match root_name.as_str() {
        "mods" => {
            scan_archive_container_dir(root, ArchiveHint::Mod, ctx);
            return Ok(());
        }
        "resourcepacks" => {
            scan_archive_container_dir(root, ArchiveHint::ResourcePack, ctx);
            return Ok(());
        }
        "shaderpacks" => {
            scan_archive_container_dir(root, ArchiveHint::ShaderPack, ctx);
            return Ok(());
        }
        "plugins" => {
            scan_archive_container_dir(root, ArchiveHint::Plugin, ctx);
            return Ok(());
        }
        _ => {}
    }

    let has_pack_structure = [
        "mods",
        "resourcepacks",
        "shaderpacks",
        "plugins",
        "config",
        "kubejs",
        "scripts",
    ]
    .iter()
    .any(|d| root.join(d).exists());

    for (dir, hint) in [
        ("mods", ArchiveHint::Mod),
        ("resourcepacks", ArchiveHint::ResourcePack),
        ("shaderpacks", ArchiveHint::ShaderPack),
        ("plugins", ArchiveHint::Plugin),
    ] {
        let base = root.join(dir);
        if base.is_dir() {
            scan_archive_container_dir(&base, hint, ctx);
        }
    }

    let kube_root = if root.join("kubejs").is_dir() {
        Some(root.join("kubejs"))
    } else if is_kubejs_root(root) {
        Some(root.to_path_buf())
    } else {
        None
    };
    if let Some(kube_root) = kube_root {
        scan_kubejs(&kube_root, root, ctx);
    }

    scan_quest_books(root, ctx);

    if !has_pack_structure {
        if is_kubejs_root(root) && root_name == "kubejs" {
            // 已由上方 kube_root 处理。
        } else if let Some(kind) = detect_package_dir_kind(root) {
            scan_extracted_package(root, kind, ctx);
        }
    } else if root.join("pack.mcmeta").is_file() && !ctx.packages.iter().any(|p| p.root == ctx.root)
    {
        scan_extracted_package(root, ContentKind::ResourcePack, ctx);
    }
    Ok(())
}

fn scan_archive_container_dir(base: &Path, hint: ArchiveHint, ctx: &mut ScanContext<'_>) {
    let Ok(entries) = fs::read_dir(base) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        if name.starts_with('.') {
            continue;
        }
        if path.is_file() {
            let ext = path
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if matches!(ext.as_str(), "jar" | "zip") {
                if let Err(err) = scan_archive(&path, hint, ctx) {
                    ctx.warn(format!("无法扫描 {}：{err}", path.display()));
                }
            }
        } else if path.is_dir() {
            let kind = match hint {
                ArchiveHint::Mod => ContentKind::Mod,
                ArchiveHint::ResourcePack => ContentKind::ResourcePack,
                ArchiveHint::ShaderPack => ContentKind::ShaderPack,
                ArchiveHint::Plugin => ContentKind::Plugin,
                ArchiveHint::Auto => detect_package_dir_kind(&path).unwrap_or(ContentKind::Other),
            };
            scan_extracted_package(&path, kind, ctx);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ArchiveHint {
    Auto,
    Mod,
    ResourcePack,
    ShaderPack,
    Plugin,
}

fn scan_single_file(path: &Path, ctx: &mut ScanContext<'_>) -> Result<()> {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "jar" | "zip" => scan_archive(path, ArchiveHint::Auto, ctx),
        "snbt" => {
            let text = read_text(path)?;
            ctx.scanned_files += 1;
            let is_lang = is_lang_path(
                &normalize_rel_path(path).to_ascii_lowercase(),
                &ctx.options.source_lang,
            );
            let raw = extract_snbt_strings(&text, !is_lang);
            let units = raw
                .into_iter()
                .map(|r| {
                    make_disk_unit(
                        &ctx.root,
                        path,
                        &normalize_rel_path(path),
                        r,
                        TextFormat::Snbt,
                        if is_lang {
                            "FTB Quests · 语言文件"
                        } else {
                            "FTB Quests · SNBT"
                        },
                        None,
                    )
                })
                .collect::<Vec<_>>();
            ctx.push_package(ContentPackage {
                id: stable_id(&["questbook", &ctx.root, &path.to_string_lossy()]),
                name: format!("任务书 · {}", file_stem(path)),
                file_name: file_name(path),
                kind: ContentKind::QuestBook,
                loader: Some("FTB Quests".to_string()),
                mc_version: None,
                root: path.to_string_lossy().to_string(),
                units,
                notes: Vec::new(),
            });
            Ok(())
        }
        "json" => {
            let text = read_text(path)?;
            ctx.scanned_files += 1;
            let lower = normalize_rel_path(path).to_ascii_lowercase();
            if is_lang_path(&lower, &ctx.options.source_lang) {
                let rows = parse_json_lang(&text)?;
                let target_pack = derive_pack_path(
                    &file_name(path),
                    &ctx.options.target_lang,
                    &ctx.options.source_lang,
                )
                .unwrap_or_else(|| file_name(path));
                let units = rows
                    .into_iter()
                    .map(|r| {
                        make_lang_unit(
                            path,
                            &file_name(path),
                            Some(target_pack.clone()),
                            r,
                            TextFormat::Json,
                            true,
                            ctx,
                        )
                    })
                    .collect();
                ctx.push_package(ContentPackage {
                    id: stable_id(&["lang", &ctx.root, &file_name(path)]),
                    name: format!("语言文件 · {}", file_stem(path)),
                    file_name: file_name(path),
                    kind: ContentKind::Other,
                    loader: None,
                    mc_version: None,
                    root: path.to_string_lossy().to_string(),
                    units,
                    notes: Vec::new(),
                });
            } else {
                let raw = extract_json_strings(&text, true);
                let units = raw
                    .into_iter()
                    .map(|r| {
                        make_disk_unit(
                            &ctx.root,
                            path,
                            &normalize_rel_path(path),
                            r,
                            TextFormat::Json,
                            "任务书 · JSON",
                            None,
                        )
                    })
                    .collect();
                ctx.push_package(ContentPackage {
                    id: stable_id(&["quest-json", &ctx.root, &path.to_string_lossy()]),
                    name: format!("任务书 · {}", file_stem(path)),
                    file_name: file_name(path),
                    kind: ContentKind::QuestBook,
                    loader: Some("Better Questing / JSON".to_string()),
                    mc_version: None,
                    root: path.to_string_lossy().to_string(),
                    units,
                    notes: Vec::new(),
                });
            }
            Ok(())
        }
        "js" | "ts" | "zs" | "jsx" | "tsx" => {
            let text = read_text(path)?;
            ctx.scanned_files += 1;
            let rel = file_name(path);
            let units = extract_js_strings(&text)
                .into_iter()
                .map(|r| {
                    make_disk_unit(
                        &ctx.root,
                        path,
                        &rel,
                        r,
                        TextFormat::JsString,
                        "KubeJS 脚本",
                        None,
                    )
                })
                .collect();
            ctx.push_package(ContentPackage {
                id: stable_id(&["kubejs", &ctx.root, &path.to_string_lossy()]),
                name: format!("KubeJS · {}", file_stem(path)),
                file_name: file_name(path),
                kind: ContentKind::KubeJs,
                loader: Some("KubeJS".to_string()),
                mc_version: None,
                root: path.to_string_lossy().to_string(),
                units,
                notes: Vec::new(),
            });
            Ok(())
        }
        "lang" | "yml" | "yaml" | "properties" => {
            let text = read_text(path)?;
            ctx.scanned_files += 1;
            let format = if ext == "lang" || ext == "properties" {
                TextFormat::LegacyLang
            } else {
                TextFormat::Yaml
            };
            let rows = if format == TextFormat::LegacyLang {
                parse_legacy_lang(&text)
            } else {
                parse_yaml_lang(&text)
            };
            let target = if format == TextFormat::LegacyLang {
                derive_pack_path(
                    &file_name(path),
                    &ctx.options.target_lang,
                    &ctx.options.source_lang,
                )
            } else {
                None
            };
            let units = rows
                .into_iter()
                .map(|r| {
                    make_lang_unit(path, &file_name(path), target.clone(), r, format, true, ctx)
                })
                .collect();
            ctx.push_package(ContentPackage {
                id: stable_id(&["text-lang", &ctx.root, &path.to_string_lossy()]),
                name: format!("语言文件 · {}", file_stem(path)),
                file_name: file_name(path),
                kind: ContentKind::Other,
                loader: None,
                mc_version: None,
                root: path.to_string_lossy().to_string(),
                units,
                notes: Vec::new(),
            });
            Ok(())
        }
        _ => Err(anyhow!(
            "暂不支持直接扫描 .{ext} 文件；请选择整合包目录、.jar、.zip、任务书或脚本"
        )),
    }
}

fn scan_extracted_package(dir: &Path, kind: ContentKind, ctx: &mut ScanContext<'_>) {
    let meta = detect_directory_meta(dir, kind);
    let name = meta.name.clone().unwrap_or_else(|| file_stem(dir));
    let mut units = Vec::new();
    let mut lang_files = 0usize;
    for entry in WalkDir::new(dir)
        .into_iter()
        .filter_entry(should_descend)
        .flatten()
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        let rel_pkg = path.strip_prefix(dir).unwrap_or(path);
        let rel_pkg_norm = normalize_rel_path(rel_pkg);
        let lower = rel_pkg_norm.to_ascii_lowercase();
        if !is_lang_file_for(&lower, &ctx.options.source_lang) {
            continue;
        }
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let Ok(text) = read_text(path) else {
            continue;
        };
        let rows = match ext.as_str() {
            "json" => parse_json_lang(&text).unwrap_or_default(),
            "lang" | "properties" => parse_legacy_lang(&text),
            "yml" | "yaml" => parse_yaml_lang(&text),
            _ => Vec::new(),
        };
        if rows.is_empty() {
            continue;
        }
        ctx.scanned_files += 1;
        lang_files += 1;
        let pack_path = derive_pack_path(
            &rel_pkg_norm,
            &ctx.options.target_lang,
            &ctx.options.source_lang,
        );
        let format = match ext.as_str() {
            "json" => TextFormat::Json,
            "lang" | "properties" => TextFormat::LegacyLang,
            _ => TextFormat::Yaml,
        };
        for row in rows {
            let mut unit = make_lang_unit(
                path,
                &rel_pkg_norm,
                pack_path.clone(),
                row,
                format,
                false,
                ctx,
            );
            unit.context = format!("{} · {}", kind.label(), format.label());
            units.push(unit);
        }
    }
    if lang_files == 0 {
        return;
    }
    let package = ContentPackage {
        id: stable_id(&[
            "package",
            kind.prompt_key(),
            &ctx.root,
            &dir.to_string_lossy(),
        ]),
        name,
        file_name: file_name(dir),
        kind,
        loader: meta.loader.clone(),
        mc_version: meta.mc_version.clone(),
        root: dir.to_string_lossy().to_string(),
        units,
        notes: vec![format!(
            "元数据：{}",
            meta.mod_id.unwrap_or_else(|| "未知 ID".to_string())
        )],
    };
    ctx.push_package(package);
}

fn scan_archive(path: &Path, hint: ArchiveHint, ctx: &mut ScanContext<'_>) -> Result<()> {
    let file = File::open(path).with_context(|| format!("无法打开压缩包 {}", path.display()))?;
    let mut archive =
        ZipArchive::new(file).with_context(|| format!("不是有效的 ZIP/JAR：{}", path.display()))?;
    let mut names = Vec::with_capacity(archive.len());
    for i in 0..archive.len() {
        if let Ok(entry) = archive.by_index(i) {
            names.push(entry.name().replace('\\', "/"));
        }
    }
    let lower_map: HashMap<String, usize> = names
        .iter()
        .enumerate()
        .map(|(i, n)| (n.to_ascii_lowercase(), i))
        .collect();
    let meta = detect_archive_meta(&mut archive, &lower_map, hint, path);
    let has_shader = names
        .iter()
        .any(|n| n.to_ascii_lowercase().starts_with("shaders/"));
    let has_assets_lang = names
        .iter()
        .any(|n| is_lang_file_for(&n.to_ascii_lowercase(), &ctx.options.source_lang));
    let is_plugin = lower_map.contains_key("plugin.yml")
        || lower_map.contains_key("paper-plugin.yml")
        || lower_map.contains_key("bungee.yml");
    let kind = match hint {
        ArchiveHint::Mod => ContentKind::Mod,
        ArchiveHint::ResourcePack => ContentKind::ResourcePack,
        ArchiveHint::ShaderPack => ContentKind::ShaderPack,
        ArchiveHint::Plugin => ContentKind::Plugin,
        ArchiveHint::Auto => {
            if is_plugin {
                ContentKind::Plugin
            } else if has_shader && !lower_map.contains_key("pack.mcmeta") {
                ContentKind::ShaderPack
            } else if lower_map.contains_key("pack.mcmeta")
                && !path.extension().map(|e| e == "jar").unwrap_or(false)
            {
                ContentKind::ResourcePack
            } else if path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .eq_ignore_ascii_case("jar")
            {
                ContentKind::Mod
            } else {
                ContentKind::ResourcePack
            }
        }
    };
    if !has_assets_lang {
        ctx.warn(format!(
            "{} 中没有发现 {} 语言文件，已跳过。",
            file_name(path),
            ctx.options.source_lang
        ));
        return Ok(());
    }

    let mut units = Vec::new();
    for (idx, name) in names.iter().enumerate() {
        let lower = name.to_ascii_lowercase();
        if !is_lang_file_for(&lower, &ctx.options.source_lang) {
            continue;
        }
        let is_lang_location = lower.contains("/lang/") || lower.starts_with("lang/");
        if !is_lang_location {
            continue;
        }
        let ext = Path::new(name)
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let mut raw_bytes = Vec::new();
        {
            let mut entry = archive.by_index(idx)?;
            entry.read_to_end(&mut raw_bytes)?;
        }
        let text = decode_text_bytes(&raw_bytes);
        let rows = match ext.as_str() {
            "json" => parse_json_lang(&text).unwrap_or_default(),
            "lang" | "properties" => parse_legacy_lang(&text),
            "yml" | "yaml" => parse_yaml_lang(&text),
            _ => Vec::new(),
        };
        if rows.is_empty() {
            continue;
        }
        ctx.scanned_files += 1;
        let format = match ext.as_str() {
            "json" => TextFormat::Json,
            "lang" | "properties" => TextFormat::LegacyLang,
            _ => TextFormat::Yaml,
        };
        let pack_path = derive_pack_path(name, &ctx.options.target_lang, &ctx.options.source_lang);
        for row in rows {
            let id = stable_id(&[
                kind.prompt_key(),
                &path.to_string_lossy(),
                name,
                &row.key,
                &row.source,
            ]);
            units.push(TranslationUnit {
                id,
                key: row.key,
                source: row.source,
                target: String::new(),
                status: TranslationStatus::Pending,
                context: format!("{} · {}", kind.label(), format.label()),
                source_path: path.to_string_lossy().to_string(),
                entry_path: name.clone(),
                pack_path: pack_path.clone(),
                format,
                span: None,
                is_archive: true,
                glossary_reused: false,
                note: String::new(),
            });
        }
    }
    let name = meta.name.unwrap_or_else(|| file_stem(path));
    let package = ContentPackage {
        id: stable_id(&[
            "archive",
            kind.prompt_key(),
            &ctx.root,
            &path.to_string_lossy(),
        ]),
        name,
        file_name: file_name(path),
        kind,
        loader: meta.loader,
        mc_version: meta.mc_version,
        root: path.to_string_lossy().to_string(),
        units,
        notes: meta
            .mod_id
            .map(|id| vec![format!("模组/插件 ID：{id}")])
            .unwrap_or_default(),
    };
    ctx.push_package(package);
    Ok(())
}

fn scan_kubejs(kube_root: &Path, scan_root: &Path, ctx: &mut ScanContext<'_>) {
    let mut units = Vec::new();
    let mut script_files = 0usize;
    let mut lang_files = 0usize;
    for entry in WalkDir::new(kube_root)
        .into_iter()
        .filter_entry(should_descend)
        .flatten()
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        let rel_root = path.strip_prefix(scan_root).unwrap_or(path);
        let rel_norm = normalize_rel_path(rel_root);
        let lower = rel_norm.to_ascii_lowercase();
        if lower.ends_with(".d.ts") {
            continue;
        }
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if ext == "snbt" && (lower.contains("ftbquests") || lower.contains("/quests/")) {
            continue;
        }
        if is_lang_file_for(&lower, &ctx.options.source_lang) && lower.contains("/lang/") {
            let Ok(text) = read_text(path) else { continue };
            let rows = match ext.as_str() {
                "json" => parse_json_lang(&text).unwrap_or_default(),
                "lang" => parse_legacy_lang(&text),
                "yml" | "yaml" => parse_yaml_lang(&text),
                _ => Vec::new(),
            };
            if rows.is_empty() {
                continue;
            }
            ctx.scanned_files += 1;
            lang_files += 1;
            let pack_path = derive_pack_path(
                &rel_norm,
                &ctx.options.target_lang,
                &ctx.options.source_lang,
            );
            let format = match ext.as_str() {
                "json" => TextFormat::Json,
                "lang" => TextFormat::LegacyLang,
                _ => TextFormat::Yaml,
            };
            for row in rows {
                let mut unit =
                    make_lang_unit(path, &rel_norm, pack_path.clone(), row, format, false, ctx);
                unit.context = format!("KubeJS 资源 · {}", format.label());
                units.push(unit);
            }
            continue;
        }
        if !matches!(
            ext.as_str(),
            "js" | "ts" | "jsx" | "tsx" | "zs" | "json" | "snbt"
        ) {
            continue;
        }
        let Ok(text) = read_text(path) else { continue };
        let (raw, format, context) = match ext.as_str() {
            "js" | "ts" | "jsx" | "tsx" | "zs" => (
                extract_js_strings(&text),
                TextFormat::JsString,
                "KubeJS · 脚本字符串",
            ),
            "json" => (
                extract_json_strings(&text, false),
                TextFormat::Json,
                "KubeJS · JSON 文本",
            ),
            "snbt" => (
                extract_snbt_strings(&text, false),
                TextFormat::Snbt,
                "KubeJS · SNBT 文本",
            ),
            _ => continue,
        };
        if raw.is_empty() {
            continue;
        }
        ctx.scanned_files += 1;
        script_files += 1;
        for r in raw {
            units.push(make_disk_unit(
                scan_root, path, &rel_norm, r, format, context, None,
            ));
        }
    }
    if units.is_empty() {
        return;
    }
    let package = ContentPackage {
        id: stable_id(&["kubejs", &ctx.root, &kube_root.to_string_lossy()]),
        name: "KubeJS 脚本与资源".to_string(),
        file_name: file_name(kube_root),
        kind: ContentKind::KubeJs,
        loader: Some("KubeJS".to_string()),
        mc_version: None,
        root: kube_root.to_string_lossy().to_string(),
        units,
        notes: vec![format!(
            "扫描脚本 {script_files} 个，语言文件 {lang_files} 个"
        )],
    };
    ctx.push_package(package);
}

fn scan_quest_books(root: &Path, ctx: &mut ScanContext<'_>) {
    let mut units = Vec::new();
    let mut file_count = 0usize;
    let mut ftb_count = 0usize;
    let mut bq_count = 0usize;
    let mut loaders = HashSet::new();
    for entry in WalkDir::new(root)
        .into_iter()
        .filter_entry(should_descend_for_quests)
        .flatten()
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        let rel = normalize_rel_path(path.strip_prefix(root).unwrap_or(path));
        let lower = rel.to_ascii_lowercase();
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let is_ftb = lower.contains("ftbquests") || lower.contains("ftb_quests");
        let is_bq = lower.contains("betterquesting") || lower.contains("better_questing");
        let is_quest_lang = is_ftb
            && lower.contains("/lang/")
            && is_lang_file_for(&lower, &ctx.options.source_lang);
        let is_snbt_quest = ext == "snbt"
            && !is_quest_lang
            && (is_ftb
                || lower.contains("/quests/")
                || lower.starts_with("quests/")
                || lower.contains("quest"));
        let is_bq_json = ext == "json"
            && !is_quest_lang
            && is_bq
            && (lower.contains("quest") || lower.contains("defaultquests"));
        if !(is_quest_lang || is_snbt_quest || is_bq_json) {
            continue;
        }
        let Ok(text) = read_text(path) else { continue };
        let raw = if ext == "snbt" {
            extract_snbt_strings(&text, !is_quest_lang)
        } else {
            extract_json_strings(&text, !is_quest_lang)
        };
        if raw.is_empty() {
            continue;
        }
        ctx.scanned_files += 1;
        file_count += 1;
        if is_ftb {
            ftb_count += 1;
            loaders.insert("FTB Quests");
        }
        if is_bq {
            bq_count += 1;
            loaders.insert("Better Questing");
        }
        let format = if ext == "snbt" {
            TextFormat::Snbt
        } else {
            TextFormat::Json
        };
        let context = if is_quest_lang {
            "任务书 · 语言文件"
        } else if is_ftb {
            "FTB Quests · 任务文本"
        } else {
            "Better Questing · 任务文本"
        };
        for r in raw {
            units.push(make_disk_unit(root, path, &rel, r, format, context, None));
        }
    }
    if units.is_empty() {
        return;
    }
    let mut notes = vec![format!("扫描任务书文件 {file_count} 个")];
    if ftb_count > 0 {
        notes.push(format!("FTB Quests 文件 {ftb_count} 个"));
    }
    if bq_count > 0 {
        notes.push(format!("Better Questing 文件 {bq_count} 个"));
    }
    let loader = if loaders.len() == 1 {
        loaders.into_iter().next().map(str::to_string)
    } else if !loaders.is_empty() {
        Some("FTB Quests / Better Questing".to_string())
    } else {
        None
    };
    let name = if root
        .file_name()
        .and_then(|s| s.to_str())
        .map(|s| s.eq_ignore_ascii_case("ftbquests"))
        .unwrap_or(false)
    {
        "FTB Quests 任务书".to_string()
    } else {
        format!("任务书 · {}", file_stem(root))
    };
    let package = ContentPackage {
        id: stable_id(&["questbook", &ctx.root]),
        name,
        file_name: file_name(root),
        kind: ContentKind::QuestBook,
        loader,
        mc_version: None,
        root: root.to_string_lossy().to_string(),
        units,
        notes,
    };
    ctx.push_package(package);
}

fn make_lang_unit(
    path: &Path,
    entry_path: &str,
    pack_path: Option<String>,
    row: LangRow,
    format: TextFormat,
    is_standalone: bool,
    _ctx: &ScanContext<'_>,
) -> TranslationUnit {
    let source_path = path.to_string_lossy().to_string();
    let id = stable_id(&["lang", &source_path, entry_path, &row.key, &row.source]);
    TranslationUnit {
        id,
        key: row.key,
        source: row.source,
        target: String::new(),
        status: TranslationStatus::Pending,
        context: format!(
            "{} · {}",
            format.label(),
            if is_standalone {
                "独立语言文件"
            } else {
                "语言条目"
            }
        ),
        source_path,
        entry_path: entry_path.to_string(),
        pack_path,
        format,
        span: None,
        is_archive: false,
        glossary_reused: false,
        note: String::new(),
    }
}

fn make_disk_unit<P: AsRef<Path>>(
    _scan_root: P,
    path: &Path,
    entry_path: &str,
    raw: crate::text_scan::RawStringUnit,
    format: TextFormat,
    context: &str,
    pack_path: Option<String>,
) -> TranslationUnit {
    let source_path = path.to_string_lossy().to_string();
    let id = stable_id(&[
        format.prompt_key(),
        &source_path,
        entry_path,
        &raw.key,
        &raw.source,
        &raw.start.to_string(),
    ]);
    TranslationUnit {
        id,
        key: raw.key,
        source: raw.source,
        target: String::new(),
        status: TranslationStatus::Pending,
        context: context.to_string(),
        source_path,
        entry_path: entry_path.to_string(),
        pack_path,
        format,
        span: Some(crate::model::SourceSpan {
            start: raw.start,
            end: raw.end,
        }),
        is_archive: false,
        glossary_reused: false,
        note: String::new(),
    }
}

fn read_text(path: &Path) -> Result<String> {
    let bytes = fs::read(path).with_context(|| format!("无法读取 {}", path.display()))?;
    Ok(decode_text_bytes(&bytes))
}

fn parse_json_lang(text: &str) -> Result<Vec<LangRow>> {
    let value: Value = serde_json::from_str(text).context("语言文件 JSON 解析失败")?;
    let mut rows = Vec::new();
    flatten_json_lang(&value, "", &mut rows);
    Ok(rows)
}

fn flatten_json_lang(value: &Value, prefix: &str, out: &mut Vec<LangRow>) {
    match value {
        Value::Object(map) => {
            for (key, val) in map {
                let next = if prefix.is_empty() {
                    key.clone()
                } else {
                    format!("{prefix}.{key}")
                };
                flatten_json_lang(val, &next, out);
            }
        }
        Value::Array(items) => {
            for (i, val) in items.iter().enumerate() {
                let next = format!("{prefix}[{i}]");
                flatten_json_lang(val, &next, out);
            }
        }
        Value::String(s) => {
            let cleaned = clean_inline(s);
            if is_probably_translatable(&cleaned) {
                out.push(LangRow {
                    key: if prefix.is_empty() {
                        "value".to_string()
                    } else {
                        prefix.to_string()
                    },
                    source: cleaned,
                });
            }
        }
        _ => {}
    }
}

fn parse_legacy_lang(text: &str) -> Vec<LangRow> {
    let mut rows = Vec::new();
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with('!') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let source = clean_inline(value);
        if key.is_empty() || !is_probably_translatable(&source) {
            continue;
        }
        rows.push(LangRow {
            key: key.to_string(),
            source,
        });
    }
    rows
}

fn parse_yaml_lang(text: &str) -> Vec<LangRow> {
    let mut rows = Vec::new();
    let mut prefix_stack: Vec<(usize, String)> = Vec::new();
    for raw_line in text.lines() {
        if raw_line.trim().is_empty() || raw_line.trim_start().starts_with('#') {
            continue;
        }
        let indent = raw_line.chars().take_while(|c| *c == ' ').count();
        let line = raw_line.trim();
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let key = key.trim().trim_matches(['"', '\'']);
        if key.is_empty() {
            continue;
        }
        while prefix_stack
            .last()
            .map(|(i, _)| *i >= indent)
            .unwrap_or(false)
        {
            prefix_stack.pop();
        }
        let full_key = if prefix_stack.is_empty() {
            key.to_string()
        } else {
            format!(
                "{}.{}",
                prefix_stack
                    .iter()
                    .map(|(_, k)| k.as_str())
                    .collect::<Vec<_>>()
                    .join("."),
                key
            )
        };
        let value = value.trim();
        if value.is_empty() {
            prefix_stack.push((indent, key.to_string()));
            continue;
        }
        let unquoted = if (value.starts_with('"') && value.ends_with('"') && value.len() >= 2)
            || (value.starts_with('\'') && value.ends_with('\'') && value.len() >= 2)
        {
            &value[1..value.len() - 1]
        } else {
            value
        };
        let source = clean_inline(unquoted);
        if is_probably_translatable(&source) {
            rows.push(LangRow {
                key: full_key,
                source,
            });
        }
    }
    rows
}

fn is_lang_file_for(lower_path: &str, source_lang: &str) -> bool {
    let file = lower_path.rsplit('/').next().unwrap_or(lower_path);
    let src = source_lang.to_ascii_lowercase();
    file == format!("{src}.json")
        || file == format!("{src}.lang")
        || file == format!("{src}.yml")
        || file == format!("{src}.yaml")
        || file == format!("{src}.properties")
}

fn is_lang_path(lower_path: &str, source_lang: &str) -> bool {
    lower_path.contains("/lang/") && is_lang_file_for(lower_path, source_lang)
}

fn derive_pack_path(rel: &str, target_lang: &str, source_lang: &str) -> Option<String> {
    let norm = rel.replace('\\', "/");
    let lower = norm.to_ascii_lowercase();
    let base_pos = if let Some(p) = lower.find("assets/") {
        Some(p)
    } else if let Some(p) = lower.find("shaders/") {
        Some(p)
    } else if lower.starts_with("assets/") || lower.starts_with("shaders/") {
        Some(0)
    } else {
        None
    };
    let sub = &norm[base_pos?..];
    let (dir, file) = sub.rsplit_once('/').unwrap_or(("", sub));
    let src = source_lang.to_ascii_lowercase();
    let file_lower = file.to_ascii_lowercase();
    if !file_lower.starts_with(&src) {
        return None;
    }
    let rest = &file[src.len()..];
    let new_file = format!("{target_lang}{rest}");
    if dir.is_empty() {
        Some(new_file)
    } else {
        Some(format!("{dir}/{new_file}"))
    }
}

fn detect_package_dir_kind(dir: &Path) -> Option<ContentKind> {
    if dir.join("META-INF/mods.toml").is_file()
        || dir.join("META-INF/neoforge.mods.toml").is_file()
        || dir.join("fabric.mod.json").is_file()
        || dir.join("quilt.mod.json").is_file()
        || dir.join("mcmod.info").is_file()
    {
        return Some(ContentKind::Mod);
    }
    if dir.join("plugin.yml").is_file() || dir.join("paper-plugin.yml").is_file() {
        return Some(ContentKind::Plugin);
    }
    if dir.join("pack.mcmeta").is_file() && dir.join("assets").is_dir() {
        return Some(ContentKind::ResourcePack);
    }
    if dir.join("shaders").is_dir() && dir.join("shaders/lang").is_dir() {
        return Some(ContentKind::ShaderPack);
    }
    if dir.join("assets").is_dir() {
        return Some(ContentKind::Mod);
    }
    None
}

fn is_kubejs_root(dir: &Path) -> bool {
    dir.join("startup_scripts").is_dir()
        || dir.join("server_scripts").is_dir()
        || dir.join("client_scripts").is_dir()
        || (dir.join("data").is_dir() && dir.join("assets").is_dir())
        || dir
            .file_name()
            .and_then(|s| s.to_str())
            .map(|s| s.eq_ignore_ascii_case("kubejs"))
            .unwrap_or(false)
}

fn should_descend(entry: &DirEntry) -> bool {
    if entry.depth() == 0 {
        return true;
    }
    let name = entry.file_name().to_string_lossy();
    if entry.file_type().is_dir() {
        !matches!(
            name.as_ref(),
            ".git"
                | "node_modules"
                | "target"
                | "logs"
                | "cache"
                | "caimeng_data"
                | ".idea"
                | ".gradle"
        )
    } else {
        true
    }
}

fn should_descend_for_quests(entry: &DirEntry) -> bool {
    if entry.depth() == 0 {
        return true;
    }
    let name = entry.file_name().to_string_lossy();
    if entry.file_type().is_dir() {
        !matches!(
            name.as_ref(),
            ".git"
                | "node_modules"
                | "target"
                | "logs"
                | "cache"
                | "caimeng_data"
                | "mods"
                | "resourcepacks"
                | "shaderpacks"
        )
    } else {
        true
    }
}

fn detect_directory_meta(dir: &Path, kind: ContentKind) -> PackageMeta {
    let mut meta = PackageMeta::default();
    for (rel, loader) in [
        ("META-INF/neoforge.mods.toml", "NeoForge"),
        ("META-INF/mods.toml", "Forge"),
    ] {
        if let Ok(text) = fs::read_to_string(dir.join(rel)) {
            let parsed = parse_forge_toml(&text);
            meta.name = meta.name.or(parsed.name);
            meta.mod_id = meta.mod_id.or(parsed.mod_id);
            meta.version = meta.version.or(parsed.version);
            meta.mc_version = meta.mc_version.or(parsed.mc_version);
            meta.loader = Some(loader.to_string());
            return meta;
        }
    }
    if let Ok(text) = fs::read_to_string(dir.join("fabric.mod.json")) {
        return parse_fabric_json(&text);
    }
    if let Ok(text) = fs::read_to_string(dir.join("quilt.mod.json")) {
        return parse_quilt_json(&text);
    }
    if let Ok(text) = fs::read_to_string(dir.join("mcmod.info")) {
        return parse_mcmod_info(&text);
    }
    if let Ok(text) = fs::read_to_string(dir.join("plugin.yml")) {
        return parse_plugin_yml(&text);
    }
    if let Ok(text) = fs::read_to_string(dir.join("paper-plugin.yml")) {
        return parse_plugin_yml(&text);
    }
    if kind == ContentKind::ShaderPack {
        meta.loader = Some("OptiFine / Iris".to_string());
    }
    meta
}

fn detect_archive_meta(
    archive: &mut ZipArchive<File>,
    lower_map: &HashMap<String, usize>,
    hint: ArchiveHint,
    _path: &Path,
) -> PackageMeta {
    let read_idx = |archive: &mut ZipArchive<File>, idx: usize| -> Option<String> {
        let mut entry = archive.by_index(idx).ok()?;
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).ok()?;
        Some(decode_text_bytes(&bytes))
    };
    for (name, loader) in [
        ("meta-inf/neoforge.mods.toml", "NeoForge"),
        ("meta-inf/mods.toml", "Forge"),
    ] {
        if let Some(&idx) = lower_map.get(name) {
            if let Some(text) = read_idx(archive, idx) {
                let mut meta = parse_forge_toml(&text);
                meta.loader = Some(loader.to_string());
                return meta;
            }
        }
    }
    if let Some(&idx) = lower_map.get("fabric.mod.json") {
        if let Some(text) = read_idx(archive, idx) {
            return parse_fabric_json(&text);
        }
    }
    if let Some(&idx) = lower_map.get("quilt.mod.json") {
        if let Some(text) = read_idx(archive, idx) {
            return parse_quilt_json(&text);
        }
    }
    if let Some(&idx) = lower_map.get("mcmod.info") {
        if let Some(text) = read_idx(archive, idx) {
            return parse_mcmod_info(&text);
        }
    }
    for name in ["plugin.yml", "paper-plugin.yml", "bungee.yml"] {
        if let Some(&idx) = lower_map.get(name) {
            if let Some(text) = read_idx(archive, idx) {
                return parse_plugin_yml(&text);
            }
        }
    }
    if hint == ArchiveHint::ShaderPack {
        return PackageMeta {
            loader: Some("OptiFine / Iris".to_string()),
            ..Default::default()
        };
    }
    if let Some(&idx) = lower_map.get("pack.mcmeta") {
        if let Some(text) = read_idx(archive, idx) {
            let mc_version = serde_json::from_str::<Value>(&text).ok().and_then(|v| {
                v.pointer("/pack/pack_format")
                    .and_then(|f| f.as_u64())
                    .and_then(pack_format_to_version)
                    .map(str::to_string)
            });
            return PackageMeta {
                loader: Some("Minecraft 资源包".to_string()),
                mc_version,
                ..Default::default()
            };
        }
    }
    PackageMeta::default()
}

fn parse_forge_toml(text: &str) -> PackageMeta {
    let display_re = Regex::new(r#"(?m)^\s*displayName\s*=\s*"([^"]+)""#).unwrap();
    let modid_re = Regex::new(r#"(?m)^\s*modId\s*=\s*"([^"]+)""#).unwrap();
    let version_re = Regex::new(r#"(?m)^\s*version\s*=\s*"([^"]+)""#).unwrap();
    let mc_re =
        Regex::new(r#"(?s)modId\s*=\s*"minecraft".{0,200}?versionRange\s*=\s*"([^"]+)""#).unwrap();
    let mc_re_rev =
        Regex::new(r#"(?s)versionRange\s*=\s*"([^"]+)".{0,200}?modId\s*=\s*"minecraft""#).unwrap();
    let mc_version = mc_re
        .captures(text)
        .or_else(|| mc_re_rev.captures(text))
        .and_then(|c| parse_version_from_text(&c[1]))
        .or_else(|| parse_version_from_text(text));
    PackageMeta {
        name: display_re.captures(text).map(|c| c[1].to_string()),
        mod_id: modid_re.captures(text).map(|c| c[1].to_string()),
        version: version_re.captures(text).map(|c| c[1].to_string()),
        loader: Some("Forge".to_string()),
        mc_version,
    }
}

fn parse_fabric_json(text: &str) -> PackageMeta {
    let Ok(value) = serde_json::from_str::<Value>(text) else {
        return PackageMeta::default();
    };
    let mc_version = value
        .pointer("/depends/minecraft")
        .and_then(|v| {
            v.as_str().map(|s| s.to_string()).or_else(|| {
                v.as_array()
                    .and_then(|a| a.first())
                    .and_then(|x| x.as_str())
                    .map(|s| s.to_string())
            })
        })
        .and_then(|s| parse_version_from_text(&s).or(Some(s)));
    PackageMeta {
        name: value
            .get("name")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        mod_id: value
            .get("id")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        version: value
            .get("version")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        loader: Some("Fabric".to_string()),
        mc_version,
    }
}

fn parse_quilt_json(text: &str) -> PackageMeta {
    let Ok(value) = serde_json::from_str::<Value>(text) else {
        return PackageMeta::default();
    };
    let meta = value.pointer("/quilt_loader/metadata");
    let mc_version = value
        .pointer("/quilt_loader/depends/minecraft")
        .and_then(|v| v.as_str())
        .and_then(|s| parse_version_from_text(s).or_else(|| Some(s.to_string())));
    PackageMeta {
        name: meta
            .and_then(|m| m.get("name"))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        mod_id: value
            .pointer("/quilt_loader/id")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        version: value
            .pointer("/quilt_loader/version")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        loader: Some("Quilt".to_string()),
        mc_version,
    }
}

fn parse_mcmod_info(text: &str) -> PackageMeta {
    let Ok(value) = serde_json::from_str::<Value>(text) else {
        return PackageMeta::default();
    };
    let first = if let Some(arr) = value.as_array() {
        arr.first()
    } else if let Some(arr) = value.get("modList").and_then(|v| v.as_array()) {
        arr.first()
    } else {
        Some(&value)
    };
    let Some(first) = first else {
        return PackageMeta::default();
    };
    PackageMeta {
        name: first
            .get("name")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        mod_id: first
            .get("modid")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        version: first
            .get("version")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        loader: Some("Forge (1.12.2)".to_string()),
        mc_version: first
            .get("mcversion")
            .and_then(|v| v.as_str())
            .and_then(|s| parse_version_from_text(s).or_else(|| Some(s.to_string()))),
    }
}

fn parse_plugin_yml(text: &str) -> PackageMeta {
    let mut name = None;
    let mut version = None;
    let mut api_version = None;
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(v) = trimmed.strip_prefix("name:") {
            name = Some(v.trim().trim_matches(['"', '\'']).to_string());
        } else if let Some(v) = trimmed.strip_prefix("version:") {
            version = Some(v.trim().trim_matches(['"', '\'']).to_string());
        } else if let Some(v) = trimmed.strip_prefix("api-version:") {
            api_version = Some(v.trim().trim_matches(['"', '\'']).to_string());
        }
    }
    PackageMeta {
        name,
        mod_id: None,
        version,
        loader: Some("Bukkit / Spigot / Paper".to_string()),
        mc_version: api_version.and_then(|v| parse_version_from_text(&v).or(Some(v))),
    }
}

fn pack_format_to_version(format: u64) -> Option<&'static str> {
    match format {
        3 => Some("1.12.2"),
        4 => Some("1.13.2"),
        5 => Some("1.16.1"),
        6 => Some("1.16.5"),
        7 => Some("1.17.1"),
        8 => Some("1.18.2"),
        9 => Some("1.19.2"),
        12 => Some("1.19.3"),
        13 => Some("1.19.4"),
        15 => Some("1.20.1"),
        18 => Some("1.20.2"),
        22 => Some("1.20.4"),
        32 => Some("1.20.6"),
        34 => Some("1.21.1"),
        42 => Some("1.21.3"),
        46 => Some("1.21.4"),
        55 => Some("1.21.5"),
        63 => Some("1.21.6"),
        64 => Some("1.21.8+"),
        _ => None,
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_string()
}

fn file_stem(path: &Path) -> String {
    path.file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "caimeng-scan-test-{}-{}-{}",
            name,
            std::process::id(),
            chrono::Local::now()
                .timestamp_nanos_opt()
                .unwrap_or_default()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(path: &Path, content: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, content).unwrap();
    }

    fn make_zip(path: &Path, files: &[(&str, &str)]) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        let file = File::create(path).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        let opts =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (name, content) in files {
            zip.start_file(*name, opts).unwrap();
            zip.write_all(content.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
    }

    #[test]
    fn scans_mod_jar_with_metadata_and_json_lang() {
        let root = temp_dir("modjar");
        let jar = root.join("mods/example.jar");
        make_zip(
            &jar,
            &[
                ("META-INF/mods.toml", "modLoader=\"javafml\"\n[[mods]]\nmodId=\"example\"\nversion=\"2.0\"\ndisplayName=\"Example Magic\"\n[[dependencies.example]]\nmodId=\"minecraft\"\nversionRange=\"[1.20.1,1.21)\"\n"),
                ("assets/example/lang/en_us.json", r#"{"item.example.wand":"Magic Wand","item.example.ore":"Mystic Ore","item.example.id":"example:wand","gui.example.title":"Spell Book"}"#),
                ("assets/example/lang/zh_cn.json", r#"{"item.example.wand":"魔杖"}"#),
            ],
        );
        let result = scan_path(&root, &ScanOptions::default()).unwrap();
        assert_eq!(result.packages.len(), 1);
        let p = &result.packages[0];
        assert_eq!(p.kind, ContentKind::Mod);
        assert_eq!(p.name, "Example Magic");
        assert_eq!(p.loader.as_deref(), Some("Forge"));
        assert_eq!(p.mc_version.as_deref(), Some("1.20.1"));
        assert_eq!(p.units.len(), 3);
        assert!(p
            .units
            .iter()
            .all(|u| u.is_archive
                && u.pack_path.as_deref() == Some("assets/example/lang/zh_cn.json")));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn scans_legacy_112_lang_in_jar() {
        let root = temp_dir("legacy");
        let jar = root.join("mods/old.jar");
        make_zip(
            &jar,
            &[
                ("mcmod.info", r#"[{"modid":"old","name":"Old Tech","version":"1.0","mcversion":"1.12.2"}]"#),
                ("assets/old/lang/en_us.lang", "item.old.ingot=Copper Ingot\ntile.old.machine.name=Alloy Smelter\nitem.old.id=old:ingot\n"),
            ],
        );
        let result = scan_path(&root, &ScanOptions::default()).unwrap();
        let p = &result.packages[0];
        assert_eq!(p.loader.as_deref(), Some("Forge (1.12.2)"));
        assert_eq!(p.mc_version.as_deref(), Some("1.12.2"));
        assert_eq!(p.units.len(), 2);
        assert_eq!(p.units[0].format, TextFormat::LegacyLang);
        assert!(p.units[0]
            .pack_path
            .as_deref()
            .unwrap()
            .ends_with("zh_cn.lang"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn scans_ftb_quests_and_kubejs_in_pack() {
        let root = temp_dir("pack");
        write(
            &root.join("config/ftbquests/quests/chapters/start.snbt"),
            r#"{
                id: "start"
                title: "A New Beginning"
                description: ["Craft a wooden pickaxe.", "Then mine stone."]
                icon: "minecraft:wooden_pickaxe"
                tasks: [{ id: "t1", type: "item", item: "minecraft:oak_log" }]
            }"#,
        );
        write(
            &root.join("kubejs/server_scripts/welcome.js"),
            r#"PlayerEvents.loggedIn(event => {
                event.player.tell("Welcome to the server!");
                const id = "minecraft:stone";
            });"#,
        );
        write(&root.join("mods/readme.txt"), "not a mod");
        let result = scan_path(&root, &ScanOptions::default()).unwrap();
        let quest = result
            .packages
            .iter()
            .find(|p| p.kind == ContentKind::QuestBook)
            .unwrap();
        assert_eq!(quest.units.len(), 3);
        assert!(quest.units.iter().all(|u| u.is_disk_writable()));
        let kube = result
            .packages
            .iter()
            .find(|p| p.kind == ContentKind::KubeJs)
            .unwrap();
        assert_eq!(kube.units.len(), 1);
        assert_eq!(kube.units[0].source, "Welcome to the server!");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn scans_resource_pack_zip_and_shader_zip() {
        let root = temp_dir("packs");
        make_zip(
            &root.join("resourcepacks/ui.zip"),
            &[
                (
                    "pack.mcmeta",
                    r#"{"pack":{"pack_format":15,"description":"UI"}}"#,
                ),
                (
                    "assets/ui/lang/en_us.json",
                    r#"{"button.start":"Start Adventure"}"#,
                ),
            ],
        );
        make_zip(
            &root.join("shaderpacks/glow.zip"),
            &[(
                "shaders/lang/en_us.lang",
                "option.shadow=Shadow Quality\noption.bloom=Enable Bloom\n",
            )],
        );
        let result = scan_path(&root, &ScanOptions::default()).unwrap();
        assert!(result
            .packages
            .iter()
            .any(|p| p.kind == ContentKind::ResourcePack));
        let shader = result
            .packages
            .iter()
            .find(|p| p.kind == ContentKind::ShaderPack)
            .unwrap();
        assert_eq!(shader.units.len(), 2);
        assert_eq!(
            shader.units[0].pack_path.as_deref(),
            Some("shaders/lang/zh_cn.lang")
        );
        let _ = fs::remove_dir_all(&root);
    }
}
