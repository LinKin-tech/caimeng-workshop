//! 外部开源汉化资源包：解析并持久化 CFPA 等资源包，并在调用 AI 前按「命名空间 + 语言键」直接复用。

use crate::db::Database;
use crate::model::{ContentKind, ScanResult, TranslationStatus};
use crate::util::{decode_text_bytes, normalize_rel_path, stable_id};
use anyhow::{anyhow, Context, Result};
use chrono::Local;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;
use walkdir::WalkDir;
use zip::ZipArchive;

pub const CFPA_REPO_OWNER: &str = "CFPAOrg";
pub const CFPA_REPO_NAME: &str = "Minecraft-Mod-Language-Package";
pub const CFPA_REPO_URL: &str =
    "https://github.com/CFPAOrg/Minecraft-Mod-Language-Package";
pub const CFPA_LICENSE: &str = "CC BY-NC-SA 4.0";
pub const CFPA_LICENSE_URL: &str = "https://creativecommons.org/licenses/by-nc-sa/4.0/";
pub const CFPA_LICENSE_FILE: &str = "LICENSE-CFPA.txt";
pub const CFPA_CONTRIBUTORS_URL: &str =
    "https://github.com/CFPAOrg/Minecraft-Mod-Language-Package/graphs/contributors";
/// CFPA 原仓库 LICENSE 全文，随含 CFPA 译文的导出资源包一并分发。
pub const CFPA_LICENSE_TEXT: &str =
    include_str!("../assets/licenses/CC-BY-NC-SA-4.0.txt");
pub const CFPA_RELEASES_API: &str =
    "https://api.github.com/repos/CFPAOrg/Minecraft-Mod-Language-Package/releases/latest";

/// 程序页脚、关于页和资源包 CREDITS 中统一使用的致谢文案。
pub const CFPA_ATTRIBUTION: &str = "外部汉化复用内容来自 CFPAOrg/Minecraft-Mod-Language-Package（Minecraft 模组汉化万用包），感谢 CFPAOrg 及全体贡献者、译者的奉献；相关内容依据 CC BY-NC-SA 4.0 许可使用，本项目与 CFPAOrg 无隶属关系。";

pub const LOCAL_ATTRIBUTION: &str = "本地导入的外部汉化资源包；请遵循原资源包随附的许可证与署名要求，感谢原作者的奉献。";
pub const LOCAL_LICENSE: &str = "遵循原资源包许可证";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ExternalPackSource {
    pub id: String,
    pub name: String,
    pub path: String,
    pub kind: String,
    pub license: String,
    pub attribution: String,
    pub release_tag: Option<String>,
    pub imported_at: String,
    pub entries: usize,
    pub namespaces: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExternalEntry {
    pub namespace: String,
    pub key: String,
    pub source_lang: String,
    pub target: String,
    pub source_text: String,
    pub pack_id: String,
    pub pack_name: String,
    /// 该条目是否来自 CFPA 资源包（用于导出时保留完整署名与许可）。
    pub is_cfpa: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExternalPackSummary {
    pub entry_count: usize,
    pub namespace_count: usize,
    pub packs: Vec<ExternalPackSource>,
}

#[derive(Clone, Debug)]
pub struct ExternalImportReport {
    pub source: ExternalPackSource,
    pub files: usize,
    pub skipped_files: usize,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct ImportOptions {
    pub source_lang: String,
    pub target_lang: String,
    pub kind: String,
    pub release_tag: Option<String>,
    pub license: Option<String>,
    pub attribution: Option<String>,
    pub name: Option<String>,
}

impl ImportOptions {
    pub fn local(source_lang: &str, target_lang: &str) -> Self {
        Self {
            source_lang: source_lang.to_string(),
            target_lang: target_lang.to_string(),
            kind: "本地资源包".to_string(),
            release_tag: None,
            license: None,
            attribution: None,
            name: None,
        }
    }

    pub fn cfpa(source_lang: &str, target_lang: &str, release_tag: &str, asset_name: &str) -> Self {
        Self {
            source_lang: source_lang.to_string(),
            target_lang: target_lang.to_string(),
            kind: "CFPA 快照".to_string(),
            release_tag: Some(release_tag.to_string()),
            license: Some(CFPA_LICENSE.to_string()),
            attribution: Some(CFPA_ATTRIBUTION.to_string()),
            name: Some(format!("CFPA · {asset_name}")),
        }
    }
}

#[derive(Clone, Debug)]
pub struct CfpaRelease {
    pub tag: String,
    pub name: String,
    pub published_at: String,
    pub html_url: String,
    pub assets: Vec<CfpaAsset>,
}

#[derive(Clone, Debug)]
pub struct CfpaAsset {
    pub name: String,
    pub download_url: String,
    pub size: u64,
    pub updated_at: String,
}

#[derive(Clone, Debug)]
struct ParsedEntry {
    target: String,
    source_text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LangKind {
    Json,
    Legacy,
}

impl LangKind {
    fn from_extension(ext: &str) -> Option<Self> {
        match ext.to_ascii_lowercase().as_str() {
            "json" => Some(Self::Json),
            "lang" | "properties" => Some(Self::Legacy),
            _ => None,
        }
    }
}

/// 解析 .zip 压缩包或已解压目录，写入 SQLite，并返回导入报告。
pub fn import_and_store(
    db: &mut Database,
    path: &Path,
    options: &ImportOptions,
) -> Result<ExternalImportReport> {
    if !path.exists() {
        return Err(anyhow!("路径不存在：{}", path.display()));
    }
    if options.target_lang.trim().is_empty() || options.source_lang.trim().is_empty() {
        return Err(anyhow!("源语言和目标语言不能为空"));
    }
    let parsed = if path.is_file() {
        parse_zip_pack(path, &options.source_lang, &options.target_lang)?
    } else if path.is_dir() {
        parse_directory_pack(path, &options.source_lang, &options.target_lang)?
    } else {
        return Err(anyhow!("不支持的路径类型：{}", path.display()));
    };
    if parsed.entries.is_empty() {
        return Err(anyhow!(
            "没有在 {} 中找到 {} 语言条目；请选择资源包 .zip、已解压资源包或 CFPA 仓库目录",
            path.display(),
            options.target_lang
        ));
    }

    let cfpa_detected = parsed.cfpa_marker || looks_like_cfpa(path);
    let is_cfpa = options.kind.contains("CFPA") || cfpa_detected;
    let license = options.license.clone().unwrap_or_else(|| {
        if is_cfpa {
            CFPA_LICENSE.to_string()
        } else {
            LOCAL_LICENSE.to_string()
        }
    });
    let attribution = options.attribution.clone().unwrap_or_else(|| {
        if is_cfpa {
            CFPA_ATTRIBUTION.to_string()
        } else {
            LOCAL_ATTRIBUTION.to_string()
        }
    });
    let kind = if is_cfpa && !options.kind.contains("CFPA") {
        "CFPA 资源包".to_string()
    } else {
        options.kind.clone()
    };
    let name = options.name.clone().unwrap_or_else(|| {
        path.file_name()
            .or_else(|| path.parent().and_then(|p| p.file_name()))
            .and_then(|s| s.to_str())
            .unwrap_or("外部汉化资源包")
            .to_string()
    });
    let id = stable_id(&["external-pack", &kind, &normalize_rel_path(path)]);
    let namespaces: HashSet<&str> = parsed
        .entries
        .keys()
        .map(|(namespace, _)| namespace.as_str())
        .collect();
    let source = ExternalPackSource {
        id: id.clone(),
        name,
        path: normalize_rel_path(path),
        kind,
        license,
        attribution,
        release_tag: options.release_tag.clone(),
        imported_at: Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
        entries: parsed.entries.len(),
        namespaces: namespaces.len(),
    };
    let mut entries = Vec::with_capacity(parsed.entries.len());
    for ((namespace, key), parsed_entry) in parsed.entries {
        entries.push(ExternalEntry {
            namespace,
            key,
            source_lang: options.source_lang.to_ascii_lowercase(),
            target: parsed_entry.target,
            source_text: parsed_entry.source_text,
            pack_id: id.clone(),
            pack_name: source.name.clone(),
            is_cfpa,
        });
    }
    db.replace_external_pack(&source, &entries)?;
    Ok(ExternalImportReport {
        source,
        files: parsed.files,
        skipped_files: parsed.skipped_files,
        warnings: parsed.warnings,
    })
}

struct ParseOutput {
    entries: BTreeMap<(String, String), ParsedEntry>,
    files: usize,
    skipped_files: usize,
    warnings: Vec<String>,
    cfpa_marker: bool,
}

impl ParseOutput {
    fn new() -> Self {
        Self {
            entries: BTreeMap::new(),
            files: 0,
            skipped_files: 0,
            warnings: Vec::new(),
            cfpa_marker: false,
        }
    }

    fn warn(&mut self, message: impl Into<String>) {
        let msg = message.into();
        if self.warnings.len() < 30 && !self.warnings.contains(&msg) {
            self.warnings.push(msg);
        }
    }
}

fn parse_zip_pack(path: &Path, source_lang: &str, target_lang: &str) -> Result<ParseOutput> {
    let file = File::open(path).with_context(|| format!("无法打开压缩包 {}", path.display()))?;
    let mut archive =
        ZipArchive::new(file).with_context(|| format!("不是有效的 ZIP 资源包：{}", path.display()))?;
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
    let mut out = ParseOutput::new();

    if let Some(idx) = lower_map.get("pack.mcmeta").copied() {
        let mut bytes = Vec::new();
        if let Ok(mut entry) = archive.by_index(idx) {
            if entry.read_to_end(&mut bytes).is_ok() {
            let text = decode_text_bytes(&bytes);
            if text.contains("汉化万用包")
                || text.contains("CFPA")
                || text.contains("Minecraft-Mod-Language")
            {
                out.cfpa_marker = true;
            }
            }
        }
    }

    let mut targets: Vec<(String, LangKind, String)> = Vec::new();
    for name in &names {
        let lower = name.to_ascii_lowercase();
        if let Some((kind, _)) = target_lang_file(&lower, target_lang) {
            targets.push((name.clone(), kind, lower));
        }
    }
    targets.sort_by(|a, b| a.2.cmp(&b.2));
    for (name, kind, lower) in targets {
        let Some(namespace) = namespace_from_lang_path(&name) else {
            out.skipped_files += 1;
            out.warn(format!("无法从路径识别模组命名空间：{name}"));
            continue;
        };
        let Some(idx) = lower_map.get(&lower).copied() else {
            out.skipped_files += 1;
            continue;
        };
        let mut bytes = Vec::new();
        let read_ok = archive
            .by_index(idx)
            .map(|mut entry| entry.read_to_end(&mut bytes).is_ok())
            .unwrap_or(false);
        if !read_ok {
            out.skipped_files += 1;
            out.warn(format!("无法读取资源包条目：{name}"));
            continue;
        }
        let text = decode_text_bytes(&bytes);
        let target_map = match parse_lang_map(&text, kind) {
            Ok(map) => map,
            Err(err) => {
                out.skipped_files += 1;
                out.warn(format!("解析 {name} 失败：{err}"));
                continue;
            }
        };
        if target_map.is_empty() {
            out.skipped_files += 1;
            continue;
        }
        let ext = file_extension(&name);
        let source_name = sibling_source_name(&name, source_lang, ext);
        let source_map = source_name
            .as_ref()
            .and_then(|candidate| lower_map.get(&candidate.to_ascii_lowercase()).copied())
            .and_then(|source_idx| {
                let mut source_bytes = Vec::new();
                let mut entry = archive.by_index(source_idx).ok()?;
                entry.read_to_end(&mut source_bytes).ok()?;
                drop(entry);
                parse_lang_map(&decode_text_bytes(&source_bytes), kind).ok()
            })
            .unwrap_or_default();
        out.files += 1;
        for (key, target) in target_map {
            let target = target.trim().to_string();
            let key = key.trim().to_string();
            if key.is_empty() || target.is_empty() {
                continue;
            }
            let source_text = source_map
                .get(&key)
                .map(|value| value.trim().to_string())
                .unwrap_or_default();
            out.entries.insert(
                (namespace.clone(), key),
                ParsedEntry {
                    target,
                    source_text,
                },
            );
        }
    }
    Ok(out)
}

fn parse_directory_pack(root: &Path, source_lang: &str, target_lang: &str) -> Result<ParseOutput> {
    let mut out = ParseOutput::new();
    for meta_name in ["pack.mcmeta", "README.txt", "README.md"] {
        let path = root.join(meta_name);
        if path.is_file() {
            if let Ok(text) = fs::read_to_string(&path) {
                if text.contains("汉化万用包")
                    || text.contains("CFPA")
                    || text.contains("Minecraft-Mod-Language")
                {
                    out.cfpa_marker = true;
                }
            }
        }
    }
    let mut target_files: Vec<(PathBuf, LangKind)> = Vec::new();
    for entry in WalkDir::new(root)
        .follow_links(false)
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|e| {
            e.depth() == 0
                || !matches!(
                    e.file_name().to_string_lossy().as_ref(),
                    ".git" | "target" | "node_modules" | "caimeng_data"
                )
        })
        .flatten()
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        if fs::metadata(path)
            .map(|m| m.len() > 32 * 1024 * 1024)
            .unwrap_or(false)
        {
            continue;
        }
        let rel = normalize_rel_path(path.strip_prefix(root).unwrap_or(path));
        let lower = rel.to_ascii_lowercase();
        if let Some((kind, _)) = target_lang_file(&lower, target_lang) {
            target_files.push((path.to_path_buf(), kind));
        }
    }
    target_files.sort_by(|a, b| a.0.cmp(&b.0));
    for (path, kind) in target_files {
        let rel = normalize_rel_path(path.strip_prefix(root).unwrap_or(&path));
        let Some(namespace) = namespace_from_lang_path(&rel) else {
            out.skipped_files += 1;
            out.warn(format!("无法从路径识别模组命名空间：{rel}"));
            continue;
        };
        let Ok(bytes) = fs::read(&path) else {
            out.skipped_files += 1;
            out.warn(format!("无法读取资源文件：{rel}"));
            continue;
        };
        let target_map = match parse_lang_map(&decode_text_bytes(&bytes), kind) {
            Ok(map) => map,
            Err(err) => {
                out.skipped_files += 1;
                out.warn(format!("解析 {rel} 失败：{err}"));
                continue;
            }
        };
        if target_map.is_empty() {
            out.skipped_files += 1;
            continue;
        }
        let ext = file_extension(&rel);
        let source_map = sibling_source_name(&rel, source_lang, ext)
            .map(|candidate| {
                candidate
                    .rsplit('/')
                    .next()
                    .unwrap_or(candidate.as_str())
                    .to_string()
            })
            .map(|file_name| path.with_file_name(file_name))
            .and_then(|source_path| fs::read(source_path).ok())
            .and_then(|source_bytes| parse_lang_map(&decode_text_bytes(&source_bytes), kind).ok())
            .unwrap_or_default();
        out.files += 1;
        for (key, target) in target_map {
            let target = target.trim().to_string();
            let key = key.trim().to_string();
            if key.is_empty() || target.is_empty() {
                continue;
            }
            let source_text = source_map
                .get(&key)
                .map(|value| value.trim().to_string())
                .unwrap_or_default();
            out.entries.insert(
                (namespace.clone(), key),
                ParsedEntry {
                    target,
                    source_text,
                },
            );
        }
    }
    Ok(out)
}

fn target_lang_file(lower_path: &str, target_lang: &str) -> Option<(LangKind, String)> {
    let file = lower_path.rsplit('/').next().unwrap_or(lower_path);
    let (stem, ext) = file.rsplit_once('.')?;
    if !stem.eq_ignore_ascii_case(target_lang) {
        return None;
    }
    let kind = LangKind::from_extension(ext)?;
    let lower = lower_path.to_ascii_lowercase();
    if !(lower.starts_with("lang/") || lower.contains("/lang/")) {
        return None;
    }
    Some((kind, ext.to_string()))
}

fn sibling_source_name(target_rel: &str, source_lang: &str, ext: &str) -> Option<String> {
    let (dir, file) = target_rel.rsplit_once('/').unwrap_or(("", target_rel));
    let stem = file.rsplit_once('.').map(|(s, _)| s).unwrap_or(file);
    if stem.eq_ignore_ascii_case(source_lang) {
        return None;
    }
    let source_name = format!("{source_lang}.{ext}");
    Some(if dir.is_empty() {
        source_name
    } else {
        format!("{dir}/{source_name}")
    })
}

fn file_extension(path: &str) -> &str {
    path.rsplit('/')
        .next()
        .unwrap_or(path)
        .rsplit_once('.')
        .map(|(_, ext)| ext)
        .unwrap_or("")
}

/// 从 `assets/<namespace>/lang/zh_cn.json` 或
/// `projects/assets/<mod>/<version>/<namespace>/lang/zh_cn.json` 提取命名空间。
pub fn namespace_from_lang_path(path: &str) -> Option<String> {
    let norm = path.replace('\\', "/");
    let parts: Vec<&str> = norm.split('/').filter(|part| !part.is_empty()).collect();
    for (i, part) in parts.iter().enumerate() {
        if part.eq_ignore_ascii_case("lang") && i > 0 {
            let namespace = parts[i - 1].trim();
            if !namespace.is_empty() && !namespace.eq_ignore_ascii_case("assets") {
                return Some(namespace.to_string());
            }
        }
    }
    None
}

fn parse_lang_map(text: &str, kind: LangKind) -> Result<HashMap<String, String>> {
    match kind {
        LangKind::Json => parse_json_map(text),
        LangKind::Legacy => Ok(parse_legacy_map(text)),
    }
}

fn parse_json_map(text: &str) -> Result<HashMap<String, String>> {
    let value: Value = serde_json::from_str(text).context("JSON 格式无效")?;
    let mut out = HashMap::new();
    flatten_json(&value, "", &mut out);
    Ok(out)
}

fn flatten_json(value: &Value, prefix: &str, out: &mut HashMap<String, String>) {
    match value {
        Value::Object(map) => {
            for (key, val) in map {
                let next = if prefix.is_empty() {
                    key.clone()
                } else {
                    format!("{prefix}.{key}")
                };
                flatten_json(val, &next, out);
            }
        }
        Value::String(text) => {
            if !prefix.is_empty() {
                out.insert(prefix.to_string(), text.clone());
            }
        }
        _ => {}
    }
}

fn parse_legacy_map(text: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for raw_line in text.lines() {
        let line = raw_line.trim().trim_start_matches('\u{feff}');
        if line.is_empty() || line.starts_with('#') || line.starts_with('!') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        if key.is_empty() {
            continue;
        }
        out.insert(key.to_string(), value.trim().to_string());
    }
    out
}

fn looks_like_cfpa(path: &Path) -> bool {
    let text = normalize_rel_path(path).to_ascii_lowercase();
    text.contains("cfpa")
        || text.contains("minecraft-mod-language")
        || path
            .file_name()
            .and_then(|s| s.to_str())
            .map(|s| s.contains("汉化万用包"))
            .unwrap_or(false)
}

/// 对扫描结果应用外部资源包复用。仅处理尚未有译文、带 pack_path 的语言条目，
/// 主键为命名空间 + 语言键；若外部包同时提供原文，还会校验原文一致。
pub fn apply_external_reuse(result: &mut ScanResult, entries: &[ExternalEntry]) -> usize {
    let mut index: HashMap<(String, String), &ExternalEntry> = HashMap::new();
    for entry in entries {
        if entry.target.trim().is_empty() {
            continue;
        }
        index.insert(
            (
                entry.namespace.to_ascii_lowercase(),
                entry.key.to_ascii_lowercase(),
            ),
            entry,
        );
    }
    if index.is_empty() {
        return 0;
    }
    let mut reused = 0usize;
    for package in &mut result.packages {
        if !matches!(
            package.kind,
            ContentKind::Mod | ContentKind::ResourcePack | ContentKind::Plugin
        ) {
            continue;
        }
        for unit in &mut package.units {
            if !unit.target.trim().is_empty() || unit.status == TranslationStatus::Skipped {
                continue;
            }
            let Some(pack_path) = unit.pack_path.as_deref() else {
                continue;
            };
            let Some(namespace) = namespace_from_lang_path(pack_path) else {
                continue;
            };
            let lookup = (
                namespace.to_ascii_lowercase(),
                unit.key.to_ascii_lowercase(),
            );
            let Some(entry) = index.get(&lookup) else {
                continue;
            };
            if !entry.source_text.trim().is_empty()
                && !entry
                    .source_text
                    .trim()
                    .eq_ignore_ascii_case(unit.source.trim())
            {
                continue;
            }
            unit.target = entry.target.clone();
            unit.status = TranslationStatus::ExternalReused;
            unit.glossary_reused = false;
            unit.note = if entry.is_cfpa {
                format!(
                    "外部汉化复用 · CFPA · {} · {}",
                    entry.pack_name, entry.pack_id
                )
            } else {
                format!("外部汉化复用 · {} · {}", entry.pack_name, entry.pack_id)
            };
            reused += 1;
        }
    }
    reused
}

/// 从程序运行目录下的 data_dir 导入资源包（供后台线程调用）。
pub fn import_into_data_dir(
    data_dir: &Path,
    path: &Path,
    options: &ImportOptions,
) -> Result<ExternalImportReport> {
    let mut db = Database::open_in(data_dir)?;
    import_and_store(&mut db, path, options)
}

/// 获取 CFPAOrg/Minecraft-Mod-Language-Package 的最新 GitHub Release 及资产列表。
pub fn fetch_cfpa_latest_release() -> Result<CfpaRelease> {
    let response = ureq::get(CFPA_RELEASES_API)
        .set("User-Agent", "caimeng-workshop/1.3.1")
        .set("Accept", "application/vnd.github+json")
        .timeout(Duration::from_secs(30))
        .call()
        .map_err(|err| anyhow!("无法访问 GitHub Releases：{err}"))?;
    let value: Value = response
        .into_json()
        .context("GitHub Releases 返回的数据不是有效 JSON")?;
    parse_release_json(&value)
}

fn parse_release_json(value: &Value) -> Result<CfpaRelease> {
    let tag = value
        .get("tag_name")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow!("Release 数据缺少 tag_name"))?
        .to_string();
    let name = value
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or(&tag)
        .to_string();
    let published_at = value
        .get("published_at")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let html_url = value
        .get("html_url")
        .and_then(Value::as_str)
        .unwrap_or(CFPA_REPO_URL)
        .to_string();
    let mut assets = Vec::new();
    for asset in value
        .get("assets")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(name) = asset.get("name").and_then(Value::as_str) else {
            continue;
        };
        let Some(download_url) = asset.get("browser_download_url").and_then(Value::as_str) else {
            continue;
        };
        if !name.to_ascii_lowercase().ends_with(".zip") {
            continue;
        }
        assets.push(CfpaAsset {
            name: name.to_string(),
            download_url: download_url.to_string(),
            size: asset.get("size").and_then(Value::as_u64).unwrap_or(0),
            updated_at: asset
                .get("updated_at")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
        });
    }
    if assets.is_empty() {
        return Err(anyhow!("该 Release 中没有可用的 ZIP 资源包"));
    }
    assets.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
    Ok(CfpaRelease {
        tag,
        name,
        published_at,
        html_url,
        assets,
    })
}

/// 下载文件到指定路径（先写 .part，完成后替换）。
pub fn download_file(url: &str, destination: &Path) -> Result<()> {
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("无法创建下载目录 {}", parent.display()))?;
    }
    let response = ureq::get(url)
        .set("User-Agent", "caimeng-workshop/1.3.1")
        .timeout(Duration::from_secs(180))
        .call()
        .map_err(|err| anyhow!("下载失败：{err}"))?;
    let mut reader = response.into_reader();
    let part = destination.with_extension(format!(
        "{}.part",
        destination
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("download")
    ));
    let mut file = File::create(&part)
        .with_context(|| format!("无法创建临时文件 {}", part.display()))?;
    std::io::copy(&mut reader, &mut file).context("写入下载内容失败")?;
    file.flush().ok();
    drop(file);
    if destination.exists() {
        fs::remove_file(destination).ok();
    }
    fs::rename(&part, destination)
        .with_context(|| format!("无法保存下载文件 {}", destination.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ContentPackage, ScanResult, TextFormat, TranslationUnit};
    use zip::write::SimpleFileOptions;
    use zip::{CompressionMethod, ZipWriter};

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "caimeng-ext-test-{}-{}-{}",
            name,
            std::process::id(),
            Local::now().timestamp_nanos_opt().unwrap_or_default()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn make_zip(path: &Path, files: &[(&str, &str)]) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        let file = File::create(path).unwrap();
        let mut zip = ZipWriter::new(file);
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        for (name, content) in files {
            zip.start_file(*name, options).unwrap();
            zip.write_all(content.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
    }

    fn unit(namespace: &str, key: &str, source: &str) -> TranslationUnit {
        TranslationUnit {
            id: format!("{namespace}:{key}"),
            key: key.to_string(),
            source: source.to_string(),
            target: String::new(),
            status: TranslationStatus::Pending,
            context: "模组 · JSON".to_string(),
            source_path: "example.jar".to_string(),
            entry_path: format!("assets/{namespace}/lang/en_us.json"),
            pack_path: Some(format!("assets/{namespace}/lang/zh_cn.json")),
            format: TextFormat::Json,
            span: None,
            is_archive: true,
            glossary_reused: false,
            note: String::new(),
        }
    }

    #[test]
    fn imports_zip_pack_and_reuses_namespace_and_key_before_ai() {
        let root = temp_dir("zip");
        let zip_path = root.join("Minecraft-Mod-Language-Modpack-1-20.zip");
        make_zip(
            &zip_path,
            &[
                (
                    "pack.mcmeta",
                    r#"{"pack":{"pack_format":15,"description":"汉化万用包"}}"#,
                ),
                (
                    "assets/example/lang/zh_cn.json",
                    r#"{"item.example.wand":"魔法法杖","item.example.ore":"神秘矿石","item.example.keep":""}"#,
                ),
                (
                    "assets/example/lang/en_us.json",
                    r#"{"item.example.wand":"Magic Wand","item.example.ore":"Mystic Ore","item.example.keep":"Keep Me"}"#,
                ),
            ],
        );
        let data_dir = root.join("data");
        let mut db = Database::open_in(&data_dir).unwrap();
        let asset_name = zip_path.file_name().unwrap().to_string_lossy().to_string();
        let report = import_and_store(
            &mut db,
            &zip_path,
            &ImportOptions::cfpa("en_us", "zh_cn", "Snapshot-test", &asset_name),
        )
        .unwrap();
        assert_eq!(report.source.entries, 2, "空译文条目不应导入");
        assert_eq!(report.source.namespaces, 1);
        assert_eq!(report.source.license, CFPA_LICENSE);
        assert!(report.source.attribution.contains("CFPA"));

        let entries = db.external_entries_for_reuse("en_us").unwrap();
        assert!(entries.iter().all(|entry| entry.is_cfpa));
        let mut result = ScanResult::default();
        result.packages.push(ContentPackage {
            id: "pkg".to_string(),
            name: "Example Mod".to_string(),
            file_name: "example.jar".to_string(),
            kind: ContentKind::Mod,
            loader: Some("Forge".to_string()),
            mc_version: Some("1.20.1".to_string()),
            root: "example.jar".to_string(),
            units: vec![
                unit("example", "item.example.wand", "Magic Wand"),
                unit("example", "item.example.ore", "Different Source Text"),
                unit("other", "item.example.wand", "Magic Wand"),
            ],
            notes: Vec::new(),
        });
        let reused = apply_external_reuse(&mut result, &entries);
        assert_eq!(reused, 1, "仅命名空间、键与原文均一致的条目录入复用");
        let pkg = &result.packages[0];
        assert_eq!(pkg.units[0].target, "魔法法杖");
        assert_eq!(pkg.units[0].status, TranslationStatus::ExternalReused);
        assert!(pkg.units[0].note.contains("外部汉化复用"));
        assert!(pkg.units[1].target.is_empty());
        assert!(pkg.units[2].target.is_empty());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn imports_legacy_lang_directory_and_does_not_overwrite_existing_translation() {
        let root = temp_dir("dir");
        let pack = root.join("CFPA-1.12.2");
        let lang_dir = pack.join("assets/oldmod/lang");
        fs::create_dir_all(&lang_dir).unwrap();
        fs::write(
            lang_dir.join("zh_cn.lang"),
            "item.old.wand=旧版法杖\nitem.old.ore=旧版矿石\n",
        )
        .unwrap();
        fs::write(
            lang_dir.join("en_us.lang"),
            "item.old.wand=Old Wand\nitem.old.ore=Old Ore\n",
        )
        .unwrap();
        let mut db = Database::open_in(root.join("data")).unwrap();
        let report =
            import_and_store(&mut db, &pack, &ImportOptions::local("en_us", "zh_cn")).unwrap();
        assert_eq!(report.source.entries, 2);
        assert_eq!(report.source.kind, "CFPA 资源包", "目录名含 CFPA 时应自动识别许可");
        let entries = db.external_entries_for_reuse("en_us").unwrap();
        let mut result = ScanResult::default();
        let mut u = unit("oldmod", "item.old.wand", "Old Wand");
        u.target = "已有译文".to_string();
        u.status = TranslationStatus::Edited;
        result.packages.push(ContentPackage {
            id: "old".to_string(),
            name: "Old Mod".to_string(),
            file_name: "oldmod.jar".to_string(),
            kind: ContentKind::Mod,
            loader: None,
            mc_version: Some("1.12.2".to_string()),
            root: "oldmod.jar".to_string(),
            units: vec![u, unit("oldmod", "item.old.ore", "Old Ore")],
            notes: Vec::new(),
        });
        assert_eq!(apply_external_reuse(&mut result, &entries), 1);
        assert_eq!(result.packages[0].units[0].target, "已有译文");
        assert_eq!(result.packages[0].units[1].target, "旧版矿石");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn parses_namespace_from_pack_and_cfpa_repository_layouts() {
        assert_eq!(
            namespace_from_lang_path("assets/jei/lang/zh_cn.json").as_deref(),
            Some("jei")
        );
        assert_eq!(
            namespace_from_lang_path("projects/assets/jei/1.20/jei/lang/zh_cn.json").as_deref(),
            Some("jei")
        );
        assert_eq!(namespace_from_lang_path("foo/bar.json"), None);
    }

    #[test]
    fn parses_cfpa_release_payload_and_filters_zip_assets() {
        let payload = serde_json::json!({
            "tag_name": "Snapshot-20261210",
            "name": "Snapshot",
            "published_at": "2026-12-10T00:00:00Z",
            "html_url": "https://github.com/CFPAOrg/Minecraft-Mod-Language-Package/releases/tag/Snapshot-20261210",
            "assets": [
                {"name": "Minecraft-Mod-Language-Modpack-1-20.zip", "browser_download_url": "https://example.com/1-20.zip", "size": 2000},
                {"name": "README.md", "browser_download_url": "https://example.com/README.md", "size": 10}
            ]
        });
        let release = parse_release_json(&payload).unwrap();
        assert_eq!(release.tag, "Snapshot-20261210");
        assert_eq!(release.assets.len(), 1);
        assert_eq!(release.assets[0].name, "Minecraft-Mod-Language-Modpack-1-20.zip");
    }
}
