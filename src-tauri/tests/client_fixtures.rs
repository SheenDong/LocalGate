use localgate_lib::clients::{claude, codex, opencode};
use serde_json::Value;

#[test]
fn codex_takeover_preserves_unrelated_toml_fields() {
    let original = br#"model_provider = "custom"
model = "gpt-5"
[model_providers.custom]
name = "External"
base_url = "https://example.com/v1"
[profile]
name = "work"
"#;
    let plan = codex::plan_takeover("config.toml", original).unwrap();
    let updated: toml::Value =
        toml::from_str(std::str::from_utf8(&plan.updated_contents).unwrap()).unwrap();
    assert_eq!(updated["model"].as_str(), Some("gpt-5"));
    assert_eq!(updated["profile"]["name"].as_str(), Some("work"));
    assert_eq!(updated["model_provider"].as_str(), Some("localgate"));
    assert_eq!(updated["model"].as_str(), Some("gpt-5"));
    assert_eq!(
        updated["model_providers"]["localgate"]["base_url"].as_str(),
        Some("http://127.0.0.1:8317/v1")
    );
}

#[test]
fn claude_and_opencode_takeover_preserve_unrelated_json_fields() {
    let original = br#"{"theme":"dark","env":{"FOO":"bar"},"provider":{"openai":{"options":{"apiKey":"secret","baseURL":"https://example.com/v1"}}}}"#;
    let claude_plan = claude::plan_takeover("settings.json", original).unwrap();
    let claude: Value = serde_json::from_slice(&claude_plan.updated_contents).unwrap();
    assert_eq!(claude["theme"], "dark");
    assert_eq!(claude["env"]["FOO"], "bar");
    assert_eq!(claude["env"]["ANTHROPIC_BASE_URL"], "http://127.0.0.1:8318");

    let opencode_plan = opencode::plan_takeover("opencode.json", original).unwrap();
    let opencode: Value = serde_json::from_slice(&opencode_plan.updated_contents).unwrap();
    assert_eq!(opencode["theme"], "dark");
    assert_eq!(
        opencode["provider"]["openai"]["options"]["baseURL"],
        "https://example.com/v1"
    );
    assert_eq!(
        opencode["provider"]["openai"]["options"]["apiKey"],
        "secret"
    );
    assert_eq!(opencode["provider"]["localgate"]["name"], "LocalGate");
}

#[test]
fn client_takeover_projects_only_each_clients_published_models() {
    let codex_models = vec!["gpt-a".to_string()];
    let claude_models = vec!["claude-sonnet-b".to_string()];
    let opencode_models = vec!["qwen-c".to_string()];

    let codex_plan = codex::plan_takeover_with_model_ids(
        "config.toml",
        br#"model = "old"
[model_providers.old]
base_url = "https://example.com"
"#,
        &codex_models,
    )
    .unwrap();
    let codex: toml::Value =
        toml::from_str(std::str::from_utf8(&codex_plan.updated_contents).unwrap()).unwrap();
    let resource = codex_plan.resource.as_ref().unwrap();
    let catalog: Value = serde_json::from_slice(&resource.updated_contents).unwrap();
    assert_eq!(codex["model"].as_str(), Some("gpt-a"));
    assert!(
        codex["model_catalog_json"]
            .as_str()
            .unwrap()
            .ends_with("localgate-model-catalog.json")
    );
    assert_eq!(resource.path, codex["model_catalog_json"].as_str().unwrap());
    assert_eq!(catalog["models"][0]["slug"], "gpt-a");
    assert_eq!(catalog["models"][0]["display_name"], "gpt-a");
    assert_eq!(catalog["models"][0]["context_window"], 200_000);
    assert!(catalog.to_string().contains("gpt-a"));
    assert!(!catalog.to_string().contains("claude-sonnet-b"));
    assert!(!catalog.to_string().contains("qwen-c"));

    let claude: Value = serde_json::from_slice(
        &claude::plan_takeover_with_model_ids("settings.json", br#"{}"#, &claude_models)
            .unwrap()
            .updated_contents,
    )
    .unwrap();
    assert_eq!(claude["env"]["ANTHROPIC_MODEL"], "claude-sonnet-b");
    assert_eq!(
        claude["env"]["ANTHROPIC_DEFAULT_SONNET_MODEL"],
        "claude-sonnet-b"
    );
    assert!(claude["env"].get("ANTHROPIC_DEFAULT_OPUS_MODEL").is_none());
    assert!(claude["env"].get("ANTHROPIC_DEFAULT_HAIKU_MODEL").is_none());
    assert!(!claude.to_string().contains("gpt-a"));
    assert!(!claude.to_string().contains("qwen-c"));

    let opencode: Value = serde_json::from_slice(
        &opencode::plan_takeover_with_model_ids("opencode.json", br#"{}"#, &opencode_models)
            .unwrap()
            .updated_contents,
    )
    .unwrap();
    assert_eq!(
        opencode["provider"]["localgate"]["models"]["qwen-c"]["name"],
        "qwen-c"
    );
    assert!(
        opencode["provider"]["localgate"]["models"]["qwen-c"]
            .get("limit")
            .is_none()
    );
    assert!(!opencode.to_string().contains("gpt-a"));
    assert!(!opencode.to_string().contains("claude-sonnet-b"));
}
