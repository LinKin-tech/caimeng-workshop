use crate::external_pack::{
    CFPA_ATTRIBUTION, CFPA_LICENSE, CFPA_LICENSE_URL, CFPA_REPO_URL, LOCAL_ATTRIBUTION,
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

#[derive(Clone, Debug)]
pub struct ExportArchive {
    pub package_id: String,
    pub name: String,
    pub kind: ContentKind,
    pub path: PathBuf,
    pub entries: usize,
}

#[derive(Clone, Debug, Default)]
pub struct ExportReport {
    pub archives: Vec<ExportArchive>,
    pub total_entries: usize,
    pub warnings: Vec<String>,
}

/// 把指定（或全部）包中已翻译的语言条目导出为可直接加载的汉化资源包 zip。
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
    for package in &result.packages {
        if !package_ids.is_empty() && !package_ids.iter().any(|id| id == &package.id) {
            continue;
        }
        let mut grouped: BTreeMap<String, Vec<&TranslationUnit>> = BTreeMap::new();
        let mut external_reused = 0usize;
        let mut cfpa_reused = 0usize;
        for unit in &package.units {
            let Some(pack_path) = &unit.pack_path else {
                continue;
            };
            if !unit.has_translation() || unit.status == TranslationStatus::Skipped {
                continue;
            }
            if settings.export_approved_only && unit.status != TranslationStatus::Approved {
                continue;
            }
            if unit.status == TranslationStatus::ExternalReused {
                external_reused += 1;
                if unit.note.contains("CFPA") {
                    cfpa_reused += 1;
                }
            }
            grouped.entry(pack_path.clone()).or_default().push(unit);
        }
        if grouped.is_empty() {
            report
                .warnings
                .push(format!("{}：没有可导出的译文", package.name));
            continue;
        }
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
                let mut out = String::new();
                for (key, value) in &merged {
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
            } else {
                let mut bytes = serde_json::to_vec_pretty(&merged)?;
                bytes.push(b'\n');
                bytes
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
                "本资源包包含复用自外部开源汉化资源包的译文，署名与许可全文见压缩包内 CREDITS.txt。"
            );
            manifest["license"] = json!(if cfpa_reused > 0 {
                "外部复用内容遵循原资源包许可证；其中来自 CFPA 的内容遵循 CC BY-NC-SA 4.0"
            } else {
                "外部复用内容遵循原资源包许可证，详见 CREDITS.txt"
            });
            if cfpa_reused > 0 {
                manifest["cfpa_attribution"] = json!(CFPA_ATTRIBUTION);
                manifest["cfpa_repo"] = json!(CFPA_REPO_URL);
                manifest["cfpa_license"] = json!(CFPA_LICENSE);
                manifest["cfpa_license_url"] = json!(CFPA_LICENSE_URL);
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

/// 当导出内容包含外部资源包复用译文时生成 CREDITS.txt，保留署名与许可声明。
fn build_credits(package: &str, generated_at: &str, external_reused: usize, cfpa_reused: usize) -> String {
    let mut out = String::new();
    out.push_str(&format!("{APP_NAME} {APP_VERSION} · 汉化资源包署名与许可\n"));
    out.push_str(&format!("内容包：{package}\n"));
    out.push_str(&format!("导出时间：{generated_at}\n"));
    out.push_str(&format!(
        "本资源包包含 {external_reused} 条复用自外部开源汉化资源包的译文。\n"
    ));
    if cfpa_reused > 0 {
        out.push_str("\n【CFPA 开源项目致谢】\n");
        out.push_str(&format!("其中 {cfpa_reused} 条来自 CFPAOrg 的开源汉化项目。\n"));
        out.push_str(CFPA_ATTRIBUTION);
        out.push('\n');
        out.push_str(&format!("项目地址：{CFPA_REPO_URL}\n"));
        out.push_str(&format!("许可协议：{CFPA_LICENSE}\n"));
        out.push_str(&format!("许可全文：{CFPA_LICENSE_URL}\n"));
        out.push_str(
            "提示：CC BY-NC-SA 4.0 要求署名、非商业性使用与相同方式共享；再分发或改编这些内容时，请保留本致谢与许可声明。\n",
        );
    }
    out.push_str("\n【本地导入的外部资源包】\n");
    out.push_str(LOCAL_ATTRIBUTION);
    out.push('\n');
    out.push_str("\n【说明】\n");
    out.push_str("复用内容按「命名空间 + 语言键」直接取自外部资源包，未提交给 AI 改写，也未替换整合包中已有的译文。\n");
    out.push_str("本程序与 CFPAOrg 无隶属关系。\n");
    out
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
