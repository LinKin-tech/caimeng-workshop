use crate::external_pack::{
    CFPA_ATTRIBUTION, CFPA_CONTRIBUTORS_URL, CFPA_LICENSE, CFPA_LICENSE_FILE, CFPA_LICENSE_TEXT,
    CFPA_LICENSE_URL, CFPA_REPO_URL, LOCAL_ATTRIBUTION,
};
use crate::model::{
    AppSettings, ContentKind, ContentPackage, ScanResult, TranslationStatus, TranslationUnit,
    APP_NAME, APP_VERSION,
};
use crate::util::{decode_text_bytes, mc_pack_format};
use anyhow::{anyhow, Context, Result};
use chrono::Local;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

const CFPA_LICENSE_MANIFEST_VALUE: &str = "CC BY-NC-SA 4.0（适用于复用自 CFPAOrg/Minecraft-Mod-Language-Package 的译文及其改编部分；如本资源包整体构成改编，则整体适用；其他外部复用内容遵循各自原许可证）";
const CFPA_SHAREALIKE_NOTICE: &str = "相同方式共享：本资源包中复用自 CFPAOrg/Minecraft-Mod-Language-Package 的译文，以及对其合并、整理或格式转换形成的改编部分，按 CC BY-NC-SA 4.0 提供；如本资源包整体构成对上述内容的改编，则整体亦按 CC BY-NC-SA 4.0 提供。";
const CFPA_NONCOMMERCIAL_NOTICE: &str = "非商业性使用：上述 CFPA 内容仅限非商业目的使用；不得将其用于商业目的，也不得施加法律条款或技术措施限制他人行使许可权利。";
const CFPA_MODIFICATION_NOTICE: &str = "修改说明：本程序对 CFPA 仓库内容进行了筛选、按命名空间与语言键整理合并，并可能进行了语言文件格式转换；复用译文文本未由本程序 AI 改写。";
const CFPA_WARRANTY_NOTICE: &str = "免责声明：相关 CFPA 内容按“现状”提供，不附带任何明示或默示的担保；完整免责声明与许可条款见随包 LICENSE-CFPA.txt。";

fn apply_cfpa_manifest_metadata(manifest: &mut Value) {
    manifest["cfpa_attribution"] = json!(CFPA_ATTRIBUTION);
    manifest["cfpa_repo"] = json!(CFPA_REPO_URL);
    manifest["cfpa_contributors"] = json!(CFPA_CONTRIBUTORS_URL);
    manifest["cfpa_license"] = json!(CFPA_LICENSE);
    manifest["cfpa_license_url"] = json!(CFPA_LICENSE_URL);
    manifest["cfpa_license_file"] = json!(CFPA_LICENSE_FILE);
    manifest["cfpa_sharealike_notice"] = json!(CFPA_SHAREALIKE_NOTICE);
    manifest["cfpa_noncommercial_notice"] = json!(CFPA_NONCOMMERCIAL_NOTICE);
    manifest["cfpa_modification_notice"] = json!(CFPA_MODIFICATION_NOTICE);
    manifest["cfpa_warranty_disclaimer"] = json!(CFPA_WARRANTY_NOTICE);
}

fn push_cfpa_license_file(files: &mut Vec<(String, Vec<u8>)>) {
    files.push((
        CFPA_LICENSE_FILE.to_string(),
        CFPA_LICENSE_TEXT.as_bytes().to_vec(),
    ));
}

#[derive(Clone, Debug)]
pub struct ExportArchive {
    pub package_id: String,
    pub name: String,
    pub kind: ContentKind,
    pub path: PathBuf,
    pub entries: usize,
    /// 合并导出时的整合包 Minecraft 版本（如 `1.19.2`）；按内容包单独导出时为 `None`。
    pub mc_version: Option<String>,
    /// 合并导出时包含的内容包数量；按内容包单独导出时为 `0`。
    pub merged_packages: usize,
}

#[derive(Clone, Debug, Default)]
pub struct ExportReport {
    pub archives: Vec<ExportArchive>,
    pub total_entries: usize,
    pub warnings: Vec<String>,
}

/// 一个内容包中可导出的译文，按目标语言文件路径（`pack_path`）分组。
struct PackageSelection<'a> {
    package: &'a ContentPackage,
    grouped: BTreeMap<String, Vec<&'a TranslationUnit>>,
}

/// 按筛选条件收集可导出的译文；`package_ids` 为空表示全部内容包。
///
/// `apply_approved_filter` 为 `true` 时（「导出当前包」）遵守设置里的“仅导出已通过审核的译文”；
/// 为 `false` 时（「导出全部」合并整体资源包）包含所有已汉化词条（草稿、已修改、复用术语等），
/// 仅排除未翻译与已跳过的条目。
fn select_exportable<'a>(
    result: &'a ScanResult,
    package_ids: &[String],
    settings: &AppSettings,
    apply_approved_filter: bool,
) -> Vec<PackageSelection<'a>> {
    let mut selected = Vec::new();
    for package in &result.packages {
        if !package_ids.is_empty() && !package_ids.iter().any(|id| id == &package.id) {
            continue;
        }
        let mut grouped: BTreeMap<String, Vec<&TranslationUnit>> = BTreeMap::new();
        for unit in &package.units {
            let Some(pack_path) = &unit.pack_path else {
                continue;
            };
            if !unit.has_translation() || unit.status == TranslationStatus::Skipped {
                continue;
            }
            if apply_approved_filter
                && settings.export_approved_only
                && unit.status != TranslationStatus::Approved
            {
                continue;
            }
            grouped.entry(pack_path.clone()).or_default().push(unit);
        }
        selected.push(PackageSelection { package, grouped });
    }
    selected
}

fn count_external_reused(units: &[&TranslationUnit]) -> (usize, usize) {
    let mut external = 0usize;
    let mut cfpa = 0usize;
    for unit in units {
        if unit.status == TranslationStatus::ExternalReused {
            external += 1;
            if unit.note.contains("CFPA") {
                cfpa += 1;
            }
        }
    }
    (external, cfpa)
}

/// 把指定内容包中已翻译的语言条目分别导出为独立的汉化资源包 zip（每个内容包一个 zip）。
///
/// 工作台的「导出当前包」使用本函数；「导出全部」请使用 [`export_merged_pack`]，把全部译文合并为
/// 一个对应整合包版本的整体汉化资源包。
pub fn export_packages(
    result: &ScanResult,
    package_ids: &[String],
    settings: &AppSettings,
    out_dir: &Path,
) -> Result<ExportReport> {
    fs::create_dir_all(out_dir)
        .with_context(|| format!("无法创建导出目录 {}", out_dir.display()))?;
    let mut report = ExportReport::default();
    let mut used_names = std::collections::HashSet::new();
    for selection in select_exportable(result, package_ids, settings, true) {
        let package = selection.package;
        let grouped = selection.grouped;
        if grouped.is_empty() {
            report
                .warnings
                .push(format!("{}：没有可导出的译文", package.name));
            continue;
        }
        let all_units: Vec<&TranslationUnit> = grouped
            .values()
            .flat_map(|units| units.iter().copied())
            .collect();
        let (external_reused, cfpa_reused) = count_external_reused(&all_units);
        let mut entries_written = 0usize;
        let mut files: Vec<(String, Vec<u8>)> = Vec::new();
        let version = package
            .mc_version
            .clone()
            .or_else(|| result.detected_mc_version.clone())
            .or_else(|| {
                if settings.mc_version != "自动检测" {
                    Some(settings.mc_version.clone())
                } else {
                    None
                }
            });
        let pack_format = mc_pack_format(version.as_deref().unwrap_or("1.20.1"));
        let description = format!("{APP_NAME} · {} 汉化资源包", package.name);
        let mcmeta = json!({
            "pack": {
                "pack_format": pack_format,
                "description": description
            }
        });
        files.push((
            "pack.mcmeta".to_string(),
            serde_json::to_vec_pretty(&mcmeta)?,
        ));
        for (pack_path, units) in &grouped {
            let is_legacy = pack_path.to_ascii_lowercase().ends_with(".lang");
            let mut merged: BTreeMap<String, String> = load_existing_map(package, pack_path);
            for unit in units {
                merged.insert(unit.key.clone(), unit.target.clone());
            }
            let bytes = if is_legacy {
                encode_legacy_lang(&merged)
            } else {
                encode_json_lang(&merged)?
            };
            entries_written += units.len();
            files.push((pack_path.clone(), bytes));
        }
        let generated_at = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
        let mut manifest = json!({
            "app": APP_NAME,
            "version": APP_VERSION,
            "package": package.name,
            "kind": package.kind.plural_label(),
            "source": package.root,
            "generated_at": generated_at,
            "entries": entries_written,
            "note": "将本压缩包放入 resourcepacks 目录并在游戏中启用；模组需支持资源包覆盖语言文件。",
        });
        if external_reused > 0 {
            manifest["external_reused_entries"] = json!(external_reused);
            manifest["credits"] = json!(
                "本资源包包含复用自外部汉化资源包的译文；署名、修改说明与许可信息见压缩包内 CREDITS.txt；如含 CFPA 内容，另附 LICENSE-CFPA.txt 许可全文。"
            );
            manifest["license"] = json!(if cfpa_reused > 0 {
                CFPA_LICENSE_MANIFEST_VALUE
            } else {
                "外部复用内容遵循原资源包许可证，详见 CREDITS.txt"
            });
            if cfpa_reused > 0 {
                apply_cfpa_manifest_metadata(&mut manifest);
            }
            files.push((
                "CREDITS.txt".to_string(),
                build_credits(
                    &package.name,
                    &generated_at,
                    external_reused,
                    cfpa_reused,
                )
                .into_bytes(),
            ));
            if cfpa_reused > 0 {
                push_cfpa_license_file(&mut files);
            }
        }
        files.push((
            "caimeng_manifest.json".to_string(),
            serde_json::to_vec_pretty(&manifest)?,
        ));
        let mut file_name = format!(
            "{}-{}.zip",
            safe_archive_name(&package.name),
            settings.target_lang
        );
        if !used_names.insert(file_name.clone()) {
            let mut n = 2;
            loop {
                let candidate = format!(
                    "{}-{}-{}.zip",
                    safe_archive_name(&package.name),
                    settings.target_lang,
                    n
                );
                if used_names.insert(candidate.clone()) {
                    file_name = candidate;
                    break;
                }
                n += 1;
            }
        }
        let out_path = out_dir.join(&file_name);
        write_zip(&out_path, &files)?;
        report.total_entries += entries_written;
        report.archives.push(ExportArchive {
            package_id: package.id.clone(),
            name: package.name.clone(),
            kind: package.kind,
            path: out_path,
            entries: entries_written,
            mc_version: None,
            merged_packages: 0,
        });
    }
    if report.archives.is_empty() {
        return Err(anyhow!(
            "没有生成任何资源包：{}",
            if report.warnings.is_empty() {
                "所选内容没有可导出的语言条目".to_string()
            } else {
                report.warnings.join("；")
            }
        ));
    }
    Ok(report)
}

/// 把全部（或指定的多个）内容包中已汉化的语言条目合并导出为「一个」对应当前整合包版本的汉化资源包 zip。
///
/// 工作台的「导出全部」使用本函数：不再为每个模组单独生成一份资源包，而是把整合包内所有可导出的
/// 译文（模组、资源包、光影包等）合并进同一个整体汉化资源包；`pack.mcmeta` 的 `pack_format`
/// 依据整合包版本换算（如 1.19.2 → 9），文件名包含整合包名与版本。
pub fn export_merged_pack(
    result: &ScanResult,
    package_ids: &[String],
    settings: &AppSettings,
    out_dir: &Path,
) -> Result<ExportReport> {
    fs::create_dir_all(out_dir)
        .with_context(|| format!("无法创建导出目录 {}", out_dir.display()))?;
    let mut report = ExportReport::default();
    let selections: Vec<PackageSelection> = select_exportable(result, package_ids, settings, false)
        .into_iter()
        .filter(|selection| !selection.grouped.is_empty())
        .collect();
    if selections.is_empty() {
        return Err(anyhow!(
            "没有生成任何资源包：所选内容没有可导出的语言条目（需要先翻译或复用术语）"
        ));
    }

    // 1) 先以各内容包自带的 zh_cn 译文为底稿：同一路径先到先得，不覆盖已写入的键。
    let mut merged: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    for selection in &selections {
        for pack_path in selection.grouped.keys() {
            let existing = load_existing_map(selection.package, pack_path);
            let target = merged.entry(pack_path.clone()).or_default();
            for (key, value) in existing {
                target.entry(key).or_insert(value);
            }
        }
    }

    // 2) 再写入扫描到的译文（译文优先于底稿）；多个内容包给出同一路径同一键的不同译文时，
    //    保留后扫描到的内容包译文并记录冲突提示。
    let mut entries_written = 0usize;
    let mut external_reused = 0usize;
    let mut cfpa_reused = 0usize;
    let mut conflicts = 0usize;
    let mut written: BTreeMap<(String, String), String> = BTreeMap::new();
    for selection in &selections {
        for (pack_path, units) in &selection.grouped {
            let target = merged
                .get_mut(pack_path)
                .expect("merged 底稿已在上一步为每个语言文件建立");
            for unit in units {
                let slot = (pack_path.clone(), unit.key.clone());
                if let Some(previous) = written.get(&slot) {
                    if previous != &unit.target {
                        conflicts += 1;
                    }
                }
                written.insert(slot, unit.target.clone());
                target.insert(unit.key.clone(), unit.target.clone());
                entries_written += 1;
            }
            let (external, cfpa) = count_external_reused(units);
            external_reused += external;
            cfpa_reused += cfpa;
        }
    }
    if conflicts > 0 {
        report.warnings.push(format!(
            "合并时发现 {conflicts} 处「同一语言文件同一键」的译文冲突，已保留后扫描到的内容包译文"
        ));
    }

    // 3) 整体资源包版本与 pack_format：优先使用扫描得到的整合包版本（如 1.19.2 → 9）。
    let packages: Vec<&ContentPackage> = selections.iter().map(|s| s.package).collect();
    let version = merged_mc_version(result, &packages, settings);
    let pack_format = mc_pack_format(&version);
    let pack_name = modpack_display_name(result);
    let generated_at = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
    let description = format!("{APP_NAME} · {pack_name} {version} 整合包整体汉化");

    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    let mcmeta = json!({
        "pack": {
            "pack_format": pack_format,
            "description": description
        }
    });
    files.push((
        "pack.mcmeta".to_string(),
        serde_json::to_vec_pretty(&mcmeta)?,
    ));

    let mut language_files: Vec<String> = Vec::new();
    for (pack_path, map) in &merged {
        let bytes = if pack_path.to_ascii_lowercase().ends_with(".lang") {
            encode_legacy_lang(map)
        } else {
            encode_json_lang(map)?
        };
        files.push((pack_path.clone(), bytes));
        language_files.push(pack_path.clone());
    }

    let included_names: Vec<String> = selections
        .iter()
        .map(|s| s.package.name.clone())
        .collect();
    let merged_packages = included_names.len();
    let mut manifest = json!({
        "app": APP_NAME,
        "version": APP_VERSION,
        "package": pack_name,
        "kind": "整合包整体汉化资源包",
        "merged": true,
        "mc_version": version,
        "pack_format": pack_format,
        "merged_packages": merged_packages,
        "packages": included_names,
        "language_files": language_files,
        "source": result.root,
        "generated_at": generated_at,
        "entries": entries_written,
        "note": "将本压缩包放入 resourcepacks 目录并在游戏中启用；已把整合包内全部可导出的汉化词条合并为单个整体汉化资源包。",
    });
    if external_reused > 0 {
        manifest["external_reused_entries"] = json!(external_reused);
        manifest["credits"] = json!(
            "本资源包包含复用自外部汉化资源包的译文；署名、修改说明与许可信息见压缩包内 CREDITS.txt；如含 CFPA 内容，另附 LICENSE-CFPA.txt 许可全文。"
        );
        manifest["license"] = json!(if cfpa_reused > 0 {
            CFPA_LICENSE_MANIFEST_VALUE
        } else {
            "外部复用内容遵循原资源包许可证，详见 CREDITS.txt"
        });
        if cfpa_reused > 0 {
            apply_cfpa_manifest_metadata(&mut manifest);
        }
        files.push((
            "CREDITS.txt".to_string(),
            build_credits(
                &format!(
                    "{pack_name} {version} 整合包整体汉化资源包（合并 {merged_packages} 个内容包）"
                ),
                &generated_at,
                external_reused,
                cfpa_reused,
            )
            .into_bytes(),
        ));
        if cfpa_reused > 0 {
            push_cfpa_license_file(&mut files);
        }
    }
    files.push((
        "caimeng_manifest.json".to_string(),
        serde_json::to_vec_pretty(&manifest)?,
    ));

    let file_name = format!(
        "{}-{}-{}.zip",
        safe_archive_name(&pack_name),
        safe_archive_name(&version),
        safe_archive_name(&settings.target_lang)
    );
    let out_path = out_dir.join(file_name);
    write_zip(&out_path, &files)?;
    report.total_entries = entries_written;
    report.archives.push(ExportArchive {
        package_id: String::new(),
        name: format!("{pack_name} · {version} 整合包整体汉化"),
        kind: ContentKind::ResourcePack,
        path: out_path,
        entries: entries_written,
        mc_version: Some(version),
        merged_packages,
    });
    Ok(report)
}

/// 当导出内容包含外部资源包复用译文时生成 CREDITS.txt，保留署名与许可声明。
fn build_credits(package: &str, generated_at: &str, external_reused: usize, cfpa_reused: usize) -> String {
    let mut out = String::new();
    out.push_str(&format!("{APP_NAME} {APP_VERSION} · 汉化资源包署名与许可\n"));
    out.push_str(&format!("内容包：{package}\n"));
    out.push_str(&format!("导出时间：{generated_at}\n"));
    out.push_str(&format!(
        "本资源包包含 {external_reused} 条复用自外部汉化资源包的译文。\n"
    ));
    if cfpa_reused > 0 {
        out.push_str("\n【CFPAOrg 开源项目致谢与许可】\n");
        out.push_str(&format!(
            "其中 {cfpa_reused} 条复用自 CFPAOrg/Minecraft-Mod-Language-Package。\n"
        ));
        out.push_str(CFPA_ATTRIBUTION);
        out.push('\n');
        out.push_str(&format!("项目地址：{CFPA_REPO_URL}\n"));
        out.push_str(&format!("贡献者页面：{CFPA_CONTRIBUTORS_URL}\n"));
        out.push_str(&format!("许可协议：{CFPA_LICENSE}\n"));
        out.push_str(&format!("许可链接：{CFPA_LICENSE_URL}\n"));
        out.push_str(&format!(
            "许可全文：随包附带的 {CFPA_LICENSE_FILE}（CC BY-NC-SA 4.0 完整协议文本）\n"
        ));
        out.push_str(CFPA_SHAREALIKE_NOTICE);
        out.push('\n');
        out.push_str(CFPA_NONCOMMERCIAL_NOTICE);
        out.push('\n');
        out.push_str(CFPA_MODIFICATION_NOTICE);
        out.push('\n');
        out.push_str(CFPA_WARRANTY_NOTICE);
        out.push('\n');
        out.push_str(
            "再分发或改编这些内容时，请保留本致谢、LICENSE-CFPA.txt 与许可链接，注明修改，并继续按 CC BY-NC-SA 4.0 相同方式共享。\n",
        );
        out.push_str("本程序与 CFPAOrg 无隶属关系。\n");
    }
    if external_reused > cfpa_reused {
        out.push_str("\n【其他本地导入的外部资源包】\n");
        out.push_str(LOCAL_ATTRIBUTION);
        out.push('\n');
        out.push_str("这些内容遵循各自原资源包的许可证与署名要求，本程序不改变其原有许可。\n");
    }
    out.push_str("\n【处理说明】\n");
    out.push_str("复用内容按「命名空间 + 语言键」直接取自外部资源包，未提交给 AI 改写，也未替换整合包中已有的译文。\n");
    out
}

fn encode_legacy_lang(map: &BTreeMap<String, String>) -> Vec<u8> {
    let mut out = String::new();
    for (key, value) in map {
        out.push_str(key);
        out.push('=');
        out.push_str(
            &value
                .replace("\r\n", "\\n")
                .replace('\n', "\\n")
                .replace('\r', "\\r"),
        );
        out.push('\n');
    }
    out.into_bytes()
}

fn encode_json_lang(map: &BTreeMap<String, String>) -> Result<Vec<u8>> {
    let mut bytes = serde_json::to_vec_pretty(map)?;
    bytes.push(b'\n');
    Ok(bytes)
}

/// 从扫描根路径推断整合包名称（目录名或压缩包文件名）。
fn modpack_display_name(result: &ScanResult) -> String {
    let root = Path::new(&result.root);
    let raw = if root.is_dir() {
        root.file_name()
    } else {
        root.file_stem()
    };
    raw.and_then(|s| s.to_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "整合包".to_string())
}

/// 推断整体汉化资源包应使用的 Minecraft 版本（如 "1.19.2"）。
/// 优先使用扫描得到的整合包版本，其次取内容包元数据里最常见的版本，再退回设置或默认值。
fn merged_mc_version(
    result: &ScanResult,
    packages: &[&ContentPackage],
    settings: &AppSettings,
) -> String {
    if let Some(version) = result
        .detected_mc_version
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        return version.to_string();
    }
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for package in packages {
        if let Some(version) = package
            .mc_version
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            *counts.entry(version).or_default() += 1;
        }
    }
    if let Some((version, _)) = counts.into_iter().max_by_key(|(_, count)| *count) {
        return version.to_string();
    }
    let configured = settings.mc_version.trim();
    if !configured.is_empty() && configured != "自动检测" {
        return configured.to_string();
    }
    "1.20.1".to_string()
}

fn write_zip(path: &Path, files: &[(String, Vec<u8>)]) -> Result<()> {
    let file = File::create(path).with_context(|| format!("无法创建 {}", path.display()))?;
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .unix_permissions(0o644);
    for (name, data) in files {
        zip.start_file(name.as_str(), options)
            .with_context(|| format!("无法写入压缩包条目 {name}"))?;
        zip.write_all(data)?;
    }
    zip.finish().context("无法完成资源包压缩")?;
    Ok(())
}

fn load_existing_map(package: &ContentPackage, pack_path: &str) -> BTreeMap<String, String> {
    let Some(bytes) = read_existing_entry(package, pack_path) else {
        return BTreeMap::new();
    };
    let text = decode_text_bytes(&bytes);
    if pack_path.to_ascii_lowercase().ends_with(".lang") {
        let mut map = BTreeMap::new();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some((key, value)) = line.split_once('=') {
                map.insert(key.trim().to_string(), value.to_string());
            }
        }
        map
    } else if let Ok(value) = serde_json::from_str::<Value>(&text) {
        let mut map = BTreeMap::new();
        flatten_lang(&value, "", &mut map);
        map
    } else {
        BTreeMap::new()
    }
}

fn flatten_lang(value: &Value, prefix: &str, out: &mut BTreeMap<String, String>) {
    match value {
        Value::String(s) => {
            if !prefix.is_empty() {
                out.insert(prefix.to_string(), s.clone());
            }
        }
        Value::Object(map) => {
            for (k, v) in map {
                let next = if prefix.is_empty() {
                    k.clone()
                } else {
                    format!("{prefix}.{k}")
                };
                flatten_lang(v, &next, out);
            }
        }
        _ => {}
    }
}

fn read_existing_entry(package: &ContentPackage, pack_path: &str) -> Option<Vec<u8>> {
    let root = Path::new(&package.root);
    if root.is_file() {
        let lower = root
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if lower == "jar" || lower == "zip" {
            let file = File::open(root).ok()?;
            let mut archive = ZipArchive::new(file).ok()?;
            let mut entry = archive.by_name(pack_path).ok()?;
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes).ok()?;
            return Some(bytes);
        }
        return None;
    }
    let candidate = root.join(pack_path);
    fs::read(candidate).ok()
}

fn safe_archive_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let cleaned = cleaned.trim().trim_matches('.').to_string();
    let limited: String = cleaned.chars().take(72).collect();
    if limited.is_empty() {
        "caimeng-export".to_string()
    } else {
        limited
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "caimeng-export-test-{}-{}-{}",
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

    fn zip_text(path: &Path, entry: &str) -> String {
        let file = File::open(path).unwrap();
        let mut archive = ZipArchive::new(file).unwrap();
        let mut out = String::new();
        archive
            .by_name(entry)
            .unwrap()
            .read_to_string(&mut out)
            .unwrap();
        out
    }

    #[test]
    fn exports_resource_pack_and_merges_existing_translation() {
        let root = temp_dir("resourcepack");
        let source = root.join("ui.zip");
        make_zip(
            &source,
            &[
                (
                    "pack.mcmeta",
                    r#"{"pack":{"pack_format":15,"description":"UI"}}"#,
                ),
                (
                    "assets/ui/lang/en_us.json",
                    r#"{"menu.play":"Play","menu.quit":"Quit"}"#,
                ),
                ("assets/ui/lang/zh_cn.json", r#"{"menu.quit":"退出游戏"}"#),
            ],
        );
        let mut result =
            crate::scanner::scan_path(&source, &crate::scanner::ScanOptions::default()).unwrap();
        let pkg = &mut result.packages[0];
        assert_eq!(pkg.kind, ContentKind::ResourcePack);
        for unit in &mut pkg.units {
            if unit.key == "menu.play" {
                unit.target = "开始游戏".to_string();
            } else if unit.key == "menu.quit" {
                unit.target = "退出".to_string();
            }
            unit.status = TranslationStatus::Approved;
        }
        let out = root.join("out");
        let mut settings = AppSettings::default();
        settings.mc_version = "1.20.1".to_string();
        let report = export_packages(&result, &[], &settings, &out).unwrap();
        assert_eq!(report.archives.len(), 1);
        let archive = &report.archives[0].path;
        let meta: Value = serde_json::from_str(&zip_text(archive, "pack.mcmeta")).unwrap();
        assert_eq!(meta["pack"]["pack_format"], 15);
        let lang: Value =
            serde_json::from_str(&zip_text(archive, "assets/ui/lang/zh_cn.json")).unwrap();
        assert_eq!(lang["menu.play"], "开始游戏");
        assert_eq!(lang["menu.quit"], "退出");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn exports_legacy_lang_from_112_mod_jar() {
        let root = temp_dir("legacy");
        let jar = root.join("old.jar");
        make_zip(
            &jar,
            &[
                (
                    "mcmod.info",
                    r#"[{"modid":"old","name":"Old Tech","version":"1.0","mcversion":"1.12.2"}]"#,
                ),
                (
                    "assets/old/lang/en_us.lang",
                    "item.old.ingot=Copper Ingot\n",
                ),
            ],
        );
        let mut result =
            crate::scanner::scan_path(&jar, &crate::scanner::ScanOptions::default()).unwrap();
        let pkg = &mut result.packages[0];
        pkg.units[0].target = "铜锭".to_string();
        pkg.units[0].status = TranslationStatus::Approved;
        let out = root.join("out");
        let settings = AppSettings::default();
        let report = export_packages(&result, &[], &settings, &out).unwrap();
        let archive = &report.archives[0].path;
        let lang = zip_text(archive, "assets/old/lang/zh_cn.lang");
        assert!(lang.contains("item.old.ingot=铜锭"));
        let _ = fs::remove_dir_all(&root);
    }
}
