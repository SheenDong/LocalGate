use crate::balance::config::{BalanceMethod, MAX_SCRIPT_BYTES};
use crate::balance::template::render_template;
use rquickjs::{Context, Runtime};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};

const MAX_JS_MEMORY: usize = 16 * 1024 * 1024;
const MAX_JS_TIME: Duration = Duration::from_millis(100);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractedBalance {
    pub amount: String,
    pub unit: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptRequest {
    pub url: String,
    pub method: BalanceMethod,
    pub headers: BTreeMap<String, String>,
    pub body: Option<serde_json::Value>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawScriptRequest {
    url: String,
    method: BalanceMethod,
    #[serde(default)]
    headers: BTreeMap<String, String>,
    #[serde(default)]
    body: Option<serde_json::Value>,
}

#[derive(Debug, Deserialize)]
struct ScriptEnvelope {
    ok: bool,
    #[serde(default)]
    value: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtractorResponse {
    pub status: u16,
    pub headers: BTreeMap<String, String>,
    pub body: serde_json::Value,
}

impl ExtractorResponse {
    pub fn json(status: u16, body: serde_json::Value) -> Self {
        Self {
            status,
            headers: BTreeMap::new(),
            body,
        }
    }
}

pub async fn evaluate_request(
    script: &str,
    base_url: &str,
    api_key: &str,
) -> Result<ScriptRequest, String> {
    if script.len() > MAX_SCRIPT_BYTES {
        return Err("余额查询脚本不能超过 64 KiB".into());
    }
    let script = script.to_string();
    let encoded = tokio::task::spawn_blocking(move || evaluate_request_blocking(&script))
        .await
        .map_err(|_| "余额查询脚本执行失败".to_string())??;
    let envelope = parse_envelope(&encoded)?;
    if !envelope.ok {
        return Err("余额查询脚本缺少有效 request".into());
    }
    let raw = serde_json::from_value::<RawScriptRequest>(
        envelope
            .value
            .ok_or_else(|| "余额查询脚本缺少有效 request".to_string())?,
    )
    .map_err(|error| {
        if error.to_string().contains("unknown variant") {
            "余额查询请求方式只支持 GET 或 POST".to_string()
        } else {
            "余额查询脚本中的 request 无效".to_string()
        }
    })?;
    Ok(ScriptRequest {
        url: render_template(&raw.url, base_url, api_key)?,
        method: raw.method,
        headers: raw
            .headers
            .into_iter()
            .map(|(name, value)| {
                Ok((
                    render_template(&name, base_url, api_key)?,
                    render_template(&value, base_url, api_key)?,
                ))
            })
            .collect::<Result<_, String>>()?,
        body: raw
            .body
            .map(|body| render_json_templates(body, base_url, api_key))
            .transpose()?,
    })
}

pub async fn execute_extractor(
    script: &str,
    _base_url: &str,
    _api_key: &str,
    response: ExtractorResponse,
) -> Result<ExtractedBalance, String> {
    if script.len() > MAX_SCRIPT_BYTES {
        return Err("余额查询脚本不能超过 64 KiB".into());
    }
    let script = script.to_string();
    let encoded =
        tokio::task::spawn_blocking(move || execute_extractor_blocking(&script, response))
            .await
            .map_err(|_| "余额提取脚本执行失败".to_string())??;
    let envelope = parse_envelope(&encoded)?;
    if !envelope.ok {
        return Err("余额查询脚本缺少 extractor(response)".into());
    }
    let value = envelope
        .value
        .ok_or_else(|| "余额提取结果不是有效对象".to_string())?;
    parse_output(
        &serde_json::to_string(&value).map_err(|_| "余额提取结果不是有效对象".to_string())?,
    )
}

fn evaluate_request_blocking(script: &str) -> Result<String, String> {
    let script_literal =
        serde_json::to_string(script).map_err(|_| "余额查询脚本无法编码".to_string())?;
    let source = format!(
        "const __config = (0, eval)({script_literal});\nJSON.stringify(__config && typeof __config.request === 'object' && __config.request !== null ? {{ ok: true, value: __config.request }} : {{ ok: false }});"
    );
    execute_javascript(source, "余额查询脚本")
}

fn execute_extractor_blocking(script: &str, response: ExtractorResponse) -> Result<String, String> {
    let script_literal =
        serde_json::to_string(script).map_err(|_| "余额查询脚本无法编码".to_string())?;
    let response_json =
        serde_json::to_string(&response).map_err(|_| "余额响应无法传入提取脚本".to_string())?;
    let response_literal = serde_json::to_string(&response_json)
        .map_err(|_| "余额响应无法传入提取脚本".to_string())?;
    let source = format!(
        "const response = JSON.parse({response_literal});\nconst __config = (0, eval)({script_literal});\nJSON.stringify(__config && typeof __config.extractor === 'function' ? {{ ok: true, value: __config.extractor(response) }} : {{ ok: false }});"
    );
    execute_javascript(source, "余额提取脚本")
}

fn execute_javascript(source: String, script_name: &str) -> Result<String, String> {
    let runtime = Runtime::new().map_err(|_| format!("{script_name}运行时不可用"))?;
    runtime.set_memory_limit(MAX_JS_MEMORY);
    runtime.set_max_stack_size(512 * 1024);
    let timed_out = Arc::new(AtomicBool::new(false));
    let timeout_flag = timed_out.clone();
    let started = Instant::now();
    runtime.set_interrupt_handler(Some(Box::new(move || {
        let expired = started.elapsed() >= MAX_JS_TIME;
        if expired {
            timeout_flag.store(true, Ordering::SeqCst);
        }
        expired
    })));
    let context = Context::full(&runtime).map_err(|_| format!("{script_name}运行时不可用"))?;
    let result = context.with(|ctx| ctx.eval::<String, _>(source));
    match result {
        Ok(encoded) => Ok(encoded),
        Err(_) if timed_out.load(Ordering::SeqCst) => Err(format!("{script_name}执行超时")),
        Err(rquickjs::Error::Allocation) => Err(format!("{script_name}超过内存限制")),
        Err(error) => Err(format!("{script_name}执行失败：{error}")),
    }
}

fn parse_envelope(encoded: &str) -> Result<ScriptEnvelope, String> {
    serde_json::from_str(encoded).map_err(|_| "余额查询脚本返回了无法解析的结果".to_string())
}

fn render_json_templates(
    value: serde_json::Value,
    base_url: &str,
    api_key: &str,
) -> Result<serde_json::Value, String> {
    match value {
        serde_json::Value::String(value) => {
            render_template(&value, base_url, api_key).map(serde_json::Value::String)
        }
        serde_json::Value::Array(values) => values
            .into_iter()
            .map(|value| render_json_templates(value, base_url, api_key))
            .collect::<Result<Vec<_>, _>>()
            .map(serde_json::Value::Array),
        serde_json::Value::Object(values) => values
            .into_iter()
            .map(|(key, value)| {
                Ok((
                    render_template(&key, base_url, api_key)?,
                    render_json_templates(value, base_url, api_key)?,
                ))
            })
            .collect::<Result<serde_json::Map<_, _>, String>>()
            .map(serde_json::Value::Object),
        value => Ok(value),
    }
}

fn parse_output(encoded: &str) -> Result<ExtractedBalance, String> {
    let value: serde_json::Value =
        serde_json::from_str(encoded).map_err(|_| "余额提取结果不是有效对象".to_string())?;
    if value.get("isValid").and_then(serde_json::Value::as_bool) != Some(true) {
        return Err("余额提取结果标记为无效".into());
    }
    let remaining = value
        .get("remaining")
        .ok_or_else(|| "余额提取结果缺少 remaining".to_string())?;
    let amount = match remaining {
        serde_json::Value::Number(number) => {
            let value = number
                .as_f64()
                .filter(|value| value.is_finite())
                .ok_or_else(|| "余额提取结果不是有限数值".to_string())?;
            let _ = value;
            number.to_string()
        }
        serde_json::Value::String(value) => {
            value
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|value| value.is_finite())
                .ok_or_else(|| "余额提取结果不是有限数值".to_string())?;
            value.trim().to_string()
        }
        _ => return Err("余额提取结果不是有限数值".into()),
    };
    let unit = value
        .get("unit")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|unit| !unit.is_empty() && unit.len() <= 32)
        .ok_or_else(|| "余额提取结果缺少有效单位".to_string())?
        .to_string();
    Ok(ExtractedBalance { amount, unit })
}

#[cfg(test)]
mod tests {
    use super::{ExtractorResponse, evaluate_request, execute_extractor};
    use crate::balance::config::{BalanceMethod, DEFAULT_QUERY_SCRIPT, MAX_SCRIPT_BYTES};

    #[tokio::test]
    async fn evaluates_request_from_query_script() {
        let request = evaluate_request(DEFAULT_QUERY_SCRIPT, "https://api.example.com/", "sk-test")
            .await
            .unwrap();
        assert_eq!(request.url, "https://api.example.com/user/balance");
        assert_eq!(request.method, BalanceMethod::Get);
        assert_eq!(request.headers["Authorization"], "Bearer sk-test");
        assert_eq!(request.body, None);
    }

    #[tokio::test]
    async fn extracts_amount_and_unit_from_json_response() {
        let response =
            ExtractorResponse::json(200, serde_json::json!({"balance": 86.4, "currency": "USD"}));
        let value = execute_extractor(
            DEFAULT_QUERY_SCRIPT,
            "https://api.example.com",
            "sk-test",
            response,
        )
        .await
        .unwrap();
        assert_eq!(value.amount, "86.4");
        assert_eq!(value.unit, "USD");
    }

    #[tokio::test]
    async fn accepts_query_script_with_trailing_semicolon() {
        let script = r#"({
          request: {
            url: "{{baseUrl}}/v1/usage",
            method: "GET",
            headers: { Authorization: "Bearer {{apiKey}}" }
          },
          extractor(response) {
            return {
              isValid: true,
              remaining: response.body.remaining,
              unit: response.body.unit
            };
          }
        });"#;

        let request = evaluate_request(script, "https://api.example.com", "sk-test")
            .await
            .unwrap();
        assert_eq!(request.url, "https://api.example.com/v1/usage");

        let value = execute_extractor(
            script,
            "https://api.example.com",
            "sk-test",
            ExtractorResponse::json(200, serde_json::json!({"remaining": 42, "unit": "USD"})),
        )
        .await
        .unwrap();
        assert_eq!(value.amount, "42");
        assert_eq!(value.unit, "USD");
    }

    #[tokio::test]
    async fn rejects_invalid_contract_and_interrupts_endless_loop() {
        assert!(
            execute_extractor(
                "({ request: {}, extractor() { return {}; } })",
                "",
                "",
                ExtractorResponse::json(200, serde_json::json!({})),
            )
            .await
            .is_err()
        );
        assert_eq!(
            execute_extractor(
                "({ request: {}, extractor() { while (true) {} } })",
                "",
                "",
                ExtractorResponse::json(200, serde_json::json!({})),
            )
            .await
            .unwrap_err(),
            "余额提取脚本执行超时"
        );
    }

    #[tokio::test]
    async fn rejects_oversized_script() {
        let oversized = "x".repeat(MAX_SCRIPT_BYTES + 1);
        assert_eq!(
            execute_extractor(
                &oversized,
                "",
                "",
                ExtractorResponse::json(200, serde_json::json!({})),
            )
            .await
            .unwrap_err(),
            "余额查询脚本不能超过 64 KiB"
        );
    }

    #[tokio::test]
    async fn rejects_scripts_without_request_or_extractor() {
        assert_eq!(
            evaluate_request("({})", "", "").await.unwrap_err(),
            "余额查询脚本缺少有效 request"
        );
        assert_eq!(
            execute_extractor(
                "({ request: {} })",
                "",
                "",
                ExtractorResponse::json(200, serde_json::json!({})),
            )
            .await
            .unwrap_err(),
            "余额查询脚本缺少 extractor(response)"
        );
    }

    #[tokio::test]
    async fn labels_request_evaluation_errors_as_query_script_errors() {
        let error = evaluate_request("({", "", "").await.unwrap_err();
        assert!(error.starts_with("余额查询脚本执行失败："));
        assert!(!error.contains("余额提取脚本"));
    }
}
