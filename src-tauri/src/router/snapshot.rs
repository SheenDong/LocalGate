use crate::clients::claude_desktop;
use crate::domain::capability::{ApiCapability, ProbeStatus};
use crate::domain::provider::Protocol;
use crate::domain::provider_address::effective_address;
use crate::network::client::ProxyPolicy;
use crate::router::forwarder::{UpstreamAuth, UpstreamEndpoint};
use crate::storage::config_store::ConfigStore;
use crate::storage::credential_store::CredentialStore;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RouteKey {
    pub capability: ApiCapability,
    pub exact_model_id: String,
}

#[derive(Clone, Default)]
pub struct RoutingSnapshot {
    generation: u64,
    routes: Arc<HashMap<RouteKey, Vec<UpstreamEndpoint>>>,
    owner_routes: Arc<HashSet<RouteKey>>,
    model_aliases: Arc<HashMap<RouteKey, String>>,
}

impl RoutingSnapshot {
    pub fn build(store: &ConfigStore, credentials: &dyn CredentialStore, generation: u64) -> Self {
        let providers = store.list_providers().unwrap_or_default();
        let mut routes: HashMap<RouteKey, Vec<UpstreamEndpoint>> = HashMap::new();
        let mut owner_routes = HashSet::new();
        for (provider_order, provider) in providers.into_iter().enumerate() {
            if !provider.enabled {
                continue;
            }
            let Some(api_key) = credentials.get(&provider.id).ok().flatten() else {
                continue;
            };
            let endpoint_probes = store.list_endpoint_probes(&provider.id).unwrap_or_default();
            let common_base_url = provider.base_url.clone();
            let full_url = provider.full_url;
            for endpoint in provider
                .endpoints
                .into_iter()
                .filter(|endpoint| endpoint.enabled)
            {
                let capabilities = capabilities_for(endpoint.protocol)
                    .iter()
                    .copied()
                    .filter(|capability| {
                        if *capability == ApiCapability::OpenAiImageGeneration {
                            return true;
                        }
                        endpoint_probes.iter().any(|probe| {
                            probe.capability == *capability && probe.status == ProbeStatus::Success
                        })
                    })
                    .collect::<Vec<_>>();
                if capabilities.is_empty() {
                    continue;
                }
                for model in provider
                    .models
                    .iter()
                    .filter(|model| model.protocol == endpoint.protocol)
                {
                    let model_capabilities = capabilities
                        .iter()
                        .copied()
                        .filter(|capability| {
                            if *capability == ApiCapability::OpenAiImageGeneration {
                                return model.id == crate::images::IMAGE_MODEL;
                            }
                            true
                        })
                        .collect::<Vec<_>>();
                    for capability in model_capabilities.iter().copied() {
                        let upstream = UpstreamEndpoint {
                            id: format!("{}:{:?}", provider.id, endpoint.protocol),
                            provider_id: provider.id.clone(),
                            provider_name: provider.name.clone(),
                            base_url: match effective_address(&common_base_url, &endpoint.base_url)
                            {
                                Ok(address) => address.to_string(),
                                Err(_) => continue,
                            },
                            full_url,
                            proxy_policy: ProxyPolicy::from(provider.use_system_proxy),
                            api_key: Some(api_key.clone()),
                            priority: endpoint.priority,
                            auth: match endpoint.protocol {
                                Protocol::OpenAi => UpstreamAuth::Bearer,
                                Protocol::Anthropic => UpstreamAuth::AnthropicApiKey,
                            },
                            capabilities: model_capabilities.clone(),
                            provider_order,
                        };
                        routes
                            .entry(RouteKey {
                                capability,
                                exact_model_id: model.id.clone(),
                            })
                            .or_default()
                            .push(upstream);
                    }
                }
            }
        }
        for (route_key, candidates) in routes.iter_mut() {
            candidates.sort_by(|left, right| {
                left.priority
                    .cmp(&right.priority)
                    .then(left.provider_order.cmp(&right.provider_order))
                    .then(left.provider_id.cmp(&right.provider_id))
            });
            candidates.dedup_by(|left, right| left.provider_id == right.provider_id);
            if let Ok(Some((provider_order, owner_enabled))) = store
                .routing_model_policy(route_key.capability.protocol(), &route_key.exact_model_id)
            {
                let rank = provider_order
                    .iter()
                    .enumerate()
                    .map(|(index, provider_id)| (provider_id.as_str(), index))
                    .collect::<HashMap<_, _>>();
                candidates.sort_by_key(|candidate| {
                    rank.get(candidate.provider_id.as_str())
                        .copied()
                        .unwrap_or(usize::MAX)
                });
                if owner_enabled {
                    owner_routes.insert(route_key.clone());
                }
            }
        }
        let mut model_aliases = HashMap::new();
        for model_id in store
            .list_client_publications("claude_desktop")
            .unwrap_or_default()
        {
            let alias = claude_desktop::route_name_for_model(&model_id);
            if alias == model_id {
                continue;
            }
            let real_key = RouteKey {
                capability: ApiCapability::AnthropicMessages,
                exact_model_id: model_id.clone(),
            };
            let Some(candidates) = routes.get(&real_key).cloned() else {
                continue;
            };
            let alias_key = RouteKey {
                capability: ApiCapability::AnthropicMessages,
                exact_model_id: alias.clone(),
            };
            if owner_routes.contains(&real_key) {
                owner_routes.insert(alias_key.clone());
            }
            model_aliases.insert(alias_key, model_id.clone());
            routes.insert(
                RouteKey {
                    capability: ApiCapability::AnthropicMessages,
                    exact_model_id: alias,
                },
                candidates,
            );
        }
        Self {
            generation,
            routes: Arc::new(routes),
            owner_routes: Arc::new(owner_routes),
            model_aliases: Arc::new(model_aliases),
        }
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn candidates(
        &self,
        capability: ApiCapability,
        exact_model_id: &str,
    ) -> Vec<UpstreamEndpoint> {
        self.routes
            .get(&RouteKey {
                capability,
                exact_model_id: exact_model_id.to_string(),
            })
            .cloned()
            .unwrap_or_default()
    }

    pub fn candidate_ids(&self, capability: ApiCapability, exact_model_id: &str) -> Vec<String> {
        self.candidates(capability, exact_model_id)
            .into_iter()
            .map(|candidate| candidate.provider_id)
            .collect()
    }

    pub fn owner_enabled(&self, capability: ApiCapability, exact_model_id: &str) -> bool {
        self.owner_routes.contains(&RouteKey {
            capability,
            exact_model_id: exact_model_id.to_string(),
        })
    }

    pub fn route_model_id(&self, capability: ApiCapability, requested_model_id: &str) -> String {
        self.model_aliases
            .get(&RouteKey {
                capability,
                exact_model_id: requested_model_id.to_string(),
            })
            .cloned()
            .unwrap_or_else(|| requested_model_id.to_string())
    }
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

#[cfg(test)]
mod tests {
    use super::RoutingSnapshot;
    use crate::domain::capability::{ApiCapability, ProbeStatus};
    use crate::domain::provider::{
        ModelSource, Protocol, ProviderDraft, ProviderEndpointDraft, ProviderModelDraft,
    };
    use crate::network::client::ProxyPolicy;
    use crate::storage::config_store::{ConfigStore, StoredProbeResult};
    use crate::storage::credential_store::{CredentialStore, MemoryCredentialStore};

    fn draft(id: &str, priority: u16, model_ids: &[&str]) -> ProviderDraft {
        ProviderDraft {
            name: id.into(),
            website_url: String::new(),
            base_url: String::new(),
            full_url: false,
            use_system_proxy: false,
            endpoints: vec![ProviderEndpointDraft {
                protocol: Protocol::OpenAi,
                base_url: format!("https://{id}.example.com/v1"),
                priority,
                enabled: true,
            }],
            models: model_ids
                .iter()
                .map(|model_id| ProviderModelDraft {
                    protocol: Protocol::OpenAi,
                    id: (*model_id).into(),
                    source: ModelSource::Discovered,
                })
                .collect(),
        }
    }

    fn probe(
        provider_id: &str,
        capability: ApiCapability,
        model_id: Option<&str>,
    ) -> StoredProbeResult {
        StoredProbeResult {
            provider_id: provider_id.into(),
            capability,
            model_id: model_id.map(str::to_string),
            status: ProbeStatus::Success,
            verified_at: 1,
            detail: None,
        }
    }

    fn seed_provider(
        store: &ConfigStore,
        id: &str,
        priority: u16,
        models: &[&str],
        model_probe: bool,
    ) {
        store
            .save_provider(id, &draft(id, priority, models))
            .unwrap();
        store
            .save_endpoint_probe(&probe(id, ApiCapability::OpenAiResponses, None))
            .unwrap();
        if model_probe {
            for model_id in models {
                store
                    .save_model_probe(&probe(id, ApiCapability::OpenAiResponses, Some(model_id)))
                    .unwrap();
            }
        }
    }

    #[test]
    fn includes_models_without_probe_before_priority_and_keeps_stable_ties() {
        let store = ConfigStore::open_in_memory().unwrap();
        seed_provider(&store, "provider-a", 1, &["gpt-5.6-sol"], false);
        seed_provider(&store, "provider-b", 2, &["gpt-5.6-sol"], true);
        seed_provider(&store, "provider-c", 2, &["gpt-5.6-sol"], true);
        let credentials = MemoryCredentialStore::default();
        credentials.put("provider-a", "a-secret").unwrap();
        credentials.put("provider-b", "b-secret").unwrap();
        credentials.put("provider-c", "c-secret").unwrap();

        let snapshot = RoutingSnapshot::build(&store, &credentials, 7);

        assert_eq!(
            snapshot.candidate_ids(ApiCapability::OpenAiResponses, "gpt-5.6-sol"),
            vec!["provider-a", "provider-b", "provider-c"]
        );
        assert!(
            snapshot
                .candidate_ids(ApiCapability::OpenAiChatCompletions, "gpt-5.6-sol")
                .is_empty()
        );
    }

    #[test]
    fn preserves_each_provider_proxy_policy_in_candidates() {
        let store = ConfigStore::open_in_memory().unwrap();
        seed_provider(&store, "provider-direct", 1, &["gpt-5.6-sol"], true);
        let mut system = draft("provider-system", 2, &["gpt-5.6-sol"]);
        system.use_system_proxy = true;
        store.save_provider("provider-system", &system).unwrap();
        store
            .save_endpoint_probe(&probe(
                "provider-system",
                ApiCapability::OpenAiResponses,
                None,
            ))
            .unwrap();
        store
            .save_model_probe(&probe(
                "provider-system",
                ApiCapability::OpenAiResponses,
                Some("gpt-5.6-sol"),
            ))
            .unwrap();
        let credentials = MemoryCredentialStore::default();
        credentials.put("provider-direct", "direct-secret").unwrap();
        credentials.put("provider-system", "system-secret").unwrap();

        let candidates = RoutingSnapshot::build(&store, &credentials, 1)
            .candidates(ApiCapability::OpenAiResponses, "gpt-5.6-sol");

        assert_eq!(candidates[0].proxy_policy, ProxyPolicy::Direct);
        assert_eq!(candidates[1].proxy_policy, ProxyPolicy::System);
    }

    #[test]
    fn keeps_exact_case_and_ignores_client_publication_selection() {
        let store = ConfigStore::open_in_memory().unwrap();
        seed_provider(&store, "provider-a", 1, &["GPT-X", "gpt-x"], true);
        store.replace_client_publications("codex", &[]).unwrap();
        let credentials = MemoryCredentialStore::default();
        credentials.put("provider-a", "secret").unwrap();

        let snapshot = RoutingSnapshot::build(&store, &credentials, 1);

        assert_eq!(
            snapshot.candidate_ids(ApiCapability::OpenAiResponses, "GPT-X"),
            vec!["provider-a"]
        );
        assert_eq!(
            snapshot.candidate_ids(ApiCapability::OpenAiResponses, "gpt-x"),
            vec!["provider-a"]
        );
        assert!(
            snapshot
                .candidate_ids(ApiCapability::OpenAiResponses, "Gpt-X")
                .is_empty()
        );
    }

    #[test]
    fn rebuilt_snapshot_excludes_deleted_provider_and_keeps_shared_fallback() {
        let store = ConfigStore::open_in_memory().unwrap();
        seed_provider(&store, "provider-a", 1, &["Shared-ID", "Only-A"], true);
        seed_provider(&store, "provider-b", 2, &["Shared-ID"], true);
        let credentials = MemoryCredentialStore::default();
        credentials.put("provider-a", "a-secret").unwrap();
        credentials.put("provider-b", "b-secret").unwrap();
        let before = RoutingSnapshot::build(&store, &credentials, 1);
        assert_eq!(
            before.candidate_ids(ApiCapability::OpenAiResponses, "Shared-ID"),
            vec!["provider-a", "provider-b"]
        );

        store
            .delete_provider_and_replace_publications("provider-a", &[])
            .unwrap();
        let rebuilt = RoutingSnapshot::build(&store, &credentials, 2);

        assert_eq!(
            rebuilt.candidate_ids(ApiCapability::OpenAiResponses, "Shared-ID"),
            vec!["provider-b"]
        );
        assert!(
            rebuilt
                .candidate_ids(ApiCapability::OpenAiResponses, "Only-A")
                .is_empty()
        );
    }

    #[test]
    fn model_policy_reorders_candidates_and_marks_owner_routes() {
        let store = ConfigStore::open_in_memory().unwrap();
        seed_provider(&store, "provider-a", 1, &["model-x"], true);
        seed_provider(&store, "provider-b", 2, &["model-x"], true);
        let credentials = MemoryCredentialStore::default();
        credentials.put("provider-a", "a-secret").unwrap();
        credentials.put("provider-b", "b-secret").unwrap();

        store
            .set_routing_model_policy(
                Protocol::OpenAi,
                "model-x",
                &["provider-b".into(), "provider-a".into()],
                true,
            )
            .unwrap();

        let snapshot = RoutingSnapshot::build(&store, &credentials, 3);

        assert_eq!(
            snapshot.candidate_ids(ApiCapability::OpenAiResponses, "model-x"),
            vec!["provider-b", "provider-a"]
        );
        assert!(snapshot.owner_enabled(ApiCapability::OpenAiResponses, "model-x"));
        assert!(!snapshot.owner_enabled(ApiCapability::OpenAiChatCompletions, "model-x"));
        assert!(!snapshot.owner_enabled(ApiCapability::OpenAiResponses, "other-model"));
    }

    #[test]
    fn owner_flag_defaults_off_and_falls_back_to_priority_order() {
        let store = ConfigStore::open_in_memory().unwrap();
        seed_provider(&store, "provider-a", 1, &["model-x"], true);
        seed_provider(&store, "provider-b", 2, &["model-x"], true);
        let credentials = MemoryCredentialStore::default();
        credentials.put("provider-a", "a-secret").unwrap();
        credentials.put("provider-b", "b-secret").unwrap();

        let snapshot = RoutingSnapshot::build(&store, &credentials, 1);

        assert_eq!(
            snapshot.candidate_ids(ApiCapability::OpenAiResponses, "model-x"),
            vec!["provider-a", "provider-b"]
        );
        assert!(!snapshot.owner_enabled(ApiCapability::OpenAiResponses, "model-x"));
    }

    #[test]
    fn maps_claude_desktop_aliases_to_published_models() {
        let store = ConfigStore::open_in_memory().unwrap();
        let mut provider = draft("provider-a", 1, &["glm-5.3-flash"]);
        provider.endpoints[0].protocol = Protocol::Anthropic;
        provider.models[0].protocol = Protocol::Anthropic;
        store.save_provider("provider-a", &provider).unwrap();
        store
            .save_endpoint_probe(&probe("provider-a", ApiCapability::AnthropicMessages, None))
            .unwrap();
        store
            .save_model_probe(&probe(
                "provider-a",
                ApiCapability::AnthropicMessages,
                Some("glm-5.3-flash"),
            ))
            .unwrap();
        store
            .replace_client_publications("claude_desktop", &["glm-5.3-flash".to_string()])
            .unwrap();
        let credentials = MemoryCredentialStore::default();
        credentials.put("provider-a", "secret").unwrap();

        let snapshot = RoutingSnapshot::build(&store, &credentials, 1);
        let alias = crate::clients::claude_desktop::route_name_for_model("glm-5.3-flash");

        assert_eq!(
            snapshot.candidate_ids(ApiCapability::AnthropicMessages, &alias),
            vec!["provider-a"]
        );
        assert_eq!(
            snapshot.route_model_id(ApiCapability::AnthropicMessages, &alias),
            "glm-5.3-flash"
        );
    }
}
