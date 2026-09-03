use super::TakeoverPlan;
use serde_json::Value;

pub fn takeover_state(contents: &[u8]) -> Result<(bool, bool), String> {
    let config: Value = serde_json::from_slice(contents).map_err(|_| "Claude CLI 配置解析失败")?;
    let current = config
        .get("env")
        .and_then(|env| env.get("ANTHROPIC_BASE_URL"))
        .and_then(Value::as_str);
    Ok((current == Some("http://127.0.0.1:8318"), false))
}

pub fn plan_takeover(path: &str, contents: &[u8]) -> Result<TakeoverPlan, String> {
    let config: Value = serde_json::from_slice(contents).map_err(|_| "Claude CLI 配置解析失败")?;
    let model_ids = config
        .pointer("/env/ANTHROPIC_MODEL")
        .and_then(Value::as_str)
        .map(|model_id| vec![model_id.to_string()])
        .unwrap_or_default();
    plan_takeover_with_model_ids(path, contents, &model_ids)
}

pub fn plan_takeover_with_model_ids(
    path: &str,
    contents: &[u8],
    model_ids: &[String],
) -> Result<TakeoverPlan, String> {
    let mut config: Value =
        serde_json::from_slice(contents).map_err(|_| "Claude CLI 配置解析失败")?;
    let object = config
        .as_object_mut()
        .ok_or("Claude CLI 配置根节点不是对象")?;
    let env = object
        .entry("env")
        .or_insert_with(|| Value::Object(serde_json::Map::new()))
        .as_object_mut()
        .ok_or("Claude CLI env 不是对象")?;
    env.insert(
        "ANTHROPIC_BASE_URL".into(),
        Value::String("http://127.0.0.1:8318".into()),
    );
    env.insert(
        "ANTHROPIC_AUTH_TOKEN".into(),
        Value::String("localgate".into()),
    );
    let ids = model_ids
        .iter()
        .filter(|id| !id.is_empty())
        .cloned()
        .collect::<Vec<_>>();
    let choose = |role: &str| {
        ids.iter()
            .find(|id| id.to_ascii_lowercase().contains(role))
            .cloned()
    };
    let default = ids.first().cloned();
    env.remove("ANTHROPIC_MODEL");
    env.remove("ANTHROPIC_DEFAULT_SONNET_MODEL");
    env.remove("ANTHROPIC_DEFAULT_OPUS_MODEL");
    env.remove("ANTHROPIC_DEFAULT_HAIKU_MODEL");
    if let Some(default) = default {
        env.insert("ANTHROPIC_MODEL".into(), Value::String(default));
    }
    for (role, key) in [
        ("sonnet", "ANTHROPIC_DEFAULT_SONNET_MODEL"),
        ("opus", "ANTHROPIC_DEFAULT_OPUS_MODEL"),
        ("haiku", "ANTHROPIC_DEFAULT_HAIKU_MODEL"),
    ] {
        if let Some(model_id) = choose(role) {
            env.insert(key.into(), Value::String(model_id));
        }
    }
    let updated_contents =
        serde_json::to_vec_pretty(&config).map_err(|_| "Claude CLI 配置序列化失败")?;
    Ok(TakeoverPlan {
        client_id: "claude".into(),
        path: path.into(),
        original_checksum: super::backup::checksum(contents),
        updated_contents,
        resource: None,
    })
}

pub fn plan_takeover_with_mappings(
    path: &str,
    contents: &[u8],
    default_role: &str,
    mappings: &[(String, String)],
) -> Result<TakeoverPlan, String> {
    let mut config: Value =
        serde_json::from_slice(contents).map_err(|_| "Claude CLI 配置解析失败")?;
    let object = config
        .as_object_mut()
        .ok_or("Claude CLI 配置根节点不是对象")?;
    object
        .entry("env")
        .or_insert_with(|| Value::Object(serde_json::Map::new()));
    let role_keys = [
        ("fable", "ANTHROPIC_DEFAULT_FABLE_MODEL"),
        ("opus", "ANTHROPIC_DEFAULT_OPUS_MODEL"),
        ("sonnet", "ANTHROPIC_DEFAULT_SONNET_MODEL"),
        ("haiku", "ANTHROPIC_DEFAULT_HAIKU_MODEL"),
    ];
    let default_mapping = mappings
        .iter()
        .find(|(role, _)| role == default_role)
        .map(|(_, model_id)| model_id.clone());
    match default_mapping.filter(|model_id| !model_id.is_empty()) {
        Some(model_id) => {
            object.insert("model".into(), Value::String(default_role.to_string()));
            object
                .get_mut("env")
                .and_then(Value::as_object_mut)
                .ok_or("Claude CLI env 不是对象")?
                .insert("ANTHROPIC_MODEL".into(), Value::String(model_id));
        }
        None => {
            object.remove("model");
            if let Some(env) = object.get_mut("env").and_then(Value::as_object_mut) {
                env.remove("ANTHROPIC_MODEL");
            }
        }
    }
    let env = object
        .get_mut("env")
        .and_then(Value::as_object_mut)
        .ok_or("Claude CLI env 不是对象")?;
    env.insert(
        "ANTHROPIC_BASE_URL".into(),
        Value::String("http://127.0.0.1:8318".into()),
    );
    env.insert(
        "ANTHROPIC_AUTH_TOKEN".into(),
        Value::String("localgate".into()),
    );
    for (_, key) in role_keys {
        env.remove(key);
    }
    for (role, key) in role_keys {
        if let Some((_, model_id)) = mappings
            .iter()
            .find(|(mapping_role, _)| mapping_role == role)
        {
            if !model_id.is_empty() {
                env.insert(key.into(), Value::String(model_id.clone()));
            }
        }
    }
    let updated_contents =
        serde_json::to_vec_pretty(&config).map_err(|_| "Claude CLI 配置序列化失败")?;
    Ok(TakeoverPlan {
        client_id: "claude".into(),
        path: path.into(),
        original_checksum: super::backup::checksum(contents),
        updated_contents,
        resource: None,
    })
}

#[cfg(test)]
mod tests {
    use super::{plan_takeover_with_mappings, plan_takeover_with_model_ids};

    #[test]
    fn projects_the_exact_model_id_into_claude_code() {
        let models = vec!["Claude-Custom-1".to_string()];
        let plan =
            plan_takeover_with_model_ids("settings.json", br#"{"env":{}}"#, &models).unwrap();
        let config: serde_json::Value = serde_json::from_slice(&plan.updated_contents).unwrap();

        assert_eq!(
            config
                .pointer("/env/ANTHROPIC_MODEL")
                .and_then(serde_json::Value::as_str),
            Some("Claude-Custom-1")
        );
    }

    #[test]
    fn explicit_empty_publication_clears_claude_model_environment() {
        let plan = plan_takeover_with_model_ids(
            "settings.json",
            br#"{"env":{"ANTHROPIC_MODEL":"old","ANTHROPIC_DEFAULT_SONNET_MODEL":"old"}}"#,
            &[],
        )
        .unwrap();
        let config: serde_json::Value = serde_json::from_slice(&plan.updated_contents).unwrap();

        assert!(config.pointer("/env/ANTHROPIC_MODEL").is_none());
        assert!(
            config
                .pointer("/env/ANTHROPIC_DEFAULT_SONNET_MODEL")
                .is_none()
        );
    }

    #[test]
    fn projects_each_claude_role_mapping() {
        let mappings = vec![
            ("fable".to_string(), "fable-custom".to_string()),
            ("opus".to_string(), "opus-custom".to_string()),
            ("sonnet".to_string(), "sonnet-custom".to_string()),
            ("haiku".to_string(), "haiku-custom".to_string()),
        ];
        let plan =
            plan_takeover_with_mappings("settings.json", br#"{"env":{}}"#, "sonnet", &mappings)
                .unwrap();
        let config: serde_json::Value = serde_json::from_slice(&plan.updated_contents).unwrap();

        assert_eq!(
            config.pointer("/model"),
            Some(&serde_json::Value::String("sonnet".into()))
        );
        assert_eq!(
            config
                .pointer("/env/ANTHROPIC_MODEL")
                .and_then(serde_json::Value::as_str),
            Some("sonnet-custom")
        );
        assert_eq!(
            config
                .pointer("/env/ANTHROPIC_DEFAULT_FABLE_MODEL")
                .and_then(serde_json::Value::as_str),
            Some("fable-custom")
        );
        assert_eq!(
            config
                .pointer("/env/ANTHROPIC_DEFAULT_OPUS_MODEL")
                .and_then(serde_json::Value::as_str),
            Some("opus-custom")
        );
        assert_eq!(
            config
                .pointer("/env/ANTHROPIC_DEFAULT_SONNET_MODEL")
                .and_then(serde_json::Value::as_str),
            Some("sonnet-custom")
        );
        assert_eq!(
            config
                .pointer("/env/ANTHROPIC_DEFAULT_HAIKU_MODEL")
                .and_then(serde_json::Value::as_str),
            Some("haiku-custom")
        );
    }
}
