use super::{ConfigStore, StoreError};
use crate::balance::config::{BalanceMethod, BalanceQueryConfig};
use rusqlite::{OptionalExtension, Row, params};
use serde::Deserialize;
use std::collections::BTreeMap;

impl ConfigStore {
    pub fn save_balance_config(&self, config: &BalanceQueryConfig) -> Result<(), StoreError> {
        config
            .validate_for_storage()
            .map_err(StoreError::BalanceValidation)?;
        self.connection.execute(
            "INSERT INTO provider_balance_configs (
                provider_id, request_url_template, method, headers_json, body_template,
                timeout_seconds, extractor_script, enabled, interval_minutes, query_script
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(provider_id) DO UPDATE SET
                request_url_template = excluded.request_url_template,
                method = excluded.method,
                headers_json = excluded.headers_json,
                body_template = excluded.body_template,
                timeout_seconds = excluded.timeout_seconds,
                extractor_script = excluded.extractor_script,
                enabled = excluded.enabled,
                interval_minutes = excluded.interval_minutes,
                query_script = excluded.query_script",
            params![
                config.provider_id,
                "",
                "GET",
                "[]",
                "",
                config.timeout_seconds,
                "",
                config.enabled,
                config.interval_minutes,
                config.query_script,
            ],
        )?;
        Ok(())
    }

    pub fn get_balance_config(
        &self,
        provider_id: &str,
    ) -> rusqlite::Result<Option<BalanceQueryConfig>> {
        self.connection
            .query_row(
                "SELECT provider_id, request_url_template, method, headers_json, body_template,
                        timeout_seconds, extractor_script, enabled, interval_minutes, query_script
                 FROM provider_balance_configs WHERE provider_id = ?1",
                params![provider_id],
                read_config,
            )
            .optional()
    }

    pub fn list_balance_configs(&self) -> rusqlite::Result<Vec<BalanceQueryConfig>> {
        let mut statement = self.connection.prepare(
            "SELECT provider_id, request_url_template, method, headers_json, body_template,
                    timeout_seconds, extractor_script, enabled, interval_minutes, query_script
             FROM provider_balance_configs ORDER BY provider_id",
        )?;
        statement.query_map([], read_config)?.collect()
    }

    pub fn list_enabled_balance_configs(&self) -> rusqlite::Result<Vec<BalanceQueryConfig>> {
        let mut statement = self.connection.prepare(
            "SELECT provider_id, request_url_template, method, headers_json, body_template,
                    timeout_seconds, extractor_script, enabled, interval_minutes, query_script
             FROM provider_balance_configs WHERE enabled = 1 ORDER BY provider_id",
        )?;
        statement.query_map([], read_config)?.collect()
    }

    pub fn delete_balance_config(&self, provider_id: &str) -> rusqlite::Result<bool> {
        self.connection
            .execute(
                "DELETE FROM provider_balance_configs WHERE provider_id = ?1",
                params![provider_id],
            )
            .map(|count| count > 0)
    }
}

fn method_name(method: BalanceMethod) -> &'static str {
    match method {
        BalanceMethod::Get => "GET",
        BalanceMethod::Post => "POST",
    }
}

fn read_config(row: &Row<'_>) -> rusqlite::Result<BalanceQueryConfig> {
    let method = match row.get::<_, String>(2)?.as_str() {
        "GET" => BalanceMethod::Get,
        "POST" => BalanceMethod::Post,
        _ => return Err(rusqlite::Error::InvalidQuery),
    };
    let headers_json = row.get::<_, String>(3)?;
    let headers = serde_json::from_str::<Vec<LegacyBalanceHeader>>(&headers_json)
        .map_err(|_| rusqlite::Error::InvalidQuery)?;
    let request_url_template = row.get::<_, String>(1)?;
    let body_template = row.get::<_, String>(4)?;
    let extractor_script = row.get::<_, String>(6)?;
    let query_script = row
        .get::<_, Option<String>>(9)?
        .filter(|script| !script.trim().is_empty())
        .unwrap_or_else(|| {
            legacy_query_script(
                &request_url_template,
                method,
                &headers,
                &body_template,
                &extractor_script,
            )
        });
    Ok(BalanceQueryConfig {
        provider_id: row.get(0)?,
        query_script,
        timeout_seconds: row.get(5)?,
        enabled: row.get(7)?,
        interval_minutes: row.get(8)?,
    })
}

#[derive(Debug, Deserialize)]
struct LegacyBalanceHeader {
    name: String,
    value: String,
}

fn legacy_query_script(
    request_url_template: &str,
    method: BalanceMethod,
    headers: &[LegacyBalanceHeader],
    body_template: &str,
    extractor_script: &str,
) -> String {
    let header_map = headers
        .iter()
        .map(|header| (header.name.clone(), header.value.clone()))
        .collect::<BTreeMap<_, _>>();
    let url = serde_json::to_string(request_url_template).unwrap_or_else(|_| "\"\"".into());
    let headers = serde_json::to_string(&header_map).unwrap_or_else(|_| "{}".into());
    let body = serde_json::to_string(body_template).unwrap_or_else(|_| "\"\"".into());
    let method = method_name(method);
    let body_line = if method == "POST" {
        format!("\n      body: {body},")
    } else {
        String::new()
    };
    format!(
        "(() => {{\n  {extractor_script}\n  return ({{\n    request: {{\n      url: {url},\n      method: \"{method}\",\n      headers: {headers},{body_line}\n    }},\n    extractor: extract\n  }});\n}})()"
    )
}

#[cfg(test)]
mod tests {
    use crate::balance::config::default_balance_config;
    use crate::storage::config_store::ConfigStore;
    use rusqlite::{Connection, params};

    fn insert_provider(store: &ConfigStore, id: &str) {
        store
            .connection
            .execute(
                "INSERT INTO providers (id, name, enabled) VALUES (?1, ?2, 1)",
                params![id, id],
            )
            .unwrap();
    }

    #[test]
    fn balance_config_survives_reopen_without_balance_snapshot_columns() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("router.sqlite3");
        let config = default_balance_config("provider-1");
        {
            let store = ConfigStore::open(&path).unwrap();
            insert_provider(&store, "provider-1");
            store.save_balance_config(&config).unwrap();
        }
        let store = ConfigStore::open(&path).unwrap();
        assert_eq!(
            store.get_balance_config("provider-1").unwrap(),
            Some(config)
        );
        let columns = store
            .connection
            .prepare("PRAGMA table_info(provider_balance_configs)")
            .unwrap()
            .query_map([], |row| row.get::<_, String>(1))
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();
        assert!(
            !columns
                .iter()
                .any(|name| { ["amount", "unit", "queried_at", "error"].contains(&name.as_str()) })
        );
    }

    #[test]
    fn migrates_legacy_balance_fields_to_query_script() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("router.sqlite3");
        let connection = Connection::open(&path).unwrap();
        connection
            .execute_batch(
                "PRAGMA foreign_keys = ON;
                 CREATE TABLE providers (
                    id TEXT PRIMARY KEY NOT NULL,
                    name TEXT NOT NULL,
                    enabled INTEGER NOT NULL DEFAULT 1
                 );
                 CREATE TABLE provider_balance_configs (
                    provider_id TEXT PRIMARY KEY NOT NULL REFERENCES providers(id) ON DELETE CASCADE,
                    request_url_template TEXT NOT NULL,
                    method TEXT NOT NULL,
                    headers_json TEXT NOT NULL,
                    body_template TEXT NOT NULL,
                    timeout_seconds INTEGER NOT NULL,
                    extractor_script TEXT NOT NULL,
                    enabled INTEGER NOT NULL,
                    interval_minutes INTEGER NOT NULL
                 );
                 INSERT INTO providers (id, name) VALUES ('provider-legacy', 'Legacy');
                 INSERT INTO provider_balance_configs (
                    provider_id, request_url_template, method, headers_json, body_template,
                    timeout_seconds, extractor_script, enabled, interval_minutes
                 ) VALUES (
                    'provider-legacy', '{{baseUrl}}/credits', 'GET',
                    '[{\"name\":\"Authorization\",\"value\":\"Bearer {{apiKey}}\"}]', '',
                    12, 'function extract(response) { return { isValid: true, remaining: response.body.credits, unit: \"credits\" }; }',
                    1, 45
                 );",
            )
            .unwrap();
        drop(connection);

        let store = ConfigStore::open(&path).unwrap();
        let config = store
            .get_balance_config("provider-legacy")
            .unwrap()
            .unwrap();
        assert!(config.query_script.contains("{{baseUrl}}/credits"));
        assert!(config.query_script.contains("Bearer {{apiKey}}"));
        assert!(config.query_script.contains("response.body.credits"));
        assert_eq!(config.timeout_seconds, 12);
        assert_eq!(config.interval_minutes, 45);
        assert!(config.enabled);
    }

    #[test]
    fn deleting_provider_cascades_balance_config() {
        let store = ConfigStore::open_in_memory().unwrap();
        insert_provider(&store, "provider-1");
        store
            .save_balance_config(&default_balance_config("provider-1"))
            .unwrap();
        assert!(store.delete_provider("provider-1").unwrap());
        assert_eq!(store.get_balance_config("provider-1").unwrap(), None);
    }

    #[test]
    fn lists_only_enabled_balance_configs() {
        let store = ConfigStore::open_in_memory().unwrap();
        insert_provider(&store, "provider-on");
        insert_provider(&store, "provider-off");
        let mut enabled = default_balance_config("provider-on");
        enabled.enabled = true;
        store.save_balance_config(&enabled).unwrap();
        let disabled = default_balance_config("provider-off");
        store.save_balance_config(&disabled).unwrap();
        let ids = store
            .list_enabled_balance_configs()
            .unwrap()
            .into_iter()
            .map(|config| config.provider_id)
            .collect::<Vec<_>>();
        assert_eq!(ids, vec!["provider-on"]);
    }
}
