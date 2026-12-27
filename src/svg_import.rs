use crate::model::NewGlossaryEntry;
use crate::util::{clean_inline, has_cjk, is_probably_translatable, xml_unescape_basic};
use anyhow::{anyhow, Context, Result};
use roxmltree::{Document, Node};
use std::collections::HashSet;

#[derive(Clone, Debug)]
pub struct SvgImportResult {
    pub entries: Vec<NewGlossaryEntry>,
    pub warnings: Vec<String>,
    pub width: Option<f32>,
    pub height: Option<f32>,
}

#[derive(Clone, Debug)]
struct TextNode {
    text: String,
    x: f32,
    y: f32,
    order: usize,
}

pub fn import_svg_glossary(svg: &str, file_name: &str) -> Result<SvgImportResult> {
    let doc = Document::parse(svg).context("SVG 不是合法的 XML 文档")?;
    let root = doc.root_element();
    if !root.tag_name().name().eq_ignore_ascii_case("svg") {
        return Err(anyhow!(
            "所选文件不是 SVG（根元素为 <{}>）",
            root.tag_name().name()
        ));
    }
    let width = root.attribute("width").and_then(parse_first_number);
    let height = root.attribute("height").and_then(parse_first_number);
    let mut warnings = Vec::new();

    // 优先读取显式结构化数据：data-source / data-target 或 data-en / data-zh。
    let mut explicit = Vec::new();
    for node in root.descendants().filter(|n| n.is_element()) {
        let src = node
            .attribute("data-source")
            .or_else(|| node.attribute("data-en"))
            .or_else(|| node.attribute("data-original"));
        let tgt = node
            .attribute("data-target")
            .or_else(|| node.attribute("data-zh"))
            .or_else(|| node.attribute("data-translation"));
        if let (Some(src), Some(tgt)) = (src, tgt) {
            let src = clean_inline(&xml_unescape_basic(src));
            let tgt = clean_inline(&xml_unescape_basic(tgt));
            if !src.is_empty() && !tgt.is_empty() {
                let mut entry = NewGlossaryEntry::new(src, tgt);
                entry.category = node
                    .attribute("data-category")
                    .unwrap_or("SVG 导入")
                    .trim()
                    .to_string();
                entry.note = node
                    .attribute("data-note")
                    .map(|s| s.trim().to_string())
                    .unwrap_or_else(|| format!("从 {file_name} 导入"));
                entry.origin = "svg".to_string();
                explicit.push(entry);
            }
        }
    }
    if !explicit.is_empty() {
        dedupe(&mut explicit);
        return Ok(SvgImportResult {
            entries: explicit,
            warnings,
            width,
            height,
        });
    }

    // 回退到布局解析：按 y 分行、按 x 排序，左侧原文 / 右侧译文。
    let mut texts = Vec::new();
    let mut order = 0usize;
    for node in root
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("text"))
    {
        let raw = collect_text(node);
        let text = clean_inline(&xml_unescape_basic(&raw));
        if text.is_empty() {
            continue;
        }
        let x = node
            .attribute("x")
            .and_then(parse_first_number)
            .or_else(|| node.attribute("transform").and_then(parse_translate))
            .unwrap_or(0.0);
        let y = node
            .attribute("y")
            .and_then(parse_first_number)
            .or_else(|| node.attribute("transform").and_then(parse_translate_y))
            .unwrap_or(order as f32 * 20.0);
        texts.push(TextNode { text, x, y, order });
        order += 1;
    }
    if texts.is_empty() {
        return Err(anyhow!(
            "SVG 中没有找到可导入的术语：请使用 <text data-source=\"英文\" data-target=\"中文\">，或按行排列原文与译文文本"
        ));
    }

    // 显式 data-role 的 tspan/text 也支持。
    let mut entries = Vec::new();
    let row_tolerance = 4.0_f32.max((height.unwrap_or(600.0) / 120.0).min(12.0));
    let mut rows: Vec<Vec<TextNode>> = Vec::new();
    for node in texts.into_iter() {
        if let Some(last_row) = rows.last_mut() {
            let row_y = last_row[0].y;
            if (row_y - node.y).abs() <= row_tolerance {
                last_row.push(node);
                continue;
            }
        }
        rows.push(vec![node]);
    }

    let mut used_alternating = false;
    for mut row in rows {
        row.sort_by(|a, b| {
            a.x.partial_cmp(&b.x)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.order.cmp(&b.order))
        });
        if row.len() >= 2 {
            // 同一行按列两两配对：英文 → 中文。
            let mut i = 0usize;
            while i + 1 < row.len() {
                let left = &row[i];
                let right = &row[i + 1];
                if is_probably_translatable(&left.text)
                    && (has_cjk(&right.text) || !is_probably_translatable(&right.text))
                {
                    let mut entry = NewGlossaryEntry::new(left.text.clone(), right.text.clone());
                    entry.category = "SVG 导入".to_string();
                    entry.note = format!("从 {file_name} 按表格行导入");
                    entry.origin = "svg".to_string();
                    entries.push(entry);
                } else if is_probably_translatable(&right.text) && has_cjk(&left.text) {
                    // 少数从右向左排版的表格。
                    let mut entry = NewGlossaryEntry::new(right.text.clone(), left.text.clone());
                    entry.category = "SVG 导入".to_string();
                    entry.note = format!("从 {file_name} 按表格行导入（反向列）");
                    entry.origin = "svg".to_string();
                    entries.push(entry);
                }
                i += 2;
            }
        } else {
            // 单列逐行排列：英文行后紧跟中文行。
            if is_probably_translatable(&row[0].text) {
                used_alternating = true;
            }
        }
    }

    if entries.is_empty() && used_alternating {
        let mut ordered = collect_text_nodes(root);
        ordered.sort_by(|a, b| {
            a.y.partial_cmp(&b.y)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.order.cmp(&b.order))
        });
        let mut pending_source: Option<String> = None;
        for node in ordered {
            if pending_source.is_none() {
                if is_probably_translatable(&node.text) {
                    pending_source = Some(node.text);
                }
            } else if has_cjk(&node.text) {
                let source = pending_source.take().unwrap();
                let mut entry = NewGlossaryEntry::new(source, node.text);
                entry.category = "SVG 导入".to_string();
                entry.note = format!("从 {file_name} 按相邻文本行导入");
                entry.origin = "svg".to_string();
                entries.push(entry);
            } else if is_probably_translatable(&node.text) {
                pending_source = Some(node.text);
            }
        }
    }

    dedupe(&mut entries);
    if entries.is_empty() {
        warnings.push("识别到了 SVG 文本，但没有发现符合“英文原文 → 中文译文”的配对。".to_string());
    }
    Ok(SvgImportResult {
        entries,
        warnings,
        width,
        height,
    })
}

fn collect_text_nodes(root: Node<'_, '_>) -> Vec<TextNode> {
    let mut texts = Vec::new();
    let mut order = 0usize;
    for node in root
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("text"))
    {
        let text = clean_inline(&xml_unescape_basic(&collect_text(node)));
        if text.is_empty() {
            continue;
        }
        let x = node
            .attribute("x")
            .and_then(parse_first_number)
            .unwrap_or(0.0);
        let y = node
            .attribute("y")
            .and_then(parse_first_number)
            .unwrap_or(order as f32 * 20.0);
        texts.push(TextNode { text, x, y, order });
        order += 1;
    }
    texts
}

fn collect_text(node: Node<'_, '_>) -> String {
    let mut out = String::new();
    for child in node.descendants() {
        if child.is_text() {
            if let Some(t) = child.text() {
                out.push_str(t);
            }
        } else if child.is_element() && child.tag_name().name().eq_ignore_ascii_case("tspan") {
            if let Some(dx) = child.attribute("dx") {
                if dx.trim() != "0" && !out.ends_with(' ') {
                    out.push(' ');
                }
            }
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn parse_first_number(value: &str) -> Option<f32> {
    let cleaned = value.trim().trim_end_matches("px").trim_end_matches("pt");
    let first = cleaned
        .split(|c: char| c == ',' || c.is_whitespace())
        .next()?;
    first.parse::<f32>().ok()
}

fn parse_translate(transform: &str) -> Option<f32> {
    parse_translate_pair(transform).map(|(x, _)| x)
}

fn parse_translate_y(transform: &str) -> Option<f32> {
    parse_translate_pair(transform).map(|(_, y)| y)
}

fn parse_translate_pair(transform: &str) -> Option<(f32, f32)> {
    let start = transform.find("translate(")? + "translate(".len();
    let end = transform[start..].find(')')? + start;
    let inner = &transform[start..end];
    let mut parts = inner
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|s| !s.is_empty());
    let x = parts.next()?.parse::<f32>().ok()?;
    let y = parts
        .next()
        .and_then(|s| s.parse::<f32>().ok())
        .unwrap_or(0.0);
    Some((x, y))
}

fn dedupe(entries: &mut Vec<NewGlossaryEntry>) {
    let mut seen = HashSet::new();
    entries.retain(|e| seen.insert((e.source.trim().to_lowercase(), e.target.trim().to_string())));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_explicit_data_attributes() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="400" height="200">
            <g data-source="Redstone" data-target="红石" data-category="物品"></g>
            <text data-en="Diamond Pickaxe" data-zh="钻石镐" x="10" y="20"></text>
        </svg>"#;
        let res = import_svg_glossary(svg, "terms.svg").unwrap();
        assert_eq!(res.entries.len(), 2);
        assert_eq!(res.entries[0].source, "Redstone");
        assert_eq!(res.entries[0].target, "红石");
        assert_eq!(res.entries[1].category, "SVG 导入");
    }

    #[test]
    fn pairs_table_rows_by_coordinates() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="600" height="300">
            <text x="20" y="40">Diamond Pickaxe</text><text x="300" y="41">钻石镐</text>
            <text x="20" y="80">Nether Portal</text><text x="300" y="80">下界传送门</text>
        </svg>"#;
        let res = import_svg_glossary(svg, "table.svg").unwrap();
        assert_eq!(res.entries.len(), 2);
        assert_eq!(res.entries[0].source, "Diamond Pickaxe");
        assert_eq!(res.entries[0].target, "钻石镐");
        assert_eq!(res.entries[1].source, "Nether Portal");
        assert_eq!(res.entries[1].target, "下界传送门");
    }

    #[test]
    fn pairs_alternating_lines() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="300" height="200">
            <text x="10" y="20">Shulker Box</text>
            <text x="10" y="44">潜影盒</text>
            <text x="10" y="80">Ender Pearl</text>
            <text x="10" y="104">末影珍珠</text>
        </svg>"#;
        let res = import_svg_glossary(svg, "lines.svg").unwrap();
        assert_eq!(res.entries.len(), 2);
        assert_eq!(res.entries[1].target, "末影珍珠");
    }

    #[test]
    fn rejects_non_svg() {
        assert!(import_svg_glossary("<html></html>", "x.svg").is_err());
        assert!(import_svg_glossary("not xml", "x.svg").is_err());
    }
}
