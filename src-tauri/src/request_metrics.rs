use serde_json::Value;
use std::time::Instant;

#[derive(Debug, Clone, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestMetadata {
    pub client: String,
    pub protocol: String,
    pub request_path: String,
    pub model: Option<String>,
    pub reasoning_effort: Option<String>,
    pub streaming: bool,
}

#[derive(Debug, Clone, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageMetrics {
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub cache_read_tokens: Option<u64>,
    pub cache_write_tokens: Option<u64>,
    pub reasoning_tokens: Option<u64>,
    pub total_tokens: Option<u64>,
}

#[derive(Debug, Clone)]
pub struct ResponseObservation {
    pub usage: UsageMetrics,
    pub first_token_latency_ms: Option<u64>,
    buffer: Vec<u8>,
    started: Instant,
}

impl ResponseObservation {
    pub fn new(started: Instant) -> Self {
        Self {
            usage: UsageMetrics::default(),
            first_token_latency_ms: None,
            buffer: Vec::new(),
            started,
        }
    }

    pub fn observe(&mut self, bytes: &[u8], streaming: bool, protocol: &str) {
        if streaming {
            self.buffer.extend_from_slice(bytes);
            while let Some(pos) = self.buffer.iter().position(|byte| *byte == b'\n') {
                let line: Vec<u8> = self.buffer.drain(..=pos).collect();
                let line = String::from_utf8_lossy(&line).trim().to_string();
                let payload = line.strip_prefix("data:").map(str::trim).unwrap_or("");
                if payload.is_empty() || payload == "[DONE]" {
                    continue;
                }
                if let Ok(value) = serde_json::from_str::<Value>(payload) {
                    self.observe_value(&value, protocol);
                }
            }
        } else {
            self.buffer.extend_from_slice(bytes);
            if let Ok(value) = serde_json::from_slice::<Value>(&self.buffer) {
                self.observe_value(&value, protocol);
                self.buffer.clear();
            }
            if self.first_token_latency_ms.is_none() {
                self.first_token_latency_ms = Some(self.started.elapsed().as_millis() as u64);
            }
        }
    }

    fn observe_value(&mut self, value: &Value, protocol: &str) {
        if has_output(value) && self.first_token_latency_ms.is_none() {
            self.first_token_latency_ms = Some(self.started.elapsed().as_millis() as u64);
        }
        let usage = value
            .get("usage")
            .or_else(|| {
                value
                    .get("response")
                    .and_then(|response| response.get("usage"))
            })
            .unwrap_or(value);
        if protocol == "anthropic" {
            self.usage.input_tokens = number(usage, "input_tokens").or(self.usage.input_tokens);
            self.usage.output_tokens = number(usage, "output_tokens").or(self.usage.output_tokens);
            self.usage.cache_read_tokens =
                number(usage, "cache_read_input_tokens").or(self.usage.cache_read_tokens);
            self.usage.cache_write_tokens =
                number(usage, "cache_creation_input_tokens").or(self.usage.cache_write_tokens);
        } else {
            self.usage.input_tokens = number(usage, "input_tokens")
                .or_else(|| number(usage, "prompt_tokens"))
                .or(self.usage.input_tokens);
            self.usage.output_tokens = number(usage, "output_tokens")
                .or_else(|| number(usage, "completion_tokens"))
                .or(self.usage.output_tokens);
            self.usage.total_tokens = number(usage, "total_tokens").or(self.usage.total_tokens);
            let details = usage
                .get("input_token_details")
                .or_else(|| usage.get("prompt_tokens_details"));
            self.usage.cache_read_tokens = details
                .and_then(|v| number(v, "cached_tokens"))
                .or(self.usage.cache_read_tokens);
            self.usage.reasoning_tokens = usage
                .get("output_token_details")
                .and_then(|v| number(v, "reasoning_tokens"))
                .or(self.usage.reasoning_tokens);
        }
    }

    pub fn finish(mut self, streaming: bool, protocol: &str) -> (UsageMetrics, Option<u64>) {
        if !self.buffer.is_empty() {
            let remaining = std::mem::take(&mut self.buffer);
            if streaming {
                self.observe(&remaining, true, protocol);
            } else if let Ok(value) = serde_json::from_slice::<Value>(&remaining) {
                self.observe_value(&value, protocol);
            }
        }
        (self.usage, self.first_token_latency_ms)
    }
}

fn has_output(value: &Value) -> bool {
    let chat_content = value
        .get("choices")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|choice| choice.get("delta"))
        .filter_map(|delta| delta.get("content"))
        .filter_map(Value::as_str)
        .any(|content| !content.is_empty());

    chat_content
        || value
            .get("delta")
            .and_then(Value::as_str)
            .is_some_and(|text| !text.is_empty())
        || value
            .get("delta")
            .and_then(|delta| delta.get("text"))
            .and_then(Value::as_str)
            .is_some_and(|text| !text.is_empty())
        || value
            .get("text")
            .and_then(Value::as_str)
            .is_some_and(|text| !text.is_empty())
        || value
            .get("content")
            .and_then(Value::as_array)
            .is_some_and(|items| !items.is_empty())
}

fn number(value: &Value, key: &str) -> Option<u64> {
    value.get(key).and_then(Value::as_u64)
}

pub fn metadata(
    path: &str,
    headers: &axum::http::HeaderMap,
    body: &[u8],
    protocol: &str,
) -> RequestMetadata {
    let value = serde_json::from_slice::<Value>(body).unwrap_or(Value::Null);
    let client = headers
        .get("user-agent")
        .and_then(|v| v.to_str().ok())
        .map(|ua| {
            let lower = ua.to_ascii_lowercase();
            if lower.contains("claude") {
                "Claude CLI"
            } else if lower.contains("opencode") {
                "OpenCode"
            } else if lower.contains("codex") {
                "Codex"
            } else {
                "未知客户端"
            }
        })
        .unwrap_or("未知客户端")
        .to_string();
    let model = value
        .get("model")
        .and_then(Value::as_str)
        .map(str::to_string);
    let reasoning_effort = value
        .get("reasoning_effort")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| {
            value
                .get("reasoning")
                .and_then(|v| v.get("effort"))
                .and_then(Value::as_str)
                .map(str::to_string)
        });
    let streaming = value
        .get("stream")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    RequestMetadata {
        client,
        protocol: protocol.to_string(),
        request_path: path.to_string(),
        model,
        reasoning_effort,
        streaming,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn maps_openai_responses_usage() {
        let mut o = ResponseObservation::new(Instant::now());
        o.observe(
            br#"{"usage":{"input_tokens":12,"output_tokens":8,"total_tokens":20}}"#,
            false,
            "openai",
        );
        let (u, _) = o.finish(false, "openai");
        assert_eq!(
            (u.input_tokens, u.output_tokens, u.total_tokens),
            (Some(12), Some(8), Some(20))
        );
    }
    #[test]
    fn maps_anthropic_stream_cache_usage() {
        let mut o = ResponseObservation::new(Instant::now());
        o.observe(
            b"data: {\"type\":\"content_block_delta\",\"delta\":{\"text\":\"hi\"}}\n",
            true,
            "anthropic",
        );
        o.observe(b"data: {\"type\":\"message_delta\",\"usage\":{\"output_tokens\":4,\"cache_read_input_tokens\":9}}\n", true, "anthropic");
        let (u, ttft) = o.finish(true, "anthropic");
        assert_eq!((u.output_tokens, u.cache_read_tokens), (Some(4), Some(9)));
        assert!(ttft.is_some());
    }
    #[test]
    fn maps_openai_response_sse_usage_and_ttft() {
        let mut o = ResponseObservation::new(Instant::now());
        o.observe(
            b"data: {\"type\":\"response.output_text.delta\",\"delta\":\"hi\"}\n",
            true,
            "openai",
        );
        o.observe(b"data: {\"type\":\"response.completed\",\"response\":{\"usage\":{\"input_tokens\":3,\"output_tokens\":5,\"total_tokens\":8}}}\n", true, "openai");
        let (u, ttft) = o.finish(true, "openai");
        assert_eq!(
            (u.input_tokens, u.output_tokens, u.total_tokens),
            (Some(3), Some(5), Some(8))
        );
        assert!(ttft.is_some());
    }
    #[test]
    fn chat_completions_role_and_empty_content_do_not_set_ttft() {
        let mut observation = ResponseObservation::new(Instant::now());
        observation.observe(
            b"data: {\"choices\":[{\"delta\":{\"role\":\"assistant\",\"content\":\"\"}}]}\n",
            true,
            "openai",
        );
        let (_, ttft) = observation.finish(true, "openai");
        assert_eq!(ttft, None);
    }
    #[test]
    fn chat_completions_content_sets_ttft() {
        let mut observation = ResponseObservation::new(Instant::now());
        observation.observe(
            b"data: {\"choices\":[{\"delta\":{\"role\":\"assistant\"}}]}\n",
            true,
            "openai",
        );
        assert_eq!(observation.first_token_latency_ms, None);
        observation.observe(
            b"data: {\"choices\":[{\"delta\":{\"content\":\"hello\"}}]}\n",
            true,
            "openai",
        );
        assert!(observation.first_token_latency_ms.is_some());
    }
    #[test]
    fn missing_usage_stays_unknown() {
        let mut o = ResponseObservation::new(Instant::now());
        o.observe(br#"{"output":"hello"}"#, false, "openai");
        let (u, _) = o.finish(false, "openai");
        assert!(u.input_tokens.is_none() && u.output_tokens.is_none());
    }
}
