use crate::domain::capability::ApiCapability;
use crate::domain::provider_address::capability_url;
use crate::network::client::{OutboundHttpClient, OutboundRequest, ProxyPolicy};
use crate::request_lifecycle::{FailureStage, RequestLifecycleDraft, RequestLifecycleHub};
use crate::router::snapshot::RoutingSnapshot;
use crate::storage::request_store::{ImageRecord, RequestRecord, RequestStore};
use axum::http::{HeaderMap, HeaderValue, Method, header};
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use url::Url;

pub const IMAGE_MODEL: &str = "gpt-image-2";
const IMAGE_TIMEOUT: Duration = Duration::from_secs(240);
const MAX_IMAGE_BYTES: usize = 40 * 1024 * 1024;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct ImageGenerationArgs {
    pub prompt: Option<String>,
    pub size: Option<String>,
    pub quality: Option<String>,
    pub output_format: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GeneratedImage {
    pub image_id: String,
    pub request_id: String,
    pub model: String,
    pub provider_id: String,
    pub provider_name: String,
    pub file_path: String,
    pub mime_type: String,
    pub bytes: u64,
}

#[derive(Clone)]
pub struct ImageService {
    snapshot: Arc<std::sync::RwLock<Option<Arc<RoutingSnapshot>>>>,
    request_store: RequestStore,
    lifecycle: RequestLifecycleHub,
    outbound: OutboundHttpClient,
    image_root: PathBuf,
}

impl ImageService {
    pub fn new(
        snapshot: Arc<std::sync::RwLock<Option<Arc<RoutingSnapshot>>>>,
        request_store: RequestStore,
        lifecycle: RequestLifecycleHub,
        outbound: OutboundHttpClient,
        image_root: PathBuf,
    ) -> Self {
        Self {
            snapshot,
            request_store,
            lifecycle,
            outbound,
            image_root,
        }
    }

    pub async fn generate(&self, args: ImageGenerationArgs) -> Result<GeneratedImage, ImageError> {
        let prompt = args.prompt.unwrap_or_default().trim().to_string();
        if prompt.is_empty() {
            return Err(ImageError::bad_request("参数校验失败：提示词不能为空"));
        }
        if prompt.chars().count() > 32000 {
            return Err(ImageError::bad_request(
                "参数校验失败：提示词超过 32000 字符",
            ));
        }
        let size = normalized_choice(
            args.size.as_deref(),
            &["1024x1024", "1536x1024", "1024x1536", "auto"],
            "1024x1024",
            "size",
        )?;
        let quality = normalized_choice(
            args.quality.as_deref(),
            &["low", "medium", "high", "auto"],
            "auto",
            "quality",
        )?;
        let output_format = normalized_choice(
            args.output_format.as_deref(),
            &["png", "jpeg", "webp"],
            "png",
            "output_format",
        )?;

        let request_id = uuid::Uuid::new_v4().to_string();
        let started = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| ImageError::internal("保存失败：系统时间无效"))?;
        self.lifecycle.publish(RequestLifecycleDraft::started(
            request_id.clone(),
            "Codex",
            "openai",
            Some(IMAGE_MODEL.to_string()),
        ));

        let Some(candidates) = self
            .snapshot
            .read()
            .ok()
            .and_then(|guard| guard.clone())
            .and_then(|snapshot| {
                Some(snapshot.candidates(ApiCapability::OpenAiImageGeneration, IMAGE_MODEL))
            })
        else {
            return self.fail_no_upstream(
                &request_id,
                started,
                "路由失败：没有可用 gpt-image-2 供应商",
            );
        };
        if candidates.is_empty() {
            return self.fail_no_upstream(
                &request_id,
                started,
                "路由失败：没有可用 gpt-image-2 供应商",
            );
        }

        let mut failures = Vec::new();
        for endpoint in candidates {
            self.lifecycle.publish(RequestLifecycleDraft::selected(
                request_id.clone(),
                "Codex",
                "openai",
                endpoint.provider_id.clone(),
                Some(IMAGE_MODEL.to_string()),
                0,
            ));
            let url = match capability_url(
                &endpoint.base_url,
                endpoint.full_url,
                ApiCapability::OpenAiImageGeneration,
            ) {
                Ok(url) => url,
                Err(message) => {
                    failures.push(format!("{}: {message}", endpoint.provider_name));
                    continue;
                }
            };
            let mut headers = HeaderMap::new();
            headers.insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/json"),
            );
            if let Some(api_key) = endpoint.api_key.as_deref() {
                if let Ok(value) = format!("Bearer {api_key}").parse() {
                    headers.insert(header::AUTHORIZATION, value);
                }
            }
            let body = json!({
                "model": IMAGE_MODEL,
                "prompt": prompt,
                "n": 1,
                "size": size,
                "quality": quality,
                "output_format": output_format,
            });
            let upstream_started = std::time::Instant::now();
            let response = match self
                .outbound
                .send(OutboundRequest {
                    proxy_policy: endpoint.proxy_policy,
                    method: Method::POST,
                    url,
                    headers,
                    body: serde_json::to_vec(&body).unwrap_or_default(),
                    timeout: Some(IMAGE_TIMEOUT),
                })
                .await
            {
                Ok(response) => response,
                Err(error) => {
                    failures.push(format!(
                        "{}: 上游请求失败（{}）",
                        endpoint.provider_name, error
                    ));
                    continue;
                }
            };
            let status = response.status();
            let response_body = match response.bytes().await {
                Ok(bytes) => bytes,
                Err(_) => {
                    failures.push(format!("{}: 读取上游响应失败", endpoint.provider_name));
                    continue;
                }
            };
            if !status.is_success() {
                failures.push(format!(
                    "{}: HTTP {}",
                    endpoint.provider_name,
                    status.as_u16()
                ));
                if status == axum::http::StatusCode::BAD_REQUEST {
                    break;
                }
                continue;
            }
            let payload: Value = match serde_json::from_slice(&response_body) {
                Ok(value) => value,
                Err(_) => {
                    failures.push(format!("{}: 响应解析失败", endpoint.provider_name));
                    continue;
                }
            };
            let Some(first) = payload.pointer("/data/0").cloned() else {
                failures.push(format!("{}: 上游未返回图片", endpoint.provider_name));
                continue;
            };
            let bytes = if let Some(encoded) = first.get("b64_json").and_then(Value::as_str) {
                match base64::engine::general_purpose::STANDARD.decode(encoded) {
                    Ok(bytes) => bytes,
                    Err(_) => {
                        failures.push(format!("{}: 图片解码失败", endpoint.provider_name));
                        continue;
                    }
                }
            } else if let Some(image_url) = first
                .get("url")
                .and_then(Value::as_str)
                .and_then(|value| Url::parse(value).ok())
            {
                match self.download(image_url, endpoint.proxy_policy).await {
                    Ok(bytes) => bytes,
                    Err(message) => {
                        failures.push(format!("{}: {message}", endpoint.provider_name));
                        continue;
                    }
                }
            } else {
                failures.push(format!("{}: 上游响应缺少图片内容", endpoint.provider_name));
                continue;
            };
            if bytes.len() > MAX_IMAGE_BYTES {
                failures.push(format!("{}: 图片超过 40 MB", endpoint.provider_name));
                continue;
            }
            let Some(mime_type) = detect_mime(&bytes) else {
                failures.push(format!("{}: 图片格式不支持", endpoint.provider_name));
                continue;
            };
            let extension = mime_type.trim_start_matches("image/");
            let image_id = uuid::Uuid::new_v4().to_string();
            let created = chrono_dir_name(started.as_secs());
            let directory = self.image_root.join(created);
            if let Err(error) = std::fs::create_dir_all(&directory) {
                return Err(ImageError::internal(format!("保存失败：{error}")));
            }
            let file_path = directory.join(format!("{image_id}.{extension}"));
            if let Err(error) = std::fs::write(&file_path, &bytes) {
                return Err(ImageError::internal(format!("保存失败：{error}")));
            }
            let upstream_latency = upstream_started.elapsed().as_millis() as u64;
            self.lifecycle
                .publish(RequestLifecycleDraft::upstream_responded(
                    request_id.clone(),
                    "Codex",
                    "openai",
                    endpoint.provider_id.clone(),
                    Some(IMAGE_MODEL.to_string()),
                    0,
                    upstream_latency,
                ));
            let record = ImageRecord {
                image_id: image_id.clone(),
                request_id: request_id.clone(),
                created_at: started.as_secs() as i64,
                client: "Codex".into(),
                provider_id: endpoint.provider_id.clone(),
                provider_name: endpoint.provider_name.clone(),
                model: IMAGE_MODEL.into(),
                prompt,
                size: size.into(),
                quality: quality.into(),
                output_format: output_format.into(),
                file_path: file_path.to_string_lossy().into_owned(),
                mime_type: mime_type.into(),
                bytes: bytes.len() as i64,
                status: "success".into(),
                upstream_image_id: first.get("id").and_then(Value::as_str).map(str::to_string),
            };
            if let Err(error) = self.request_store.insert_image_record(&record) {
                let _ = std::fs::remove_file(&file_path);
                return Err(ImageError::internal(format!("保存失败：{error}")));
            }
            self.insert_request_record(
                &request_id,
                started,
                Some(&endpoint),
                Some(status.as_u16()),
                &payload,
                upstream_latency,
                Vec::new(),
                None,
                bytes.len(),
            );
            self.lifecycle.publish(RequestLifecycleDraft::finished(
                request_id.clone(),
                "Codex",
                "openai",
                Some(endpoint.provider_id.clone()),
                Some(status.as_u16()),
            ));
            if let Err(error) = self
                .request_store
                .prune_image_records(500, 90 * 24 * 60 * 60)
            {
                eprintln!("图片记录清理失败: {error}");
            }
            return Ok(GeneratedImage {
                image_id,
                request_id,
                model: IMAGE_MODEL.into(),
                provider_id: endpoint.provider_id,
                provider_name: endpoint.provider_name,
                file_path: file_path.to_string_lossy().into_owned(),
                mime_type: mime_type.into(),
                bytes: bytes.len() as u64,
            });
        }
        let reason = if failures.is_empty() {
            "上游请求失败".to_string()
        } else {
            failures.join("；")
        };
        self.fail_no_upstream(&request_id, started, &reason)
    }

    async fn download(&self, url: Url, proxy_policy: ProxyPolicy) -> Result<Vec<u8>, String> {
        let response = self
            .outbound
            .send(OutboundRequest {
                proxy_policy,
                method: Method::GET,
                url,
                headers: HeaderMap::new(),
                body: Vec::new(),
                timeout: Some(Duration::from_secs(60)),
            })
            .await
            .map_err(|error| format!("图片下载失败（{error}）"))?;
        if let Some(length) = response
            .content_length()
            .filter(|length| *length as usize > MAX_IMAGE_BYTES)
        {
            return Err(format!("图片超过 {MAX_IMAGE_BYTES} 字节（{length}）"));
        }
        let bytes = response
            .bytes()
            .await
            .map_err(|_| "图片下载失败".to_string())?;
        if bytes.len() > MAX_IMAGE_BYTES {
            return Err(format!("图片超过 {MAX_IMAGE_BYTES} 字节"));
        }
        Ok(bytes.to_vec())
    }

    fn fail_no_upstream(
        &self,
        request_id: &str,
        started: Duration,
        reason: &str,
    ) -> Result<GeneratedImage, ImageError> {
        self.insert_request_record(
            request_id,
            started,
            None,
            None,
            &Value::Null,
            0,
            Vec::new(),
            Some(reason),
            0,
        );
        self.lifecycle.publish(RequestLifecycleDraft::failed(
            request_id.to_string(),
            Some("Codex".to_string()),
            "openai",
            None,
            FailureStage::Routing,
        ));
        Err(ImageError {
            stage: "路由".into(),
            message: reason.to_string(),
            request_id: request_id.to_string(),
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn insert_request_record(
        &self,
        request_id: &str,
        started: Duration,
        endpoint: Option<&crate::router::forwarder::UpstreamEndpoint>,
        status: Option<u16>,
        payload: &Value,
        upstream_latency: u64,
        chain: Vec<String>,
        failure: Option<&str>,
        bytes: usize,
    ) {
        let usage = payload.get("usage").cloned().unwrap_or(Value::Null);
        let record = RequestRecord {
            request_id: request_id.to_string(),
            started_at: started.as_secs().to_string(),
            client: "Codex".into(),
            protocol: "openai".into(),
            request_path: "/mcp/tools/call".into(),
            model: Some(IMAGE_MODEL.into()),
            reasoning_effort: None,
            streaming: false,
            provider_id: endpoint.map(|endpoint| endpoint.provider_id.clone()),
            provider_name: endpoint.map(|endpoint| endpoint.provider_name.clone()),
            provider_endpoint: None,
            status_code: status,
            input_tokens: usage.get("input_tokens").and_then(Value::as_u64),
            output_tokens: usage.get("output_tokens").and_then(Value::as_u64),
            cache_read_tokens: None,
            cache_write_tokens: None,
            reasoning_tokens: None,
            total_tokens: usage.get("total_tokens").and_then(Value::as_u64),
            first_token_latency_ms: None,
            total_latency_ms: Some(upstream_latency),
            retry_count: chain.len() as u32,
            failover_chain: chain,
            failure_reason: failure.map(str::to_string),
            bytes: bytes as u64,
            ingress_latency_ms: Some(0),
        };
        if let Err(error) = self.request_store.insert(&record) {
            eprintln!("生图请求记录保存失败: {error}");
        }
    }
}

#[derive(Debug, Clone, thiserror::Error)]
#[error("{stage}失败：{message}（requestId={request_id}）")]
pub struct ImageError {
    pub stage: String,
    pub message: String,
    pub request_id: String,
}

impl ImageError {
    fn bad_request(message: impl Into<String>) -> Self {
        Self {
            stage: "参数校验".into(),
            message: message.into(),
            request_id: String::new(),
        }
    }
    fn internal(message: impl Into<String>) -> Self {
        Self {
            stage: "保存".into(),
            message: message.into(),
            request_id: String::new(),
        }
    }
}

fn normalized_choice(
    value: Option<&str>,
    allowed: &[&str],
    default: &str,
    field: &str,
) -> Result<String, ImageError> {
    let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(default.to_string());
    };
    if allowed.contains(&value) {
        Ok(value.to_string())
    } else {
        Err(ImageError::bad_request(&format!(
            "参数校验失败：{field} 只支持 {}",
            allowed.join("、")
        )))
    }
}

fn detect_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0x89, 0x50, 0x4e, 0x47]) {
        Some("image/png")
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("image/jpeg")
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

fn chrono_dir_name(seconds: u64) -> String {
    let days = seconds / 86_400;
    let mut year = 1970u64;
    loop {
        if days < cumulative_days(year + 1) {
            break;
        }
        year += 1;
    }
    let day_of_year = days - cumulative_days(year);
    let leap = is_leap_year(year);
    let month_lengths = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    let mut month = 1;
    let mut remaining = day_of_year;
    for length in month_lengths {
        if remaining < length {
            break;
        }
        remaining -= length;
        month += 1;
    }
    format!("{year:04}/{month:02}")
}

fn cumulative_days(year: u64) -> u64 {
    (1970..year)
        .map(|value| if is_leap_year(value) { 366 } else { 365 })
        .sum()
}

fn is_leap_year(year: u64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

pub fn mcp_tool_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "prompt": { "type": "string", "minLength": 1, "maxLength": 32000 },
            "size": { "type": "string", "enum": ["1024x1024", "1536x1024", "1024x1536", "auto"] },
            "quality": { "type": "string", "enum": ["low", "medium", "high", "auto"] },
            "output_format": { "type": "string", "enum": ["png", "jpeg", "webp"] }
        },
        "required": ["prompt"],
        "additionalProperties": false
    })
}
