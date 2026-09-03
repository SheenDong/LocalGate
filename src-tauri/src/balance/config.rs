use serde::{Deserialize, Serialize};

pub const MAX_SCRIPT_BYTES: usize = 64 * 1024;
pub const DEFAULT_QUERY_SCRIPT: &str = r#"({
  request: {
    url: "{{baseUrl}}/user/balance",
    method: "GET",
    headers: { Authorization: "Bearer {{apiKey}}" }
  },
  extractor(response) {
    return {
      isValid: response.status >= 200 && response.status < 300,
      remaining: response.body.balance,
      unit: response.body.currency ?? "USD"
    };
  }
})"#;
pub const DEFAULT_EXTRACTOR: &str = r#"function extract(response) {
  return {
    isValid: response.status >= 200 && response.status < 300,
    remaining: response.body.balance,
    unit: response.body.currency ?? "USD"
  };
}"#;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum BalanceMethod {
    Get,
    Post,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BalanceQueryConfig {
    pub provider_id: String,
    pub query_script: String,
    pub timeout_seconds: u64,
    pub enabled: bool,
    pub interval_minutes: u64,
}

impl BalanceQueryConfig {
    pub fn validate_for_storage(&self) -> Result<(), String> {
        if self.query_script.trim().is_empty() {
            return Err("请填写余额查询脚本".into());
        }
        if !(1..=60).contains(&self.timeout_seconds) {
            return Err("余额查询超时必须在 1-60 秒之间".into());
        }
        if !(1..=1440).contains(&self.interval_minutes) {
            return Err("自动查询间隔必须在 1-1440 分钟之间".into());
        }
        if self.query_script.len() > MAX_SCRIPT_BYTES {
            return Err("余额查询脚本不能超过 64 KiB".into());
        }
        validate_variables(&self.query_script)?;
        Ok(())
    }
}

pub fn default_balance_config(provider_id: &str) -> BalanceQueryConfig {
    BalanceQueryConfig {
        provider_id: provider_id.into(),
        query_script: DEFAULT_QUERY_SCRIPT.into(),
        timeout_seconds: 10,
        enabled: false,
        interval_minutes: 30,
    }
}

fn validate_variables(text: &str) -> Result<(), String> {
    let mut remaining = text;
    while let Some(start) = remaining.find("{{") {
        let after_start = &remaining[start + 2..];
        let Some(end) = after_start.find("}}") else {
            return Err("模板变量格式无效".into());
        };
        if !matches!(&after_start[..end], "baseUrl" | "apiKey") {
            return Err("仅支持 {{baseUrl}} 和 {{apiKey}} 变量".into());
        }
        remaining = &after_start[end + 2..];
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::default_balance_config;

    #[test]
    fn default_config_uses_a_single_query_script() {
        let config = default_balance_config("provider-1");
        assert!(config.query_script.contains("{{baseUrl}}/user/balance"));
        assert!(config.query_script.contains("Bearer {{apiKey}}"));
        assert!(config.query_script.contains("extractor(response)"));
        assert_eq!(config.timeout_seconds, 10);
        assert!(!config.enabled);
        assert_eq!(config.interval_minutes, 30);
    }

    #[test]
    fn rejects_unknown_variables_and_out_of_range_intervals() {
        let mut config = default_balance_config("provider-1");
        config.query_script =
            "({ request: { url: '{{openaiBaseUrl}}/balance' }, extractor() {} })".into();
        assert_eq!(
            config.validate_for_storage().unwrap_err(),
            "仅支持 {{baseUrl}} 和 {{apiKey}} 变量"
        );
        config.query_script =
            "({ request: { url: '{{baseUrl}}/balance' }, extractor() {} })".into();
        config.interval_minutes = 0;
        assert_eq!(
            config.validate_for_storage().unwrap_err(),
            "自动查询间隔必须在 1-1440 分钟之间"
        );
    }
}
