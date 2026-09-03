#[cfg(test)]
mod tests {
    use super::{ModelSource, Protocol, ProviderDraft, ProviderModelDraft, ValidationError};

    fn endpoint(protocol: Protocol, url: &str, priority: u16) -> super::ProviderEndpointDraft {
        super::ProviderEndpointDraft {
            protocol,
            base_url: url.to_string(),
            priority,
            enabled: true,
        }
    }

    fn provider_draft() -> ProviderDraft {
        ProviderDraft {
            name: "Website Provider".into(),
            website_url: String::new(),
            base_url: String::new(),
            full_url: false,
            use_system_proxy: false,
            endpoints: vec![endpoint(Protocol::OpenAi, "https://api.example.com/v1", 1)],
            models: vec![],
        }
    }

    #[test]
    fn accepts_empty_override_when_common_address_is_valid() {
        let mut draft = provider_draft();
        draft.base_url = "https://api.example.com".into();
        draft.endpoints[0].base_url.clear();
        assert_eq!(draft.validate(), Ok(()));
    }

    #[test]
    fn rejects_endpoint_without_common_or_override_address() {
        let mut draft = provider_draft();
        draft.base_url.clear();
        draft.endpoints[0].base_url.clear();
        assert_eq!(
            draft.validate(),
            Err(ValidationError::MissingEffectiveAddress(Protocol::OpenAi))
        );
    }

    #[test]
    fn accepts_empty_or_http_website_and_rejects_other_schemes() {
        let mut draft = provider_draft();
        draft.website_url = String::new();
        assert!(draft.validate().is_ok());
        draft.website_url = "https://www.google.com/about".into();
        assert!(draft.validate().is_ok());
        draft.website_url = "file:///tmp/logo.png".into();
        assert_eq!(draft.validate(), Err(ValidationError::InvalidWebsiteUrl));
    }

    #[test]
    fn accepts_one_or_both_supported_protocol_endpoints() {
        let openai_only = ProviderDraft {
            name: "AnyRouter".into(),
            website_url: String::new(),
            base_url: String::new(),
            full_url: false,
            use_system_proxy: false,
            endpoints: vec![endpoint(Protocol::OpenAi, "https://api.example.com/v1", 1)],
            models: vec![],
        };
        let anthropic_only = ProviderDraft {
            name: "Claude Relay".into(),
            website_url: String::new(),
            base_url: String::new(),
            full_url: false,
            use_system_proxy: false,
            endpoints: vec![endpoint(Protocol::Anthropic, "https://api.example.com", 1)],
            models: vec![],
        };
        let both = ProviderDraft {
            name: "Dual Provider".into(),
            website_url: String::new(),
            base_url: String::new(),
            full_url: false,
            use_system_proxy: false,
            endpoints: vec![
                endpoint(Protocol::OpenAi, "https://api.example.com/v1", 1),
                endpoint(Protocol::Anthropic, "https://api.example.com", 2),
            ],
            models: vec![],
        };

        assert!(openai_only.validate().is_ok());
        assert!(anthropic_only.validate().is_ok());
        assert!(both.validate().is_ok());
    }

    #[test]
    fn accepts_configured_endpoints_when_all_protocols_are_closed() {
        let draft = ProviderDraft {
            name: "Configured Provider".into(),
            website_url: String::new(),
            base_url: String::new(),
            full_url: false,
            use_system_proxy: false,
            endpoints: vec![super::ProviderEndpointDraft {
                protocol: Protocol::OpenAi,
                base_url: "https://api.example.com/v1".into(),
                priority: 1,
                enabled: false,
            }],
            models: vec![],
        };

        assert!(draft.validate().is_ok());
    }

    #[test]
    fn rejects_duplicate_protocol_endpoints() {
        let draft = ProviderDraft {
            name: "Duplicate".into(),
            website_url: String::new(),
            base_url: String::new(),
            full_url: false,
            use_system_proxy: false,
            endpoints: vec![
                endpoint(Protocol::OpenAi, "https://a.example.com", 1),
                endpoint(Protocol::OpenAi, "https://b.example.com", 2),
            ],
            models: vec![],
        };

        assert_eq!(
            draft.validate(),
            Err(ValidationError::DuplicateProtocol(Protocol::OpenAi))
        );
    }

    #[test]
    fn trims_name_and_rejects_invalid_endpoint_configuration() {
        let draft = ProviderDraft {
            name: "  AnyRouter  ".into(),
            website_url: String::new(),
            base_url: String::new(),
            full_url: false,
            use_system_proxy: false,
            endpoints: vec![endpoint(Protocol::OpenAi, "ftp://api.example.com", 0)],
            models: vec![],
        };

        assert_eq!(draft.validate(), Err(ValidationError::InvalidUrl));
        assert_eq!(draft.trimmed_name(), "AnyRouter");
    }

    #[test]
    fn rejects_duplicate_model_ids_within_a_protocol() {
        let draft = ProviderDraft {
            name: "Duplicate Models".into(),
            website_url: String::new(),
            base_url: String::new(),
            full_url: false,
            use_system_proxy: false,
            endpoints: vec![endpoint(Protocol::OpenAi, "https://api.example.com", 1)],
            models: vec![
                ProviderModelDraft {
                    protocol: Protocol::OpenAi,
                    id: "gpt-5.6-sol".into(),
                    source: ModelSource::Discovered,
                },
                ProviderModelDraft {
                    protocol: Protocol::OpenAi,
                    id: "gpt-5.6-sol".into(),
                    source: ModelSource::Discovered,
                },
            ],
        };

        assert_eq!(
            draft.validate(),
            Err(ValidationError::DuplicateModelId(
                Protocol::OpenAi,
                "gpt-5.6-sol".into()
            ))
        );
    }

    #[test]
    fn accepts_same_model_id_in_different_protocols() {
        let valid = ProviderDraft {
            name: "Shared Model ID".into(),
            website_url: String::new(),
            base_url: String::new(),
            full_url: false,
            use_system_proxy: false,
            endpoints: vec![
                endpoint(Protocol::OpenAi, "https://api.example.com/v1", 1),
                endpoint(Protocol::Anthropic, "https://api.example.com", 2),
            ],
            models: vec![
                ProviderModelDraft {
                    protocol: Protocol::OpenAi,
                    id: "shared-model".into(),
                    source: ModelSource::Discovered,
                },
                ProviderModelDraft {
                    protocol: Protocol::Anthropic,
                    id: "shared-model".into(),
                    source: ModelSource::Discovered,
                },
            ],
        };

        assert!(valid.validate().is_ok());
    }

    #[test]
    fn model_source_does_not_change_identity_and_model_ids_remain_case_sensitive() {
        let duplicate = ProviderDraft {
            name: "Duplicate Sources".into(),
            website_url: String::new(),
            base_url: String::new(),
            full_url: false,
            use_system_proxy: false,
            endpoints: vec![endpoint(Protocol::OpenAi, "https://api.example.com", 1)],
            models: vec![
                ProviderModelDraft {
                    protocol: Protocol::OpenAi,
                    id: "gpt-x".into(),
                    source: ModelSource::Discovered,
                },
                ProviderModelDraft {
                    protocol: Protocol::OpenAi,
                    id: "gpt-x".into(),
                    source: ModelSource::Manual,
                },
            ],
        };
        assert_eq!(
            duplicate.validate(),
            Err(ValidationError::DuplicateModelId(
                Protocol::OpenAi,
                "gpt-x".into()
            ))
        );

        let case_sensitive = ProviderDraft {
            name: "Case Sensitive".into(),
            website_url: String::new(),
            base_url: String::new(),
            full_url: false,
            use_system_proxy: false,
            endpoints: vec![endpoint(Protocol::OpenAi, "https://api.example.com", 1)],
            models: vec![
                ProviderModelDraft {
                    protocol: Protocol::OpenAi,
                    id: "GPT-X".into(),
                    source: ModelSource::Discovered,
                },
                ProviderModelDraft {
                    protocol: Protocol::OpenAi,
                    id: "gpt-x".into(),
                    source: ModelSource::Manual,
                },
            ],
        };
        assert!(case_sensitive.validate().is_ok());
    }
}
use crate::domain::provider_address::effective_address;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use url::Url;

pub use crate::domain::capability::ModelSource;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Protocol {
    OpenAi,
    Anthropic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProviderLogoState {
    Missing,
    Loading,
    Cached,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValidationError {
    EmptyName,
    NoEndpoints,
    DuplicateProtocol(Protocol),
    InvalidUrl,
    MissingEffectiveAddress(Protocol),
    InvalidPriority,
    EmptyModelId,
    DuplicateModelId(Protocol, String),
    InvalidWebsiteUrl,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderEndpointDraft {
    pub protocol: Protocol,
    pub base_url: String,
    pub priority: u16,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderModelDraft {
    pub protocol: Protocol,
    pub id: String,
    #[serde(default)]
    pub source: ModelSource,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderValidationModel {
    pub protocol: Protocol,
    pub model_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderDraft {
    pub name: String,
    #[serde(default)]
    pub website_url: String,
    #[serde(default)]
    pub base_url: String,
    #[serde(default)]
    pub full_url: bool,
    #[serde(default)]
    pub use_system_proxy: bool,
    pub endpoints: Vec<ProviderEndpointDraft>,
    #[serde(default)]
    pub models: Vec<ProviderModelDraft>,
}

impl ProviderDraft {
    pub fn trimmed_name(&self) -> String {
        self.name.trim().to_string()
    }

    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.trimmed_name().is_empty() {
            return Err(ValidationError::EmptyName);
        }
        if self.endpoints.is_empty() {
            return Err(ValidationError::NoEndpoints);
        }
        if !self.website_url.trim().is_empty() {
            let website_url = Url::parse(self.website_url.trim())
                .map_err(|_| ValidationError::InvalidWebsiteUrl)?;
            if !matches!(website_url.scheme(), "http" | "https") || website_url.host().is_none() {
                return Err(ValidationError::InvalidWebsiteUrl);
            }
        }

        let mut protocols = HashSet::new();
        for endpoint in &self.endpoints {
            if !protocols.insert(endpoint.protocol) {
                return Err(ValidationError::DuplicateProtocol(endpoint.protocol));
            }
            match effective_address(&self.base_url, &endpoint.base_url) {
                Ok(_) => {}
                Err(_)
                    if self.base_url.trim().is_empty() && endpoint.base_url.trim().is_empty() =>
                {
                    return Err(ValidationError::MissingEffectiveAddress(endpoint.protocol));
                }
                Err(_) => return Err(ValidationError::InvalidUrl),
            }
            if endpoint.priority == 0 {
                return Err(ValidationError::InvalidPriority);
            }
        }
        let mut model_ids = HashSet::new();
        for model in &self.models {
            if model.id.is_empty() {
                return Err(ValidationError::EmptyModelId);
            }
            if !model_ids.insert((model.protocol, model.id.clone())) {
                return Err(ValidationError::DuplicateModelId(
                    model.protocol,
                    model.id.clone(),
                ));
            }
        }
        Ok(())
    }
}
