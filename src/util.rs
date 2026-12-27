use regex::Regex;
use sha2::{Digest, Sha256};
use std::path::Path;
use std::sync::OnceLock;

pub fn sha256_hex(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    format!("{:x}", hasher.finalize())
}

pub fn stable_id(parts: &[&str]) -> String {
    let mut hasher = Sha256::new();
    for part in parts {
        hasher.update(part.as_bytes());
        hasher.update([0u8]);
    }
    let digest = format!("{:x}", hasher.finalize());
    digest[..16].to_string()
}

pub fn normalize_rel_path(path: &Path) -> String {
    path.to_string_lossy()
        .replace('\\', "/")
        .trim_start_matches("./")
        .to_string()
}

pub fn clean_inline(text: &str) -> String {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .trim()
        .to_string()
}

pub fn truncate_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_string()
    } else {
        let mut out: String = text.chars().take(max.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

pub fn strip_color_codes(text: &str) -> String {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"[§&][0-9a-fk-orA-FK-OR]").unwrap());
    re.replace_all(text, "").to_string()
}

pub fn has_cjk(text: &str) -> bool {
    text.chars().any(|c| {
        matches!(
            c as u32,
            0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0x3040..=0x30FF | 0xAC00..=0xD7AF
        )
    })
}

fn cjk_ratio(text: &str) -> f32 {
    let mut letters = 0usize;
    let mut cjk = 0usize;
    for c in text.chars() {
        if c.is_alphabetic() {
            letters += 1;
            if has_cjk(&c.to_string()) {
                cjk += 1;
            }
        }
    }
    if letters == 0 {
        0.0
    } else {
        cjk as f32 / letters as f32
    }
}

/// 保守判断一段字符串是否值得送去翻译，过滤 ID、代码、URL 和已是中文的文本。
pub fn is_probably_translatable(input: &str) -> bool {
    let text = input.trim();
    if text.len() < 2 || text.chars().count() > 5000 {
        return false;
    }
    let stripped = strip_color_codes(text);
    let stripped = stripped.trim();
    if stripped.is_empty() {
        return false;
    }
    if cjk_ratio(stripped) >= 0.35 {
        return false;
    }
    let ascii_letters = stripped.chars().filter(|c| c.is_ascii_alphabetic()).count();
    if ascii_letters < 2 {
        return false;
    }
    let lower = stripped.to_ascii_lowercase();
    const CODE_WORDS: &[&str] = &[
        "true",
        "false",
        "null",
        "undefined",
        "function",
        "return",
        "const",
        "let",
        "var",
        "if",
        "else",
        "for",
        "while",
        "switch",
        "case",
        "break",
        "continue",
        "import",
        "export",
        "class",
        "extends",
        "new",
        "this",
        "typeof",
        "instanceof",
        "await",
        "async",
        "yield",
        "nan",
        "infinity",
    ];
    if CODE_WORDS.contains(&lower.as_str()) {
        return false;
    }
    if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("data:") {
        return false;
    }
    if lower.starts_with("minecraft:") || lower.starts_with("forge:") || lower.starts_with("c:") {
        return false;
    }
    if lower.starts_with('/') && !lower.contains(' ') {
        return false;
    }
    // 单个标识符式字符串：小写 + 下划线/冒号/斜杠/点，通常不是玩家可见文本。
    if stripped.contains('_') && !stripped.contains(char::is_whitespace) {
        return false;
    }
    if (stripped.contains(':') || stripped.contains('/') || stripped.contains('\\'))
        && !stripped.contains(char::is_whitespace)
    {
        return false;
    }
    if stripped.matches('.').count() >= 2 && !stripped.contains(char::is_whitespace) {
        return false;
    }
    if !stripped.contains(char::is_whitespace) {
        // 纯小写无空格的内部标识；但全大写常量或带数字的短 ID 也跳过。
        if lower == stripped && stripped.len() <= 24 && !stripped.contains('-') {
            return false;
        }
        if stripped.starts_with('$') || stripped.starts_with('@') || stripped.starts_with('#') {
            return false;
        }
    }
    // 至少包含一个字母单词。
    static WORD_RE: OnceLock<Regex> = OnceLock::new();
    let re = WORD_RE.get_or_init(|| Regex::new(r"[A-Za-z]{2,}").unwrap());
    if !re.is_match(stripped) {
        return false;
    }
    // 看起来像文件路径或资源位置。
    static PATH_RE: OnceLock<Regex> = OnceLock::new();
    let path_re =
        PATH_RE.get_or_init(|| Regex::new(r"^[A-Za-z0-9_.-]+(/[A-Za-z0-9_.-]+)+$").unwrap());
    if path_re.is_match(stripped) {
        return false;
    }
    true
}

/// 提取所有需要严格保留的格式 token，用于自动校验译文是否漏掉占位符。
pub fn format_tokens(input: &str) -> Vec<String> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(
            r"\$\{[^}]+\}|\{[A-Za-z0-9_.:-]+\}|%[0-9$+\-.#]*[A-Za-z%]|§[0-9A-FK-ORa-fk-or]|&[0-9A-FK-ORa-fk-or]|\\[nrt]|<[^>]{1,24}>",
        )
        .unwrap()
    });
    let mut tokens: Vec<String> = re
        .find_iter(input)
        .map(|m| m.as_str().to_string())
        .collect();
    tokens.sort();
    tokens.dedup();
    tokens
}

pub fn missing_format_tokens(source: &str, target: &str) -> Vec<String> {
    format_tokens(source)
        .into_iter()
        .filter(|token| !target.contains(token))
        .collect()
}

pub fn escape_json_content(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

pub fn escape_double_quoted(text: &str) -> String {
    escape_json_content(text)
}

pub fn escape_js_double_quoted(text: &str) -> String {
    escape_json_content(text).replace("</", "<\\/")
}

pub fn decode_text_bytes(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(&bytes[3..]).to_string();
    }
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let u16s: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
            .collect();
        return String::from_utf16_lossy(&u16s);
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        let u16s: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|b| u16::from_be_bytes([b[0], b[1]]))
            .collect();
        return String::from_utf16_lossy(&u16s);
    }
    String::from_utf8_lossy(bytes).to_string()
}

pub fn xml_unescape_basic(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

pub fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{} {}", bytes, UNITS[unit])
    } else {
        format!("{:.1} {}", value, UNITS[unit])
    }
}

pub fn mc_pack_format(version: &str) -> u32 {
    let v = version.trim().trim_end_matches('+');
    if v == "自动检测" || v.is_empty() {
        return 34;
    }
    let parts: Vec<u32> = v.split('.').filter_map(|p| p.parse::<u32>().ok()).collect();
    if parts.len() < 2 {
        return 34;
    }
    match (parts[0], parts[1], parts.get(2).copied().unwrap_or(0)) {
        (1, 12, _) => 3,
        (1, 13, _) => 4,
        (1, 14, _) => 4,
        (1, 15, _) => 5,
        (1, 16, 0) | (1, 16, 1) => 5,
        (1, 16, _) => 6,
        (1, 17, _) => 7,
        (1, 18, _) => 8,
        (1, 19, 0) | (1, 19, 1) | (1, 19, 2) => 9,
        (1, 19, 3) => 12,
        (1, 19, _) => 13,
        (1, 20, 0) | (1, 20, 1) => 15,
        (1, 20, 2) => 18,
        (1, 20, 3) | (1, 20, 4) => 22,
        (1, 20, _) => 32,
        (1, 21, 0) | (1, 21, 1) => 34,
        (1, 21, 2) | (1, 21, 3) => 42,
        (1, 21, 4) => 46,
        (1, 21, 5) => 55,
        (1, 21, 6) => 63,
        (1, 21, 7) | (1, 21, 8) => 64,
        (1, 21, _) => 64,
        _ if parts[0] > 1 || (parts[0] == 1 && parts[1] > 21) => 64,
        _ => 3,
    }
}

pub fn parse_version_from_text(text: &str) -> Option<String> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(r"(?i)(?:minecraft|mc|game)[^\n\r]{0,16}?(\d+\.\d+(?:\.\d+)?)").unwrap()
    });
    if let Some(caps) = re.captures(text) {
        return Some(caps[1].to_string());
    }
    static RE2: OnceLock<Regex> = OnceLock::new();
    let re2 = RE2.get_or_init(|| {
        Regex::new(r"\b(1\.(?:12\.2|16\.5|18\.2|19\.[234]|20\.\d+|21\.\d+))\b").unwrap()
    });
    re2.captures(text).map(|c| c[1].to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_identifiers_and_keeps_player_text() {
        assert!(is_probably_translatable("Diamond Pickaxe"));
        assert!(is_probably_translatable("Welcome to the Nether!"));
        assert!(!is_probably_translatable("minecraft:diamond_pickaxe"));
        assert!(!is_probably_translatable("diamond_pickaxe"));
        assert!(!is_probably_translatable("true"));
        assert!(!is_probably_translatable("https://example.com/a/b"));
        assert!(!is_probably_translatable("已经是中文"));
        assert!(!is_probably_translatable("12345"));
    }

    #[test]
    fn format_tokens_are_checked() {
        let src = "Hello %1$s, press §a[Enter] to get {count} items\\n";
        let tokens = format_tokens(src);
        assert!(tokens.contains(&"%1$s".to_string()));
        assert!(tokens.contains(&"§a".to_string()));
        assert!(tokens.contains(&"{count}".to_string()));
        let missing = missing_format_tokens(src, "你好 %1$s，按 §a[Enter] 获取物品");
        assert!(missing.contains(&"{count}".to_string()));
    }

    #[test]
    fn pack_formats_cover_old_and_new_versions() {
        assert_eq!(mc_pack_format("1.12.2"), 3);
        assert_eq!(mc_pack_format("1.20.1"), 15);
        assert_eq!(mc_pack_format("1.21.1"), 34);
        assert_eq!(mc_pack_format("1.21.8+"), 64);
        assert_eq!(mc_pack_format("自动检测"), 34);
    }

    #[test]
    fn decodes_bom_encodings() {
        assert_eq!(decode_text_bytes(&[0xEF, 0xBB, 0xBF, b'h', b'i']), "hi");
        assert_eq!(decode_text_bytes(&[0xFF, 0xFE, b'h', 0, b'i', 0]), "hi");
    }
}
