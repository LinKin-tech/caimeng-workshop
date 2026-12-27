use crate::model::{
    ApiProtocol, AppSettings, ContentKind, GlossaryEntry, ProviderKind, Skill, TranslationUnit,
};
use crate::prompts::{kind_context_hint, system_contract};
use crate::util::missing_format_tokens;
use anyhow::{anyhow, Context, Result};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TranslatedItem {
    pub id: String,
    pub target: String,
}

#[derive(Clone, Debug, Default)]
pub struct BatchResult {
    pub translations: Vec<TranslatedItem>,
    pub warnings: Vec<String>,
}

pub fn build_prompt(
    settings: &AppSettings,
    kind: ContentKind,
    skills: &[Skill],
    glossary: &[GlossaryEntry],
    batch: &[TranslationUnit],
) -> (String, String) {
    let mut system = String::new();
    system.push_str(&system_contract(settings.target_language_name()));
    system.push_str("\n\n【内容类型】\n");
    system.push_str(&format!(
        "{}\n{}\n",
        kind.plural_label(),
        kind_context_hint(kind)
    ));
    let custom = settings.prompt_for(kind);
    if !custom.trim().is_empty() {
        system.push_str("\n【译者自定义提示词】\n");
        system.push_str(custom.trim());
        system.push('\n');
    }
    let active_skills: Vec<&Skill> = skills
        .iter()
        .filter(|s| s.enabled && (s.category == kind || s.category == ContentKind::Other))
        .collect();
    if !active_skills.is_empty() {
        system.push_str("\n【已启用技能】\n");
        for skill in active_skills {
            system.push_str(&format!(
                "◆ {}：{}\n{}\n",
                skill.name,
                skill.description,
                skill.content.trim()
            ));
            system.push('\n');
        }
    }
    let glossary_block = select_glossary(glossary, batch);
    if !glossary_block.is_empty() {
        system.push_str("\n【优先术语表｜必须采用】\n");
        for entry in glossary_block {
            let note = if entry.note.trim().is_empty() {
                String::new()
            } else {
                format!("（{}）", entry.note.trim())
            };
            system.push_str(&format!(
                "{} => {}{}\n",
                entry.source.trim(),
                entry.target.trim(),
                note
            ));
        }
    }
    let items: Vec<Value> = batch
        .iter()
        .map(|u| {
            json!({
                "id": u.id,
                "key": u.key,
                "source": u.source,
                "context": u.context,
            })
        })
        .collect();
    let user = format!(
        "请翻译以下 {} 个本地化单元。注意：source 是待翻译原文，key 和 context 仅用于理解语境，不要翻译它们。\n只返回 JSON：{{\"translations\":[{{\"id\":\"...\",\"target\":\"...\"}}]}}\n\n{}",
        batch.len(),
        serde_json::to_string_pretty(&items).unwrap_or_else(|_| "[]".to_string())
    );
    (system, user)
}

fn select_glossary<'a>(
    glossary: &'a [GlossaryEntry],
    batch: &[TranslationUnit],
) -> Vec<&'a GlossaryEntry> {
    let haystack: Vec<String> = batch.iter().map(|u| u.source.to_lowercase()).collect();
    let mut picked: Vec<&GlossaryEntry> = Vec::new();
    let mut seen: HashSet<&str> = HashSet::new();
    for entry in glossary {
        let src = entry.source.trim();
        if src.is_empty() || entry.target.trim().is_empty() || !seen.insert(src) {
            continue;
        }
        let lower = src.to_lowercase();
        if haystack.iter().any(|text| text.contains(&lower)) {
            picked.push(entry);
            if picked.len() >= 80 {
                break;
            }
        }
    }
    if picked.len() < 40 {
        for entry in glossary {
            let src = entry.source.trim();
            if src.is_empty() || entry.target.trim().is_empty() || !seen.insert(src) {
                continue;
            }
            picked.push(entry);
            if picked.len() >= 40 {
                break;
            }
        }
    }
    picked
}

pub fn endpoint_url(
    _kind: ProviderKind,
    protocol: ApiProtocol,
    base_url: &str,
    model: &str,
    api_key: &str,
) -> String {
    let base = base_url.trim().trim_end_matches('/');
    match protocol {
        ApiProtocol::OpenAi => {
            if base.ends_with("/chat/completions") {
                base.to_string()
            } else {
                format!("{base}/chat/completions")
            }
        }
        ApiProtocol::Anthropic => {
            if base.ends_with("/messages") {
                base.to_string()
            } else if base.ends_with("/v1") {
                format!("{base}/messages")
            } else {
                format!("{base}/v1/messages")
            }
        }
        ApiProtocol::Gemini => {
            let key = api_key.trim();
            let path = if base.ends_with("/v1beta") {
                format!("{base}/models/{model}:generateContent")
            } else {
                format!("{base}/v1beta/models/{model}:generateContent")
            };
            if key.is_empty() {
                path
            } else {
                format!("{path}?key={key}")
            }
        }
    }
    .trim_end_matches('/')
    .to_string()
}

/// 构造各协议的平台模型列表接口地址。
/// 会容错处理用户误填的 `/chat/completions`、`/messages`、`/models` 后缀。
pub fn models_endpoint_url(protocol: ApiProtocol, base_url: &str, api_key: &str) -> String {
    let raw = base_url.trim().trim_end_matches('/');
    match protocol {
        ApiProtocol::OpenAi => {
            if raw.ends_with("/models") {
                raw.to_string()
            } else if let Some(base) = raw.strip_suffix("/chat/completions") {
                format!("{base}/models")
            } else {
                format!("{raw}/models")
            }
        }
        ApiProtocol::Anthropic => {
            if raw.ends_with("/models") {
                raw.to_string()
            } else if let Some(base) = raw.strip_suffix("/messages") {
                if base.ends_with("/v1") {
                    format!("{base}/models")
                } else {
                    format!("{base}/v1/models")
                }
            } else if raw.ends_with("/v1") {
                format!("{raw}/models")
            } else {
                format!("{raw}/v1/models")
            }
        }
        ApiProtocol::Gemini => {
            let base = raw.strip_suffix("/models").unwrap_or(raw);
            let path =
                if base.ends_with("/v1beta") || base.ends_with("/v1") || base.ends_with("/v1alpha")
                {
                    format!("{base}/models")
                } else {
                    format!("{base}/v1beta/models")
                };
            let key = api_key.trim();
            if key.is_empty() {
                path
            } else if path.contains('?') {
                format!("{path}&key={key}")
            } else {
                format!("{path}?key={key}")
            }
        }
    }
}

fn get_models_json(config: &crate::model::ProviderConfig, protocol: ApiProtocol) -> Result<Value> {
    let url = models_endpoint_url(protocol, &config.base_url, &config.api_key);
    let timeout = Duration::from_secs(config.timeout_secs.clamp(5, 30));
    let agent = ureq::AgentBuilder::new().timeout(timeout).build();
    let mut request = agent.get(&url);
    match protocol {
        ApiProtocol::OpenAi => {
            if !config.api_key.trim().is_empty() {
                request = request.set(
                    "Authorization",
                    &format!("Bearer {}", config.api_key.trim()),
                );
            }
        }
        ApiProtocol::Anthropic => {
            request = request
                .set("x-api-key", config.api_key.trim())
                .set("anthropic-version", "2023-06-01");
        }
        ApiProtocol::Gemini => {}
    }
    let response = match request.call() {
        Ok(resp) => resp,
        Err(ureq::Error::Status(code, resp)) => {
            let text = resp.into_string().unwrap_or_default();
            return Err(anyhow!(
                "平台返回 HTTP {code}：{}",
                extract_error_message(&text)
            ));
        }
        Err(err) => return Err(anyhow!("网络请求失败：{err}")),
    };
    let text = response.into_string().context("无法读取模型列表响应")?;
    serde_json::from_str::<Value>(&text).with_context(|| {
        format!(
            "模型列表接口返回的不是合法 JSON：{}",
            crate::util::truncate_chars(text.trim(), 200)
        )
    })
}

/// 解析不同协议的模型列表响应，去重并保持平台返回顺序。
pub fn parse_models_response(protocol: ApiProtocol, value: &Value) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let candidates: Vec<&Value> = if protocol == ApiProtocol::Gemini {
        ["/models", "/data"]
            .into_iter()
            .filter_map(|ptr| value.pointer(ptr).and_then(Value::as_array))
            .flatten()
            .collect()
    } else {
        let arrays: Vec<&Vec<Value>> = ["/data", "/models"]
            .into_iter()
            .filter_map(|ptr| value.pointer(ptr).and_then(Value::as_array))
            .collect();
        if arrays.is_empty() {
            value
                .as_array()
                .map(|items| items.iter().collect())
                .unwrap_or_default()
        } else {
            arrays.into_iter().flatten().collect()
        }
    };

    for item in candidates {
        let raw = match item {
            Value::String(text) => Some(text.as_str()),
            Value::Object(_) => {
                if protocol == ApiProtocol::Gemini {
                    if let Some(methods) = item
                        .get("supportedGenerationMethods")
                        .and_then(Value::as_array)
                    {
                        if !methods
                            .iter()
                            .any(|method| method.as_str() == Some("generateContent"))
                        {
                            continue;
                        }
                    }
                }
                item.get("id")
                    .or_else(|| item.get("name"))
                    .or_else(|| item.get("model"))
                    .and_then(Value::as_str)
            }
            _ => None,
        };
        let Some(raw) = raw else { continue };
        let mut name = raw.trim();
        if protocol == ApiProtocol::Gemini {
            name = name.strip_prefix("models/").unwrap_or(name);
        }
        if name.is_empty() {
            continue;
        }
        if seen.insert(name.to_string()) {
            out.push(name.to_string());
        }
    }
    out
}

/// 请求平台模型列表。只使用当前平台的 API 地址、Key 与协议，不需要模型名。
pub fn fetch_models(
    config: &crate::model::ProviderConfig,
    _kind: ProviderKind,
) -> Result<Vec<String>> {
    let protocol = config.protocol;
    if config.base_url.trim().is_empty() {
        return Err(anyhow!("请先填写 API 地址"));
    }
    if !(config.base_url.trim().starts_with("http://")
        || config.base_url.trim().starts_with("https://"))
    {
        return Err(anyhow!("API 地址需要以 http:// 或 https:// 开头"));
    }
    if !_kind.is_local() && config.api_key.trim().is_empty() {
        return Err(anyhow!("获取云端平台模型列表需要 API Key"));
    }
    let value = get_models_json(config, protocol)?;
    if let Some(err) = value.pointer("/error/message").and_then(Value::as_str) {
        return Err(anyhow!(
            "平台错误：{}",
            crate::util::truncate_chars(err, 300)
        ));
    }
    let models = parse_models_response(protocol, &value);
    if models.is_empty() {
        return Err(anyhow!(
            "平台返回了空的模型列表，请检查 API 地址、协议与 API Key，或继续手动填写模型名称"
        ));
    }
    Ok(models)
}

pub fn build_request_body(
    protocol: ApiProtocol,
    config: &crate::model::ProviderConfig,
    system: &str,
    user: &str,
) -> Value {
    let temperature = config.temperature.clamp(0.0, 2.0);
    let max_tokens = config.max_tokens.max(64);
    match protocol {
        ApiProtocol::OpenAi => json!({
            "model": config.model,
            "messages": [
                {"role": "system", "content": system},
                {"role": "user", "content": user}
            ],
            "temperature": temperature,
            "max_tokens": max_tokens,
            "stream": false
        }),
        ApiProtocol::Anthropic => json!({
            "model": config.model,
            "max_tokens": max_tokens,
            "temperature": temperature,
            "system": system,
            "messages": [{"role": "user", "content": user}]
        }),
        ApiProtocol::Gemini => json!({
            "system_instruction": {"parts": [{"text": system}]},
            "contents": [{"role": "user", "parts": [{"text": user}]}],
            "generationConfig": {
                "temperature": temperature,
                "maxOutputTokens": max_tokens
            }
        }),
    }
}

fn post_json(
    config: &crate::model::ProviderConfig,
    kind: ProviderKind,
    protocol: ApiProtocol,
    body: &Value,
) -> Result<Value> {
    let url = endpoint_url(
        kind,
        protocol,
        &config.base_url,
        config.model.trim(),
        &config.api_key,
    );
    let timeout = Duration::from_secs(config.timeout_secs.clamp(5, 900));
    let agent = ureq::AgentBuilder::new().timeout(timeout).build();
    let mut request = agent.post(&url).set("Content-Type", "application/json");
    match protocol {
        ApiProtocol::OpenAi => {
            if !config.api_key.trim().is_empty() {
                request = request.set(
                    "Authorization",
                    &format!("Bearer {}", config.api_key.trim()),
                );
            }
        }
        ApiProtocol::Anthropic => {
            request = request
                .set("x-api-key", config.api_key.trim())
                .set("anthropic-version", "2023-06-01");
        }
        ApiProtocol::Gemini => {}
    }
    let response = match request.send_json(body.clone()) {
        Ok(resp) => resp,
        Err(ureq::Error::Status(code, resp)) => {
            let text = resp.into_string().unwrap_or_default();
            return Err(anyhow!(
                "AI 平台返回 HTTP {code}：{}",
                extract_error_message(&text)
            ));
        }
        Err(err) => return Err(anyhow!("网络请求失败：{err}")),
    };
    let text = response.into_string().context("无法读取 AI 平台响应")?;
    serde_json::from_str::<Value>(&text).with_context(|| {
        format!(
            "AI 平台返回的不是合法 JSON：{}",
            crate::util::truncate_chars(text.trim(), 200)
        )
    })
}

fn extract_error_message(text: &str) -> String {
    if let Ok(value) = serde_json::from_str::<Value>(text) {
        if let Some(msg) = value.pointer("/error/message").and_then(Value::as_str) {
            return crate::util::truncate_chars(msg, 300);
        }
        if let Some(msg) = value.pointer("/message").and_then(Value::as_str) {
            return crate::util::truncate_chars(msg, 300);
        }
    }
    crate::util::truncate_chars(text.trim(), 300)
}

pub fn extract_response_text(protocol: ApiProtocol, value: &Value) -> Result<String> {
    if let Some(err) = value.pointer("/error/message").and_then(Value::as_str) {
        return Err(anyhow!(
            "AI 平台错误：{}",
            crate::util::truncate_chars(err, 300)
        ));
    }
    let text = match protocol {
        ApiProtocol::OpenAi => {
            let content = value
                .pointer("/choices/0/message/content")
                .or_else(|| value.pointer("/choices/0/text"))
                .or_else(|| value.pointer("/output_text"));
            match content {
                Some(Value::String(s)) => s.clone(),
                Some(Value::Array(parts)) => parts
                    .iter()
                    .filter_map(|p| {
                        p.get("text")
                            .and_then(Value::as_str)
                            .or_else(|| p.get("content").and_then(Value::as_str))
                    })
                    .collect::<Vec<_>>()
                    .join(""),
                _ => String::new(),
            }
        }
        ApiProtocol::Anthropic => value
            .pointer("/content")
            .and_then(Value::as_array)
            .map(|parts| {
                parts
                    .iter()
                    .filter(|p| p.get("type").and_then(Value::as_str).unwrap_or("text") == "text")
                    .filter_map(|p| p.get("text").and_then(Value::as_str))
                    .collect::<Vec<_>>()
                    .join("")
            })
            .unwrap_or_default(),
        ApiProtocol::Gemini => {
            if let Some(reason) = value
                .pointer("/promptFeedback/blockReason")
                .and_then(Value::as_str)
            {
                return Err(anyhow!("Gemini 因安全策略阻止了请求：{reason}"));
            }
            value
                .pointer("/candidates/0/content/parts")
                .and_then(Value::as_array)
                .map(|parts| {
                    parts
                        .iter()
                        .filter_map(|p| p.get("text").and_then(Value::as_str))
                        .collect::<Vec<_>>()
                        .join("")
                })
                .unwrap_or_default()
        }
    };
    if text.trim().is_empty() {
        return Err(anyhow!(
            "AI 返回内容为空，可能是模型不支持当前协议或触发了内容过滤"
        ));
    }
    Ok(text)
}

fn strip_code_fences(raw: &str) -> String {
    let trimmed = raw.trim();
    let mut body = trimmed;
    if let Some(rest) = body.strip_prefix("```") {
        let after_line = rest.find('\n').map(|i| &rest[i + 1..]).unwrap_or("");
        body = after_line;
        if let Some(end) = body.rfind("```") {
            body = &body[..end];
        }
    }
    let body = body.trim();
    if body.starts_with('{') || body.starts_with('[') {
        return body.to_string();
    }
    if let (Some(start), Some(end)) = (body.find('{'), body.rfind('}')) {
        if start < end {
            return body[start..=end].to_string();
        }
    }
    body.to_string()
}

pub fn parse_translation_payload(raw: &str) -> Result<Vec<TranslatedItem>> {
    let cleaned = strip_code_fences(raw);
    let value: Value = serde_json::from_str(&cleaned).with_context(|| {
        format!(
            "AI 译文不是合法 JSON：{}",
            crate::util::truncate_chars(&cleaned, 160)
        )
    })?;
    let mut out = Vec::new();
    if let Some(list) = value.get("translations").and_then(Value::as_array) {
        for item in list {
            let id = item.get("id").and_then(value_to_string).unwrap_or_default();
            let target = item
                .get("target")
                .or_else(|| item.get("translation"))
                .or_else(|| item.get("text"))
                .and_then(value_to_string)
                .unwrap_or_default();
            if !id.trim().is_empty() {
                out.push(TranslatedItem {
                    id: id.trim().to_string(),
                    target,
                });
            }
        }
        return Ok(out);
    }
    if let Some(list) = value.as_array() {
        for item in list {
            let id = item.get("id").and_then(value_to_string).unwrap_or_default();
            let target = item
                .get("target")
                .or_else(|| item.get("translation"))
                .or_else(|| item.get("text"))
                .and_then(value_to_string)
                .unwrap_or_default();
            if !id.trim().is_empty() {
                out.push(TranslatedItem {
                    id: id.trim().to_string(),
                    target,
                });
            }
        }
        return Ok(out);
    }
    if let Some(map) = value.as_object() {
        for (id, val) in map {
            if let Some(target) = value_to_string(val) {
                out.push(TranslatedItem {
                    id: id.clone(),
                    target,
                });
            }
        }
    }
    Ok(out)
}

fn value_to_string(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

pub fn validate_translations(batch: &[TranslationUnit], items: &[TranslatedItem]) -> BatchResult {
    let mut map: HashMap<&str, &str> = HashMap::new();
    for item in items {
        map.insert(item.id.as_str(), item.target.as_str());
    }
    let known: HashSet<&str> = batch.iter().map(|u| u.id.as_str()).collect();
    let mut warnings = Vec::new();
    for item in items {
        if !known.contains(item.id.as_str()) {
            warnings.push(format!(
                "AI 返回了未知单元 ID：{}",
                crate::util::truncate_chars(&item.id, 24)
            ));
        }
    }
    let mut translations = Vec::new();
    for unit in batch {
        let Some(raw_target) = map.get(unit.id.as_str()) else {
            warnings.push(format!(
                "AI 遗漏了单元 {}（{}）",
                crate::util::truncate_chars(&unit.key, 32),
                crate::util::truncate_chars(&unit.source, 24)
            ));
            continue;
        };
        let target = raw_target.trim();
        if target.is_empty() {
            warnings.push(format!(
                "AI 返回了空译文：{}",
                crate::util::truncate_chars(&unit.source, 32)
            ));
            continue;
        }
        let missing = missing_format_tokens(&unit.source, target);
        if !missing.is_empty() {
            warnings.push(format!(
                "译文缺少格式占位符 {}：{}",
                missing.join(" "),
                crate::util::truncate_chars(&unit.source, 24)
            ));
            continue;
        }
        translations.push(TranslatedItem {
            id: unit.id.clone(),
            target: target.to_string(),
        });
    }
    BatchResult {
        translations,
        warnings,
    }
}

fn request_completion(settings: &AppSettings, system: &str, user: &str) -> Result<String> {
    let config = &settings.provider;
    config
        .validate(settings.active_provider)
        .map_err(|e| anyhow!(e))?;
    let protocol = config.protocol;
    let body = build_request_body(protocol, config, system, user);
    let value = post_json(config, settings.active_provider, protocol, &body)?;
    extract_response_text(protocol, &value)
}

pub fn translate_batch(
    settings: &AppSettings,
    kind: ContentKind,
    skills: &[Skill],
    glossary: &[GlossaryEntry],
    batch: &[TranslationUnit],
) -> Result<BatchResult> {
    if batch.is_empty() {
        return Ok(BatchResult::default());
    }
    let (system, base_user) = build_prompt(settings, kind, skills, glossary, batch);
    let mut user = base_user.clone();
    let mut last_error: Option<anyhow::Error> = None;
    for attempt in 0..2 {
        match request_completion(settings, &system, &user) {
            Ok(text) => match parse_translation_payload(&text) {
                Ok(items) => {
                    let result = validate_translations(batch, &items);
                    if !result.translations.is_empty() || result.warnings.is_empty() {
                        return Ok(result);
                    }
                    last_error = Some(anyhow!("AI 返回的译文未通过格式校验"));
                }
                Err(err) => last_error = Some(err),
            },
            Err(err) => last_error = Some(err),
        }
        if attempt == 0 {
            user = format!(
                "{base_user}\n\n注意：上一次回复无法解析或未通过校验。请严格只返回合法 JSON 对象 {{\"translations\":[{{\"id\":\"...\",\"target\":\"...\"}}]}}，不要 Markdown 代码块，并确保 id 与输入完全一致。"
            );
        }
    }
    Err(last_error.unwrap_or_else(|| anyhow!("AI 翻译失败")))
}

pub fn test_connection(settings: &AppSettings) -> Result<String> {
    let system = "你是连接测试助手。只返回用户要求的 JSON，不要任何解释。";
    let user = "请原样返回：{\"translations\":[{\"id\":\"ping\",\"target\":\"pong\"}]}";
    let text = request_completion(settings, system, user)?;
    let items = parse_translation_payload(&text)?;
    if items
        .iter()
        .any(|i| i.id == "ping" && i.target.trim() == "pong")
    {
        Ok("连接成功，模型正确返回了测试 JSON。".to_string())
    } else {
        Ok(format!(
            "连接成功，模型返回：{}",
            crate::util::truncate_chars(text.trim(), 80)
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ProviderConfig, TextFormat, TranslationStatus};

    fn unit(id: &str, source: &str) -> TranslationUnit {
        TranslationUnit {
            id: id.to_string(),
            key: format!("key.{id}"),
            source: source.to_string(),
            target: String::new(),
            status: TranslationStatus::Pending,
            context: "test".to_string(),
            source_path: "test.json".to_string(),
            entry_path: "test.json".to_string(),
            pack_path: None,
            format: TextFormat::Json,
            span: None,
            is_archive: false,
            glossary_reused: false,
            note: String::new(),
        }
    }

    #[test]
    fn model_list_urls_are_built_per_protocol() {
        assert_eq!(
            models_endpoint_url(ApiProtocol::OpenAi, "https://api.example.com/v1/", "k"),
            "https://api.example.com/v1/models"
        );
        assert_eq!(
            models_endpoint_url(
                ApiProtocol::OpenAi,
                "https://api.example.com/v1/chat/completions",
                "k"
            ),
            "https://api.example.com/v1/models"
        );
        assert_eq!(
            models_endpoint_url(ApiProtocol::Anthropic, "https://api.anthropic.com", "k"),
            "https://api.anthropic.com/v1/models"
        );
        assert_eq!(
            models_endpoint_url(ApiProtocol::Anthropic, "https://api.anthropic.com/v1", "k"),
            "https://api.anthropic.com/v1/models"
        );
        assert_eq!(
            models_endpoint_url(
                ApiProtocol::Gemini,
                "https://generativelanguage.googleapis.com",
                "secret"
            ),
            "https://generativelanguage.googleapis.com/v1beta/models?key=secret"
        );
        assert_eq!(
            models_endpoint_url(
                ApiProtocol::Gemini,
                "https://generativelanguage.googleapis.com/v1beta/models",
                ""
            ),
            "https://generativelanguage.googleapis.com/v1beta/models"
        );
    }

    #[test]
    fn parses_model_lists_from_each_protocol() {
        let openai = json!({"object":"list","data":[{"id":"gpt-4.1-mini"},{"id":"gpt-4.1"},{"id":"gpt-4.1-mini"}]});
        assert_eq!(
            parse_models_response(ApiProtocol::OpenAi, &openai),
            vec!["gpt-4.1-mini", "gpt-4.1"]
        );
        let anthropic =
            json!({"data":[{"id":"claude-sonnet-4-20250514","type":"model"}],"has_more":false});
        assert_eq!(
            parse_models_response(ApiProtocol::Anthropic, &anthropic),
            vec!["claude-sonnet-4-20250514"]
        );
        let gemini = json!({"models":[
            {"name":"models/gemini-2.5-flash","supportedGenerationMethods":["generateContent","countTokens"]},
            {"name":"models/text-embedding-004","supportedGenerationMethods":["embedContent"]},
            {"name":"models/gemini-2.5-pro"}
        ]});
        assert_eq!(
            parse_models_response(ApiProtocol::Gemini, &gemini),
            vec!["gemini-2.5-flash", "gemini-2.5-pro"]
        );
        let bare = json!(["local-model-a", "local-model-b"]);
        assert_eq!(
            parse_models_response(ApiProtocol::OpenAi, &bare),
            vec!["local-model-a", "local-model-b"]
        );
    }

    #[test]
    fn request_bodies_match_each_protocol() {
        let mut config = ProviderConfig::for_kind(ProviderKind::Anthropic);
        config.model = "claude-test".to_string();
        let openai = build_request_body(ApiProtocol::OpenAi, &config, "sys", "usr");
        assert_eq!(openai["messages"][0]["role"], "system");
        assert_eq!(openai["messages"][1]["content"], "usr");
        let anthropic = build_request_body(ApiProtocol::Anthropic, &config, "sys", "usr");
        assert_eq!(anthropic["system"], "sys");
        assert_eq!(anthropic["messages"][0]["role"], "user");
        let gemini = build_request_body(ApiProtocol::Gemini, &config, "sys", "usr");
        assert_eq!(gemini["system_instruction"]["parts"][0]["text"], "sys");
        assert_eq!(gemini["contents"][0]["parts"][0]["text"], "usr");
    }

    #[test]
    fn endpoint_urls_are_built_per_protocol() {
        assert_eq!(
            endpoint_url(
                ProviderKind::OpenAi,
                ApiProtocol::OpenAi,
                "https://api.example.com/v1/",
                "m",
                "k"
            ),
            "https://api.example.com/v1/chat/completions"
        );
        assert_eq!(
            endpoint_url(
                ProviderKind::Anthropic,
                ApiProtocol::Anthropic,
                "https://api.anthropic.com",
                "m",
                "k"
            ),
            "https://api.anthropic.com/v1/messages"
        );
        assert_eq!(
            endpoint_url(ProviderKind::Gemini, ApiProtocol::Gemini, "https://generativelanguage.googleapis.com", "gemini-2.5-flash", "secret"),
            "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-flash:generateContent?key=secret"
        );
    }

    #[test]
    fn extracts_text_from_provider_envelopes() {
        let openai = json!({"choices":[{"message":{"content":"{\"translations\":[]}"}}]});
        assert_eq!(
            extract_response_text(ApiProtocol::OpenAi, &openai).unwrap(),
            "{\"translations\":[]}"
        );
        let anthropic =
            json!({"content":[{"type":"text","text":"hello"},{"type":"text","text":" world"}]});
        assert_eq!(
            extract_response_text(ApiProtocol::Anthropic, &anthropic).unwrap(),
            "hello world"
        );
        let gemini = json!({"candidates":[{"content":{"parts":[{"text":"a"},{"text":"b"}]}}]});
        assert_eq!(
            extract_response_text(ApiProtocol::Gemini, &gemini).unwrap(),
            "ab"
        );
    }

    #[test]
    fn parses_fenced_payload_and_validates_placeholders() {
        let raw = "```json\n{\"translations\":[{\"id\":\"a\",\"target\":\"你好 %s\"},{\"id\":\"b\",\"target\":\"缺少占位符\"},{\"id\":\"x\",\"target\":\"多余\"}]}\n```";
        let items = parse_translation_payload(raw).unwrap();
        assert_eq!(items.len(), 3);
        let batch = vec![unit("a", "Hello %s"), unit("b", "Hi %1$s")];
        let result = validate_translations(&batch, &items);
        assert_eq!(result.translations.len(), 1);
        assert_eq!(result.translations[0].target, "你好 %s");
        assert!(result.warnings.iter().any(|w| w.contains("占位符")));
        assert!(result.warnings.iter().any(|w| w.contains("未知单元")));
    }

    #[test]
    fn builds_prompt_with_skills_and_glossary() {
        let mut settings = AppSettings::default();
        settings
            .prompt_templates
            .insert("mod".into(), "自定义规则XYZ".into());
        let mut skill = Skill {
            id: "s".into(),
            name: "测试技能".into(),
            description: "desc".into(),
            category: ContentKind::Mod,
            content: "技能内容ABC".into(),
            built_in: false,
            enabled: true,
            path: String::new(),
        };
        let glossary = vec![GlossaryEntry {
            id: 1,
            source: "Netherite".into(),
            target: "下界合金".into(),
            category: "物品".into(),
            note: "官方译名".into(),
            approved: true,
            origin: "manual".into(),
            created_at: String::new(),
            updated_at: String::new(),
        }];
        let batch = vec![unit("a", "Netherite Sword")];
        let (system, user) = build_prompt(
            &settings,
            ContentKind::Mod,
            &[skill.clone()],
            &glossary,
            &batch,
        );
        assert!(system.contains("自定义规则XYZ"));
        assert!(system.contains("技能内容ABC"));
        assert!(system.contains("Netherite => 下界合金"));
        assert!(user.contains("Netherite Sword"));
        skill.enabled = false;
        let (system2, _) = build_prompt(&settings, ContentKind::Mod, &[skill], &glossary, &batch);
        assert!(!system2.contains("技能内容ABC"));
    }
}
