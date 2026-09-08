use crate::commands::providers::{CredentialRegistry, ProviderRegistry};
use crate::domain::capability::{ApiCapability, ProbeStatus};
use crate::domain::provider::{Protocol, ProviderLogoState};
use crate::router::runtime::RouterRuntimeState;
use crate::router::snapshot::RoutingSnapshot;
use crate::storage::config_store::{ConfigStore, StoredProvider};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use tauri::State;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoutingPolicyView {
    pub protocol: Protocol,
    pub owner_enabled: bool,
    pub providers: Vec<RoutingProviderView>,
    pub model: Option<RoutingModelView>,
    pub priority_warning: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoutingProviderView {
    pub provider_id: String,
    pub provider_name: String,
    pub logo_state: ProviderLogoState,
    pub logo_version: Option<String>,
    pub priority: u16,
    pub capabilities: Vec<ApiCapability>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoutingModelView {
    pub exact_model_id: String,
    pub chains: Vec<RoutingCapabilityChain>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoutingExclusion {
    pub provider_id: String,
    pub provider_name: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoutingCapabilityChain {
    pub capability: ApiCapability,
    pub provider_ids: Vec<String>,
    pub provider_names: Vec<String>,
    pub excluded: Vec<RoutingExclusion>,
}

#[tauri::command]
pub fn get_routing_policy(
    protocol: Protocol,
    model_id: Option<String>,
    registry: State<'_, ProviderRegistry>,
    runtime: State<'_, RouterRuntimeState>,
) -> Result<RoutingPolicyView, String> {
    let snapshot = runtime.snapshot().unwrap_or_default();
    let store = registry
        .0
        .lock()
        .map_err(|_| "无法读取供应商配置".to_string())?;
    build_routing_policy_view(&store, &snapshot, protocol, model_id)
}

#[tauri::command]
pub fn set_routing_provider_order(
    protocol: Protocol,
    provider_ids: Vec<String>,
    owner_enabled: bool,
    model_id: Option<String>,
    registry: State<'_, ProviderRegistry>,
    credentials: State<'_, CredentialRegistry>,
    runtime: State<'_, RouterRuntimeState>,
) -> Result<RoutingPolicyView, String> {
    let store = registry
        .0
        .lock()
        .map_err(|_| "无法锁定 Router 配置".to_string())?;
    match model_id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
    {
        Some(exact_model_id) => {
            store
                .set_routing_model_policy(protocol, exact_model_id, &provider_ids, owner_enabled)
                .map_err(|error| format!("{error:?}"))?;
        }
        None => {
            store
                .set_protocol_provider_order(protocol, &provider_ids)
                .map_err(|error| format!("{error:?}"))?;
        }
    }
    runtime.reload(&store, credentials.0.as_ref())?;
    let snapshot = runtime.snapshot().unwrap_or_default();
    build_routing_policy_view(&store, &snapshot, protocol, model_id)
}

pub(crate) fn build_routing_policy_view(
    store: &ConfigStore,
    snapshot: &RoutingSnapshot,
    protocol: Protocol,
    model_id: Option<String>,
) -> Result<RoutingPolicyView, String> {
    let configured = store
        .list_providers()
        .map_err(|_| "无法读取供应商顺序".to_string())?
        .into_iter()
        .enumerate()
        .filter_map(|(order, provider)| {
            if !provider.enabled {
                return None;
            }
            let priority = provider
                .endpoints
                .iter()
                .find(|endpoint| endpoint.protocol == protocol && endpoint.enabled)?
                .priority;
            Some((order, provider, priority))
        })
        .collect::<Vec<_>>();

    let mut configured = configured;
    configured.sort_by(|left, right| {
        left.2
            .cmp(&right.2)
            .then(left.0.cmp(&right.0))
            .then(left.1.id.cmp(&right.1.id))
    });

    let exact_model_id = model_id.and_then(|model_id| {
        let trimmed = model_id.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_string())
    });
    let model_policy = exact_model_id
        .as_deref()
        .and_then(|id| store.routing_model_policy(protocol, id).ok().flatten());
    let owner_enabled = model_policy
        .as_ref()
        .map(|(_, owner)| *owner)
        .unwrap_or(false);
    let model_rank = model_policy
        .as_ref()
        .map(|(order, _)| {
            order
                .iter()
                .enumerate()
                .map(|(index, provider_id)| (provider_id.as_str(), index))
                .collect::<HashMap<_, _>>()
        })
        .unwrap_or_default();
    if !model_rank.is_empty() {
        configured.sort_by(|left, right| {
            let left_rank = model_rank
                .get(left.1.id.as_str())
                .copied()
                .unwrap_or(usize::MAX);
            let right_rank = model_rank
                .get(right.1.id.as_str())
                .copied()
                .unwrap_or(usize::MAX);
            left_rank.cmp(&right_rank)
        });
    }
    let providers = configured
        .iter()
        .map(|(_, provider, priority)| {
            let endpoint_probes = store.list_endpoint_probes(&provider.id).unwrap_or_default();
            RoutingProviderView {
                provider_id: provider.id.clone(),
                provider_name: provider.name.clone(),
                logo_state: provider.logo_state,
                logo_version: provider.logo_version.clone(),
                priority: *priority,
                capabilities: capabilities_for(protocol)
                    .iter()
                    .copied()
                    .filter(|capability| {
                        endpoint_probes.iter().any(|probe| {
                            probe.capability == *capability && probe.status == ProbeStatus::Success
                        })
                    })
                    .collect(),
            }
        })
        .collect::<Vec<_>>();
    let priority_warning = duplicate_priority_warning(&providers);
    let model = exact_model_id.map(|exact_model_id| {
        let chains = capabilities_for(protocol)
            .iter()
            .copied()
            .map(|capability| {
                build_chain(store, snapshot, &configured, capability, &exact_model_id)
            })
            .collect();
        RoutingModelView {
            exact_model_id,
            chains,
        }
    });

    Ok(RoutingPolicyView {
        protocol,
        owner_enabled,
        providers,
        model,
        priority_warning,
    })
}

fn build_chain(
    store: &ConfigStore,
    snapshot: &RoutingSnapshot,
    configured: &[(usize, StoredProvider, u16)],
    capability: ApiCapability,
    exact_model_id: &str,
) -> RoutingCapabilityChain {
    let candidates = snapshot.candidates(capability, exact_model_id);
    let candidate_ids = candidates
        .iter()
        .map(|candidate| candidate.provider_id.as_str())
        .collect::<HashSet<_>>();
    let excluded = configured
        .iter()
        .filter(|(_, provider, _)| !candidate_ids.contains(provider.id.as_str()))
        .map(|(_, provider, _)| RoutingExclusion {
            provider_id: provider.id.clone(),
            provider_name: provider.name.clone(),
            reason: exclusion_reason(store, provider, capability, exact_model_id),
        })
        .collect();
    RoutingCapabilityChain {
        capability,
        provider_ids: candidates
            .iter()
            .map(|candidate| candidate.provider_id.clone())
            .collect(),
        provider_names: candidates
            .iter()
            .map(|candidate| candidate.provider_name.clone())
            .collect(),
        excluded,
    }
}

fn exclusion_reason(
    store: &ConfigStore,
    provider: &StoredProvider,
    capability: ApiCapability,
    exact_model_id: &str,
) -> String {
    let capability_name = capability_name(capability);
    let endpoint_ready = store
        .list_endpoint_probes(&provider.id)
        .unwrap_or_default()
        .iter()
        .any(|probe| probe.capability == capability && probe.status == ProbeStatus::Success);
    if !endpoint_ready {
        return format!("{capability_name} 未验证");
    }
    if !provider
        .models
        .iter()
        .any(|model| model.protocol == capability.protocol() && model.id == exact_model_id)
    {
        return "未声明该模型".to_string();
    }
    let model_probe = store
        .list_model_probes(&provider.id)
        .unwrap_or_default()
        .into_iter()
        .find(|probe| {
            probe.capability == capability && probe.model_id.as_deref() == Some(exact_model_id)
        });
    match model_probe {
        Some(probe) if probe.status != ProbeStatus::Success => {
            probe.detail.unwrap_or_else(|| "模型验证未通过".to_string())
        }
        None => "模型尚未验证".to_string(),
        _ => "当前路由快照未包含该供应商".to_string(),
    }
}

fn duplicate_priority_warning(providers: &[RoutingProviderView]) -> Option<String> {
    let mut counts = HashMap::<u16, usize>::new();
    for provider in providers {
        *counts.entry(provider.priority).or_default() += 1;
    }
    let mut duplicates = counts
        .into_iter()
        .filter_map(|(priority, count)| (count > 1).then_some(priority))
        .collect::<Vec<_>>();
    duplicates.sort_unstable();
    (!duplicates.is_empty()).then(|| {
        let priorities = duplicates
            .iter()
            .map(u16::to_string)
            .collect::<Vec<_>>()
            .join("、");
        format!("优先级 {priorities} 存在重复，当前按供应商创建顺序稳定排列")
    })
}

fn capabilities_for(protocol: Protocol) -> &'static [ApiCapability] {
    match protocol {
        Protocol::OpenAi => &[
            ApiCapability::OpenAiResponses,
            ApiCapability::OpenAiChatCompletions,
            ApiCapability::OpenAiImageGeneration,
        ],
        Protocol::Anthropic => &[ApiCapability::AnthropicMessages],
    }
}

fn capability_name(capability: ApiCapability) -> &'static str {
    match capability {
        ApiCapability::OpenAiResponses => "Responses API",
        ApiCapability::OpenAiChatCompletions => "Chat Completions",
        ApiCapability::OpenAiImageGeneration => "OpenAI Image Generation",
        ApiCapability::AnthropicMessages => "Messages API",
    }
}

#[cfg(test)]
mod tests {
    use super::{RoutingPolicyView, build_routing_policy_view};
    use crate::domain::capability::{ApiCapability, ProbeStatus};
    use crate::domain::provider::{
        ModelSource, Protocol, ProviderDraft, ProviderEndpointDraft, ProviderModelDraft,
    };
    use crate::router::snapshot::RoutingSnapshot;
    use crate::storage::config_store::{ConfigStore, StoredProbeResult};
    use crate::storage::credential_store::{CredentialStore, MemoryCredentialStore};

    fn provider(name: &str, protocol: Protocol, priority: u16, models: &[&str]) -> ProviderDraft {
        ProviderDraft {
            name: name.into(),
            website_url: String::new(),
            base_url: String::new(),
            full_url: false,
            use_system_proxy: false,
            endpoints: vec![ProviderEndpointDraft {
                protocol,
                base_url: format!("https://{}.example.com", name.to_lowercase()),
                priority,
                enabled: true,
            }],
            models: models
                .iter()
                .map(|model_id| ProviderModelDraft {
                    protocol,
                    id: (*model_id).into(),
                    source: ModelSource::Discovered,
                })
                .collect(),
        }
    }

    fn probe(
        store: &ConfigStore,
        provider_id: &str,
        capability: ApiCapability,
        model_id: Option<&str>,
    ) {
        let result = StoredProbeResult {
            provider_id: provider_id.into(),
            capability,
            model_id: model_id.map(str::to_string),
            status: ProbeStatus::Success,
            verified_at: 1,
            detail: None,
        };
        if model_id.is_some() {
            store.save_model_probe(&result).unwrap();
        } else {
            store.save_endpoint_probe(&result).unwrap();
        }
    }

    fn snapshot(store: &ConfigStore, provider_ids: &[&str]) -> RoutingSnapshot {
        let credentials = MemoryCredentialStore::default();
        for provider_id in provider_ids {
            credentials.put(provider_id, "secret").unwrap();
        }
        RoutingSnapshot::build(store, &credentials, 1)
    }

    #[test]
    fn openai_model_uses_distinct_snapshot_chains_for_responses_and_chat() {
        let store = ConfigStore::open_in_memory().unwrap();
        store
            .save_provider("a", &provider("A", Protocol::OpenAi, 1, &["model-x"]))
            .unwrap();
        store
            .save_provider("b", &provider("B", Protocol::OpenAi, 2, &["model-x"]))
            .unwrap();
        store
            .save_provider("c", &provider("C", Protocol::OpenAi, 3, &["model-x"]))
            .unwrap();
        probe(&store, "a", ApiCapability::OpenAiResponses, None);
        probe(&store, "a", ApiCapability::OpenAiResponses, Some("model-x"));
        for capability in [
            ApiCapability::OpenAiResponses,
            ApiCapability::OpenAiChatCompletions,
        ] {
            probe(&store, "b", capability, None);
            probe(&store, "b", capability, Some("model-x"));
        }
        probe(&store, "c", ApiCapability::OpenAiChatCompletions, None);
        probe(
            &store,
            "c",
            ApiCapability::OpenAiChatCompletions,
            Some("model-x"),
        );
        let snapshot = snapshot(&store, &["a", "b", "c"]);

        let view =
            build_routing_policy_view(&store, &snapshot, Protocol::OpenAi, Some("model-x".into()))
                .unwrap();

        assert_eq!(
            chain_ids(&view, ApiCapability::OpenAiResponses),
            vec!["a", "b"]
        );
        assert_eq!(
            chain_ids(&view, ApiCapability::OpenAiChatCompletions),
            vec!["b", "c"]
        );
    }

    #[test]
    fn anthropic_returns_only_messages_chain() {
        let store = ConfigStore::open_in_memory().unwrap();
        store
            .save_provider("a", &provider("A", Protocol::Anthropic, 1, &["glm-5.2"]))
            .unwrap();
        probe(&store, "a", ApiCapability::AnthropicMessages, None);
        probe(
            &store,
            "a",
            ApiCapability::AnthropicMessages,
            Some("glm-5.2"),
        );
        let snapshot = snapshot(&store, &["a"]);

        let view = build_routing_policy_view(
            &store,
            &snapshot,
            Protocol::Anthropic,
            Some("glm-5.2".into()),
        )
        .unwrap();

        let chains = &view.model.unwrap().chains;
        assert_eq!(chains.len(), 1);
        assert_eq!(chains[0].capability, ApiCapability::AnthropicMessages);
        assert_eq!(chains[0].provider_ids, vec!["a"]);
    }

    #[test]
    fn duplicate_priority_is_stable_and_missing_model_keeps_provider_order() {
        let store = ConfigStore::open_in_memory().unwrap();
        store
            .save_provider("b", &provider("B", Protocol::OpenAi, 1, &["known"]))
            .unwrap();
        store
            .save_provider("a", &provider("A", Protocol::OpenAi, 1, &["known"]))
            .unwrap();
        let snapshot = snapshot(&store, &["a", "b"]);

        let view =
            build_routing_policy_view(&store, &snapshot, Protocol::OpenAi, Some("missing".into()))
                .unwrap();

        assert_eq!(
            view.providers
                .iter()
                .map(|provider| provider.provider_id.as_str())
                .collect::<Vec<_>>(),
            vec!["a", "b"]
        );
        assert!(
            view.priority_warning
                .as_deref()
                .unwrap()
                .contains("优先级 1")
        );
        assert!(
            view.model
                .as_ref()
                .unwrap()
                .chains
                .iter()
                .all(|chain| chain.provider_ids.is_empty())
        );
        assert!(
            view.model
                .unwrap()
                .chains
                .iter()
                .all(|chain| !chain.excluded.is_empty())
        );
    }

    fn chain_ids(view: &RoutingPolicyView, capability: ApiCapability) -> Vec<&str> {
        view.model
            .as_ref()
            .unwrap()
            .chains
            .iter()
            .find(|chain| chain.capability == capability)
            .unwrap()
            .provider_ids
            .iter()
            .map(String::as_str)
            .collect()
    }

    #[test]
    fn model_policy_controls_owner_flag_and_provider_order() {
        let store = ConfigStore::open_in_memory().unwrap();
        store
            .save_provider("a", &provider("A", Protocol::OpenAi, 1, &["model-x"]))
            .unwrap();
        store
            .save_provider("b", &provider("B", Protocol::OpenAi, 2, &["model-x"]))
            .unwrap();
        probe(&store, "a", ApiCapability::OpenAiResponses, None);
        probe(&store, "a", ApiCapability::OpenAiResponses, Some("model-x"));
        probe(&store, "b", ApiCapability::OpenAiResponses, None);
        probe(&store, "b", ApiCapability::OpenAiResponses, Some("model-x"));
        let credentials = MemoryCredentialStore::default();
        credentials.put("a", "secret").unwrap();
        credentials.put("b", "secret").unwrap();
        let snapshot = RoutingSnapshot::build(&store, &credentials, 1);

        let default_view =
            build_routing_policy_view(&store, &snapshot, Protocol::OpenAi, Some("model-x".into()))
                .unwrap();
        assert!(!default_view.owner_enabled);
        assert_eq!(
            default_view
                .providers
                .iter()
                .map(|provider| provider.provider_id.as_str())
                .collect::<Vec<_>>(),
            vec!["a", "b"]
        );

        store
            .set_routing_model_policy(Protocol::OpenAi, "model-x", &["b".into(), "a".into()], true)
            .unwrap();
        let snapshot = RoutingSnapshot::build(&store, &credentials, 2);
        let owner_view =
            build_routing_policy_view(&store, &snapshot, Protocol::OpenAi, Some("model-x".into()))
                .unwrap();
        assert!(owner_view.owner_enabled);
        assert_eq!(
            owner_view
                .providers
                .iter()
                .map(|provider| provider.provider_id.as_str())
                .collect::<Vec<_>>(),
            vec!["b", "a"]
        );
        assert_eq!(
            chain_ids(&owner_view, ApiCapability::OpenAiResponses),
            vec!["b", "a"]
        );
    }
}
