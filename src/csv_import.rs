use crate::model::NewGlossaryEntry;
use crate::util::decode_text_bytes;
use anyhow::{anyhow, Result};
use std::collections::HashSet;

const MAX_WARNINGS: usize = 40;

const SOURCE_HEADERS: &[&str] = &[
    "source",
    "src",
    "original",
    "originaltext",
    "source_text",
    "english",
    "en",
    "en_us",
    "原文",
    "英文",
    "原词",
];
const TARGET_HEADERS: &[&str] = &[
    "target",
    "dst",
    "translation",
    "translated",
    "translatedtext",
    "targettext",
    "chinese",
    "zh",
    "zh_cn",
    "中文",
    "译文",
    "翻译",
    "译名",
];
const CATEGORY_HEADERS: &[&str] = &[
    "category", "type", "group", "domain", "分类", "类别", "类型", "领域",
];
const NOTE_HEADERS: &[&str] = &[
    "note", "notes", "comment", "comments", "remark", "remarks", "备注", "说明", "注释",
];
const APPROVED_HEADERS: &[&str] = &[
    "approved",
    "approve",
    "reviewed",
    "review_status",
    "status",
    "已审核",
    "是否审核",
    "是否批准",
    "批准",
    "审核",
    "审核状态",
    "状态",
];

#[derive(Clone, Debug)]
pub struct CsvImportResult {
    pub entries: Vec<NewGlossaryEntry>,
    pub warnings: Vec<String>,
    pub total_rows: usize,
    pub skipped_rows: usize,
    pub delimiter: char,
    pub has_header: bool,
}

#[derive(Clone, Debug)]
struct CsvRecord {
    line: usize,
    fields: Vec<String>,
}

#[derive(Clone, Copy, Debug)]
struct ColumnLayout {
    source: usize,
    target: usize,
    category: Option<usize>,
    note: Option<usize>,
    approved: Option<usize>,
}

/// 将 CSV 文件字节安全解码为字符串。
/// 支持 UTF-8（含 BOM）、UTF-16（含 BOM）以及中文 Windows 下 Excel 常见的 GBK/GB18030 编码；
/// 其他无法识别的编码会给出明确提示，避免产生乱码。
pub fn decode_csv_bytes(bytes: &[u8]) -> Result<String> {
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF])
        || bytes.starts_with(&[0xFF, 0xFE])
        || bytes.starts_with(&[0xFE, 0xFF])
    {
        return Ok(decode_text_bytes(bytes));
    }
    match std::str::from_utf8(bytes) {
        Ok(text) => Ok(text.to_string()),
        Err(_) => {
            // 非 UTF-8：尝试用 GB18030（GBK 超集）解码，兼容中文 Excel 直接另存的 CSV。
            let (decoded, _, had_errors) = encoding_rs::GB18030.decode(bytes);
            if !had_errors {
                return Ok(decoded.into_owned());
            }
            Err(anyhow!(
                "CSV 文件编码无法识别；请使用 UTF-8（推荐）或 UTF-16，或在 Excel 中另存为「CSV UTF-8（逗号分隔）」后重试"
            ))
        }
    }
}

pub fn import_csv_glossary(csv: &str) -> Result<CsvImportResult> {
    let text = csv.strip_prefix('\u{feff}').unwrap_or(csv);
    if text.trim().is_empty() {
        return Err(anyhow!("CSV 文件为空"));
    }

    let (records, delimiter) = parse_best_delimiter(text)?;
    if records.is_empty() {
        return Err(anyhow!("CSV 中没有可读取的内容"));
    }

    let mut warnings = Vec::new();
    let first = &records[0];
    let (layout, has_header) = match detect_header(&first.fields) {
        HeaderDetection::Found(layout) => (layout, true),
        HeaderDetection::Malformed => {
            return Err(anyhow!(
                "无法识别 CSV 表头：请使用 source,target 或 原文,译文，可选列为 category,note,approved（分类,备注,已审核）"
            ));
        }
        HeaderDetection::None => {
            let layout = ColumnLayout {
                source: 0,
                target: 1,
                category: Some(2),
                note: Some(3),
                approved: Some(4),
            };
            push_warning(
                &mut warnings,
                "未检测到表头，按列顺序读取：原文、译文、分类、备注、已审核（至少需要前两列）。"
                    .to_string(),
            );
            (layout, false)
        }
    };

    let data_records = if has_header {
        &records[1..]
    } else {
        &records[..]
    };
    let total_rows = data_records.len();
    let mut entries: Vec<NewGlossaryEntry> = Vec::new();
    let mut seen: HashSet<(String, String)> = HashSet::new();
    let mut skipped_rows = 0usize;
    let mut duplicate_rows = 0usize;

    for record in data_records {
        let source = value_at(&record.fields, Some(layout.source))
            .trim()
            .to_string();
        let target = value_at(&record.fields, Some(layout.target))
            .trim()
            .to_string();
        if source.is_empty() && target.is_empty() {
            skipped_rows += 1;
            continue;
        }
        if source.is_empty() || target.is_empty() {
            let missing = if source.is_empty() {
                "原文"
            } else {
                "译文"
            };
            push_warning(
                &mut warnings,
                format!("第 {} 行缺少{missing}，已跳过。", record.line),
            );
            skipped_rows += 1;
            continue;
        }

        let dedupe_key = (source.to_lowercase(), target.clone());
        if !seen.insert(dedupe_key) {
            duplicate_rows += 1;
            skipped_rows += 1;
            continue;
        }

        let category_raw = value_at(&record.fields, layout.category).trim().to_string();
        let category = if category_raw.is_empty() {
            "CSV 导入".to_string()
        } else {
            category_raw
        };
        let note = value_at(&record.fields, layout.note).trim().to_string();
        let approved_raw = value_at(&record.fields, layout.approved).trim().to_string();
        let approved = if approved_raw.is_empty() {
            true
        } else {
            match parse_approved(&approved_raw) {
                Some(value) => value,
                None => {
                    push_warning(
                        &mut warnings,
                        format!(
                            "第 {} 行审核状态「{}」无法识别，已按“已审核”处理。",
                            record.line,
                            crate::util::truncate_chars(&approved_raw, 20)
                        ),
                    );
                    true
                }
            }
        };

        let mut entry = NewGlossaryEntry::new(source, target);
        entry.category = category;
        entry.note = note;
        entry.approved = approved;
        entry.origin = "csv".to_string();
        entries.push(entry);
    }

    if duplicate_rows > 0 {
        push_warning(
            &mut warnings,
            format!("已忽略 {duplicate_rows} 条重复术语（原文与译文均相同）。"),
        );
    }
    if data_records.is_empty() {
        push_warning(&mut warnings, "CSV 只有表头，没有数据行。".to_string());
    }

    Ok(CsvImportResult {
        entries,
        warnings,
        total_rows,
        skipped_rows,
        delimiter,
        has_header,
    })
}

enum HeaderDetection {
    Found(ColumnLayout),
    Malformed,
    None,
}

fn detect_header(fields: &[String]) -> HeaderDetection {
    let headers: Vec<String> = fields.iter().map(|value| normalize_header(value)).collect();
    let source = find_header(&headers, SOURCE_HEADERS);
    let target = find_header(&headers, TARGET_HEADERS);
    match (source, target) {
        (Some(source), Some(target)) if source != target => HeaderDetection::Found(ColumnLayout {
            source,
            target,
            category: find_header(&headers, CATEGORY_HEADERS),
            note: find_header(&headers, NOTE_HEADERS),
            approved: find_header(&headers, APPROVED_HEADERS),
        }),
        (Some(_), Some(_)) => HeaderDetection::Malformed,
        (Some(_), None) | (None, Some(_)) => HeaderDetection::Malformed,
        (None, None) => HeaderDetection::None,
    }
}

fn normalize_header(value: &str) -> String {
    value
        .trim()
        .trim_start_matches('\u{feff}')
        .to_lowercase()
        .chars()
        .filter(|ch| ch.is_alphanumeric())
        .collect()
}

fn find_header(headers: &[String], aliases: &[&str]) -> Option<usize> {
    headers.iter().position(|header| {
        !header.is_empty()
            && aliases
                .iter()
                .any(|alias| normalize_header(alias) == header.as_str())
    })
}

fn value_at(fields: &[String], index: Option<usize>) -> &str {
    index
        .and_then(|idx| fields.get(idx))
        .map(String::as_str)
        .unwrap_or("")
}

fn parse_approved(raw: &str) -> Option<bool> {
    let normalized: String = raw
        .trim()
        .to_lowercase()
        .chars()
        .filter(|ch| ch.is_alphanumeric())
        .collect();
    match normalized.as_str() {
        "1" | "true" | "yes" | "y" | "approved" | "reviewed" | "是" | "已审核" | "已批准"
        | "通过" | "启用" => Some(true),
        "0" | "false" | "no" | "n" | "pending" | "unapproved" | "否" | "待审核" | "未审核"
        | "未批准" | "禁用" => Some(false),
        _ => None,
    }
}

fn push_warning(warnings: &mut Vec<String>, message: String) {
    if warnings.len() < MAX_WARNINGS {
        warnings.push(message);
    } else if warnings.len() == MAX_WARNINGS {
        warnings.push("更多提示已省略。".to_string());
    }
}

fn parse_best_delimiter(text: &str) -> Result<(Vec<CsvRecord>, char)> {
    let mut best: Option<(usize, char, Vec<CsvRecord>)> = None;
    let mut last_error: Option<String> = None;

    for delimiter in [',', ';', '\t'] {
        match parse_records(text, delimiter) {
            Ok(records) => {
                let score = score_records(&records);
                let replace = best
                    .as_ref()
                    .map(|(best_score, _, _)| score > *best_score)
                    .unwrap_or(true);
                if replace {
                    best = Some((score, delimiter, records));
                }
            }
            Err(err) => last_error = Some(err.to_string()),
        }
    }

    if let Some((_, delimiter, records)) = best {
        Ok((records, delimiter))
    } else {
        Err(anyhow!(
            "{}",
            last_error.unwrap_or_else(|| "无法解析 CSV".to_string())
        ))
    }
}

fn score_records(records: &[CsvRecord]) -> usize {
    let Some(first) = records.first() else {
        return 0;
    };
    let header_bonus = if matches!(detect_header(&first.fields), HeaderDetection::Found(_)) {
        100_000
    } else {
        0
    };
    let widest = records
        .iter()
        .map(|record| record.fields.len())
        .max()
        .unwrap_or(0)
        .min(16);
    let multi_column_rows = records
        .iter()
        .filter(|record| record.fields.len() >= 2)
        .count();
    header_bonus + widest * 1_000 + multi_column_rows * 50
}

fn parse_records(input: &str, delimiter: char) -> Result<Vec<CsvRecord>> {
    let text = input.strip_prefix('\u{feff}').unwrap_or(input);
    let mut chars = text.chars().peekable();
    let mut records: Vec<CsvRecord> = Vec::new();
    let mut fields: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut field_quoted = false;
    let mut in_quotes = false;
    let mut quote_start_line = 0usize;
    let mut line = 1usize;
    let mut record_line = 1usize;
    let mut comment = false;

    while let Some(ch) = chars.next() {
        if comment {
            if ch == '\n' {
                comment = false;
                line += 1;
                record_line = line;
            }
            continue;
        }

        if in_quotes {
            match ch {
                '"' => {
                    if chars.peek() == Some(&'"') {
                        chars.next();
                        field.push('"');
                    } else {
                        in_quotes = false;
                    }
                }
                '\r' => {
                    if chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                    field.push('\n');
                    line += 1;
                }
                '\n' => {
                    field.push('\n');
                    line += 1;
                }
                other => field.push(other),
            }
            continue;
        }

        if ch == '#' && fields.is_empty() && field.trim().is_empty() {
            comment = true;
            field.clear();
            record_line = line;
            continue;
        }

        match ch {
            '"' if field.trim().is_empty() && !field_quoted => {
                field.clear();
                in_quotes = true;
                field_quoted = true;
                quote_start_line = line;
            }
            '"' => field.push('"'),
            current if current == delimiter => {
                fields.push(std::mem::take(&mut field));
                field_quoted = false;
            }
            '\r' | '\n' => {
                if ch == '\r' && chars.peek() == Some(&'\n') {
                    chars.next();
                }
                fields.push(std::mem::take(&mut field));
                let blank = fields.len() == 1 && fields[0].trim().is_empty() && !field_quoted;
                if blank {
                    fields.clear();
                } else {
                    records.push(CsvRecord {
                        line: record_line,
                        fields: std::mem::take(&mut fields),
                    });
                }
                field_quoted = false;
                line += 1;
                record_line = line;
            }
            other => field.push(other),
        }
    }

    if in_quotes {
        return Err(anyhow!(
            "CSV 第 {quote_start_line} 行开始的双引号未闭合，请检查引号转义"
        ));
    }

    if !field.is_empty() || !fields.is_empty() || field_quoted {
        fields.push(field);
        let blank = fields.len() == 1 && fields[0].trim().is_empty() && !field_quoted;
        if !blank {
            records.push(CsvRecord {
                line: record_line,
                fields,
            });
        }
    }

    Ok(records)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_chinese_header_quotes_bom_and_crlf() {
        let csv = "\u{feff}原文,译文,分类,备注,已审核\r\n\"Magic, Wand\",\"魔法\"\"法杖\",物品,\"含逗号, 引号\",是\r\n\"Multi\nLine\",\"多\n行\",通用,,否\r\n";
        let result = import_csv_glossary(csv).unwrap();
        assert!(result.has_header);
        assert_eq!(result.delimiter, ',');
        assert_eq!(result.total_rows, 2);
        assert_eq!(result.skipped_rows, 0);
        assert_eq!(result.entries.len(), 2);
        assert_eq!(result.entries[0].source, "Magic, Wand");
        assert_eq!(result.entries[0].target, "魔法\"法杖");
        assert_eq!(result.entries[0].note, "含逗号, 引号");
        assert!(result.entries[0].approved);
        assert_eq!(result.entries[0].origin, "csv");
        assert_eq!(result.entries[1].source, "Multi\nLine");
        assert_eq!(result.entries[1].target, "多\n行");
        assert!(!result.entries[1].approved);
    }

    #[test]
    fn auto_detects_semicolon_and_headerless_extended_columns() {
        let csv = "# 注释行不导入\nMagic Wand;魔法法杖;物品;常用;yes\nMystic Ore;神秘矿石;;;no\n";
        let result = import_csv_glossary(csv).unwrap();
        assert!(!result.has_header);
        assert_eq!(result.delimiter, ';');
        assert_eq!(result.entries.len(), 2);
        assert_eq!(result.entries[0].category, "物品");
        assert_eq!(result.entries[0].note, "常用");
        assert!(result.entries[0].approved);
        assert_eq!(result.entries[1].category, "CSV 导入");
        assert!(!result.entries[1].approved);
        assert!(result
            .warnings
            .iter()
            .any(|warning| warning.contains("未检测到表头")));
    }

    #[test]
    fn detects_tab_delimiter_and_english_headers() {
        let csv = "source\ttarget\tcategory\tnote\tapproved\nIron Pickaxe\t铁镐\t物品\t\t1\n";
        let result = import_csv_glossary(csv).unwrap();
        assert!(result.has_header);
        assert_eq!(result.delimiter, '\t');
        assert_eq!(result.entries.len(), 1);
        assert_eq!(result.entries[0].source, "Iron Pickaxe");
        assert_eq!(result.entries[0].target, "铁镐");
        assert_eq!(result.entries[0].category, "物品");
        assert!(result.entries[0].approved);
    }

    #[test]
    fn skips_invalid_and_duplicate_rows_with_warnings() {
        let csv = "source,target,category\nApple,苹果,物品\napple,苹果,物品\nBanana,,物品\n";
        let result = import_csv_glossary(csv).unwrap();
        assert_eq!(result.entries.len(), 1);
        assert_eq!(result.skipped_rows, 2);
        assert!(result
            .warnings
            .iter()
            .any(|warning| warning.contains("缺少译文")));
        assert!(result
            .warnings
            .iter()
            .any(|warning| warning.contains("重复术语")));
    }

    #[test]
    fn rejects_unclosed_quotes_and_non_utf8_bytes() {
        assert!(import_csv_glossary("source,target\n\"Apple,苹果\n").is_err());
        assert!(decode_csv_bytes(&[0xFF, 0xFF, 0xFF]).is_err());
        let utf8_bom = [0xEF, 0xBB, 0xBF, b'a', b',', b'b'];
        assert_eq!(decode_csv_bytes(&utf8_bom).unwrap(), "a,b");
    }
}
