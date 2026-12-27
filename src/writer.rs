use crate::db::Database;
use crate::model::{ScanResult, SourceSpan, TextFormat, TranslationStatus};
use crate::util::{decode_text_bytes, escape_json_content};
use anyhow::{anyhow, Context, Result};
use chrono::Local;
use serde_json::json;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct WriteUnit {
    pub unit_id: String,
    pub key: String,
    pub source: String,
    pub target: String,
    pub span: SourceSpan,
    pub original_literal: String,
    pub replacement_literal: String,
}

#[derive(Clone, Debug)]
pub struct WriteFile {
    pub source_path: PathBuf,
    pub backup_rel: String,
    pub units: Vec<WriteUnit>,
    pub format: TextFormat,
}

#[derive(Clone, Debug)]
pub struct WriteBackPlan {
    pub created_at: String,
    pub backup_root: PathBuf,
    pub files: Vec<WriteFile>,
    pub total_units: usize,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct WriteBackReport {
    pub files_written: usize,
    pub units_written: usize,
    pub backup_root: PathBuf,
    pub manifest_path: PathBuf,
}

/// 生成写回计划。此函数只读取文件、不修改原文件；调用方必须先向用户确认。
pub fn plan_writeback(
    result: &ScanResult,
    db: &Database,
    package_filter: Option<&str>,
) -> Result<WriteBackPlan> {
    let stamp = Local::now();
    let created_at = stamp.format("%Y-%m-%d %H:%M:%S").to_string();
    let folder = format!("writeback-{}", stamp.format("%Y%m%d-%H%M%S-%3f"));
    let backup_root = db.backup_dir().join(folder);
    let mut grouped: BTreeMap<String, Vec<&crate::model::TranslationUnit>> = BTreeMap::new();
    for package in &result.packages {
        if let Some(filter) = package_filter {
            if package.id != filter {
                continue;
            }
        }
        for unit in &package.units {
            if !unit.is_disk_writable()
                || !unit.has_translation()
                || unit.status == TranslationStatus::Skipped
            {
                continue;
            }
            grouped
                .entry(unit.source_path.clone())
                .or_default()
                .push(unit);
        }
    }
    if grouped.is_empty() {
        return Err(anyhow!(
            "没有可写回的磁盘文本。模组压缩包内语言文件请使用“导出资源包”。"
        ));
    }
    let mut files = Vec::new();
    let mut warnings = Vec::new();
    for (index, (path_text, units)) in grouped.into_iter().enumerate() {
        let path = PathBuf::from(&path_text);
        let bytes =
            fs::read(&path).with_context(|| format!("无法读取待写回文件 {}", path.display()))?;
        let text = decode_text_bytes(&bytes);
        let mut planned = Vec::new();
        let file_format = units
            .first()
            .map(|u| u.format)
            .unwrap_or(TextFormat::PlainText);
        for unit in units {
            let Some(span) = &unit.span else { continue };
            if span.start >= span.end
                || span.end > text.len()
                || !text.is_char_boundary(span.start)
                || !text.is_char_boundary(span.end)
            {
                warnings.push(format!(
                    "跳过区间无效的单元：{}（{}）",
                    unit.key,
                    path.display()
                ));
                continue;
            }
            let original = &text[span.start..span.end];
            let decoded = decode_literal(original).unwrap_or_default();
            if decoded != unit.source {
                warnings.push(format!(
                    "源文件内容与扫描结果不一致，已跳过：{}（{}）",
                    unit.key,
                    path.display()
                ));
                continue;
            }
            let replacement =
                match encode_literal(unit.format, &unit.target, original.chars().next()) {
                    Ok(value) => value,
                    Err(err) => {
                        warnings.push(format!("无法编码译文 {}：{err}", unit.key));
                        continue;
                    }
                };
            planned.push(WriteUnit {
                unit_id: unit.id.clone(),
                key: unit.key.clone(),
                source: unit.source.clone(),
                target: unit.target.clone(),
                span: span.clone(),
                original_literal: original.to_string(),
                replacement_literal: replacement,
            });
        }
        if planned.is_empty() {
            continue;
        }
        let backup_rel = format!("{:02}_{}", index + 1, safe_file_name(&path));
        files.push(WriteFile {
            source_path: path,
            backup_rel,
            units: planned,
            format: file_format,
        });
    }
    if files.is_empty() {
        return Err(anyhow!("没有通过校验的可写回单元。{}", warnings.join("；")));
    }
    let total_units = files.iter().map(|f| f.units.len()).sum();
    Ok(WriteBackPlan {
        created_at,
        backup_root,
        files,
        total_units,
        warnings,
    })
}

/// 执行写回：先完整校验并生成新内容，再备份所有原文件，最后才替换原文件。
pub fn execute_writeback(plan: &WriteBackPlan) -> Result<WriteBackReport> {
    if plan.files.is_empty() {
        return Err(anyhow!("写回计划为空"));
    }
    struct Prepared {
        index: usize,
        original_bytes: Vec<u8>,
        new_bytes: Vec<u8>,
        units: usize,
    }
    let mut prepared = Vec::new();
    for (index, file) in plan.files.iter().enumerate() {
        let original_bytes = fs::read(&file.source_path)
            .with_context(|| format!("无法读取 {}", file.source_path.display()))?;
        let text = decode_text_bytes(&original_bytes);
        let mut sorted: Vec<&WriteUnit> = file.units.iter().collect();
        sorted.sort_by(|a, b| b.span.start.cmp(&a.span.start));
        let mut last_start = text.len() + 1;
        for unit in &sorted {
            if unit.span.end > text.len() || unit.span.start >= unit.span.end {
                return Err(anyhow!(
                    "{} 的写回区间越界，已中止（未修改任何文件）",
                    file.source_path.display()
                ));
            }
            if unit.span.end > last_start {
                return Err(anyhow!(
                    "{} 存在重叠的写回区间，已中止",
                    file.source_path.display()
                ));
            }
            last_start = unit.span.start;
            let current = &text[unit.span.start..unit.span.end];
            if current != unit.original_literal {
                return Err(anyhow!(
                    "{} 在扫描后已被外部修改（字段 {} 不再匹配），已中止且未写入任何文件。请重新扫描。",
                    file.source_path.display(),
                    unit.key
                ));
            }
        }
        let mut new_text = text;
        for unit in &sorted {
            new_text.replace_range(unit.span.start..unit.span.end, &unit.replacement_literal);
        }
        if file.format == TextFormat::Json {
            serde_json::from_str::<serde_json::Value>(&new_text).with_context(|| {
                format!(
                    "写回后 JSON 结构校验失败：{}，已中止",
                    file.source_path.display()
                )
            })?;
        }
        let new_bytes = encode_like_original(&original_bytes, &new_text);
        prepared.push(Prepared {
            index,
            original_bytes,
            new_bytes,
            units: file.units.len(),
        });
    }
    fs::create_dir_all(&plan.backup_root)
        .with_context(|| format!("无法创建备份目录 {}", plan.backup_root.display()))?;
    let mut manifest_files = Vec::new();
    for item in &prepared {
        let file = &plan.files[item.index];
        let backup_path = plan.backup_root.join(&file.backup_rel);
        if let Some(parent) = backup_path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&backup_path, &item.original_bytes)
            .with_context(|| format!("无法写入备份 {}", backup_path.display()))?;
        manifest_files.push(json!({
            "source": file.source_path.to_string_lossy(),
            "backup": backup_path.to_string_lossy(),
            "units": item.units,
            "bytes": item.original_bytes.len(),
        }));
    }
    let manifest = json!({
        "app": crate::model::APP_NAME,
        "version": crate::model::APP_VERSION,
        "created_at": plan.created_at,
        "files": manifest_files,
    });
    let manifest_path = plan.backup_root.join("manifest.json");
    fs::write(&manifest_path, serde_json::to_string_pretty(&manifest)?)
        .with_context(|| format!("无法写入备份清单 {}", manifest_path.display()))?;
    let mut written_files = 0usize;
    let mut written_units = 0usize;
    for item in &prepared {
        let file = &plan.files[item.index];
        write_replacing(&file.source_path, &item.new_bytes)?;
        written_files += 1;
        written_units += item.units;
    }
    Ok(WriteBackReport {
        files_written: written_files,
        units_written: written_units,
        backup_root: plan.backup_root.clone(),
        manifest_path,
    })
}

fn write_replacing(path: &Path, bytes: &[u8]) -> Result<()> {
    let file_name = path.file_name().and_then(|s| s.to_str()).unwrap_or("file");
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let tmp = parent.join(format!(".{file_name}.caimeng.tmp"));
    fs::write(&tmp, bytes).with_context(|| format!("无法写入临时文件 {}", tmp.display()))?;
    #[cfg(windows)]
    {
        let old = parent.join(format!(".{file_name}.caimeng.old"));
        let _ = fs::remove_file(&old);
        fs::rename(path, &old).with_context(|| format!("无法准备替换 {}", path.display()))?;
        if let Err(err) = fs::rename(&tmp, path) {
            let _ = fs::rename(&old, path);
            let _ = fs::remove_file(&tmp);
            return Err(anyhow!("无法替换原文件 {}：{err}", path.display()));
        }
        let _ = fs::remove_file(&old);
    }
    #[cfg(not(windows))]
    {
        fs::rename(&tmp, path).with_context(|| format!("无法替换原文件 {}", path.display()))?;
    }
    Ok(())
}

fn encode_like_original(original: &[u8], text: &str) -> Vec<u8> {
    if original.starts_with(&[0xFF, 0xFE]) {
        let mut out = vec![0xFF, 0xFE];
        for unit in text.encode_utf16() {
            out.extend_from_slice(&unit.to_le_bytes());
        }
        return out;
    }
    if original.starts_with(&[0xFE, 0xFF]) {
        let mut out = vec![0xFE, 0xFF];
        for unit in text.encode_utf16() {
            out.extend_from_slice(&unit.to_be_bytes());
        }
        return out;
    }
    if original.starts_with(&[0xEF, 0xBB, 0xBF]) {
        let mut out = vec![0xEF, 0xBB, 0xBF];
        out.extend_from_slice(text.as_bytes());
        return out;
    }
    text.as_bytes().to_vec()
}

pub fn encode_literal(
    format: TextFormat,
    target: &str,
    original_quote: Option<char>,
) -> Result<String> {
    let quote = match format {
        TextFormat::Json => '"',
        TextFormat::Snbt | TextFormat::JsString => original_quote.unwrap_or('"'),
        _ => '"',
    };
    if !matches!(quote, '"' | '\'' | '`') {
        return Err(anyhow!("不支持的字符串引号类型"));
    }
    let mut body = escape_json_content(target);
    if quote == '\'' {
        body = body.replace('\'', "\\'");
    } else if quote == '`' {
        body = body.replace('`', "\\`").replace("${", "\\${");
    }
    Ok(format!("{quote}{body}{quote}"))
}

pub fn decode_literal(literal: &str) -> Result<String> {
    let mut chars = literal.chars();
    let quote = chars.next().ok_or_else(|| anyhow!("空字面量"))?;
    if !matches!(quote, '"' | '\'' | '`') {
        return Err(anyhow!("不是字符串字面量"));
    }
    let inner: String = chars.collect();
    let inner = inner
        .strip_suffix(quote)
        .ok_or_else(|| anyhow!("字符串缺少结束引号"))?;
    let mut out = String::new();
    let mut it = inner.chars().peekable();
    while let Some(ch) = it.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        let Some(esc) = it.next() else {
            out.push('\\');
            break;
        };
        match esc {
            'n' => out.push('\n'),
            'r' => out.push('\r'),
            't' => out.push('\t'),
            'b' => out.push('\u{0008}'),
            'f' => out.push('\u{000c}'),
            '\\' => out.push('\\'),
            '"' => out.push('"'),
            '\'' => out.push('\''),
            '`' => out.push('`'),
            '/' => out.push('/'),
            'u' => {
                let mut hex = String::new();
                for _ in 0..4 {
                    if let Some(h) = it.next() {
                        hex.push(h);
                    }
                }
                if let Ok(code) = u32::from_str_radix(&hex, 16) {
                    if let Some(c) = char::from_u32(code) {
                        out.push(c);
                    }
                }
            }
            other => {
                out.push('\\');
                out.push(other);
            }
        }
    }
    Ok(out)
}

fn safe_file_name(path: &Path) -> String {
    let raw = path.file_name().and_then(|s| s.to_str()).unwrap_or("file");
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "file".to_string()
    } else {
        cleaned
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::TranslationStatus;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "caimeng-writer-test-{}-{}-{}",
            name,
            std::process::id(),
            Local::now().timestamp_nanos_opt().unwrap_or_default()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn literal_roundtrip_handles_quotes_and_newlines() {
        let target = "他说：\"你好\"\n第二行 'ok'";
        for quote in ['"', '\'', '`'] {
            let encoded = encode_literal(TextFormat::JsString, target, Some(quote)).unwrap();
            assert!(encoded.starts_with(quote));
            assert!(encoded.ends_with(quote));
            assert_eq!(decode_literal(&encoded).unwrap(), target);
        }
        let json_literal = encode_literal(TextFormat::Json, target, Some('"')).unwrap();
        let parsed: String = serde_json::from_str(&json_literal).unwrap();
        assert_eq!(parsed, target);
    }

    #[test]
    fn json_writeback_backs_up_and_validates() {
        let root = temp_dir("json");
        let file = root.join("quest.json");
        let original = "{\n  \"title\": \"The First Night\",\n  \"description\": \"Build a shelter before dusk.\"\n}\n";
        fs::write(&file, original).unwrap();
        let mut result =
            crate::scanner::scan_path(&file, &crate::scanner::ScanOptions::default()).unwrap();
        let units = &mut result.packages[0].units;
        assert_eq!(units.len(), 2);
        for unit in units.iter_mut() {
            match unit.key.as_str() {
                "title" => {
                    unit.target = "第一夜".to_string();
                    unit.status = TranslationStatus::Approved;
                }
                "description" => {
                    unit.target = "在黄昏前搭好庇护所。".to_string();
                    unit.status = TranslationStatus::Edited;
                }
                other => panic!("unexpected key {other}"),
            }
        }
        let db = Database::open_in(root.join("data")).unwrap();
        let plan = plan_writeback(&result, &db, None).unwrap();
        assert_eq!(plan.total_units, 2);
        let report = execute_writeback(&plan).unwrap();
        assert_eq!(report.units_written, 2);
        let new_text = fs::read_to_string(&file).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&new_text).unwrap();
        assert_eq!(parsed["title"], "第一夜");
        assert_eq!(parsed["description"], "在黄昏前搭好庇护所。");
        let backup = fs::read(plan.backup_root.join(&plan.files[0].backup_rel)).unwrap();
        assert_eq!(String::from_utf8(backup).unwrap(), original);
        assert!(report.manifest_path.exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn aborts_when_file_changed_after_scan() {
        let root = temp_dir("changed");
        let file = root.join("quest.json");
        fs::write(&file, "{\"title\":\"Old Title\"}").unwrap();
        let mut result =
            crate::scanner::scan_path(&file, &crate::scanner::ScanOptions::default()).unwrap();
        result.packages[0].units[0].target = "旧标题".to_string();
        let db = Database::open_in(root.join("data")).unwrap();
        let plan = plan_writeback(&result, &db, None).unwrap();
        fs::write(&file, "{\"title\":\"Changed Title\"}").unwrap();
        let err = execute_writeback(&plan).unwrap_err();
        assert!(err.to_string().contains("已被外部修改"));
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            "{\"title\":\"Changed Title\"}"
        );
        assert!(!plan.backup_root.exists());
        let _ = fs::remove_dir_all(&root);
    }
}
