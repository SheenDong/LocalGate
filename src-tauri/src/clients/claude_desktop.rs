use super::TakeoverPlan;
use serde_json::Value;
use sha2::{Digest, Sha256};

const MANAGED_BASE_URL: &str = "http://127.0.0.1:8318";

pub fn takeover_state(contents: &[u8]) -> Result<(bool, bool), String> {
    let config: Value =
        serde_json::from_slice(contents).map_err(|_| "Claude Desktop 配置解析失败")?;
    let managed = config.get("inferenceProvider").and_then(Value::as_str) == Some("gateway")
        && config
            .get("inferenceGatewayBaseUrl")
            .and_then(Value::as_str)
            == Some(MANAGED_BASE_URL);
    Ok((managed, false))
}

pub fn plan_takeover(path: &str, contents: &[u8]) -> Result<TakeoverPlan, String> {
    plan_takeover_with_model_ids(path, contents, &[])
}

pub fn published_model_ids(contents: &[u8]) -> Result<Vec<String>, String> {
    let config: Value =
        serde_json::from_slice(contents).map_err(|_| "Claude Desktop 配置解析失败")?;
    Ok(unique_model_ids(
        config
            .get("inferenceModels")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|model| {
                let name = model.get("name").and_then(Value::as_str)?;
                let label = model.get("labelOverride").and_then(Value::as_str);
                Some(if is_localgate_alias(name) {
                    label.unwrap_or(name)
                } else {
                    name
                })
            }),
    ))
}

pub fn route_name_for_model(model_id: &str) -> String {
    if model_id.starts_with("claude-") {
        model_id.to_string()
    } else {
        let mut hasher = Sha256::new();
        hasher.update(model_id.as_bytes());
        let digest = hasher.finalize();
        let fingerprint = digest
            .iter()
            .take(6)
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        format!("claude-localgate-{fingerprint}")
    }
}

fn is_localgate_alias(model_name: &str) -> bool {
    model_name.starts_with("claude-localgate-")
}

fn unique_model_ids<'a>(values: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    values
        .into_iter()
        .filter(|value| !value.is_empty())
        .filter(|value| seen.insert((*value).to_string()))
        .map(str::to_string)
        .collect()
}

pub fn plan_takeover_with_model_ids(
    path: &str,
    contents: &[u8],
    model_ids: &[String],
) -> Result<TakeoverPlan, String> {
    let mut config: Value =
        serde_json::from_slice(contents).map_err(|_| "Claude Desktop 配置解析失败")?;
    let object = config
        .as_object_mut()
        .ok_or("Claude Desktop 配置根节点不是对象")?;
    object.insert("inferenceProvider".into(), Value::String("gateway".into()));
    object.insert(
        "inferenceGatewayBaseUrl".into(),
        Value::String(MANAGED_BASE_URL.into()),
    );
    object.insert(
        "inferenceGatewayApiKey".into(),
        Value::String("localgate".into()),
    );
    object.insert(
        "inferenceGatewayAuthScheme".into(),
        Value::String("bearer".into()),
    );
    object.insert("modelDiscoveryEnabled".into(), Value::Bool(false));
    let models = model_ids
        .iter()
        .filter(|model_id| !model_id.is_empty())
        .map(|model_id| {
            let name = route_name_for_model(model_id);
            if name == *model_id {
                serde_json::json!({ "name": name })
            } else {
                serde_json::json!({
                    "name": name,
                    "labelOverride": model_id,
                })
            }
        })
        .collect::<Vec<_>>();
    object.insert("inferenceModels".into(), Value::Array(models));
    let updated_contents =
        serde_json::to_vec_pretty(&config).map_err(|_| "Claude Desktop 配置序列化失败")?;
    Ok(TakeoverPlan {
        client_id: "claude_desktop".into(),
        path: path.into(),
        original_checksum: super::backup::checksum(contents),
        updated_contents,
        resource: None,
    })
}

#[cfg(test)]
mod tests {
    use super::{
        plan_takeover_with_model_ids, published_model_ids, route_name_for_model, takeover_state,
    };

    #[test]
    fn detects_only_the_localgate_gateway() {
        assert_eq!(
            takeover_state(br#"{"inferenceProvider":"gateway","inferenceGatewayBaseUrl":"http://127.0.0.1:8318"}"#).unwrap(),
            (true, false)
        );
        assert_eq!(
            takeover_state(br#"{"inferenceProvider":"gateway","inferenceGatewayBaseUrl":"https://example.com"}"#).unwrap(),
            (false, false)
        );
        assert_eq!(takeover_state(br#"{}"#).unwrap(), (false, false));
    }

    #[test]
    fn projects_published_models_and_preserves_other_fields() {
        let plan = plan_takeover_with_model_ids(
            "applied.json",
            br#"{"inferenceModels":[{"name":"old"}],"other":true}"#,
            &["claude-sonnet-5".to_string(), "claude-opus-5".to_string()],
        )
        .unwrap();
        let config: serde_json::Value = serde_json::from_slice(&plan.updated_contents).unwrap();

        assert_eq!(plan.client_id, "claude_desktop");
        assert_eq!(config.get("other"), Some(&serde_json::Value::Bool(true)));
        assert_eq!(
            config
                .pointer("/inferenceGatewayBaseUrl")
                .and_then(serde_json::Value::as_str),
            Some("http://127.0.0.1:8318")
        );
        assert_eq!(
            config
                .pointer("/inferenceModels/0/name")
                .and_then(serde_json::Value::as_str),
            Some(route_name_for_model("claude-sonnet-5").as_str())
        );
        assert_eq!(
            config
                .pointer("/inferenceModels/1/name")
                .and_then(serde_json::Value::as_str),
            Some(route_name_for_model("claude-opus-5").as_str())
        );
    }

    #[test]
    fn projects_non_claude_names_as_claude_route_aliases() {
        let plan =
            plan_takeover_with_model_ids("applied.json", br#"{}"#, &["glm-5.3-flash".to_string()])
                .unwrap();
        let config: serde_json::Value = serde_json::from_slice(&plan.updated_contents).unwrap();

        assert_eq!(
            config
                .pointer("/inferenceModels/0/name")
                .and_then(serde_json::Value::as_str),
            Some(route_name_for_model("glm-5.3-flash").as_str())
        );
        assert_eq!(
            config
                .pointer("/inferenceModels/0/labelOverride")
                .and_then(serde_json::Value::as_str),
            Some("glm-5.3-flash")
        );
        assert_eq!(
            route_name_for_model("glm-5.3-flash"),
            route_name_for_model("glm-5.3-flash")
        );
    }

    #[test]
    fn restores_real_models_from_aliases_or_direct_names() {
        let alias = route_name_for_model("glm-5.3-flash");
        let contents = format!(
            r#"{{"inferenceModels":[{{"name":"{alias}","labelOverride":"glm-5.3-flash"}},{{"name":"claude-opus-5"}}]}}"#
        );

        assert_eq!(
            published_model_ids(contents.as_bytes()).unwrap(),
            vec!["glm-5.3-flash".to_string(), "claude-opus-5".to_string()]
        );
    }
}
