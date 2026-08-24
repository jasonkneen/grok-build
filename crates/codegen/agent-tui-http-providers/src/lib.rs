//! One package of **API-key HTTP providers** for the built-in Agent TUI agent.
//!
//! These are not vendor harnesses (Codex / Claude CLI / Lazar / Hermes). Turns
//! stay on the Grok ACP + sampler path; only `base_url`, auth, and model ids
//! change. Third-party tokens never go to the Grok chat proxy.

use serde::Deserialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock};

struct ProcessRuntime {
    provider: HttpProvider,
    catalog_id: String,
}

static PROCESS: RwLock<Option<ProcessRuntime>> = RwLock::new(None);
static MERGED_MODELS: RwLock<Option<HashMap<HttpProvider, Vec<HttpModel>>>> = RwLock::new(None);

/// Pager sets this when `/runtime vercel` (etc.) is active so the in-process
/// shell sampler uses that provider instead of the Grok session JWT.
pub fn set_process_runtime(provider: HttpProvider, catalog_id: Option<String>) {
    let catalog_id =
        catalog_id.filter(|s| !s.is_empty()).unwrap_or_else(|| provider.catalog_id(provider.default_model_id()));
    if let Ok(mut g) = PROCESS.write() {
        *g = Some(ProcessRuntime {
            provider,
            catalog_id,
        });
    }
}

pub fn clear_process_runtime() {
    if let Ok(mut g) = PROCESS.write() {
        *g = None;
    }
}

pub fn process_runtime() -> Option<(HttpProvider, String)> {
    PROCESS
        .read()
        .ok()
        .and_then(|g| g.as_ref().map(|p| (p.provider, p.catalog_id.clone())))
}

/// Remember the last static+live catalog so the sampler overlay can read
/// per-model windows (not a flattened 200k).
pub fn store_merged_models(provider: HttpProvider, models: Vec<HttpModel>) {
    if let Ok(mut g) = MERGED_MODELS.write() {
        g.get_or_insert_with(HashMap::new).insert(provider, models);
    }
}

pub fn clear_merged_models_for_test() {
    if let Ok(mut g) = MERGED_MODELS.write() {
        *g = None;
    }
}

/// Context window for a wire id: live catalog, then static defaults, then guess.
pub fn context_window_for(provider: HttpProvider, wire: &str) -> u64 {
    if let Ok(g) = MERGED_MODELS.read()
        && let Some(models) = g.as_ref().and_then(|m| m.get(&provider))
        && let Some(m) = models.iter().find(|m| m.id == wire)
        && let Some(w) = sane_context_window(m.context_window)
    {
        return w;
    }
    provider
        .default_models()
        .iter()
        .find(|(id, _, _)| *id == wire)
        .map(|(_, _, cw)| *cw)
        .unwrap_or_else(|| guess_context_window(wire))
}

/// Display name for a wire id from live catalog or static defaults.
pub fn display_name_for(provider: HttpProvider, wire: &str) -> String {
    if let Ok(g) = MERGED_MODELS.read()
        && let Some(models) = g.as_ref().and_then(|m| m.get(&provider))
        && let Some(m) = models.iter().find(|m| m.id == wire)
        && !m.name.trim().is_empty()
    {
        return m.name.clone();
    }
    provider
        .default_models()
        .iter()
        .find(|(id, _, _)| *id == wire)
        .map(|(_, name, _)| (*name).to_string())
        .unwrap_or_else(|| format!("{} {wire}", provider.label()))
}

/// Accept token windows that look like real model limits, not parse junk.
pub fn sane_context_window(n: u64) -> Option<u64> {
    (1_024..=16_777_216).contains(&n).then_some(n)
}

/// Best-effort window when `/models` omits `context_window` / `context_length`.
pub fn guess_context_window(wire_id: &str) -> u64 {
    let id = wire_id.to_ascii_lowercase();
    if id.contains("[1m]") {
        return 1_000_000;
    }
    if id.contains("gpt-4.1") {
        return 1_047_576;
    }
    if id.contains("gemini") {
        return 1_048_576;
    }
    if id.contains("gpt-4o") {
        return 128_000;
    }
    if id.contains("claude") {
        return 200_000;
    }
    if id.contains("grok-4.5") || id.contains("grok-4.6") {
        return 500_000;
    }
    if id.contains("grok") {
        return 256_000;
    }
    200_000
}

/// Wire protocol the sampler already speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HttpApiBackend {
    ChatCompletions,
    Responses,
    Messages,
}

/// How the API key is sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HttpAuthScheme {
    Bearer,
    XApiKey,
}

/// Built-in API-key provider preset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HttpProvider {
    OpenAI,
    Anthropic,
    OpenRouter,
    Vercel,
    XaiApi,
    Groq,
    Together,
    Fireworks,
    DeepSeek,
    Mistral,
    Google,
    Cerebras,
    Ollama,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpModel {
    pub id: String,
    pub name: String,
    pub context_window: u64,
}

impl HttpProvider {
    pub const ALL: &'static [Self] = &[
        Self::OpenAI,
        Self::Anthropic,
        Self::OpenRouter,
        Self::Vercel,
        Self::XaiApi,
        Self::Groq,
        Self::Together,
        Self::Fireworks,
        Self::DeepSeek,
        Self::Mistral,
        Self::Google,
        Self::Cerebras,
        Self::Ollama,
    ];

    pub fn slug(self) -> &'static str {
        match self {
            Self::OpenAI => "openai",
            Self::Anthropic => "anthropic",
            Self::OpenRouter => "openrouter",
            Self::Vercel => "vercel",
            Self::XaiApi => "xai-api",
            Self::Groq => "groq",
            Self::Together => "together",
            Self::Fireworks => "fireworks",
            Self::DeepSeek => "deepseek",
            Self::Mistral => "mistral",
            Self::Google => "google",
            Self::Cerebras => "cerebras",
            Self::Ollama => "ollama",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::OpenAI => "OpenAI (API key)",
            Self::Anthropic => "Anthropic (API key)",
            Self::OpenRouter => "OpenRouter",
            Self::Vercel => "Vercel AI Gateway",
            Self::XaiApi => "xAI API",
            Self::Groq => "Groq",
            Self::Together => "Together",
            Self::Fireworks => "Fireworks",
            Self::DeepSeek => "DeepSeek",
            Self::Mistral => "Mistral",
            Self::Google => "Google Gemini",
            Self::Cerebras => "Cerebras",
            Self::Ollama => "Ollama (local)",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "openai" | "openai-api" | "oai" => Some(Self::OpenAI),
            "anthropic" | "anthropic-api" => Some(Self::Anthropic),
            "openrouter" | "or" => Some(Self::OpenRouter),
            "vercel" | "ai-gateway" | "gateway" | "vercel-ai" => Some(Self::Vercel),
            "xai-api" | "xaiapi" | "xai-direct" => Some(Self::XaiApi),
            "groq" => Some(Self::Groq),
            "together" | "togetherai" => Some(Self::Together),
            "fireworks" | "fireworks-ai" => Some(Self::Fireworks),
            "deepseek" => Some(Self::DeepSeek),
            "mistral" => Some(Self::Mistral),
            "google" | "gemini" | "google-ai" => Some(Self::Google),
            "cerebras" => Some(Self::Cerebras),
            "ollama" => Some(Self::Ollama),
            _ => None,
        }
    }

    pub fn base_url(self) -> &'static str {
        match self {
            Self::OpenAI => "https://api.openai.com/v1",
            Self::Anthropic => "https://api.anthropic.com",
            Self::OpenRouter => "https://openrouter.ai/api/v1",
            Self::Vercel => "https://ai-gateway.vercel.sh/v1",
            Self::XaiApi => "https://api.x.ai/v1",
            Self::Groq => "https://api.groq.com/openai/v1",
            Self::Together => "https://api.together.xyz/v1",
            Self::Fireworks => "https://api.fireworks.ai/inference/v1",
            Self::DeepSeek => "https://api.deepseek.com",
            Self::Mistral => "https://api.mistral.ai/v1",
            Self::Google => "https://generativelanguage.googleapis.com/v1beta/openai",
            Self::Cerebras => "https://api.cerebras.ai/v1",
            Self::Ollama => "http://127.0.0.1:11434/v1",
        }
    }

    pub fn env_keys(self) -> &'static [&'static str] {
        match self {
            Self::OpenAI => &["OPENAI_API_KEY"],
            Self::Anthropic => &[
                "ANTHROPIC_API_KEY",
                "ANTHROPIC_AUTH_TOKEN",
                "CLAUDE_API_KEY",
            ],
            Self::OpenRouter => &["OPENROUTER_API_KEY"],
            Self::Vercel => &[
                "AI_GATEWAY_API_KEY",
                "VERCEL_AI_GATEWAY_API_KEY",
                "VERCEL_AI_GATEWAY",
                "VERCEL_OIDC_TOKEN",
            ],
            Self::XaiApi => &["XAI_API_KEY", "GROK_CODE_XAI_API_KEY", "GROK_API_KEY"],
            Self::Groq => &["GROQ_API_KEY"],
            Self::Together => &["TOGETHER_API_KEY", "TOGETHERAI_API_KEY"],
            Self::Fireworks => &["FIREWORKS_API_KEY", "FIREWORKS_AI_API_KEY"],
            Self::DeepSeek => &["DEEPSEEK_API_KEY"],
            Self::Mistral => &["MISTRAL_API_KEY"],
            Self::Google => &[
                "GOOGLE_API_KEY",
                "GEMINI_API_KEY",
                "GOOGLE_GENERATIVE_AI_API_KEY",
            ],
            Self::Cerebras => &["CEREBRAS_API_KEY"],
            Self::Ollama => &["OLLAMA_API_KEY"],
        }
    }

    pub fn api_backend(self) -> HttpApiBackend {
        match self {
            Self::Anthropic => HttpApiBackend::Messages,
            _ => HttpApiBackend::ChatCompletions,
        }
    }

    pub fn auth_scheme(self) -> HttpAuthScheme {
        match self {
            Self::Anthropic => HttpAuthScheme::XApiKey,
            _ => HttpAuthScheme::Bearer,
        }
    }

    /// Extra headers sent on every request (no secrets).
    pub fn extra_headers(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::Anthropic => &[("anthropic-version", "2023-06-01")],
            Self::OpenRouter => &[
                ("HTTP-Referer", "https://github.com/jasonkneen/agent-tui"),
                ("X-Title", "Agent TUI"),
            ],
            _ => &[],
        }
    }

    pub fn key_required(self) -> bool {
        !matches!(self, Self::Ollama)
    }

    pub fn resolve_api_key(self) -> Option<String> {
        load_dotenv_files();
        for name in self.env_keys() {
            if let Ok(v) = std::env::var(name) {
                let t = v.trim();
                if !t.is_empty() {
                    return Some(t.to_string());
                }
            }
        }
        None
    }

    pub fn ready(self) -> (bool, String) {
        if !self.key_required() {
            return (true, format!("{} — no API key required", self.base_url()));
        }
        match self.resolve_api_key() {
            Some(_) => {
                let primary = self.env_keys()[0];
                (true, format!("{primary} set · {}", self.base_url()))
            }
            None => {
                let names = self.env_keys().join(" / ");
                (
                    false,
                    format!("export {names} (same shell as the binary; .env in cwd or ~/.agent-tui also works)"),
                )
            }
        }
    }

    pub fn default_models(self) -> &'static [(&'static str, &'static str, u64)] {
        match self {
            Self::OpenAI => &[
                ("gpt-4.1", "GPT-4.1", 1_047_576),
                ("gpt-4.1-mini", "GPT-4.1 mini", 1_047_576),
                ("gpt-4o", "GPT-4o", 128_000),
                ("o3", "o3", 200_000),
                ("o4-mini", "o4-mini", 200_000),
            ],
            Self::Anthropic => &[
                ("claude-sonnet-4-5", "Claude Sonnet 4.5", 200_000),
                ("claude-opus-4-5", "Claude Opus 4.5", 200_000),
                ("claude-haiku-4-5", "Claude Haiku 4.5", 200_000),
            ],
            Self::OpenRouter => &[
                ("anthropic/claude-sonnet-4.6", "Claude Sonnet 4.6", 1_000_000),
                ("openai/gpt-5.6-luna", "GPT-5.6 Luna", 272_000),
                ("google/gemini-3.5-flash", "Gemini 3.5 Flash", 1_000_000),
                ("x-ai/grok-4.6", "Grok 4.6", 500_000),
                ("z-ai/glm-5.3", "GLM 5.3", 200_000),
                ("moonshotai/kimi-k2.5", "Kimi K2.5", 262_144),
            ],
            Self::Vercel => &[
                ("openai/gpt-4.1", "GPT-4.1 via Gateway", 1_047_576),
                ("anthropic/claude-sonnet-4.6", "Sonnet 4.6 via Gateway", 1_000_000),
                ("openai/gpt-5.6-luna", "GPT-5.6 Luna via Gateway", 272_000),
                ("google/gemini-3.5-flash", "Gemini 3.5 Flash via Gateway", 1_000_000),
                ("google/gemini-2.5-pro", "Gemini 2.5 Pro via Gateway", 1_048_576),
                ("zai/glm-5.3", "GLM 5.3 via Gateway", 200_000),
                ("moonshotai/kimi-k2.5", "Kimi K2.5 via Gateway", 262_144),
            ],
            Self::XaiApi => &[
                ("grok-4.6", "Grok 4.6", 500_000),
                ("grok-4.5", "Grok 4.5", 500_000),
                ("grok-4.3", "Grok 4.3", 256_000),
            ],
            Self::Groq => &[
                ("llama-3.3-70b-versatile", "Llama 3.3 70B", 131_072),
                ("openai/gpt-oss-120b", "GPT-OSS 120B", 131_072),
            ],
            Self::Together => &[
                (
                    "meta-llama/Meta-Llama-3.1-70B-Instruct-Turbo",
                    "Llama 3.1 70B Turbo",
                    131_072,
                ),
                ("deepseek-ai/DeepSeek-V3", "DeepSeek V3", 131_072),
            ],
            Self::Fireworks => &[
                (
                    "accounts/fireworks/models/llama-v3p3-70b-instruct",
                    "Llama 3.3 70B",
                    131_072,
                ),
                (
                    "accounts/fireworks/models/deepseek-v3",
                    "DeepSeek V3",
                    131_072,
                ),
            ],
            Self::DeepSeek => &[
                ("deepseek-chat", "DeepSeek Chat", 128_000),
                ("deepseek-reasoner", "DeepSeek Reasoner", 128_000),
            ],
            Self::Mistral => &[
                ("mistral-large-latest", "Mistral Large", 128_000),
                ("codestral-latest", "Codestral", 256_000),
            ],
            Self::Google => &[
                ("gemini-2.5-pro", "Gemini 2.5 Pro", 1_048_576),
                ("gemini-2.5-flash", "Gemini 2.5 Flash", 1_048_576),
            ],
            Self::Cerebras => &[
                ("llama-3.3-70b", "Llama 3.3 70B", 131_072),
                ("qwen-3-32b", "Qwen 3 32B", 131_072),
            ],
            Self::Ollama => &[
                ("llama3.2", "Llama 3.2", 128_000),
                ("qwen2.5-coder", "Qwen 2.5 Coder", 128_000),
            ],
        }
    }

    pub fn models(self) -> Vec<HttpModel> {
        self.default_models()
            .iter()
            .map(|(id, name, cw)| HttpModel {
                id: (*id).to_string(),
                name: (*name).to_string(),
                context_window: *cw,
            })
            .collect()
    }

    pub fn default_model_id(self) -> &'static str {
        self.default_models()[0].0
    }

    /// Catalog id used in `/model` and ACP (`openai/gpt-4.1`).
    pub fn catalog_id(self, wire_model: &str) -> String {
        format!("{}/{wire_model}", self.slug())
    }
}

/// Split `openai/gpt-4.1` → (OpenAI, "gpt-4.1"). OpenRouter wire ids keep slashes.
pub fn parse_catalog_id(id: &str) -> Option<(HttpProvider, &str)> {
    let (prefix, rest) = id.split_once('/')?;
    if rest.is_empty() {
        return None;
    }
    let provider = HttpProvider::parse(prefix)?;
    if prefix != provider.slug() {
        return None;
    }
    Some((provider, rest))
}

static DOTENV_LOADED: OnceLock<()> = OnceLock::new();

/// Fill unset env vars from `.env` files. Never overwrites a real export.
pub fn load_dotenv_files() {
    let _ = DOTENV_LOADED.get_or_init(|| {
        for path in dotenv_search_paths() {
            apply_dotenv_file(&path);
        }
    });
}

fn dotenv_search_paths() -> Vec<PathBuf> {
    let mut out = Vec::new();
    out.push(PathBuf::from(".env"));
    if let Ok(cwd) = std::env::current_dir() {
        out.push(cwd.join(".env"));
    }
    for key in ["AGENT_TUI_HOME", "GROK_HOME"] {
        if let Ok(home) = std::env::var(key) {
            let p = PathBuf::from(home.trim());
            if !p.as_os_str().is_empty() {
                out.push(p.join(".env"));
            }
        }
    }
    if let Some(home) = std::env::var_os("HOME") {
        let home = PathBuf::from(home);
        out.push(home.join(".agent-tui").join(".env"));
        out.push(home.join(".grok").join(".env"));
    }
    out
}

fn apply_dotenv_file(path: &Path) {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return;
    };
    for line in raw.lines() {
        let Some((key, value)) = parse_dotenv_line(line) else {
            continue;
        };
        if std::env::var_os(&key).is_none() {
            // SAFETY: process-wide config load before the TUI event loop.
            unsafe { std::env::set_var(key, value) };
        }
    }
}

fn parse_dotenv_line(line: &str) -> Option<(String, String)> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let line = line.strip_prefix("export ").unwrap_or(line).trim();
    let (key, value) = line.split_once('=')?;
    let key = key.trim();
    if key.is_empty() || key.contains(char::is_whitespace) {
        return None;
    }
    let value = parse_dotenv_value(value.trim());
    Some((key.to_string(), value))
}

fn parse_dotenv_value(value: &str) -> String {
    let value = value.trim();
    if let Some(q) = value.chars().next().filter(|c| *c == '"' || *c == '\'')
        && let Some(end) = value[1..].find(q)
    {
        return value[1..=end].to_string();
    }
    value.split('#').next().unwrap_or(value).trim().to_string()
}

#[derive(Deserialize)]
struct ModelsList {
    #[serde(default)]
    data: Vec<ListedModel>,
}

#[derive(Deserialize)]
struct ListedModel {
    id: String,
    #[serde(default)]
    display_name: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    context_window: Option<u64>,
    #[serde(default)]
    context_length: Option<u64>,
    #[serde(default)]
    max_model_len: Option<u64>,
    #[serde(default)]
    max_input_tokens: Option<u64>,
    #[serde(default)]
    top_provider: Option<ListedTopProvider>,
    #[serde(default, rename = "type")]
    kind: Option<String>,
    #[serde(default)]
    tags: Vec<String>,
}

#[derive(Deserialize)]
struct ListedTopProvider {
    #[serde(default)]
    context_length: Option<u64>,
}

/// GET `{base}/models` (OpenAI-compat and Anthropic share this shape).
pub async fn fetch_live_models(
    provider: HttpProvider,
    api_key: Option<&str>,
) -> Result<Vec<HttpModel>, String> {
    let url = format!("{}/models", provider.base_url().trim_end_matches('/'));
    let mut req = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(8))
        .build()
        .map_err(|e| e.to_string())?
        .get(&url);
    if let Some(key) = api_key.filter(|k| !k.is_empty()) {
        req = match provider.auth_scheme() {
            HttpAuthScheme::Bearer => req.bearer_auth(key),
            HttpAuthScheme::XApiKey => req.header("x-api-key", key),
        };
    }
    for (k, v) in provider.extra_headers() {
        req = req.header(*k, *v);
    }
    let resp = req.send().await.map_err(|e| e.to_string())?;
    let status = resp.status();
    let body = resp.text().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!("HTTP {status}: {}", body.chars().take(200).collect::<String>()));
    }
    parse_models_list(&body)
}

fn parse_models_list(body: &str) -> Result<Vec<HttpModel>, String> {
    let parsed: ModelsList = serde_json::from_str(body).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for m in parsed.data {
        let id = m.id.trim();
        if id.is_empty() || !keep_listed_model(&m, id) {
            continue;
        }
        let name = m
            .display_name
            .as_deref()
            .or(m.name.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(id)
            .to_string();
        out.push(HttpModel {
            context_window: listed_context_window(&m, id),
            id: id.to_string(),
            name,
        });
    }
    if out.is_empty() {
        return Err("empty model list".into());
    }
    Ok(out)
}

fn keep_listed_model(m: &ListedModel, id: &str) -> bool {
    let id_l = id.to_ascii_lowercase();
    if id_l.contains("-image")
        || id_l.contains("image-preview")
        || id_l.contains("t2v")
        || id_l.contains("i2v")
        || id_l.contains("embedding")
    {
        return false;
    }
    if let Some(kind) = m.kind.as_deref() {
        let kind = kind.trim();
        if !kind.is_empty() && !kind.eq_ignore_ascii_case("language") {
            return false;
        }
    }
    !m.tags.iter().any(|t| {
        matches!(
            t.to_ascii_lowercase().as_str(),
            "image-generation" | "video-generation" | "embedding"
        )
    })
}

fn listed_context_window(m: &ListedModel, id: &str) -> u64 {
    [
        m.context_window,
        m.context_length,
        m.max_model_len,
        m.max_input_tokens,
        m.top_provider.as_ref().and_then(|t| t.context_length),
    ]
    .into_iter()
    .flatten()
    .find_map(sane_context_window)
    .unwrap_or_else(|| guess_context_window(id))
}

/// Static defaults plus live ids. Matching ids take a sane live window.
pub fn merge_live(static_models: Vec<HttpModel>, live: Vec<HttpModel>) -> Vec<HttpModel> {
    let mut out = static_models;
    for m in live {
        if let Some(existing) = out.iter_mut().find(|s| s.id == m.id) {
            if sane_context_window(m.context_window).is_some() {
                existing.context_window = m.context_window;
            }
            if existing.name == existing.id && m.name != m.id {
                existing.name = m.name;
            }
        } else {
            out.push(m);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs_are_unique_and_parse() {
        let mut seen = std::collections::HashSet::new();
        for p in HttpProvider::ALL {
            assert!(seen.insert(p.slug()), "duplicate slug {}", p.slug());
            assert_eq!(HttpProvider::parse(p.slug()), Some(*p));
            assert!(!p.default_models().is_empty());
            assert!(!p.base_url().is_empty());
        }
    }

    #[test]
    fn openai_is_not_a_codex_alias() {
        assert_eq!(HttpProvider::parse("openai"), Some(HttpProvider::OpenAI));
        assert_eq!(HttpProvider::parse("openai-api"), Some(HttpProvider::OpenAI));
    }

    #[test]
    fn anthropic_is_not_a_claude_harness_alias() {
        assert_eq!(
            HttpProvider::parse("anthropic"),
            Some(HttpProvider::Anthropic)
        );
        assert_eq!(HttpProvider::parse("claude"), None);
    }

    #[test]
    fn xai_api_does_not_steal_grok_slug() {
        assert_eq!(HttpProvider::parse("xai"), None);
        assert_eq!(HttpProvider::parse("xai-api"), Some(HttpProvider::XaiApi));
        assert_eq!(HttpProvider::parse("grok"), None);
    }

    #[test]
    fn catalog_ids_round_trip() {
        let id = HttpProvider::OpenAI.catalog_id("gpt-4.1");
        assert_eq!(id, "openai/gpt-4.1");
        let (p, wire) = parse_catalog_id(&id).expect("parse");
        assert_eq!(p, HttpProvider::OpenAI);
        assert_eq!(wire, "gpt-4.1");

        let or = HttpProvider::OpenRouter.catalog_id("anthropic/claude-sonnet-4.5");
        let (p, wire) = parse_catalog_id(&or).expect("openrouter");
        assert_eq!(p, HttpProvider::OpenRouter);
        assert_eq!(wire, "anthropic/claude-sonnet-4.5");
    }

    #[test]
    fn parse_models_list_openai_shape() {
        let models = parse_models_list(
            r#"{"data":[{"id":"gpt-4.1"},{"id":"o3","display_name":"o3"}]}"#,
        )
        .unwrap();
        assert_eq!(models[0].id, "gpt-4.1");
        assert_eq!(models[0].context_window, 1_047_576);
        assert_eq!(models[1].name, "o3");
        assert_eq!(models[1].context_window, 200_000);
    }

    #[test]
    fn parse_models_list_vercel_context_window() {
        let models = parse_models_list(
            r#"{"data":[
                {"id":"openai/gpt-4.1","name":"GPT-4.1","context_window":1000000},
                {"id":"anthropic/claude-sonnet-4.5","context_window":200000}
            ]}"#,
        )
        .unwrap();
        assert_eq!(models[0].context_window, 1_000_000);
        assert_eq!(models[1].context_window, 200_000);
        assert_eq!(models[0].name, "GPT-4.1");
    }

    #[test]
    fn parse_models_list_skips_image_and_video() {
        let models = parse_models_list(
            r#"{"data":[
                {"id":"google/gemini-3.5-flash","type":"language","tags":["tool-use"],"context_window":1000000},
                {"id":"google/gemini-3.1-flash-image","type":"language","tags":["image-generation"]},
                {"id":"alibaba/wan-v2.6-t2v","type":"video"},
                {"id":"amazon/titan-embed-text-v2","type":"embedding"}
            ]}"#,
        )
        .unwrap();
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].id, "google/gemini-3.5-flash");
    }

    #[test]
    fn parse_models_list_openrouter_context_length() {
        let models = parse_models_list(
            r#"{"data":[{"id":"google/gemini-2.5-pro","name":"Gemini","context_length":1048576,"top_provider":{"context_length":1048576}}]}"#,
        )
        .unwrap();
        assert_eq!(models[0].id, "google/gemini-2.5-pro");
        assert_eq!(models[0].context_window, 1_048_576);
    }

    #[test]
    fn merge_keeps_static_first() {
        let static_models = HttpProvider::OpenAI.models();
        let live = vec![HttpModel {
            id: "gpt-4.1".into(),
            name: "dup".into(),
            context_window: 1,
        }, HttpModel {
            id: "brand-new".into(),
            name: "Brand New".into(),
            context_window: 32_000,
        }];
        let merged = merge_live(static_models.clone(), live);
        assert_eq!(merged[0].id, static_models[0].id);
        assert_eq!(
            merged.iter().find(|m| m.id == "gpt-4.1").unwrap().context_window,
            1_047_576,
            "junk live window must not clobber static"
        );
        assert!(merged.iter().any(|m| m.id == "brand-new"));
        assert_eq!(
            merged.iter().filter(|m| m.id == "gpt-4.1").count(),
            1
        );
    }

    #[test]
    fn merge_takes_sane_live_window() {
        let static_models = HttpProvider::OpenAI.models();
        let live = vec![HttpModel {
            id: "gpt-4o".into(),
            name: "GPT-4o".into(),
            context_window: 128_000,
        }];
        let merged = merge_live(static_models, live);
        assert_eq!(
            merged.iter().find(|m| m.id == "gpt-4o").unwrap().context_window,
            128_000
        );
    }

    #[test]
    fn context_window_for_uses_stored_live_catalog() {
        clear_merged_models_for_test();
        store_merged_models(
            HttpProvider::Vercel,
            vec![HttpModel {
                id: "moonshotai/kimi-k2.5".into(),
                name: "Kimi K2.5".into(),
                context_window: 262_144,
            }],
        );
        assert_eq!(
            context_window_for(HttpProvider::Vercel, "moonshotai/kimi-k2.5"),
            262_144
        );
        assert_eq!(
            context_window_for(HttpProvider::Vercel, "openai/gpt-4.1"),
            1_047_576
        );
        clear_merged_models_for_test();
    }

    #[test]
    fn vercel_aliases() {
        assert_eq!(HttpProvider::parse("ai-gateway"), Some(HttpProvider::Vercel));
        assert_eq!(HttpProvider::parse("gateway"), Some(HttpProvider::Vercel));
    }

    #[test]
    fn vercel_accepts_common_env_names() {
        let keys = HttpProvider::Vercel.env_keys();
        assert_eq!(keys[0], "AI_GATEWAY_API_KEY");
        assert!(keys.contains(&"VERCEL_AI_GATEWAY_API_KEY"));
        assert!(keys.contains(&"VERCEL_AI_GATEWAY"));
    }

    #[test]
    fn every_provider_has_a_primary_env_key() {
        for p in HttpProvider::ALL {
            if p.key_required() {
                assert!(!p.env_keys().is_empty(), "{}", p.slug());
            }
        }
        assert!(HttpProvider::Google.env_keys().contains(&"GOOGLE_GENERATIVE_AI_API_KEY"));
        assert!(HttpProvider::Fireworks.env_keys().contains(&"FIREWORKS_AI_API_KEY"));
        assert!(HttpProvider::Anthropic.env_keys().contains(&"CLAUDE_API_KEY"));
    }

    #[test]
    fn parse_dotenv_line_handles_export_quotes_and_comments() {
        assert_eq!(
            parse_dotenv_line("export AI_GATEWAY_API_KEY=abc"),
            Some(("AI_GATEWAY_API_KEY".into(), "abc".into()))
        );
        assert_eq!(
            parse_dotenv_line("OPENAI_API_KEY=\"sk-x\" # comment"),
            Some(("OPENAI_API_KEY".into(), "sk-x".into()))
        );
        assert_eq!(
            parse_dotenv_line("GROQ_API_KEY='gsk-1'"),
            Some(("GROQ_API_KEY".into(), "gsk-1".into()))
        );
        assert!(parse_dotenv_line("# OPENAI_API_KEY=no").is_none());
        assert!(parse_dotenv_line("").is_none());
    }

    #[test]
    fn process_runtime_round_trip() {
        clear_process_runtime();
        assert!(process_runtime().is_none());
        set_process_runtime(HttpProvider::Vercel, Some("vercel/openai/gpt-4.1".into()));
        let (p, id) = process_runtime().expect("set");
        assert_eq!(p, HttpProvider::Vercel);
        assert_eq!(id, "vercel/openai/gpt-4.1");
        clear_process_runtime();
        assert!(process_runtime().is_none());
    }
}
