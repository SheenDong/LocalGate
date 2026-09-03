use crate::domain::provider::{
    ModelSource, Protocol, ProviderDraft, ProviderEndpointDraft, ProviderLogoState,
    ProviderModelDraft, ProviderValidationModel, ValidationError,
};
use rusqlite::{Connection, params};
use std::path::Path;
use url::Url;

mod balance;
mod model_publication;
use model_publication::replace_client_publications_in_transaction;
pub use model_publication::{StoredClientModelMapping, StoredProbeResult};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredProvider {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub website_url: String,
    pub base_url: String,
    pub full_url: bool,
    pub use_system_proxy: bool,
    pub logo_state: ProviderLogoState,
    pub logo_version: Option<String>,
    pub logo_mime: Option<String>,
    pub endpoints: Vec<ProviderEndpointDraft>,
    pub models: Vec<ProviderModelDraft>,
    pub validation_models: Vec<ProviderValidationModel>,
}

pub struct ConfigStore {
    connection: Connection,
}

impl ConfigStore {
    pub fn open(path: impl AsRef<Path>) -> rusqlite::Result<Self> {
        let connection = Connection::open(path)?;
        let store = Self { connection };
        store.initialize()?;
        Ok(store)
    }

    pub fn open_in_memory() -> rusqlite::Result<Self> {
        let connection = Connection::open_in_memory()?;
        let store = Self { connection };
        store.initialize()?;
        Ok(store)
    }

    fn initialize(&self) -> rusqlite::Result<()> {
        self.connection.execute_batch(
            "PRAGMA foreign_keys = ON;
            CREATE TABLE IF NOT EXISTS providers (
                id TEXT PRIMARY KEY NOT NULL,
                name TEXT NOT NULL,
                enabled INTEGER NOT NULL DEFAULT 1,
                website_url TEXT NOT NULL DEFAULT '',
                base_url TEXT NOT NULL DEFAULT '',
                full_url INTEGER NOT NULL DEFAULT 0,
                use_system_proxy INTEGER NOT NULL DEFAULT 0,
                logo_state TEXT NOT NULL DEFAULT 'missing',
                logo_version TEXT,
                logo_mime TEXT,
                created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
            );
            CREATE TABLE IF NOT EXISTS provider_endpoints (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                provider_id TEXT NOT NULL REFERENCES providers(id) ON DELETE CASCADE,
                protocol TEXT NOT NULL,
                base_url TEXT NOT NULL,
                priority INTEGER NOT NULL,
                enabled INTEGER NOT NULL,
                UNIQUE(provider_id, protocol)
            );
            CREATE TABLE IF NOT EXISTS provider_models (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                provider_id TEXT NOT NULL REFERENCES providers(id) ON DELETE CASCADE,
                protocol TEXT NOT NULL,
                model_id TEXT NOT NULL,
                display_name TEXT,
                context_window INTEGER,
                source TEXT NOT NULL DEFAULT 'discovered',
                UNIQUE(provider_id, protocol, model_id)
            );
            CREATE TABLE IF NOT EXISTS provider_validation_models (
                provider_id TEXT NOT NULL,
                protocol TEXT NOT NULL,
                model_id TEXT NOT NULL,
                PRIMARY KEY(provider_id, protocol),
                FOREIGN KEY(provider_id, protocol, model_id)
                    REFERENCES provider_models(provider_id, protocol, model_id)
                    ON DELETE CASCADE
            );
            CREATE TABLE IF NOT EXISTS endpoint_capability_validations (
                provider_id TEXT NOT NULL REFERENCES providers(id) ON DELETE CASCADE,
                capability TEXT NOT NULL,
                status TEXT NOT NULL,
                verified_at INTEGER NOT NULL,
                detail TEXT,
                PRIMARY KEY (provider_id, capability)
            );
            CREATE TABLE IF NOT EXISTS model_capability_validations (
                provider_id TEXT NOT NULL REFERENCES providers(id) ON DELETE CASCADE,
                capability TEXT NOT NULL,
                model_id TEXT NOT NULL,
                status TEXT NOT NULL,
                verified_at INTEGER NOT NULL,
                detail TEXT,
                PRIMARY KEY (provider_id, capability, model_id)
            );
            CREATE TABLE IF NOT EXISTS client_model_publications (
                client_id TEXT NOT NULL,
                model_id TEXT NOT NULL,
                selected_at INTEGER NOT NULL,
                PRIMARY KEY (client_id, model_id)
            );
            CREATE TABLE IF NOT EXISTS client_claude_model_mappings (
                client_id TEXT NOT NULL,
                role TEXT NOT NULL,
                model_id TEXT NOT NULL,
                selected_at INTEGER NOT NULL,
                PRIMARY KEY (client_id, role)
            );
            CREATE TABLE IF NOT EXISTS client_claude_default_roles (
                client_id TEXT PRIMARY KEY NOT NULL,
                role TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS client_publication_states (
                client_id TEXT PRIMARY KEY NOT NULL,
                migrated_at INTEGER NOT NULL,
                config_updated_at INTEGER
            );
            CREATE TABLE IF NOT EXISTS provider_balance_configs (
                provider_id TEXT PRIMARY KEY NOT NULL REFERENCES providers(id) ON DELETE CASCADE,
                request_url_template TEXT NOT NULL,
                method TEXT NOT NULL,
                headers_json TEXT NOT NULL,
                body_template TEXT NOT NULL,
                timeout_seconds INTEGER NOT NULL,
                extractor_script TEXT NOT NULL,
                enabled INTEGER NOT NULL,
                interval_minutes INTEGER NOT NULL,
                query_script TEXT
            );
            CREATE TABLE IF NOT EXISTS routing_model_policies (
                protocol TEXT NOT NULL,
                exact_model_id TEXT NOT NULL,
                provider_order_json TEXT NOT NULL,
                owner_enabled INTEGER NOT NULL DEFAULT 0,
                PRIMARY KEY (protocol, exact_model_id)
            );",
        )?;
        self.add_column_if_missing("providers", "website_url", "TEXT NOT NULL DEFAULT ''")?;
        self.add_column_if_missing("providers", "base_url", "TEXT NOT NULL DEFAULT ''")?;
        self.add_column_if_missing("providers", "full_url", "INTEGER NOT NULL DEFAULT 0")?;
        self.add_column_if_missing(
            "providers",
            "use_system_proxy",
            "INTEGER NOT NULL DEFAULT 0",
        )?;
        self.add_column_if_missing("providers", "logo_state", "TEXT NOT NULL DEFAULT 'missing'")?;
        self.add_column_if_missing("providers", "logo_version", "TEXT")?;
        self.add_column_if_missing("providers", "logo_mime", "TEXT")?;
        self.add_column_if_missing("provider_balance_configs", "query_script", "TEXT")?;
        self.add_column_if_missing(
            "provider_models",
            "source",
            "TEXT NOT NULL DEFAULT 'discovered'",
        )?;
        let has_context_window = self
            .connection
            .prepare("PRAGMA table_info(provider_models)")?
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<rusqlite::Result<Vec<_>>>()?
            .iter()
            .any(|column| column == "context_window");
        if !has_context_window {
            self.connection
                .execute_batch("ALTER TABLE provider_models ADD COLUMN context_window INTEGER;")?;
        }
        Ok(())
    }

    fn add_column_if_missing(
        &self,
        table: &str,
        column: &str,
        definition: &str,
    ) -> rusqlite::Result<()> {
        let columns = self
            .connection
            .prepare(&format!("PRAGMA table_info({table})"))?
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if !columns.iter().any(|existing| existing == column) {
            self.connection.execute_batch(&format!(
                "ALTER TABLE {table} ADD COLUMN {column} {definition};"
            ))?;
        }
        Ok(())
    }

    pub fn save_provider(&self, id: &str, draft: &ProviderDraft) -> Result<(), StoreError> {
        draft.validate().map_err(StoreError::Validation)?;
        let website_url = draft.website_url.trim();
        let transaction = self.connection.unchecked_transaction()?;
        transaction.execute(
            "INSERT INTO providers (id, name, website_url, base_url, full_url, use_system_proxy) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                website_url = excluded.website_url,
                base_url = excluded.base_url,
                full_url = excluded.full_url,
                use_system_proxy = excluded.use_system_proxy,
                logo_state = CASE WHEN providers.website_url <> excluded.website_url THEN 'missing' ELSE providers.logo_state END,
                logo_version = CASE WHEN providers.website_url <> excluded.website_url THEN NULL ELSE providers.logo_version END,
                logo_mime = CASE WHEN providers.website_url <> excluded.website_url THEN NULL ELSE providers.logo_mime END",
            params![
                id,
                draft.trimmed_name(),
                website_url,
                draft.base_url.trim(),
                draft.full_url,
                draft.use_system_proxy
            ],
        )?;
        transaction.execute(
            "DELETE FROM provider_endpoints WHERE provider_id = ?1",
            params![id],
        )?;
        for endpoint in &draft.endpoints {
            transaction.execute(
                "INSERT INTO provider_endpoints (provider_id, protocol, base_url, priority, enabled)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    id,
                    protocol_name(endpoint.protocol),
                    endpoint.base_url.trim(),
                    endpoint.priority,
                    endpoint.enabled,
                ],
            )?;
        }
        transaction.execute(
            "DELETE FROM provider_models WHERE provider_id = ?1",
            params![id],
        )?;
        for model in &draft.models {
            transaction.execute(
                "INSERT INTO provider_models (provider_id, protocol, model_id, display_name, context_window, source) VALUES (?1, ?2, ?3, NULL, NULL, ?4)",
                params![
                    id,
                    protocol_name(model.protocol),
                    model.id.as_str(),
                    model_source_name(model.source),
                ],
            )?;
        }
        transaction.commit()?;
        Ok(())
    }

    pub fn replace_provider_validation_models(
        &self,
        provider_id: &str,
        selections: &[ProviderValidationModel],
    ) -> rusqlite::Result<()> {
        let transaction = self.connection.unchecked_transaction()?;
        transaction.execute(
            "DELETE FROM provider_validation_models WHERE provider_id = ?1",
            params![provider_id],
        )?;
        for selection in selections {
            transaction.execute(
                "INSERT INTO provider_validation_models (provider_id, protocol, model_id)
                 VALUES (?1, ?2, ?3)",
                params![
                    provider_id,
                    protocol_name(selection.protocol),
                    selection.model_id.as_str(),
                ],
            )?;
        }
        transaction.commit()?;
        Ok(())
    }

    fn list_provider_validation_models(
        &self,
        provider_id: &str,
    ) -> rusqlite::Result<Vec<ProviderValidationModel>> {
        let mut statement = self.connection.prepare(
            "SELECT protocol, model_id
             FROM provider_validation_models
             WHERE provider_id = ?1
             ORDER BY CASE protocol WHEN 'openai' THEN 0 ELSE 1 END",
        )?;
        statement
            .query_map(params![provider_id], |row| {
                let protocol = match row.get::<_, String>(0)?.as_str() {
                    "openai" => Protocol::OpenAi,
                    "anthropic" => Protocol::Anthropic,
                    _ => return Err(rusqlite::Error::InvalidQuery),
                };
                Ok(ProviderValidationModel {
                    protocol,
                    model_id: row.get(1)?,
                })
            })?
            .collect()
    }

    pub fn get_provider(&self, id: &str) -> rusqlite::Result<Option<StoredProvider>> {
        let Some((id, name, enabled, website_url, base_url, full_url, use_system_proxy, logo_state, logo_version, logo_mime)) = self
            .connection
            .query_row("SELECT id, name, enabled, website_url, base_url, full_url, use_system_proxy, logo_state, logo_version, logo_mime FROM providers WHERE id = ?1", params![id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, bool>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, bool>(5)?,
                    row.get::<_, bool>(6)?,
                    row.get::<_, String>(7)?,
                    row.get::<_, Option<String>>(8)?,
                    row.get::<_, Option<String>>(9)?,
                ))
            })
            .optional()?
        else {
            return Ok(None);
        };

        let mut statement = self.connection.prepare(
            "SELECT protocol, base_url, priority, enabled
             FROM provider_endpoints WHERE provider_id = ?1 ORDER BY priority, id",
        )?;
        let endpoints = statement
            .query_map(params![id.as_str()], |row| {
                let protocol = match row.get::<_, String>(0)?.as_str() {
                    "openai" => Protocol::OpenAi,
                    "anthropic" => Protocol::Anthropic,
                    _ => return Err(rusqlite::Error::InvalidQuery),
                };
                let base_url = row.get::<_, String>(1)?;
                if !base_url.trim().is_empty() {
                    let _ = Url::parse(&base_url).map_err(|_| rusqlite::Error::InvalidQuery)?;
                }
                Ok(ProviderEndpointDraft {
                    protocol,
                    base_url,
                    priority: row.get::<_, u16>(2)?,
                    enabled: row.get::<_, bool>(3)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut models_statement = self.connection.prepare("SELECT protocol, model_id, source FROM provider_models WHERE provider_id = ?1 ORDER BY id")?;
        let models = models_statement
            .query_map(params![id.as_str()], |row| {
                let protocol = match row.get::<_, String>(0)?.as_str() {
                    "openai" => Protocol::OpenAi,
                    "anthropic" => Protocol::Anthropic,
                    _ => return Err(rusqlite::Error::InvalidQuery),
                };
                let source = match row.get::<_, String>(2)?.as_str() {
                    "discovered" => ModelSource::Discovered,
                    "manual" => ModelSource::Manual,
                    _ => return Err(rusqlite::Error::InvalidQuery),
                };
                Ok(ProviderModelDraft {
                    protocol,
                    id: row.get(1)?,
                    source,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let validation_models = self.list_provider_validation_models(&id)?;
        Ok(Some(StoredProvider {
            id,
            name,
            enabled,
            website_url,
            base_url,
            full_url,
            use_system_proxy,
            logo_state: provider_logo_state(&logo_state)?,
            logo_version,
            logo_mime,
            endpoints,
            models,
            validation_models,
        }))
    }

    pub fn list_providers(&self) -> rusqlite::Result<Vec<StoredProvider>> {
        let mut statement = self
            .connection
            .prepare("SELECT id FROM providers ORDER BY created_at, id")?;
        let ids = statement
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        ids.into_iter()
            .map(|id| {
                self.get_provider(&id)?
                    .ok_or(rusqlite::Error::QueryReturnedNoRows)
            })
            .collect()
    }

    pub fn set_protocol_provider_order(
        &self,
        protocol: Protocol,
        provider_ids: &[String],
    ) -> Result<(), StoreError> {
        let protocol_name = protocol_name(protocol);
        let mut statement = self.connection.prepare(
            "SELECT pe.provider_id
             FROM provider_endpoints pe
             JOIN providers p ON p.id = pe.provider_id
             WHERE pe.protocol = ?1 AND pe.enabled = 1 AND p.enabled = 1",
        )?;
        let expected = statement
            .query_map(params![protocol_name], |row| row.get::<_, String>(0))?
            .collect::<rusqlite::Result<std::collections::HashSet<_>>>()?;
        let supplied = provider_ids
            .iter()
            .cloned()
            .collect::<std::collections::HashSet<_>>();
        if supplied.len() != provider_ids.len() || supplied != expected {
            return Err(StoreError::RoutingOrder(
                "供应商顺序必须完整包含当前协议的全部已启用供应商，且不能重复".into(),
            ));
        }

        let transaction = self.connection.unchecked_transaction()?;
        for (index, provider_id) in provider_ids.iter().enumerate() {
            transaction.execute(
                "UPDATE provider_endpoints
                 SET priority = ?3
                 WHERE provider_id = ?1 AND protocol = ?2 AND enabled = 1",
                params![provider_id, protocol_name, ((index + 1) * 10) as u16],
            )?;
        }
        transaction.commit()?;
        Ok(())
    }

    pub fn set_routing_model_policy(
        &self,
        protocol: Protocol,
        exact_model_id: &str,
        provider_ids: &[String],
        owner_enabled: bool,
    ) -> Result<(), StoreError> {
        let model_id = exact_model_id.trim();
        if model_id.is_empty() {
            return Err(StoreError::RoutingOrder("模型 ID 不能为空".into()));
        }
        let mut supplied = provider_ids.to_vec();
        supplied.sort();
        supplied.dedup();
        if supplied.len() != provider_ids.len() {
            return Err(StoreError::RoutingOrder(
                "模型供应商顺序不能包含重复供应商".into(),
            ));
        }
        let protocol_name = protocol_name(protocol);
        let mut statement = self.connection.prepare(
            "SELECT 1
             FROM provider_endpoints pe
             JOIN providers p ON p.id = pe.provider_id
             WHERE pe.protocol = ?1 AND pe.enabled = 1 AND p.enabled = 1 AND pe.provider_id = ?2",
        )?;
        for provider_id in provider_ids {
            let found = statement
                .query_row(params![protocol_name, provider_id], |_| Ok(()))
                .optional()?;
            if found.is_none() {
                return Err(StoreError::RoutingOrder(format!(
                    "供应商顺序包含不可用的 {protocol_name} 供应商"
                )));
            }
        }
        let transaction = self.connection.unchecked_transaction()?;
        transaction.execute(
            "INSERT INTO routing_model_policies
                (protocol, exact_model_id, provider_order_json, owner_enabled)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(protocol, exact_model_id) DO UPDATE SET
                provider_order_json = excluded.provider_order_json,
                owner_enabled = excluded.owner_enabled",
            params![
                protocol_name,
                model_id,
                serde_json::to_string(provider_ids)
                    .map_err(|_| StoreError::RoutingOrder("无法保存模型供应商顺序".into()))?,
                owner_enabled,
            ],
        )?;
        transaction.commit()?;
        Ok(())
    }

    pub fn routing_model_policy(
        &self,
        protocol: Protocol,
        exact_model_id: &str,
    ) -> rusqlite::Result<Option<(Vec<String>, bool)>> {
        let protocol_name = protocol_name(protocol);
        let mut statement = self.connection.prepare(
            "SELECT provider_order_json, owner_enabled
             FROM routing_model_policies
             WHERE protocol = ?1 AND exact_model_id = ?2",
        )?;
        statement
            .query_row(params![protocol_name, exact_model_id], |row| {
                let order_json: String = row.get(0)?;
                let owner_enabled = row.get::<_, i64>(1)? != 0;
                let provider_ids =
                    serde_json::from_str::<Vec<String>>(&order_json).map_err(|_| {
                        rusqlite::Error::InvalidColumnType(
                            0,
                            "provider_order_json".into(),
                            rusqlite::types::Type::Text,
                        )
                    })?;
                Ok((provider_ids, owner_enabled))
            })
            .optional()
    }

    pub fn set_provider_enabled(&self, id: &str, enabled: bool) -> rusqlite::Result<bool> {
        self.connection
            .execute(
                "UPDATE providers SET enabled = ?2 WHERE id = ?1",
                params![id, enabled],
            )
            .map(|updated| updated > 0)
    }

    pub fn mark_provider_logo_loading(&self, id: &str) -> rusqlite::Result<bool> {
        self.connection
            .execute(
                "UPDATE providers SET logo_state = 'loading' WHERE id = ?1",
                params![id],
            )
            .map(|updated| updated > 0)
    }

    pub fn set_provider_logo_cached(
        &self,
        id: &str,
        version: &str,
        mime: &str,
    ) -> rusqlite::Result<bool> {
        self.connection
            .execute(
                "UPDATE providers SET logo_state = 'cached', logo_version = ?2, logo_mime = ?3 WHERE id = ?1",
                params![id, version, mime],
            )
            .map(|updated| updated > 0)
    }

    pub fn set_provider_logo_failed(&self, id: &str) -> rusqlite::Result<bool> {
        self.connection
            .execute(
                "UPDATE providers SET logo_state = 'failed' WHERE id = ?1",
                params![id],
            )
            .map(|updated| updated > 0)
    }

    pub fn delete_provider(&self, id: &str) -> rusqlite::Result<bool> {
        self.connection
            .execute("DELETE FROM providers WHERE id = ?1", params![id])
            .map(|updated| updated > 0)
    }

    pub fn delete_provider_and_replace_publications(
        &self,
        provider_id: &str,
        publications: &[(String, Vec<String>)],
    ) -> rusqlite::Result<bool> {
        let transaction = self.connection.unchecked_transaction()?;
        let exists = transaction.query_row(
            "SELECT EXISTS(SELECT 1 FROM providers WHERE id = ?1)",
            params![provider_id],
            |row| row.get::<_, bool>(0),
        )?;
        if !exists {
            return Ok(false);
        }

        transaction.execute("DELETE FROM providers WHERE id = ?1", params![provider_id])?;
        for (client_id, model_ids) in publications {
            replace_client_publications_in_transaction(&transaction, client_id, model_ids)?;
        }
        transaction.commit()?;
        Ok(true)
    }
}

fn protocol_name(protocol: Protocol) -> &'static str {
    match protocol {
        Protocol::OpenAi => "openai",
        Protocol::Anthropic => "anthropic",
    }
}

fn model_source_name(source: ModelSource) -> &'static str {
    match source {
        ModelSource::Discovered => "discovered",
        ModelSource::Manual => "manual",
    }
}

fn provider_logo_state(value: &str) -> rusqlite::Result<ProviderLogoState> {
    match value {
        "missing" => Ok(ProviderLogoState::Missing),
        "loading" => Ok(ProviderLogoState::Loading),
        "cached" => Ok(ProviderLogoState::Cached),
        "failed" => Ok(ProviderLogoState::Failed),
        _ => Err(rusqlite::Error::InvalidQuery),
    }
}

#[derive(Debug)]
pub enum StoreError {
    Validation(ValidationError),
    BalanceValidation(String),
    RoutingOrder(String),
    Sqlite(rusqlite::Error),
}

impl From<rusqlite::Error> for StoreError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Sqlite(error)
    }
}

use rusqlite::OptionalExtension;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrates_existing_endpoint_urls_as_overrides() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("router.sqlite3");
        let connection = Connection::open(&path).unwrap();
        connection
            .execute_batch(
                "CREATE TABLE providers (
                    id TEXT PRIMARY KEY NOT NULL,
                    name TEXT NOT NULL,
                    enabled INTEGER NOT NULL DEFAULT 1,
                    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
                );
                CREATE TABLE provider_endpoints (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    provider_id TEXT NOT NULL,
                    protocol TEXT NOT NULL,
                    base_url TEXT NOT NULL,
                    priority INTEGER NOT NULL,
                    enabled INTEGER NOT NULL,
                    UNIQUE(provider_id, protocol)
                );
                INSERT INTO providers (id, name) VALUES ('provider-legacy', 'Legacy');
                INSERT INTO provider_endpoints (provider_id, protocol, base_url, priority, enabled)
                VALUES ('provider-legacy', 'openai', 'https://legacy.example.com/v1', 1, 1);",
            )
            .unwrap();
        drop(connection);

        let store = ConfigStore::open(&path).unwrap();
        let provider = store.get_provider("provider-legacy").unwrap().unwrap();
        assert_eq!(provider.base_url, "");
        assert!(!provider.full_url);
        assert_eq!(
            provider.endpoints[0].base_url,
            "https://legacy.example.com/v1"
        );
    }

    fn seed_order_provider(store: &ConfigStore, id: &str, protocol: Protocol, priority: u16) {
        store
            .save_provider(
                id,
                &ProviderDraft {
                    name: id.into(),
                    website_url: String::new(),
                    base_url: String::new(),
                    full_url: false,
                    use_system_proxy: false,
                    endpoints: vec![ProviderEndpointDraft {
                        protocol,
                        base_url: "https://api.example.com".into(),
                        priority,
                        enabled: true,
                    }],
                    models: vec![],
                },
            )
            .unwrap();
    }

    fn endpoint_priority(store: &ConfigStore, id: &str, protocol: Protocol) -> u16 {
        store
            .get_provider(id)
            .unwrap()
            .unwrap()
            .endpoints
            .into_iter()
            .find(|endpoint| endpoint.protocol == protocol)
            .unwrap()
            .priority
    }

    #[test]
    fn replaces_enabled_protocol_provider_order_in_one_transaction() {
        let store = ConfigStore::open_in_memory().unwrap();
        seed_order_provider(&store, "a", Protocol::OpenAi, 30);
        seed_order_provider(&store, "b", Protocol::OpenAi, 10);
        seed_order_provider(&store, "c", Protocol::Anthropic, 7);

        store
            .set_protocol_provider_order(Protocol::OpenAi, &["a".into(), "b".into()])
            .unwrap();

        assert_eq!(endpoint_priority(&store, "a", Protocol::OpenAi), 10);
        assert_eq!(endpoint_priority(&store, "b", Protocol::OpenAi), 20);
        assert_eq!(endpoint_priority(&store, "c", Protocol::Anthropic), 7);
    }

    #[test]
    fn rejects_incomplete_or_duplicate_provider_order_without_writes() {
        let store = ConfigStore::open_in_memory().unwrap();
        seed_order_provider(&store, "a", Protocol::OpenAi, 10);
        seed_order_provider(&store, "b", Protocol::OpenAi, 20);
        let before = (
            endpoint_priority(&store, "a", Protocol::OpenAi),
            endpoint_priority(&store, "b", Protocol::OpenAi),
        );

        assert!(
            store
                .set_protocol_provider_order(Protocol::OpenAi, &["a".into()])
                .is_err()
        );
        assert!(
            store
                .set_protocol_provider_order(Protocol::OpenAi, &["a".into(), "a".into()])
                .is_err()
        );
        assert_eq!(
            (
                endpoint_priority(&store, "a", Protocol::OpenAi),
                endpoint_priority(&store, "b", Protocol::OpenAi),
            ),
            before,
        );
    }

    #[test]
    fn migrates_existing_provider_to_direct_without_changing_runtime_state() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("router.sqlite3");
        let connection = Connection::open(&path).unwrap();
        connection
            .execute_batch(
                "CREATE TABLE providers (
                    id TEXT PRIMARY KEY NOT NULL,
                    name TEXT NOT NULL,
                    enabled INTEGER NOT NULL DEFAULT 1,
                    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
                );
                CREATE TABLE provider_endpoints (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    provider_id TEXT NOT NULL,
                    protocol TEXT NOT NULL,
                    base_url TEXT NOT NULL,
                    priority INTEGER NOT NULL,
                    enabled INTEGER NOT NULL,
                    UNIQUE(provider_id, protocol)
                );
                CREATE TABLE endpoint_capability_validations (
                    provider_id TEXT NOT NULL,
                    capability TEXT NOT NULL,
                    status TEXT NOT NULL,
                    verified_at INTEGER NOT NULL,
                    detail TEXT,
                    PRIMARY KEY (provider_id, capability)
                );
                CREATE TABLE model_capability_validations (
                    provider_id TEXT NOT NULL,
                    capability TEXT NOT NULL,
                    model_id TEXT NOT NULL,
                    status TEXT NOT NULL,
                    verified_at INTEGER NOT NULL,
                    detail TEXT,
                    PRIMARY KEY (provider_id, capability, model_id)
                );
                CREATE TABLE provider_balance_configs (
                    provider_id TEXT PRIMARY KEY NOT NULL,
                    request_url_template TEXT NOT NULL,
                    method TEXT NOT NULL,
                    headers_json TEXT NOT NULL,
                    body_template TEXT NOT NULL,
                    timeout_seconds INTEGER NOT NULL,
                    extractor_script TEXT NOT NULL,
                    enabled INTEGER NOT NULL,
                    interval_minutes INTEGER NOT NULL,
                    query_script TEXT
                );
                INSERT INTO providers (id, name) VALUES ('provider-legacy', 'Legacy');
                INSERT INTO provider_endpoints (provider_id, protocol, base_url, priority, enabled)
                VALUES ('provider-legacy', 'openai', 'https://legacy.example.com/v1', 1, 1);
                INSERT INTO endpoint_capability_validations
                VALUES ('provider-legacy', 'openai_responses', 'success', 1, NULL);
                INSERT INTO model_capability_validations
                VALUES ('provider-legacy', 'openai_responses', 'model-a', 'success', 1, NULL);
                INSERT INTO provider_balance_configs
                VALUES ('provider-legacy', '', 'GET', '[]', '', 10, '', 1, 30, 'return {};');",
            )
            .unwrap();
        drop(connection);

        let store = ConfigStore::open(&path).unwrap();
        let provider = store.get_provider("provider-legacy").unwrap().unwrap();

        assert!(!provider.use_system_proxy);
        assert!(provider.endpoints[0].enabled);
        assert_eq!(
            store.list_endpoint_probes("provider-legacy").unwrap().len(),
            1
        );
        assert_eq!(store.list_model_probes("provider-legacy").unwrap().len(), 1);
        assert!(
            store
                .get_balance_config("provider-legacy")
                .unwrap()
                .unwrap()
                .enabled
        );
    }

    #[test]
    fn reads_empty_endpoint_override_as_inherited_address() {
        let store = ConfigStore::open_in_memory().unwrap();
        let draft = ProviderDraft {
            name: "Inherited Address".into(),
            website_url: String::new(),
            base_url: "https://api.example.com".into(),
            full_url: false,
            use_system_proxy: false,
            endpoints: vec![ProviderEndpointDraft {
                protocol: Protocol::Anthropic,
                base_url: String::new(),
                priority: 1,
                enabled: true,
            }],
            models: vec![],
        };
        store.save_provider("provider-inherited", &draft).unwrap();

        let loaded = store.get_provider("provider-inherited").unwrap().unwrap();
        assert_eq!(loaded.endpoints[0].base_url, "");
        assert_eq!(store.list_providers().unwrap().len(), 1);
    }

    #[test]
    fn saved_provider_survives_reopen_and_database_has_no_secret_column() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("router.sqlite3");
        let draft = ProviderDraft {
            name: "AnyRouter".into(),
            website_url: String::new(),
            base_url: String::new(),
            full_url: false,
            use_system_proxy: true,
            endpoints: vec![ProviderEndpointDraft {
                protocol: Protocol::OpenAi,
                base_url: "https://api.example.com/v1".into(),
                priority: 1,
                enabled: true,
            }],
            models: vec![ProviderModelDraft {
                protocol: Protocol::OpenAi,
                id: "gpt-5.6-sol".into(),
                source: ModelSource::Manual,
            }],
        };
        {
            let store = ConfigStore::open(&path).unwrap();
            store.save_provider("provider-1", &draft).unwrap();
        }
        let store = ConfigStore::open(&path).unwrap();
        let loaded = store.get_provider("provider-1").unwrap().unwrap();

        assert_eq!(loaded.name, "AnyRouter");
        assert!(loaded.enabled);
        assert!(loaded.use_system_proxy);
        assert_eq!(loaded.endpoints, draft.endpoints);
        assert_eq!(
            loaded.models,
            vec![ProviderModelDraft {
                protocol: Protocol::OpenAi,
                id: "gpt-5.6-sol".into(),
                source: ModelSource::Manual,
            }]
        );
        let columns = store
            .connection
            .prepare("PRAGMA table_info(providers)")
            .unwrap()
            .query_map([], |row| row.get::<_, String>(1))
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();
        assert!(!columns.iter().any(|column| column.contains("key")));
    }

    #[test]
    fn connection_validation_models_survive_reopen() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("router.sqlite3");
        let draft = ProviderDraft {
            name: "Dual Provider".into(),
            website_url: String::new(),
            base_url: String::new(),
            full_url: false,
            use_system_proxy: false,
            endpoints: vec![
                ProviderEndpointDraft {
                    protocol: Protocol::OpenAi,
                    base_url: "https://api.example.com/v1".into(),
                    priority: 1,
                    enabled: false,
                },
                ProviderEndpointDraft {
                    protocol: Protocol::Anthropic,
                    base_url: "https://api.example.com".into(),
                    priority: 1,
                    enabled: false,
                },
            ],
            models: vec![
                ProviderModelDraft {
                    protocol: Protocol::OpenAi,
                    id: "model-openai".into(),
                    source: ModelSource::Discovered,
                },
                ProviderModelDraft {
                    protocol: Protocol::Anthropic,
                    id: "model-anthropic".into(),
                    source: ModelSource::Manual,
                },
            ],
        };
        let selections = vec![
            crate::domain::provider::ProviderValidationModel {
                protocol: Protocol::OpenAi,
                model_id: "model-openai".into(),
            },
            crate::domain::provider::ProviderValidationModel {
                protocol: Protocol::Anthropic,
                model_id: "model-anthropic".into(),
            },
        ];

        {
            let store = ConfigStore::open(&path).unwrap();
            store.save_provider("provider-1", &draft).unwrap();
            store
                .replace_provider_validation_models("provider-1", &selections)
                .unwrap();
        }

        let store = ConfigStore::open(&path).unwrap();
        let loaded = store.get_provider("provider-1").unwrap().unwrap();
        assert_eq!(loaded.validation_models, selections);
    }

    #[test]
    fn migrates_old_providers_table_and_preserves_website_and_logo_metadata_after_reopen() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("router.sqlite3");
        let connection = Connection::open(&path).unwrap();
        connection
            .execute_batch(
                "CREATE TABLE providers (
                    id TEXT PRIMARY KEY NOT NULL,
                    name TEXT NOT NULL,
                    enabled INTEGER NOT NULL DEFAULT 1,
                    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
                );
                INSERT INTO providers (id, name) VALUES ('provider-1', 'Google');",
            )
            .unwrap();
        drop(connection);

        {
            let store = ConfigStore::open(&path).unwrap();
            let columns = store
                .connection
                .prepare("PRAGMA table_info(providers)")
                .unwrap()
                .query_map([], |row| row.get::<_, String>(1))
                .unwrap()
                .collect::<rusqlite::Result<Vec<_>>>()
                .unwrap();
            assert!(columns.iter().any(|column| column == "website_url"));
            assert!(columns.iter().any(|column| column == "logo_state"));
            assert!(columns.iter().any(|column| column == "logo_version"));
            assert!(columns.iter().any(|column| column == "logo_mime"));
            store
                .connection
                .execute(
                    "UPDATE providers
                     SET website_url = ?2, logo_state = ?3, logo_version = ?4, logo_mime = ?5
                     WHERE id = ?1",
                    params![
                        "provider-1",
                        "https://www.google.com/about",
                        "cached",
                        "v1",
                        "image/png"
                    ],
                )
                .unwrap();
        }

        let store = ConfigStore::open(&path).unwrap();
        let loaded = store.get_provider("provider-1").unwrap().unwrap();
        assert_eq!(loaded.website_url, "https://www.google.com/about");
        assert_eq!(
            loaded.logo_state,
            crate::domain::provider::ProviderLogoState::Cached
        );
        assert_eq!(loaded.logo_version.as_deref(), Some("v1"));
        assert_eq!(loaded.logo_mime.as_deref(), Some("image/png"));
    }

    #[test]
    fn saving_the_same_website_keeps_logo_metadata_and_a_changed_website_resets_it() {
        let store = ConfigStore::open_in_memory().unwrap();
        let mut draft = ProviderDraft {
            name: "Google".into(),
            website_url: "https://www.google.com".into(),
            base_url: String::new(),
            full_url: false,
            use_system_proxy: false,
            endpoints: vec![ProviderEndpointDraft {
                protocol: Protocol::OpenAi,
                base_url: "https://api.example.com/v1".into(),
                priority: 1,
                enabled: true,
            }],
            models: vec![],
        };

        store.save_provider("provider-1", &draft).unwrap();
        store
            .set_provider_logo_cached("provider-1", "v1", "image/png")
            .unwrap();
        store.save_provider("provider-1", &draft).unwrap();
        let unchanged = store.get_provider("provider-1").unwrap().unwrap();
        assert_eq!(
            unchanged.logo_state,
            crate::domain::provider::ProviderLogoState::Cached
        );
        assert_eq!(unchanged.logo_version.as_deref(), Some("v1"));
        assert_eq!(unchanged.logo_mime.as_deref(), Some("image/png"));

        draft.website_url = "https://about.google".into();
        store.save_provider("provider-1", &draft).unwrap();
        let changed = store.get_provider("provider-1").unwrap().unwrap();
        assert_eq!(
            changed.logo_state,
            crate::domain::provider::ProviderLogoState::Missing
        );
        assert_eq!(changed.logo_version, None);
        assert_eq!(changed.logo_mime, None);
    }

    #[test]
    fn deleting_provider_removes_its_endpoints_and_models() {
        let store = ConfigStore::open_in_memory().unwrap();
        let draft = ProviderDraft {
            name: "Delete Me".into(),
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
            models: vec![ProviderModelDraft {
                protocol: Protocol::OpenAi,
                id: "model-a".into(),
                source: ModelSource::Discovered,
            }],
        };
        store.save_provider("provider-delete", &draft).unwrap();
        assert!(store.delete_provider("provider-delete").unwrap());
        assert!(store.get_provider("provider-delete").unwrap().is_none());
    }

    #[test]
    fn migrates_old_provider_models_table_with_context_window() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("router.sqlite3");
        let connection = Connection::open(&path).unwrap();
        connection
            .execute_batch(
                "CREATE TABLE provider_models (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    provider_id TEXT NOT NULL,
                    protocol TEXT NOT NULL,
                    model_id TEXT NOT NULL,
                    display_name TEXT,
                    UNIQUE(provider_id, protocol, model_id)
                );",
            )
            .unwrap();
        drop(connection);

        let store = ConfigStore::open(&path).unwrap();
        let columns = store
            .connection
            .prepare("PRAGMA table_info(provider_models)")
            .unwrap()
            .query_map([], |row| row.get::<_, String>(1))
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();

        assert!(columns.iter().any(|column| column == "context_window"));
        assert!(columns.iter().any(|column| column == "source"));
    }

    #[test]
    fn routing_model_policy_persists_order_and_owner_flag_with_false_default() {
        let store = ConfigStore::open_in_memory().unwrap();
        seed_order_provider(&store, "a", Protocol::OpenAi, 10);
        seed_order_provider(&store, "b", Protocol::OpenAi, 20);

        assert_eq!(
            store
                .routing_model_policy(Protocol::OpenAi, "model-x")
                .unwrap(),
            None
        );

        store
            .set_routing_model_policy(Protocol::OpenAi, "model-x", &["b".into(), "a".into()], true)
            .unwrap();
        assert_eq!(
            store
                .routing_model_policy(Protocol::OpenAi, "model-x")
                .unwrap(),
            Some((vec!["b".to_string(), "a".to_string()], true))
        );

        store
            .set_routing_model_policy(
                Protocol::OpenAi,
                "model-x",
                &["a".into(), "b".into()],
                false,
            )
            .unwrap();
        assert_eq!(
            store
                .routing_model_policy(Protocol::OpenAi, "model-x")
                .unwrap(),
            Some((vec!["a".to_string(), "b".to_string()], false))
        );
    }
}
