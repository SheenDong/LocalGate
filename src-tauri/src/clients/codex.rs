use super::{TakeoverPlan, TakeoverResource};
use std::path::{Path, PathBuf, absolute};

const CATALOG_NAME: &str = "localgate-model-catalog.json";
const BASE_INSTRUCTIONS: &str = "You are Codex, a coding agent. Help the user complete their task.";

pub fn takeover_state(contents: &[u8]) -> Result<(bool, bool), String> {
    let config: toml::Value =
        toml::from_str(std::str::from_utf8(contents).map_err(|_| "Codex 配置不是 UTF-8")?)
            .map_err(|_| "Codex 配置解析失败")?;
    let current = config
        .get("model_provider")
        .and_then(toml::Value::as_str)
        .and_then(|name| {
            config
                .get("model_providers")
                .and_then(|value| value.get(name))
        })
        .and_then(|provider| provider.get("base_url"))
        .and_then(toml::Value::as_str);
    Ok((current == Some("http://127.0.0.1:8317/v1"), false))
}
pub fn plan_takeover(path: &str, contents: &[u8]) -> Result<TakeoverPlan, String> {
    let config: toml::Value =
        toml::from_str(std::str::from_utf8(contents).map_err(|_| "Codex 配置不是 UTF-8")?)
            .map_err(|_| "Codex 配置解析失败")?;
    let model_ids = config
        .get("model")
        .and_then(toml::Value::as_str)
        .map(|model_id| vec![model_id.to_string()])
        .unwrap_or_default();
    plan_takeover_with_model_ids(path, contents, &model_ids)
}

pub fn plan_takeover_with_model_ids(
    path: &str,
    contents: &[u8],
    model_ids: &[String],
) -> Result<TakeoverPlan, String> {
    let mut config: toml::Value =
        toml::from_str(std::str::from_utf8(contents).map_err(|_| "Codex 配置不是 UTF-8")?)
            .map_err(|_| "Codex 配置解析失败")?;
    let published_models = model_ids
        .iter()
        .filter(|model_id| !model_id.is_empty())
        .collect::<Vec<_>>();
    let catalog_path = {
        let table = config.as_table_mut().ok_or("Codex 配置根节点不是对象")?;
        let providers = table
            .entry("model_providers")
            .or_insert_with(|| toml::Value::Table(Default::default()))
            .as_table_mut()
            .ok_or("Codex model_providers 不是对象")?;
        let mut provider = toml::map::Map::new();
        provider.insert("name".into(), toml::Value::String("LocalGate".into()));
        provider.insert(
            "base_url".into(),
            toml::Value::String("http://127.0.0.1:8317/v1".into()),
        );
        provider.insert("wire_api".into(), toml::Value::String("responses".into()));
        provider.insert("requires_openai_auth".into(), toml::Value::Boolean(true));
        providers.insert("localgate".into(), toml::Value::Table(provider));
        table.insert(
            "model_provider".into(),
            toml::Value::String("localgate".into()),
        );
        let catalog_path = localgate_catalog_path(Path::new(path))?;
        match published_models.first() {
            Some(model_id) => {
                table.insert("model".into(), toml::Value::String((*model_id).clone()));
            }
            None => {
                table.remove("model");
            }
        }
        table.insert(
            "model_catalog_json".into(),
            toml::Value::String(catalog_path.to_string_lossy().into_owned()),
        );
        catalog_path
    };
    let updated_contents = toml::to_string_pretty(&config)
        .map_err(|_| "Codex 配置序列化失败")?
        .into_bytes();
    let catalog_models = published_models
        .into_iter()
        .map(|model_id| catalog_entry(model_id, model_id, 200_000))
        .collect::<Vec<_>>();
    let resource = TakeoverResource {
        path: catalog_path.to_string_lossy().into_owned(),
        updated_contents: serde_json::to_vec_pretty(
            &serde_json::json!({ "models": catalog_models }),
        )
        .map_err(|_| "Codex 模型目录序列化失败")?,
    };
    Ok(TakeoverPlan {
        client_id: "codex".into(),
        path: path.into(),
        original_checksum: super::backup::checksum(contents),
        updated_contents,
        resource: Some(resource),
    })
}

pub fn localgate_catalog_path(config_path: &Path) -> Result<PathBuf, String> {
    let directory = config_path
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    absolute(directory.join(CATALOG_NAME))
        .map_err(|error| format!("Codex 模型目录路径无效: {error}"))
}

fn catalog_entry(slug: &str, display_name: &str, context_window: u32) -> serde_json::Value {
    serde_json::json!({
        "slug": slug,
        "display_name": display_name,
        "description": "LocalGate model.",
        "context_window": context_window,
        "max_context_window": context_window,
        "effective_context_window_percent": 95,
        "supported_in_api": true,
        "visibility": "list",
        "priority": 1,
        "shell_type": "shell_command",
        "apply_patch_tool_type": "freeform",
        "base_instructions": BASE_INSTRUCTIONS,
        "input_modalities": ["text"],
        "model_messages": {
            "instructions_template": BASE_INSTRUCTIONS,
            "instructions_variables": {
                "personality_default": "",
                "personality_friendly": "",
                "personality_pragmatic": ""
            }
        },
        "supported_reasoning_levels": [
            { "effort": "low", "description": "Fast responses with lighter reasoning" },
            { "effort": "medium", "description": "Balances speed and reasoning depth for everyday tasks" },
            { "effort": "high", "description": "Greater reasoning depth for complex problems" }
        ],
        "default_reasoning_level": "medium",
        "default_reasoning_summary": "none",
        "default_verbosity": "low",
        "supports_image_detail_original": false,
        "supports_parallel_tool_calls": true,
        "supports_reasoning_summaries": true,
        "supports_search_tool": false,
        "support_verbosity": true,
        "use_responses_lite": false,
        "additional_speed_tiers": [],
        "experimental_supported_tools": [],
        "service_tiers": [],
        "availability_nux": null,
        "upgrade": null,
        "truncation_policy": { "mode": "tokens", "limit": 10000 },
        "web_search_tool_type": "text_and_image"
    })
}

#[cfg(test)]
mod tests {
    use super::plan_takeover_with_model_ids;

    #[test]
    fn projects_the_exact_model_id_into_codex_config_and_catalog() {
        let directory = tempfile::tempdir().unwrap();
        let config_path = directory.path().join("config.toml");
        let models = vec!["GPT-5.Custom".to_string()];
        let plan = plan_takeover_with_model_ids(
            config_path.to_str().unwrap(),
            b"model = \"old-model\"",
            &models,
        )
        .unwrap();
        let config: toml::Value =
            toml::from_str(std::str::from_utf8(&plan.updated_contents).unwrap()).unwrap();
        let catalog: serde_json::Value =
            serde_json::from_slice(&plan.resource.unwrap().updated_contents).unwrap();

        assert_eq!(
            config.get("model").and_then(toml::Value::as_str),
            Some("GPT-5.Custom")
        );
        assert_eq!(
            catalog
                .pointer("/models/0/slug")
                .and_then(serde_json::Value::as_str),
            Some("GPT-5.Custom")
        );
        assert_eq!(
            catalog
                .pointer("/models/0/display_name")
                .and_then(serde_json::Value::as_str),
            Some("GPT-5.Custom")
        );
    }

    #[test]
    fn explicit_empty_publication_clears_codex_model_and_catalog() {
        let directory = tempfile::tempdir().unwrap();
        let config_path = directory.path().join("config.toml");
        let plan = plan_takeover_with_model_ids(
            config_path.to_str().unwrap(),
            b"model = \"old-model\"",
            &[],
        )
        .unwrap();
        let config: toml::Value =
            toml::from_str(std::str::from_utf8(&plan.updated_contents).unwrap()).unwrap();
        let catalog: serde_json::Value =
            serde_json::from_slice(&plan.resource.unwrap().updated_contents).unwrap();

        assert!(config.get("model").is_none());
        assert_eq!(catalog["models"].as_array().unwrap().len(), 0);
    }
}
