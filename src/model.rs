use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub const APP_NAME: &str = "彩梦汉化工坊";
pub const APP_VERSION: &str = "v1.3.1";
pub const APP_TAGLINE: &str = "Minecraft 整合包汉化工作台";

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ContentKind {
    Mod,
    ResourcePack,
    ShaderPack,
    QuestBook,
    KubeJs,
    Plugin,
    Other,
}

impl ContentKind {
    pub const ALL: [ContentKind; 7] = [
        ContentKind::Mod,
        ContentKind::ResourcePack,
        ContentKind::ShaderPack,
        ContentKind::QuestBook,
        ContentKind::KubeJs,
        ContentKind::Plugin,
        ContentKind::Other,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ContentKind::Mod => "模组",
            ContentKind::ResourcePack => "资源包",
            ContentKind::ShaderPack => "光影包",
            ContentKind::QuestBook => "任务书",
            ContentKind::KubeJs => "KubeJS 脚本",
            ContentKind::Plugin => "服务端插件",
            ContentKind::Other => "其他文本",
        }
    }

    pub fn plural_label(self) -> &'static str {
        match self {
            ContentKind::Mod => "模组",
            ContentKind::ResourcePack => "资源包",
            ContentKind::ShaderPack => "光影包",
            ContentKind::QuestBook => "任务书",
            ContentKind::KubeJs => "KubeJS",
            ContentKind::Plugin => "服务端插件",
            ContentKind::Other => "其他内容",
        }
    }

    pub fn glyph(self) -> &'static str {
        match self {
            ContentKind::Mod => "◆",
            ContentKind::ResourcePack => "▧",
            ContentKind::ShaderPack => "✦",
            ContentKind::QuestBook => "▤",
            ContentKind::KubeJs => "⌘",
            ContentKind::Plugin => "⬡",
            ContentKind::Other => "◇",
        }
    }

    pub fn prompt_key(self) -> &'static str {
        match self {
            ContentKind::Mod => "mod",
            ContentKind::ResourcePack => "resourcepack",
            ContentKind::ShaderPack => "shaderpack",
            ContentKind::QuestBook => "questbook",
            ContentKind::KubeJs => "kubejs",
            ContentKind::Plugin => "plugin",
            ContentKind::Other => "other",
        }
    }

    pub fn from_prompt_key(key: &str) -> Option<ContentKind> {
        ContentKind::ALL.into_iter().find(|k| k.prompt_key() == key)
    }

    pub fn color_slot(self) -> usize {
        match self {
            ContentKind::Mod => 0,
            ContentKind::ResourcePack => 1,
            ContentKind::ShaderPack => 2,
            ContentKind::QuestBook => 3,
            ContentKind::KubeJs => 4,
            ContentKind::Plugin => 5,
            ContentKind::Other => 6,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum TranslationStatus {
    Pending,
    GlossaryReused,
    ExternalReused,
    AiDraft,
    Edited,
    Approved,
    Skipped,
}

impl TranslationStatus {
    pub fn label(self) -> &'static str {
        match self {
            TranslationStatus::Pending => "待翻译",
            TranslationStatus::GlossaryReused => "术语复用",
            TranslationStatus::ExternalReused => "外部复用",
            TranslationStatus::AiDraft => "AI 草稿",
            TranslationStatus::Edited => "已修改",
            TranslationStatus::Approved => "已审核",
            TranslationStatus::Skipped => "已跳过",
        }
    }

    pub fn is_done(self) -> bool {
        !matches!(
            self,
            TranslationStatus::Pending | TranslationStatus::Skipped
        )
    }

    pub fn is_reviewed(self) -> bool {
        matches!(self, TranslationStatus::Approved)
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum TextFormat {
    Json,
    LegacyLang,
    Snbt,
    JsString,
    PlainText,
    Yaml,
}

impl TextFormat {
    pub fn label(self) -> &'static str {
        match self {
            TextFormat::Json => "JSON",
            TextFormat::LegacyLang => "1.12 .lang",
            TextFormat::Snbt => "SNBT",
            TextFormat::JsString => "JavaScript 字符串",
            TextFormat::PlainText => "纯文本",
            TextFormat::Yaml => "YAML",
        }
    }

    pub fn file_extension(self) -> &'static str {
        match self {
            TextFormat::Json => "json",
            TextFormat::LegacyLang => "lang",
            TextFormat::Snbt => "snbt",
            TextFormat::JsString => "js",
            TextFormat::PlainText => "txt",
            TextFormat::Yaml => "yml",
        }
    }

    pub fn prompt_key(self) -> &'static str {
        match self {
            TextFormat::Json => "json",
            TextFormat::LegacyLang => "legacy_lang",
            TextFormat::Snbt => "snbt",
            TextFormat::JsString => "js",
            TextFormat::PlainText => "plain",
            TextFormat::Yaml => "yaml",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SourceSpan {
    /// 字节偏移：包含原始引号（或模板字符串边界）。
    pub start: usize,
    pub end: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TranslationUnit {
    pub id: String,
    /// 对应语言文件中的键名、任务字段路径或脚本位置。
    pub key: String,
    pub source: String,
    pub target: String,
    pub status: TranslationStatus,
    /// 给译者和 AI 的上下文说明，例如 `FTB Quests · title`。
    pub context: String,
    /// 压缩包路径或磁盘文件绝对路径。
    pub source_path: String,
    /// 压缩包内路径；磁盘文件则为相对扫描根的路径。
    pub entry_path: String,
    /// 导出为资源包时的目标相对路径，例如 `assets/foo/lang/zh_cn.json`。
    pub pack_path: Option<String>,
    pub format: TextFormat,
    /// 仅磁盘源文件可原位写回时存在；区间覆盖原始字面量（含引号）。
    pub span: Option<SourceSpan>,
    pub is_archive: bool,
    pub glossary_reused: bool,
    pub note: String,
}

impl TranslationUnit {
    pub fn has_translation(&self) -> bool {
        !self.target.trim().is_empty()
    }

    pub fn is_disk_writable(&self) -> bool {
        !self.is_archive && self.span.is_some()
    }

    pub fn mark_edited(&mut self) {
        if self.target.trim().is_empty() {
            self.status = TranslationStatus::Pending;
        } else if self.status != TranslationStatus::Approved {
            self.status = TranslationStatus::Edited;
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ContentPackage {
    pub id: String,
    pub name: String,
    pub file_name: String,
    pub kind: ContentKind,
    pub loader: Option<String>,
    pub mc_version: Option<String>,
    pub root: String,
    pub units: Vec<TranslationUnit>,
    pub notes: Vec<String>,
}

impl ContentPackage {
    pub fn translated_count(&self) -> usize {
        self.units.iter().filter(|u| u.has_translation()).count()
    }

    pub fn approved_count(&self) -> usize {
        self.units
            .iter()
            .filter(|u| u.status == TranslationStatus::Approved)
            .count()
    }

    pub fn reused_count(&self) -> usize {
        self.units.iter().filter(|u| u.glossary_reused).count()
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ScanResult {
    pub root: String,
    pub packages: Vec<ContentPackage>,
    pub scanned_files: usize,
    pub elapsed_ms: u128,
    pub warnings: Vec<String>,
    pub detected_mc_version: Option<String>,
    pub detected_loader: Option<String>,
}

impl ScanResult {
    pub fn total_units(&self) -> usize {
        self.packages.iter().map(|p| p.units.len()).sum()
    }

    pub fn translated_units(&self) -> usize {
        self.packages
            .iter()
            .map(ContentPackage::translated_count)
            .sum()
    }

    pub fn approved_units(&self) -> usize {
        self.packages
            .iter()
            .map(ContentPackage::approved_count)
            .sum()
    }

    pub fn reused_units(&self) -> usize {
        self.packages.iter().map(ContentPackage::reused_count).sum()
    }

    pub fn pending_units(&self) -> usize {
        self.packages
            .iter()
            .flat_map(|p| &p.units)
            .filter(|u| !u.has_translation() && u.status != TranslationStatus::Skipped)
            .count()
    }

    pub fn packages_of(&self, kind: ContentKind) -> usize {
        self.packages.iter().filter(|p| p.kind == kind).count()
    }

    pub fn has_kind(&self, kind: ContentKind) -> bool {
        self.packages.iter().any(|p| p.kind == kind)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct GlossaryEntry {
    pub id: i64,
    pub source: String,
    pub target: String,
    pub category: String,
    pub note: String,
    pub approved: bool,
    pub origin: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewGlossaryEntry {
    pub source: String,
    pub target: String,
    #[serde(default = "default_category")]
    pub category: String,
    #[serde(default)]
    pub note: String,
    #[serde(default = "default_true")]
    pub approved: bool,
    #[serde(default = "default_origin")]
    pub origin: String,
}

fn default_category() -> String {
    "通用".to_string()
}

fn default_true() -> bool {
    true
}

fn default_origin() -> String {
    "manual".to_string()
}

impl NewGlossaryEntry {
    pub fn new(source: impl Into<String>, target: impl Into<String>) -> Self {
        Self {
            source: source.into(),
            target: target.into(),
            category: default_category(),
            note: String::new(),
            approved: true,
            origin: default_origin(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Skill {
    pub id: String,
    pub name: String,
    pub description: String,
    pub category: ContentKind,
    pub content: String,
    pub built_in: bool,
    pub enabled: bool,
    #[serde(skip)]
    pub path: String,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum ApiProtocol {
    OpenAi,
    Anthropic,
    Gemini,
}

impl ApiProtocol {
    pub fn label(self) -> &'static str {
        match self {
            ApiProtocol::OpenAi => "OpenAI Chat Completions 兼容",
            ApiProtocol::Anthropic => "Anthropic Messages",
            ApiProtocol::Gemini => "Google Gemini generateContent",
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub enum ProviderKind {
    OpenAi,
    DeepSeek,
    Moonshot,
    Zhipu,
    Qwen,
    SiliconFlow,
    Anthropic,
    Gemini,
    Ollama,
    LmStudio,
    LlamaCpp,
    Custom,
}

impl ProviderKind {
    pub const ALL: [ProviderKind; 12] = [
        ProviderKind::OpenAi,
        ProviderKind::DeepSeek,
        ProviderKind::Moonshot,
        ProviderKind::Zhipu,
        ProviderKind::Qwen,
        ProviderKind::SiliconFlow,
        ProviderKind::Anthropic,
        ProviderKind::Gemini,
        ProviderKind::Ollama,
        ProviderKind::LmStudio,
        ProviderKind::LlamaCpp,
        ProviderKind::Custom,
    ];

    pub fn id(self) -> &'static str {
        match self {
            ProviderKind::OpenAi => "openai",
            ProviderKind::DeepSeek => "deepseek",
            ProviderKind::Moonshot => "moonshot",
            ProviderKind::Zhipu => "zhipu",
            ProviderKind::Qwen => "qwen",
            ProviderKind::SiliconFlow => "siliconflow",
            ProviderKind::Anthropic => "anthropic",
            ProviderKind::Gemini => "gemini",
            ProviderKind::Ollama => "ollama",
            ProviderKind::LmStudio => "lmstudio",
            ProviderKind::LlamaCpp => "llamacpp",
            ProviderKind::Custom => "custom",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ProviderKind::OpenAi => "OpenAI",
            ProviderKind::DeepSeek => "DeepSeek",
            ProviderKind::Moonshot => "Moonshot Kimi",
            ProviderKind::Zhipu => "智谱 GLM",
            ProviderKind::Qwen => "通义千问 DashScope",
            ProviderKind::SiliconFlow => "硅基流动",
            ProviderKind::Anthropic => "Anthropic Claude",
            ProviderKind::Gemini => "Google Gemini",
            ProviderKind::Ollama => "Ollama（本地）",
            ProviderKind::LmStudio => "LM Studio（本地）",
            ProviderKind::LlamaCpp => "llama.cpp（本地）",
            ProviderKind::Custom => "自定义兼容平台",
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            ProviderKind::OpenAi => "GPT-4.1 / GPT-4o 等",
            ProviderKind::DeepSeek => "deepseek-chat / deepseek-reasoner",
            ProviderKind::Moonshot => "kimi-k2 / moonshot-v1",
            ProviderKind::Zhipu => "glm-4-plus / glm-4-flash",
            ProviderKind::Qwen => "qwen-plus / qwen-max",
            ProviderKind::SiliconFlow => "多模型聚合推理",
            ProviderKind::Anthropic => "Claude Sonnet / Haiku",
            ProviderKind::Gemini => "Gemini 2.5 Flash / Pro",
            ProviderKind::Ollama => "本机 11434 端口",
            ProviderKind::LmStudio => "本机 1234 端口",
            ProviderKind::LlamaCpp => "本机 8080 端口",
            ProviderKind::Custom => "任意 OpenAI / Anthropic / Gemini 代理",
        }
    }

    pub fn default_base_url(self) -> &'static str {
        match self {
            ProviderKind::OpenAi => "https://api.openai.com/v1",
            ProviderKind::DeepSeek => "https://api.deepseek.com/v1",
            ProviderKind::Moonshot => "https://api.moonshot.cn/v1",
            ProviderKind::Zhipu => "https://open.bigmodel.cn/api/paas/v4",
            ProviderKind::Qwen => "https://dashscope.aliyuncs.com/compatible-mode/v1",
            ProviderKind::SiliconFlow => "https://api.siliconflow.cn/v1",
            ProviderKind::Anthropic => "https://api.anthropic.com",
            ProviderKind::Gemini => "https://generativelanguage.googleapis.com",
            ProviderKind::Ollama => "http://127.0.0.1:11434/v1",
            ProviderKind::LmStudio => "http://127.0.0.1:1234/v1",
            ProviderKind::LlamaCpp => "http://127.0.0.1:8080/v1",
            ProviderKind::Custom => "https://example.com/v1",
        }
    }

    pub fn default_model(self) -> &'static str {
        match self {
            ProviderKind::OpenAi => "gpt-4.1-mini",
            ProviderKind::DeepSeek => "deepseek-chat",
            ProviderKind::Moonshot => "kimi-k2-0905-preview",
            ProviderKind::Zhipu => "glm-4-flash",
            ProviderKind::Qwen => "qwen-plus",
            ProviderKind::SiliconFlow => "Qwen/Qwen2.5-72B-Instruct",
            ProviderKind::Anthropic => "claude-sonnet-4-20250514",
            ProviderKind::Gemini => "gemini-2.5-flash",
            ProviderKind::Ollama => "qwen2.5:7b",
            ProviderKind::LmStudio => "local-model",
            ProviderKind::LlamaCpp => "local-model",
            ProviderKind::Custom => "your-model",
        }
    }

    pub fn default_protocol(self) -> ApiProtocol {
        match self {
            ProviderKind::Anthropic => ApiProtocol::Anthropic,
            ProviderKind::Gemini => ApiProtocol::Gemini,
            _ => ApiProtocol::OpenAi,
        }
    }

    pub fn is_local(self) -> bool {
        matches!(
            self,
            ProviderKind::Ollama | ProviderKind::LmStudio | ProviderKind::LlamaCpp
        )
    }

    pub fn badge(self) -> &'static str {
        match self {
            ProviderKind::OpenAi => "OPENAI",
            ProviderKind::DeepSeek => "DEEPSEEK",
            ProviderKind::Moonshot => "KIMI",
            ProviderKind::Zhipu => "GLM",
            ProviderKind::Qwen => "QWEN",
            ProviderKind::SiliconFlow => "SILICON",
            ProviderKind::Anthropic => "CLAUDE",
            ProviderKind::Gemini => "GEMINI",
            ProviderKind::Ollama => "LOCAL",
            ProviderKind::LmStudio => "LOCAL",
            ProviderKind::LlamaCpp => "LOCAL",
            ProviderKind::Custom => "CUSTOM",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.id() == id)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ProviderConfig {
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    pub protocol: ApiProtocol,
    pub temperature: f32,
    pub timeout_secs: u64,
    pub max_tokens: u32,
}

impl Default for ProviderConfig {
    fn default() -> Self {
        Self::for_kind(ProviderKind::OpenAi)
    }
}

impl ProviderConfig {
    pub fn for_kind(kind: ProviderKind) -> Self {
        Self {
            base_url: kind.default_base_url().to_string(),
            api_key: String::new(),
            model: kind.default_model().to_string(),
            protocol: kind.default_protocol(),
            temperature: 0.2,
            timeout_secs: 90,
            max_tokens: 4096,
        }
    }

    pub fn validate(&self, kind: ProviderKind) -> Result<(), String> {
        if self.base_url.trim().is_empty() {
            return Err("API 地址不能为空".to_string());
        }
        if self.model.trim().is_empty() {
            return Err("模型名称不能为空".to_string());
        }
        if !kind.is_local() && self.api_key.trim().is_empty() {
            return Err("该平台需要 API Key；本地模型可留空".to_string());
        }
        if !(self.base_url.starts_with("http://") || self.base_url.starts_with("https://")) {
            return Err("API 地址需要以 http:// 或 https:// 开头".to_string());
        }
        Ok(())
    }
}

pub const MC_VERSIONS: &[&str] = &[
    "自动检测",
    "1.12.2",
    "1.16.5",
    "1.18.2",
    "1.19.2",
    "1.19.4",
    "1.20.1",
    "1.20.4",
    "1.20.6",
    "1.21.1",
    "1.21.4",
    "1.21.5",
    "1.21.8+",
];

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub theme: String,
    pub source_lang: String,
    pub target_lang: String,
    pub mc_version: String,
    pub active_provider: ProviderKind,
    pub provider: ProviderConfig,
    pub saved_providers: HashMap<String, ProviderConfig>,
    pub batch_size: usize,
    pub auto_glossary: bool,
    pub export_approved_only: bool,
    pub prompt_templates: HashMap<String, String>,
    pub enabled_skills: Vec<String>,
    pub recent_root: Option<String>,
    pub compact_mode: bool,
    pub request_interval_ms: u64,
}

impl Default for AppSettings {
    fn default() -> Self {
        let mut prompt_templates = HashMap::new();
        for kind in ContentKind::ALL {
            prompt_templates.insert(
                kind.prompt_key().to_string(),
                crate::prompts::default_custom_prompt(kind).to_string(),
            );
        }
        Self {
            theme: "nebula".to_string(),
            source_lang: "en_us".to_string(),
            target_lang: "zh_cn".to_string(),
            mc_version: "自动检测".to_string(),
            active_provider: ProviderKind::OpenAi,
            provider: ProviderConfig::default(),
            saved_providers: HashMap::new(),
            batch_size: 24,
            auto_glossary: true,
            export_approved_only: false,
            prompt_templates,
            enabled_skills: crate::prompts::builtin_skill_ids(),
            recent_root: None,
            compact_mode: false,
            request_interval_ms: 250,
        }
    }
}

impl AppSettings {
    pub fn target_language_name(&self) -> &'static str {
        match self.target_lang.as_str() {
            "zh_tw" => "繁体中文（台湾用语）",
            "zh_hk" => "繁体中文（香港用语）",
            _ => "简体中文",
        }
    }

    pub fn save_active_provider(&mut self) {
        self.saved_providers
            .insert(self.active_provider.id().to_string(), self.provider.clone());
    }

    pub fn switch_provider(&mut self, kind: ProviderKind) {
        if kind == self.active_provider {
            return;
        }
        self.save_active_provider();
        self.provider = self
            .saved_providers
            .get(kind.id())
            .cloned()
            .unwrap_or_else(|| ProviderConfig::for_kind(kind));
        self.active_provider = kind;
    }

    pub fn prompt_for(&self, kind: ContentKind) -> String {
        self.prompt_templates
            .get(kind.prompt_key())
            .cloned()
            .unwrap_or_else(|| crate::prompts::default_custom_prompt(kind).to_string())
    }

    pub fn reset_prompt(&mut self, kind: ContentKind) {
        self.prompt_templates.insert(
            kind.prompt_key().to_string(),
            crate::prompts::default_custom_prompt(kind).to_string(),
        );
    }
}

#[derive(Clone, Debug)]
pub struct Toast {
    pub text: String,
    pub kind: ToastKind,
    pub created: std::time::Instant,
}

#[derive(Clone, Copy, Debug)]
pub enum ToastKind {
    Info,
    Success,
    Warning,
    Error,
}
