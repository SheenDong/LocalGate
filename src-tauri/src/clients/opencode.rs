use super::TakeoverPlan;
use serde_json::Value;

pub fn takeover_state(contents: &[u8]) -> Result<(bool, bool), String> {
    let config: Value = serde_json::from_slice(contents).map_err(|_| "OpenCode 配置解析失败")?;
    let providers = config.get("provider").and_then(Value::as_object);
    let Some(providers) = providers else {
        return Ok((false, false));
    };
    let managed = providers
        .get("localgate")
        .and_then(|provider| provider.get("options"))
        .and_then(|options| options.get("baseURL"))
        .and_then(Value::as_str)
        == Some("http://127.0.0.1:8317/v1");
    Ok((managed, false))
}

pub fn plan_takeover(path: &str, contents: &[u8]) -> Result<TakeoverPlan, String> {
    plan_takeover_with_model_ids(path, contents, &[])
}

pub fn plan_takeover_with_model_ids(
    path: &str,
    contents: &[u8],
    model_ids: &[String],
) -> Result<TakeoverPlan, String> {
    let mut config: Value =
        serde_json::from_slice(contents).map_err(|_| "OpenCode 配置解析失败")?;
    let object = config
        .as_object_mut()
        .ok_or("OpenCode 配置根节点不是对象")?;
    let providers = object
        .entry("provider")
        .or_insert_with(|| Value::Object(serde_json::Map::new()))
        .as_object_mut()
        .ok_or("OpenCode provider 不是对象")?;
    let mut localgate = serde_json::Map::new();
    localgate.insert("name".into(), Value::String("LocalGate".into()));
    localgate.insert(
        "npm".into(),
        Value::String("@ai-sdk/openai-compatible".into()),
    );
    localgate.insert(
        "options".into(),
        serde_json::json!({ "baseURL": "http://127.0.0.1:8317/v1", "apiKey": "localgate" }),
    );
    let mut model_map = serde_json::Map::new();
    for id in model_ids {
        let id = id.as_str();
        if !id.is_empty() {
            let mut projected = serde_json::Map::new();
            projected.insert("name".into(), Value::String(id.into()));
            model_map.insert(id.into(), Value::Object(projected));
        }
    }
    localgate.insert("models".into(), Value::Object(model_map));
    providers.insert("localgate".into(), Value::Object(localgate));
    let updated_contents =
        serde_json::to_vec_pretty(&config).map_err(|_| "OpenCode 配置序列化失败")?;
    Ok(TakeoverPlan {
        client_id: "opencode".into(),
        path: path.into(),
        original_checksum: super::backup::checksum(contents),
        updated_contents,
        resource: None,
    })
}

#[cfg(test)]
mod tests {
    use super::plan_takeover_with_model_ids;

    #[test]
    fn projects_the_exact_model_id_into_opencode() {
        let models = vec!["GPT-5.Custom".to_string()];
        let plan = plan_takeover_with_model_ids("opencode.json", br#"{}"#, &models).unwrap();
        let config: serde_json::Value = serde_json::from_slice(&plan.updated_contents).unwrap();

        assert_eq!(
            config
                .pointer("/provider/localgate/models/GPT-5.Custom/name")
                .and_then(serde_json::Value::as_str),
            Some("GPT-5.Custom")
        );
        assert!(
            config
                .pointer("/provider/localgate/models/GPT-5.Custom/limit")
                .is_none()
        );
    }

    #[test]
    fn explicit_empty_publication_clears_opencode_models() {
        let plan = plan_takeover_with_model_ids(
            "opencode.json",
            br#"{"provider":{"localgate":{"models":{"old":{}}}}}"#,
            &[],
        )
        .unwrap();
        let config: serde_json::Value = serde_json::from_slice(&plan.updated_contents).unwrap();

        assert_eq!(
            config.pointer("/provider/localgate/models").unwrap(),
            &serde_json::json!({})
        );
    }
}
