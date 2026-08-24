//! Synthesize [`ModelEntry`] for `/runtime openai` (etc.) catalog ids.
//!
//! Catalog ids are `{provider}/{wire-model}` (OpenRouter keeps slashes in the
//! wire id). Unknown prefixes are ignored so Grok slugs never hit this path.

use std::num::NonZeroU64;

use agent_tui_http_providers::{HttpApiBackend, HttpAuthScheme, parse_catalog_id};
use agent_tui_sampler::{AuthScheme, SamplerConfig};
use agent_tui_sampling_types::ApiBackend;
use indexmap::IndexMap;

use super::config::{EnvKeys, ModelEntry, ModelInfo, default_agent_type};

pub(crate) fn model_entry_for_catalog_id(id: &str) -> Option<ModelEntry> {
    let (provider, wire) = parse_catalog_id(id)?;
    let mut extra_headers = IndexMap::new();
    for (k, v) in provider.extra_headers() {
        extra_headers.insert((*k).to_string(), (*v).to_string());
    }
    let context_window = agent_tui_http_providers::context_window_for(provider, wire);
    let name = agent_tui_http_providers::display_name_for(provider, wire);
    let info = ModelInfo {
        user_selectable: true,
        id: Some(id.to_string()),
        model: wire.to_string(),
        model_family: Some(provider.slug().to_string()),
        base_url: provider.base_url().to_string(),
        name: Some(name),
        description: Some(format!("{} via {}", wire, provider.label())),
        max_completion_tokens: None,
        temperature: None,
        top_p: None,
        api_backend: match provider.api_backend() {
            HttpApiBackend::ChatCompletions => ApiBackend::ChatCompletions,
            HttpApiBackend::Responses => ApiBackend::Responses,
            HttpApiBackend::Messages => ApiBackend::Messages,
        },
        auth_scheme: match provider.auth_scheme() {
            HttpAuthScheme::Bearer => AuthScheme::Bearer,
            HttpAuthScheme::XApiKey => AuthScheme::XApiKey,
        },
        extra_headers,
        query_params: IndexMap::new(),
        env_http_headers: IndexMap::new(),
        context_window: NonZeroU64::new(context_window).unwrap_or(NonZeroU64::MIN),
        auto_compact_threshold_percent: None,
        system_prompt_label: None,
        use_concise: false,
        agent_type: default_agent_type(),
        inference_idle_timeout_secs: None,
        max_retries: None,
        subagent_rate_limit_max_attempts: None,
        hidden: true,
        supported_in_api: true,
        reasoning_effort: None,
        supports_reasoning_effort: matches!(provider.api_backend(), HttpApiBackend::Messages),
        reasoning_efforts: Vec::new(),
        supports_backend_search: false,
        compactions_remaining: None,
        compaction_at_tokens: None,
        show_model_fingerprint: false,
        stream_tool_calls: None,
        laziness_detector: Default::default(),
    };
    Some(ModelEntry {
        info,
        api_key: None,
        env_key: Some(EnvKeys::new(provider.env_keys().iter().copied())),
        // Fail-closed helper so a missing env key never falls through to the
        // Grok session JWT / XAI_API_KEY on a third-party base_url.
        auth_provider: Some(crate::auth::AuthProviderRef::fail_closed(format!(
            "http-provider:{}",
            provider.slug()
        ))),
        api_base_url: None,
    })
}

/// First-sentence identity so GPT-4.1 via Gateway does not claim to be Grok 4.6.
/// The grok-build template is `You are ${system_prompt_label} released by xAI.`
pub(crate) fn identity_opening() -> Option<String> {
    let (provider, catalog_id) = agent_tui_http_providers::process_runtime()?;
    let wire = parse_catalog_id(&catalog_id)
        .map(|(_, w)| w)
        .unwrap_or(catalog_id.as_str());
    Some(format!(
        "You are {wire} via {}, not Grok and not an xAI model.",
        provider.label()
    ))
}

/// Replace the baked-in "You are Grok 4.6 released by xAI." opening.
pub(crate) fn apply_system_identity(system: &str) -> String {
    let Some(opening) = identity_opening() else {
        return system.to_string();
    };
    if system.starts_with(&opening) {
        return system.to_string();
    }
    if let Some((_, rest)) = system.split_once(". ") {
        format!("{opening} {rest}")
    } else {
        opening
    }
}

/// Per-turn overlay: when `/runtime vercel` (etc.) is active, the session
/// actor must not keep using the Grok JWT / cli-chat-proxy config.
pub(crate) fn sampler_config_for_process_runtime() -> Option<SamplerConfig> {
    let (provider, catalog_id) = agent_tui_http_providers::process_runtime()?;
    let entry = model_entry_for_catalog_id(&catalog_id).or_else(|| {
        model_entry_for_catalog_id(&provider.catalog_id(provider.default_model_id()))
    })?;
    let creds = super::config::resolve_credentials(&entry, None);
    Some(SamplerConfig {
        api_key: creds.api_key,
        base_url: creds.base_url,
        model: entry.info.model.clone(),
        api_backend: entry.info.api_backend.clone(),
        auth_scheme: creds.auth_scheme,
        extra_headers: entry.info.extra_headers.clone(),
        context_window: entry.info.context_window.get(),
        bearer_resolver: None,
        supports_backend_search: false,
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::config::resolve_credentials;

    #[test]
    fn openai_catalog_id_uses_openai_endpoint() {
        let entry = model_entry_for_catalog_id("openai/gpt-4.1").expect("entry");
        assert_eq!(entry.info.model, "gpt-4.1");
        assert_eq!(entry.info.base_url, "https://api.openai.com/v1");
        assert!(matches!(
            entry.info.api_backend,
            ApiBackend::ChatCompletions
        ));
        let creds = resolve_credentials(&entry, Some("session-jwt-must-not-leak"));
        assert_eq!(creds.api_key, None);
        assert_eq!(creds.base_url, "https://api.openai.com/v1");
    }

    #[test]
    fn anthropic_uses_messages_and_x_api_key() {
        let entry = model_entry_for_catalog_id("anthropic/claude-sonnet-4-5").expect("entry");
        assert!(matches!(entry.info.api_backend, ApiBackend::Messages));
        assert!(matches!(entry.info.auth_scheme, AuthScheme::XApiKey));
        assert_eq!(
            entry.info.extra_headers.get("anthropic-version").map(String::as_str),
            Some("2023-06-01")
        );
    }

    #[test]
    fn grok_slugs_are_not_http_providers() {
        assert!(model_entry_for_catalog_id("grok-4.6").is_none());
        assert!(model_entry_for_catalog_id("grok-build").is_none());
    }

    #[test]
    fn live_catalog_window_is_used_for_unknown_static_id() {
        agent_tui_http_providers::clear_merged_models_for_test();
        agent_tui_http_providers::store_merged_models(
            agent_tui_http_providers::HttpProvider::Vercel,
            vec![agent_tui_http_providers::HttpModel {
                id: "moonshotai/kimi-k2.5".into(),
                name: "Kimi K2.5".into(),
                context_window: 262_144,
            }],
        );
        let entry = model_entry_for_catalog_id("vercel/moonshotai/kimi-k2.5").expect("entry");
        assert_eq!(entry.info.context_window.get(), 262_144);
        assert_eq!(entry.info.model, "moonshotai/kimi-k2.5");
        agent_tui_http_providers::clear_merged_models_for_test();
    }

    #[test]
    fn process_runtime_overlay_uses_vercel_url_not_session_jwt() {
        agent_tui_http_providers::clear_process_runtime();
        agent_tui_http_providers::set_process_runtime(
            agent_tui_http_providers::HttpProvider::Vercel,
            Some("vercel/openai/gpt-4.1".into()),
        );
        let cfg = sampler_config_for_process_runtime().expect("overlay");
        assert_eq!(cfg.base_url, "https://ai-gateway.vercel.sh/v1");
        assert_eq!(cfg.model, "openai/gpt-4.1");
        assert!(cfg.bearer_resolver.is_none());
        let leaked = resolve_credentials(
            &model_entry_for_catalog_id("vercel/openai/gpt-4.1").unwrap(),
            Some("session-jwt-must-not-leak"),
        );
        assert_eq!(leaked.api_key, None);
        agent_tui_http_providers::clear_process_runtime();
    }

    #[test]
    fn apply_system_identity_replaces_grok_xai_opening() {
        agent_tui_http_providers::clear_process_runtime();
        agent_tui_http_providers::set_process_runtime(
            agent_tui_http_providers::HttpProvider::Vercel,
            Some("vercel/openai/gpt-4.1".into()),
        );
        let original = "You are Grok 4.6 released by xAI. You are an interactive CLI tool.";
        let rewritten = apply_system_identity(original);
        assert!(
            rewritten.starts_with("You are openai/gpt-4.1 via Vercel AI Gateway"),
            "{rewritten}"
        );
        assert!(!rewritten.contains("released by xAI"), "{rewritten}");
        assert!(rewritten.contains("interactive CLI tool"), "{rewritten}");
        assert_eq!(rewritten, apply_system_identity(&rewritten));
        agent_tui_http_providers::clear_process_runtime();
    }

    fn openrouter_keeps_slashes_in_wire_id() {
        let entry =
            model_entry_for_catalog_id("openrouter/anthropic/claude-sonnet-4.5").expect("entry");
        assert_eq!(entry.info.model, "anthropic/claude-sonnet-4.5");
        assert_eq!(entry.info.base_url, "https://openrouter.ai/api/v1");
    }
}
