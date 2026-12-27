use crate::util::is_probably_translatable;

#[derive(Clone, Debug)]
pub struct RawStringUnit {
    pub key: String,
    pub source: String,
    /// 字节区间，包含原始引号。
    pub start: usize,
    pub end: usize,
}

const QUEST_FIELDS: &[&str] = &[
    "title",
    "subtitle",
    "description",
    "text",
    "name",
    "lore",
    "hover",
    "tooltip",
    "message",
    "messages",
    "summary",
    "note",
    "hint",
    "objective",
    "completion",
    "reward_text",
    "quest_desc",
    "quest_text",
    "desc",
    "chapter_title",
    "quest_title",
    "display",
    "display_name",
    "custom_name",
    "prompt",
    "label",
    "list",
];

pub fn is_quest_text_field(key: &str) -> bool {
    let last = key
        .rsplit('.')
        .next()
        .unwrap_or(key)
        .split('[')
        .next()
        .unwrap_or(key)
        .to_ascii_lowercase();
    QUEST_FIELDS.iter().any(|f| *f == last)
}

/// 从 FTB Quests 等使用的 SNBT 文本中提取自然语言字符串字段，并保留字面量字节区间。
pub fn extract_snbt_strings(text: &str, only_quest_fields: bool) -> Vec<RawStringUnit> {
    let tokens = lex_snbt_like(text, true, true);
    extract_values_from_tokens(text, &tokens, only_quest_fields)
}

/// 从 JSON 中提取字符串值，并保留原始字面量区间。用于任务书 JSON 和 KubeJS JSON。
pub fn extract_json_strings(text: &str, only_quest_fields: bool) -> Vec<RawStringUnit> {
    let tokens = lex_snbt_like(text, false, false);
    extract_values_from_tokens(text, &tokens, only_quest_fields)
}

#[derive(Clone, Debug, PartialEq)]
enum TokKind {
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Colon,
    Comma,
    Quoted(String),
    Bare(String),
}

#[derive(Clone, Debug)]
struct Tok {
    kind: TokKind,
    start: usize,
    end: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum FrameKind {
    Object,
    Array,
}

#[derive(Clone, Debug)]
struct Frame {
    kind: FrameKind,
    current_key: Option<String>,
    inherited_key: Option<String>,
    array_index: usize,
}

fn extract_values_from_tokens(
    text: &str,
    tokens: &[Tok],
    only_quest_fields: bool,
) -> Vec<RawStringUnit> {
    let mut out = Vec::new();
    let mut frames = vec![Frame {
        kind: FrameKind::Object,
        current_key: None,
        inherited_key: None,
        array_index: 0,
    }];
    let mut i = 0usize;
    while i < tokens.len() {
        let tok = &tokens[i];
        match &tok.kind {
            TokKind::LBrace => {
                let inherited = frames.last().and_then(|f| {
                    if f.kind == FrameKind::Object {
                        f.current_key.clone()
                    } else {
                        f.inherited_key.clone()
                    }
                });
                frames.push(Frame {
                    kind: FrameKind::Object,
                    current_key: None,
                    inherited_key: inherited,
                    array_index: 0,
                });
            }
            TokKind::RBrace | TokKind::RBracket => {
                if frames.len() > 1 {
                    frames.pop();
                }
            }
            TokKind::LBracket => {
                let inherited = frames.last().and_then(|f| {
                    if f.kind == FrameKind::Object {
                        f.current_key.clone()
                    } else {
                        f.inherited_key.clone()
                    }
                });
                frames.push(Frame {
                    kind: FrameKind::Array,
                    current_key: None,
                    inherited_key: inherited,
                    array_index: 0,
                });
            }
            TokKind::Colon | TokKind::Comma => {}
            TokKind::Quoted(value) => {
                let next_is_colon = tokens
                    .get(i + 1)
                    .map(|t| matches!(t.kind, TokKind::Colon))
                    .unwrap_or(false);
                if next_is_colon {
                    if let Some(frame) = frames.last_mut() {
                        frame.current_key = Some(value.clone());
                    }
                } else {
                    let prev_is_colon = i > 0 && matches!(tokens[i - 1].kind, TokKind::Colon);
                    let in_array = frames
                        .last()
                        .map(|f| f.kind == FrameKind::Array)
                        .unwrap_or(false);
                    if prev_is_colon || in_array {
                        let array_index = frames.last().map(|f| f.array_index).unwrap_or(0);
                        let key_path = build_key_path(&frames, in_array, array_index);
                        let field_name = frames
                            .iter()
                            .rev()
                            .find_map(|f| {
                                if f.kind == FrameKind::Array {
                                    f.inherited_key.clone()
                                } else {
                                    f.current_key.clone()
                                }
                            })
                            .unwrap_or_default();
                        if in_array {
                            if let Some(frame) = frames.last_mut() {
                                frame.array_index += 1;
                            }
                        }
                        if (!only_quest_fields || is_quest_text_field(&field_name))
                            && is_probably_translatable(value)
                        {
                            let _ = text;
                            out.push(RawStringUnit {
                                key: key_path,
                                source: value.clone(),
                                start: tok.start,
                                end: tok.end,
                            });
                        }
                    }
                }
            }
            TokKind::Bare(value) => {
                let next_is_colon = tokens
                    .get(i + 1)
                    .map(|t| matches!(t.kind, TokKind::Colon))
                    .unwrap_or(false);
                if next_is_colon {
                    if let Some(frame) = frames.last_mut() {
                        if frame.kind == FrameKind::Object {
                            frame.current_key = Some(value.clone());
                        }
                    }
                }
            }
        }
        i += 1;
    }
    out
}

fn build_key_path(frames: &[Frame], in_array: bool, array_index: usize) -> String {
    let mut parts: Vec<String> = Vec::new();
    for frame in frames {
        match frame.kind {
            FrameKind::Object => {
                if let Some(key) = &frame.current_key {
                    if parts.last().map(|p| p.as_str()) != Some(key.as_str()) {
                        parts.push(key.clone());
                    }
                }
            }
            FrameKind::Array => {
                let key = frame
                    .inherited_key
                    .clone()
                    .or_else(|| parts.last().cloned())
                    .unwrap_or_else(|| "item".to_string());
                if parts.last().map(|p| p.as_str()) != Some(key.as_str()) {
                    parts.push(key);
                }
            }
        }
    }
    let mut path = parts.join(".");
    if in_array {
        path.push_str(&format!("[{array_index}]"));
    }
    if path.is_empty() {
        "value".to_string()
    } else {
        path
    }
}

fn lex_snbt_like(text: &str, allow_single: bool, allow_bare_keys: bool) -> Vec<Tok> {
    let bytes = text.as_bytes();
    let mut tokens = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b == b'#' && allow_bare_keys {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        let single_punct = match b {
            b'{' => Some(TokKind::LBrace),
            b'}' => Some(TokKind::RBrace),
            b'[' => Some(TokKind::LBracket),
            b']' => Some(TokKind::RBracket),
            b':' | b'=' => Some(TokKind::Colon),
            b',' | b';' => Some(TokKind::Comma),
            _ => None,
        };
        if let Some(kind) = single_punct {
            tokens.push(Tok {
                kind,
                start: i,
                end: i + 1,
            });
            i += 1;
            continue;
        }
        if b == b'"' || (allow_single && b == b'\'') {
            let quote = b;
            let (decoded, end) = parse_quoted(text, i, quote);
            tokens.push(Tok {
                kind: TokKind::Quoted(decoded),
                start: i,
                end,
            });
            i = end;
            continue;
        }
        // 未加引号的裸值/键：数字、布尔、SNBT 的简单 key。
        let start = i;
        while i < bytes.len() {
            let c = bytes[i];
            if c.is_ascii_whitespace()
                || matches!(c, b'{' | b'}' | b'[' | b']' | b':' | b'=' | b',' | b';')
            {
                break;
            }
            i += 1;
        }
        if i > start {
            let raw = &text[start..i];
            tokens.push(Tok {
                kind: TokKind::Bare(raw.to_string()),
                start,
                end: i,
            });
        } else {
            i += 1;
        }
    }
    tokens
}

/// 解析带引号的字面量，返回 (解码后的文本, 结束字节偏移[不含])。
fn parse_quoted(text: &str, start: usize, quote: u8) -> (String, usize) {
    let mut out = String::new();
    let mut chars = text[start + 1..].char_indices().peekable();
    let base = start + 1;
    while let Some((rel, ch)) = chars.next() {
        let pos = base + rel;
        if ch as u32 == quote as u32 {
            return (out, pos + 1);
        }
        if ch == '\\' {
            if let Some((_, esc)) = chars.next() {
                match esc {
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    'b' => out.push('\u{0008}'),
                    'f' => out.push('\u{000c}'),
                    '\\' => out.push('\\'),
                    '"' => out.push('"'),
                    '\'' => out.push('\''),
                    'u' => {
                        let mut hex = String::new();
                        for _ in 0..4 {
                            if let Some((_, h)) = chars.next() {
                                hex.push(h);
                            }
                        }
                        if let Ok(code) = u32::from_str_radix(&hex, 16) {
                            if let Some(decoded) = char::from_u32(code) {
                                out.push(decoded);
                            }
                        }
                    }
                    other => {
                        out.push('\\');
                        out.push(other);
                    }
                }
            }
            continue;
        }
        // 保留原始 Unicode 字符。
        let _ = pos;
        out.push(ch);
    }
    (out, text.len())
}

/// 扫描 JavaScript / TypeScript / KubeJS 脚本中的字符串字面量，跳过注释与正则字面量。
pub fn extract_js_strings(text: &str) -> Vec<RawStringUnit> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    let mut prev_significant: Option<u8> = None;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'/' && i + 1 < bytes.len() {
            if bytes[i + 1] == b'/' {
                i += 2;
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            if bytes[i + 1] == b'*' {
                i += 2;
                while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                    i += 1;
                }
                i = (i + 2).min(bytes.len());
                continue;
            }
            if matches!(
                prev_significant,
                None | Some(b'=')
                    | Some(b'(')
                    | Some(b',')
                    | Some(b':')
                    | Some(b'[')
                    | Some(b'!')
                    | Some(b'?')
                    | Some(b'&')
                    | Some(b'|')
                    | Some(b';')
            ) {
                // 跳过正则字面量，避免把正则里的引号当成字符串。
                i += 1;
                let mut in_class = false;
                while i < bytes.len() {
                    match bytes[i] {
                        b'\\' => i += 2,
                        b'[' => {
                            in_class = true;
                            i += 1;
                        }
                        b']' => {
                            in_class = false;
                            i += 1;
                        }
                        b'/' if !in_class => {
                            i += 1;
                            break;
                        }
                        b'\n' => break,
                        _ => i += 1,
                    }
                }
                prev_significant = Some(b'/');
                continue;
            }
        }
        if b == b'\'' || b == b'"' || b == b'`' {
            let quote = b;
            let (decoded, end) = parse_quoted(text, i, quote);
            let raw = &text[i..end.min(text.len())];
            let has_interpolation = quote == b'`' && raw.contains("${");
            if !has_interpolation && is_probably_translatable(&decoded) {
                let (line, col) = line_col(text, i);
                out.push(RawStringUnit {
                    key: format!("L{line}:C{col}"),
                    source: decoded,
                    start: i,
                    end,
                });
            }
            i = end;
            prev_significant = Some(quote);
            continue;
        }
        if !b.is_ascii_whitespace() {
            prev_significant = Some(b);
        }
        i += 1;
    }
    out
}

fn line_col(text: &str, pos: usize) -> (usize, usize) {
    let before = &text[..pos.min(text.len())];
    let line = before.bytes().filter(|b| *b == b'\n').count() + 1;
    let col = before
        .rsplit('\n')
        .next()
        .map(|s| s.chars().count() + 1)
        .unwrap_or(1);
    (line, col)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snbt_extracts_only_quest_text_fields_with_spans() {
        let snbt = r#"{
            id: "abc123"
            title: "The First Night"
            icon: "minecraft:oak_log"
            description: [
                "Build a shelter before dusk."
                "Keep your fire burning."
            ]
            tasks: [{ id: "t1", type: "item", item: "minecraft:oak_log" }]
        }"#;
        let units = extract_snbt_strings(snbt, true);
        assert_eq!(units.len(), 3);
        assert_eq!(units[0].source, "The First Night");
        assert_eq!(units[1].source, "Build a shelter before dusk.");
        assert_eq!(units[2].source, "Keep your fire burning.");
        let span = &snbt[units[0].start..units[0].end];
        assert_eq!(span, "\"The First Night\"");
        assert!(units[0].key.contains("title"));
        assert!(units[1].key.contains("description"));
    }

    #[test]
    fn json_extracts_values_and_ignores_keys() {
        let json = r#"{"id":"quest_1","title":"A New Dawn","nested":{"description":"Explore the world"},"list":["One","Two"]}"#;
        let units = extract_json_strings(json, true);
        assert_eq!(units.len(), 4);
        assert_eq!(units[0].source, "A New Dawn");
        assert_eq!(units[1].source, "Explore the world");
        assert_eq!(&json[units[0].start..units[0].end], "\"A New Dawn\"");
    }

    #[test]
    fn js_skips_comments_regex_and_interpolation() {
        let js = r#"
            // "not this"
            const re = /"also-not"/g;
            Player.tell("Welcome, traveler!");
            const id = "minecraft:diamond_sword";
            const name = `Hello ${player.name}`;
            /* "hidden" */
            console.log('Second message');
        "#;
        let units = extract_js_strings(js);
        let sources: Vec<&str> = units.iter().map(|u| u.source.as_str()).collect();
        assert!(sources.contains(&"Welcome, traveler!"));
        assert!(sources.contains(&"Second message"));
        assert!(!sources
            .iter()
            .any(|s| s.contains("not this") || s.contains("hidden")));
        assert!(!sources.iter().any(|s| s.contains("minecraft:")));
        assert!(!sources.iter().any(|s| s.contains("player.name")));
    }

    #[test]
    fn handles_escaped_quotes() {
        let text = r#"title: "Say \"hello\" to the world""#;
        let units = extract_snbt_strings(text, true);
        assert_eq!(units.len(), 1);
        assert_eq!(units[0].source, "Say \"hello\" to the world");
    }
}
