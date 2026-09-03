use super::BalanceResult;
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomBalanceAdapterConfig {
    pub url: String,
    pub amount_path: String,
    pub currency_path: Option<String>,
    pub secret_header_name: Option<String>,
}

pub fn extract_json_path(payload: &Value, path: &str) -> Option<String> {
    let mut current = payload;
    for segment in path.trim_matches('.').split('.') {
        current = current.get(segment)?;
    }
    match current {
        Value::String(value) => Some(value.clone()),
        Value::Number(value) => Some(value.to_string()),
        Value::Bool(value) => Some(value.to_string()),
        _ => None,
    }
}

pub fn parse_balance(payload: &Value, config: &CustomBalanceAdapterConfig) -> BalanceResult {
    BalanceResult {
        amount: extract_json_path(payload, &config.amount_path),
        currency: config
            .currency_path
            .as_deref()
            .and_then(|path| extract_json_path(payload, path)),
        stale: false,
        error: None,
    }
}

pub fn failed_balance(error: impl Into<String>) -> BalanceResult {
    BalanceResult {
        amount: None,
        currency: None,
        stale: true,
        error: Some(error.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::{CustomBalanceAdapterConfig, extract_json_path, failed_balance, parse_balance};
    use serde_json::json;

    #[test]
    fn extracts_nested_amount_and_currency() {
        let payload = json!({"data": {"balance": 86.4, "currency": "CNY"}});
        let config = CustomBalanceAdapterConfig {
            url: "https://billing.example.com".into(),
            amount_path: "data.balance".into(),
            currency_path: Some("data.currency".into()),
            secret_header_name: Some("x-api-key".into()),
        };
        let result = parse_balance(&payload, &config);
        assert_eq!(result.amount.as_deref(), Some("86.4"));
        assert_eq!(result.currency.as_deref(), Some("CNY"));
        assert!(!result.stale);
    }

    #[test]
    fn missing_path_and_query_failure_are_isolated() {
        let payload = json!({"data": {"remaining": 4}});
        assert_eq!(extract_json_path(&payload, "data.balance"), None);
        let result = failed_balance("billing endpoint unavailable");
        assert!(result.stale);
        assert_eq!(
            result.error.as_deref(),
            Some("billing endpoint unavailable")
        );
    }

    #[test]
    fn adapter_config_does_not_include_secret_value() {
        let config = CustomBalanceAdapterConfig {
            url: "https://billing.example.com".into(),
            amount_path: "balance".into(),
            currency_path: None,
            secret_header_name: Some("authorization".into()),
        };
        let encoded = format!("{:?}", config);
        assert!(!encoded.contains("secret-value"));
    }
}
