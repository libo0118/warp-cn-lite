//! warp-cn fork: dynamic model catalog fetcher.
//!
//! Replaces the upstream `FreeAvailableModels` GraphQL fetch with a direct
//! `/v1/models` (or equivalent) call against whichever provider the user has
//! configured in `DirectBackendConfig`. Maps the provider's native list shape
//! into the same `ModelsByFeature` struct the rest of the app already
//! consumes, so zero changes are needed downstream of `LLMPreferences`.
//!
//! Provider endpoints:
//!   OpenAI / OpenAI-compatible: `GET {base_url}/v1/models`
//!     Authorization: Bearer {api_key}
//!     Response: `{ "data": [{ "id": "...", "owned_by": "...", ... }, ...] }`
//!   Anthropic: `GET {base_url}/v1/models`
//!     x-api-key, anthropic-version: 2023-06-01
//!     Response: `{ "data": [{ "id": "...", "display_name": "...", ... }, ...] }`
//!   Gemini: `GET {base_url}/v1beta/models`
//!     x-goog-api-key
//!     Response: `{ "models": [{ "name": "models/...", "displayName": "...", ... }] }`
//!   Ollama (auto-detected by base_url containing :11434 or /api): `GET {base_url}/api/tags`
//!     Response: `{ "models": [{ "name": "llama3:8b", "size": ..., ... }] }`
//!
//! Catalog entries are emitted with `spec: None`, so the picker side panel
//! won't show fabricated Intelligence / Speed / Cost bars for third-party
//! models — those are Warp-specific benchmarks. `disable_reason: None`
//! since we already have a key configured for the chosen provider.

use std::collections::HashMap;
use std::time::Duration;

use ai::direct_backend::{current_snapshot, DirectProviderKind};
use ai::LLMId;
use anyhow::{anyhow, Context};
use reqwest::Client;
use serde::Deserialize;

use crate::ai::llms::{
    AvailableLLMs, LLMContextWindow, LLMInfo, LLMProvider, LLMUsageMetadata, ModelsByFeature,
};

const HTTP_TIMEOUT: Duration = Duration::from_secs(15);

/// Detect Ollama by URL shape — it uses `/api/tags`, not `/v1/models`.
fn looks_like_ollama(base_url: &str) -> bool {
    base_url.contains(":11434") || base_url.contains("/api/")
}

/// Top-level entry. Reads the active provider from `DirectBackendConfig` snapshot,
/// fetches its model list, returns a fully-populated `ModelsByFeature` ready for
/// `LLMPreferences::on_server_update`. Returns `None` when no provider is
/// configured (caller should fall back to the upstream GraphQL fetch).
pub async fn fetch_dynamic_catalog() -> Option<anyhow::Result<ModelsByFeature>> {
    let snap = current_snapshot();
    for kind in [
        DirectProviderKind::Anthropic,
        DirectProviderKind::OpenAi,
        DirectProviderKind::Gemini,
    ] {
        let overrides = match kind {
            DirectProviderKind::Anthropic => &snap.anthropic,
            DirectProviderKind::OpenAi => &snap.openai,
            DirectProviderKind::Gemini => &snap.gemini,
            DirectProviderKind::OpenAiCompatible => continue,
        };
        let api_key = overrides.api_key.trim();
        if api_key.is_empty() {
            continue;
        }
        let base_url = if overrides.base_url.trim().is_empty() {
            default_base_url(kind).to_string()
        } else {
            super::normalize_base_url(&overrides.base_url)
        };
        return Some(fetch_for_provider(kind, &base_url, api_key).await);
    }
    None
}

fn default_base_url(kind: DirectProviderKind) -> &'static str {
    match kind {
        DirectProviderKind::OpenAi | DirectProviderKind::OpenAiCompatible => {
            "https://api.openai.com"
        }
        DirectProviderKind::Anthropic => "https://api.anthropic.com",
        DirectProviderKind::Gemini => "https://generativelanguage.googleapis.com",
    }
}

async fn fetch_for_provider(
    kind: DirectProviderKind,
    base_url: &str,
    api_key: &str,
) -> anyhow::Result<ModelsByFeature> {
    let infos = match kind {
        DirectProviderKind::OpenAi | DirectProviderKind::OpenAiCompatible => {
            if looks_like_ollama(base_url) {
                fetch_ollama(base_url).await?
            } else {
                fetch_openai_like(base_url, api_key).await?
            }
        }
        DirectProviderKind::Anthropic => fetch_anthropic(base_url, api_key).await?,
        DirectProviderKind::Gemini => fetch_gemini(base_url, api_key).await?,
    };
    if infos.is_empty() {
        return Err(anyhow!("provider returned an empty model list"));
    }
    build_models_by_feature(infos)
}

/// Project a flat `Vec<LLMInfo>` into the 4-feature catalog. The same list is
/// reused for every feature: third-party providers don't differentiate by
/// agent/coding/cli/computer-use the way Warp's internal routing does, and
/// the picker's tab UI still works (each tab renders the same set).
fn build_models_by_feature(infos: Vec<LLMInfo>) -> anyhow::Result<ModelsByFeature> {
    let default_id = infos[0].id.clone();
    let agent_mode = AvailableLLMs::new(default_id.clone(), infos.clone(), None)?;
    let coding = AvailableLLMs::new(default_id.clone(), infos.clone(), None)?;
    let cli_agent = AvailableLLMs::new(default_id, infos, None)?;
    Ok(ModelsByFeature {
        agent_mode,
        coding,
        cli_agent: Some(cli_agent),
        computer_use: None,
    })
}

// ── OpenAI / OpenAI-compatible ──────────────────────────────────────────────

#[derive(Deserialize)]
struct OpenAiModelsResponse {
    data: Vec<OpenAiModelEntry>,
}

#[derive(Deserialize)]
struct OpenAiModelEntry {
    id: String,
    #[serde(default)]
    #[allow(dead_code)]
    owned_by: Option<String>,
}

async fn fetch_openai_like(base_url: &str, api_key: &str) -> anyhow::Result<Vec<LLMInfo>> {
    let url = format!("{base_url}/v1/models");
    let client = Client::builder()
        .timeout(HTTP_TIMEOUT)
        .build()
        .context("OpenAI catalog client init")?;
    let resp = client
        .get(&url)
        .bearer_auth(api_key)
        .send()
        .await
        .context("OpenAI catalog transport error")?;
    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(anyhow!(
            "OpenAI catalog HTTP {}: {}",
            status.as_u16(),
            truncate(&body, 256)
        ));
    }
    let parsed: OpenAiModelsResponse = serde_json::from_str(&body)
        .with_context(|| format!("OpenAI catalog parse: {}", truncate(&body, 256)))?;
    let mut ids: Vec<String> = parsed.data.into_iter().map(|m| m.id).collect();
    ids.sort();
    Ok(ids
        .into_iter()
        .map(|id| build_info(LLMProvider::OpenAI, &id, &id))
        .collect())
}

// ── Anthropic ────────────────────────────────────────────────────────────────

#[derive(Deserialize)]
struct AnthropicModelsResponse {
    data: Vec<AnthropicModelEntry>,
}

#[derive(Deserialize)]
struct AnthropicModelEntry {
    id: String,
    #[serde(default)]
    display_name: Option<String>,
}

async fn fetch_anthropic(base_url: &str, api_key: &str) -> anyhow::Result<Vec<LLMInfo>> {
    let url = format!("{base_url}/v1/models");
    let client = Client::builder()
        .timeout(HTTP_TIMEOUT)
        .build()
        .context("Anthropic catalog client init")?;
    let resp = client
        .get(&url)
        .header("x-api-key", api_key)
        .header("anthropic-version", "2023-06-01")
        .send()
        .await
        .context("Anthropic catalog transport error")?;
    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(anyhow!(
            "Anthropic catalog HTTP {}: {}",
            status.as_u16(),
            truncate(&body, 256)
        ));
    }
    let parsed: AnthropicModelsResponse = serde_json::from_str(&body)
        .with_context(|| format!("Anthropic catalog parse: {}", truncate(&body, 256)))?;
    Ok(parsed
        .data
        .into_iter()
        .map(|m| {
            let display = m.display_name.unwrap_or_else(|| m.id.clone());
            build_info(LLMProvider::Anthropic, &m.id, &display)
        })
        .collect())
}

// ── Gemini ──────────────────────────────────────────────────────────────────

#[derive(Deserialize)]
struct GeminiModelsResponse {
    #[serde(default)]
    models: Vec<GeminiModelEntry>,
}

#[derive(Deserialize)]
struct GeminiModelEntry {
    /// Always prefixed with "models/" — strip it for the wire id.
    name: String,
    #[serde(default, rename = "displayName")]
    display_name: Option<String>,
    #[serde(default, rename = "supportedGenerationMethods")]
    supported_methods: Vec<String>,
}

async fn fetch_gemini(base_url: &str, api_key: &str) -> anyhow::Result<Vec<LLMInfo>> {
    let url = format!("{base_url}/v1beta/models");
    let client = Client::builder()
        .timeout(HTTP_TIMEOUT)
        .build()
        .context("Gemini catalog client init")?;
    let resp = client
        .get(&url)
        .header("x-goog-api-key", api_key)
        .send()
        .await
        .context("Gemini catalog transport error")?;
    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(anyhow!(
            "Gemini catalog HTTP {}: {}",
            status.as_u16(),
            truncate(&body, 256)
        ));
    }
    let parsed: GeminiModelsResponse = serde_json::from_str(&body)
        .with_context(|| format!("Gemini catalog parse: {}", truncate(&body, 256)))?;
    Ok(parsed
        .models
        .into_iter()
        // Filter to chat-capable models — Gemini lists embedding/image models too.
        .filter(|m| {
            m.supported_methods.is_empty()
                || m.supported_methods
                    .iter()
                    .any(|s| s == "generateContent" || s == "streamGenerateContent")
        })
        .map(|m| {
            let id = m.name.strip_prefix("models/").unwrap_or(&m.name).to_string();
            let display = m.display_name.unwrap_or_else(|| id.clone());
            build_info(LLMProvider::Google, &id, &display)
        })
        .collect())
}

// ── Ollama ──────────────────────────────────────────────────────────────────

#[derive(Deserialize)]
struct OllamaTagsResponse {
    #[serde(default)]
    models: Vec<OllamaTagEntry>,
}

#[derive(Deserialize)]
struct OllamaTagEntry {
    name: String,
}

async fn fetch_ollama(base_url: &str) -> anyhow::Result<Vec<LLMInfo>> {
    let url = format!("{base_url}/api/tags");
    let client = Client::builder()
        .timeout(HTTP_TIMEOUT)
        .build()
        .context("Ollama catalog client init")?;
    let resp = client
        .get(&url)
        .send()
        .await
        .context("Ollama catalog transport error (is `ollama serve` running?)")?;
    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(anyhow!(
            "Ollama catalog HTTP {}: {}",
            status.as_u16(),
            truncate(&body, 256)
        ));
    }
    let parsed: OllamaTagsResponse = serde_json::from_str(&body)
        .with_context(|| format!("Ollama catalog parse: {}", truncate(&body, 256)))?;
    Ok(parsed
        .models
        .into_iter()
        .map(|m| build_info(LLMProvider::Unknown, &m.name, &m.name))
        .collect())
}

/// Fetches `(model_id, optional_alias)` pairs for an arbitrary user-entered custom endpoint
/// from `{base}/v1/models` (with fallbacks to `{base}/models`, Bearer auth on Anthropic relays,
/// and Ollama `/api/tags`).
pub(crate) async fn fetch_models_for_custom_endpoint(
    raw_url: &str,
    api_key: &str,
    is_anthropic: bool,
) -> anyhow::Result<Vec<(String, Option<String>)>> {
    let base_url = super::normalize_base_url(raw_url);
    if base_url.is_empty() {
        return Err(anyhow!("Endpoint URL 不能为空"));
    }
    let api_key = api_key.trim();
    if api_key.is_empty() {
        return Err(anyhow!("API key 不能为空"));
    }

    let client = Client::builder()
        .timeout(HTTP_TIMEOUT)
        .build()
        .context("HTTP client init failed")?;

    #[derive(Deserialize)]
    struct CustomModelsEnvelope {
        #[serde(default)]
        data: Vec<CustomModelEntry>,
        #[serde(default)]
        models: Vec<OllamaTagEntry>,
    }

    #[derive(Deserialize)]
    struct CustomModelEntry {
        id: String,
        #[serde(default)]
        display_name: Option<String>,
        #[serde(default)]
        owned_by: Option<String>,
        #[serde(default)]
        provider: Option<String>,
    }

    fn format_vendor_label(raw: &str) -> Option<String> {
        let trimmed = raw.trim().trim_matches(|c| c == '/' || c == ':' || c == '-');
        if trimmed.is_empty() {
            return None;
        }
        let lower = trimmed.to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "system"
                | "custom"
                | "user"
                | "default"
                | "unknown"
                | "library"
                | "organization-owner"
                | "magpie"
        ) {
            return None;
        }
        let nice = match lower.as_str() {
            "qoder" => "Qoder".to_string(),
            "workbuddy" => "Workbuddy".to_string(),
            "workbuddyai" | "workbuddy-ai" | "workbuddy_ai" => "WorkbuddyAI".to_string(),
            "openai" => "OpenAI".to_string(),
            "anthropic" => "Anthropic".to_string(),
            "deepseek" => "DeepSeek".to_string(),
            "google" => "Google".to_string(),
            "codex" => "Codex".to_string(),
            "xai" => "xAI".to_string(),
            "qwen" => "Qwen".to_string(),
            "kimi" => "Kimi".to_string(),
            "glm" | "zhipu" => "Zhipu".to_string(),
            "minimax" => "MiniMax".to_string(),
            "moonshot" => "Moonshot".to_string(),
            "siliconflow" => "SiliconFlow".to_string(),
            "openrouter" => "OpenRouter".to_string(),
            "doubao" | "volcengine" => "Doubao".to_string(),
            "xiaomi" => "Xiaomi".to_string(),
            "meta" => "Meta".to_string(),
            _ => {
                // Preserve existing CamelCase (e.g. "WorkbuddyAI"), else capitalize first letter.
                let has_upper = trimmed.chars().any(|c| c.is_ascii_uppercase());
                if has_upper {
                    trimmed.to_string()
                } else {
                    let mut chars = trimmed.chars();
                    match chars.next() {
                        Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
                        None => return None,
                    }
                }
            }
        };
        Some(nice)
    }

    fn extract_vendor(
        id: &str,
        provider: Option<&str>,
        owned_by: Option<&str>,
    ) -> Option<String> {
        if let Some((prefix, _)) = id.split_once('/')
            && let Some(v) = format_vendor_label(prefix)
        {
            return Some(v);
        }
        if let Some(p) = provider
            && let Some(v) = format_vendor_label(p)
        {
            return Some(v);
        }
        if let Some(o) = owned_by
            && let Some(v) = format_vendor_label(o)
        {
            return Some(v);
        }
        None
    }

    let try_parse = |body: &str| -> anyhow::Result<Vec<(String, Option<String>)>> {
        let parsed: CustomModelsEnvelope = serde_json::from_str(body)
            .map_err(|_| anyhow!("无法解析模型列表响应: {}", truncate(body, 180)))?;

        if !parsed.data.is_empty() {
            let mut entries: Vec<(String, Option<String>, Option<String>)> = parsed
                .data
                .into_iter()
                .filter_map(|m| {
                    let id = m.id.trim().to_string();
                    if id.is_empty() {
                        return None;
                    }
                    let dn = m
                        .display_name
                        .map(|d| d.trim().to_string())
                        .filter(|d| !d.is_empty());
                    let vendor =
                        extract_vendor(&id, m.provider.as_deref(), m.owned_by.as_deref());
                    Some((id, dn, vendor))
                })
                .collect();

            entries.sort_by(|a, b| a.0.cmp(&b.0));
            entries.dedup_by(|a, b| a.0 == b.0);

            // Count how many models share the same base display name (case-insensitive)
            // so duplicates (e.g. GLM-5.4 from Qoder vs Workbuddy vs WorkbuddyAI)
            // automatically get their upstream vendor appended.
            let mut base_counts: HashMap<String, usize> = HashMap::new();
            for (id, dn, _) in &entries {
                let base = dn
                    .as_deref()
                    .unwrap_or_else(|| id.split_once('/').map(|(_, r)| r).unwrap_or(id.as_str()));
                *base_counts.entry(base.to_ascii_lowercase()).or_insert(0) += 1;
            }

            let out = entries
                .into_iter()
                .map(|(id, dn, vendor)| {
                    let base = dn
                        .as_deref()
                        .unwrap_or_else(|| {
                            id.split_once('/').map(|(_, r)| r).unwrap_or(id.as_str())
                        });
                    let is_dup = base_counts
                        .get(&base.to_ascii_lowercase())
                        .copied()
                        .unwrap_or(0)
                        > 1;
                    let has_slash_prefix = id.contains('/');

                    let alias = match (dn.as_deref(), vendor.as_deref()) {
                        (Some(name), Some(v))
                            if (is_dup || has_slash_prefix)
                                && !name.to_ascii_lowercase().contains(&v.to_ascii_lowercase()) =>
                        {
                            Some(format!("{name} {v}"))
                        }
                        (Some(name), _) if name != id => Some(name.to_string()),
                        (None, Some(v))
                            if is_dup
                                && !base.to_ascii_lowercase().contains(&v.to_ascii_lowercase()) =>
                        {
                            Some(format!("{base} {v}"))
                        }
                        _ => None,
                    };
                    (id, alias)
                })
                .collect();
            return Ok(out);
        }

        if !parsed.models.is_empty() {
            let mut out: Vec<(String, Option<String>)> = parsed
                .models
                .into_iter()
                .filter(|m| !m.name.trim().is_empty())
                .map(|m| (m.name.trim().to_string(), None))
                .collect();
            out.sort_by(|a, b| a.0.cmp(&b.0));
            out.dedup_by(|a, b| a.0 == b.0);
            return Ok(out);
        }

        Err(anyhow!("无法解析模型列表响应: {}", truncate(body, 180)))
    };

    let candidate_urls = [
        format!("{base_url}/v1/models"),
        format!("{base_url}/models"),
    ];
    let mut last_err: Option<anyhow::Error> = None;

    for url in &candidate_urls {
        let resp = if is_anthropic {
            let r = client
                .get(url)
                .header("x-api-key", api_key)
                .header("anthropic-version", "2023-06-01")
                .send()
                .await;
            match r {
                Ok(resp) if resp.status().as_u16() == 401 || resp.status().as_u16() == 403 => {
                    client.get(url).bearer_auth(api_key).send().await
                }
                other => other,
            }
        } else {
            client.get(url).bearer_auth(api_key).send().await
        };

        match resp {
            Ok(r) => {
                let status = r.status();
                let body = r.text().await.unwrap_or_default();
                if status.is_success() {
                    let models = try_parse(&body)?;
                    if !models.is_empty() {
                        return Ok(models);
                    }
                    last_err = Some(anyhow!("接口返回了空的模型列表"));
                } else {
                    last_err = Some(anyhow!(
                        "HTTP {} ({}): {}",
                        status.as_u16(),
                        url,
                        truncate(&body, 160)
                    ));
                    // Only fall through to next URL on 404/405; auth/5xx errors stop early
                    if status.as_u16() != 404 && status.as_u16() != 405 {
                        break;
                    }
                }
            }
            Err(e) => {
                last_err = Some(anyhow!("请求失败 ({url}): {e}"));
                break;
            }
        }
    }

    Err(last_err.unwrap_or_else(|| anyhow!("未能获取到模型列表")))
}

// ── Helpers ──────────────────────────────────────────────────────────────────

fn build_info(provider: LLMProvider, id: &str, display: &str) -> LLMInfo {
    LLMInfo {
        display_name: display.to_string(),
        base_model_name: id.to_string(),
        id: LLMId::from(id),
        reasoning_level: None,
        usage_metadata: LLMUsageMetadata {
            request_multiplier: 1,
            credit_multiplier: None,
        },
        description: None,
        // Already authenticated — we have the key on file.
        disable_reason: None,
        // Conservatively false; users who know better can still use these
        // models with vision-capable requests, but the picker won't
        // misadvertise (e.g. `gpt-4o-mini` *does* support vision but the
        // /v1/models endpoint doesn't expose that flag).
        vision_supported: false,
        // None → picker side panel hides the bars (Phase 3 of M4.3 ships the
        // "no benchmark" rendering path).
        spec: None,
        provider,
        host_configs: HashMap::new(),
        discount_percentage: None,
        context_window: LLMContextWindow::default(),
    }
}

fn truncate(s: &str, max: usize) -> String {
    if s.len() <= max {
        s.to_string()
    } else {
        let mut end = max;
        while !s.is_char_boundary(end) && end > 0 {
            end -= 1;
        }
        format!("{}…", &s[..end])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ollama_url_detection() {
        assert!(looks_like_ollama("http://localhost:11434"));
        assert!(looks_like_ollama("http://192.168.1.50:11434"));
        assert!(looks_like_ollama("http://gateway/api/v1"));
        assert!(!looks_like_ollama("https://api.openai.com"));
        assert!(!looks_like_ollama("https://api.deepseek.com"));
    }

    #[test]
    fn truncate_respects_utf8_boundary() {
        let s = "中文测试";
        let t = truncate(s, 5);
        assert!(s.starts_with(&t.trim_end_matches('…')));
    }

    #[test]
    fn parses_openai_response() {
        let body = r#"{"data":[{"id":"gpt-4o-mini","object":"model","owned_by":"openai"},{"id":"gpt-4o"}]}"#;
        let parsed: OpenAiModelsResponse = serde_json::from_str(body).unwrap();
        assert_eq!(parsed.data.len(), 2);
        assert_eq!(parsed.data[0].id, "gpt-4o-mini");
    }

    #[test]
    fn parses_anthropic_response() {
        let body = r#"{"data":[{"id":"claude-sonnet-4-6","display_name":"Claude Sonnet 4.6"}]}"#;
        let parsed: AnthropicModelsResponse = serde_json::from_str(body).unwrap();
        assert_eq!(parsed.data[0].id, "claude-sonnet-4-6");
        assert_eq!(parsed.data[0].display_name.as_deref(), Some("Claude Sonnet 4.6"));
    }

    #[test]
    fn parses_gemini_response() {
        let body = r#"{
            "models": [
                {"name":"models/gemini-2.5-flash","displayName":"Gemini 2.5 Flash","supportedGenerationMethods":["generateContent"]},
                {"name":"models/text-embedding-004","displayName":"Embedding","supportedGenerationMethods":["embedContent"]}
            ]
        }"#;
        let parsed: GeminiModelsResponse = serde_json::from_str(body).unwrap();
        assert_eq!(parsed.models.len(), 2);
    }

    #[test]
    fn parses_ollama_response() {
        let body = r#"{"models":[{"name":"llama3:8b","size":1000},{"name":"qwen2.5:14b"}]}"#;
        let parsed: OllamaTagsResponse = serde_json::from_str(body).unwrap();
        assert_eq!(parsed.models.len(), 2);
        assert_eq!(parsed.models[0].name, "llama3:8b");
    }
}
