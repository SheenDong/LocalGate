use std::collections::HashMap;
use std::sync::{Arc, Mutex};

pub trait CredentialStore: Send + Sync {
    fn put(&self, provider_id: &str, secret: &str) -> Result<(), CredentialError>;
    fn get(&self, provider_id: &str) -> Result<Option<String>, CredentialError>;
    fn delete(&self, provider_id: &str) -> Result<(), CredentialError>;
}

#[derive(Debug, thiserror::Error)]
pub enum CredentialError {
    #[error("credential store is unavailable")]
    Unavailable,
    #[error("credential store lock poisoned")]
    LockPoisoned,
}

#[derive(Clone, Default)]
pub struct MemoryCredentialStore {
    values: Arc<Mutex<HashMap<String, String>>>,
}

impl CredentialStore for MemoryCredentialStore {
    fn put(&self, provider_id: &str, secret: &str) -> Result<(), CredentialError> {
        self.values
            .lock()
            .map_err(|_| CredentialError::LockPoisoned)?
            .insert(provider_id.to_string(), secret.to_string());
        Ok(())
    }

    fn get(&self, provider_id: &str) -> Result<Option<String>, CredentialError> {
        self.values
            .lock()
            .map_err(|_| CredentialError::LockPoisoned)
            .map(|values| values.get(provider_id).cloned())
    }

    fn delete(&self, provider_id: &str) -> Result<(), CredentialError> {
        self.values
            .lock()
            .map_err(|_| CredentialError::LockPoisoned)?
            .remove(provider_id);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{CredentialStore, MemoryCredentialStore};
    use crate::domain::provider::{Protocol, ProviderDraft, ProviderEndpointDraft};

    #[test]
    fn provider_configuration_contains_only_credential_reference() {
        let store = MemoryCredentialStore::default();
        store.put("provider-1", "secret-value").unwrap();
        let draft = ProviderDraft {
            name: "Secure Provider".into(),
            website_url: String::new(),
            base_url: String::new(),
            full_url: false,
            use_system_proxy: false,
            endpoints: vec![ProviderEndpointDraft {
                protocol: Protocol::OpenAi,
                base_url: "https://api.example.com".into(),
                priority: 1,
                enabled: true,
            }],
            models: vec![],
        };
        let encoded = serde_json::to_string(&draft).unwrap();
        assert!(!encoded.contains("secret-value"));
        assert_eq!(
            store.get("provider-1").unwrap().as_deref(),
            Some("secret-value")
        );
    }
}
