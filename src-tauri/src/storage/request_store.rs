use crate::request_metrics::{RequestMetadata, UsageMetrics};
use rusqlite::{Connection, Row, params, params_from_iter, types::Value};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestRecord {
    pub request_id: String,
    pub started_at: String,
    pub client: String,
    pub protocol: String,
    pub request_path: String,
    pub model: Option<String>,
    pub reasoning_effort: Option<String>,
    pub streaming: bool,
    pub provider_id: Option<String>,
    pub provider_name: Option<String>,
    pub provider_endpoint: Option<String>,
    pub status_code: Option<u16>,
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub cache_read_tokens: Option<u64>,
    pub cache_write_tokens: Option<u64>,
    pub reasoning_tokens: Option<u64>,
    pub total_tokens: Option<u64>,
    pub first_token_latency_ms: Option<u64>,
    pub total_latency_ms: Option<u64>,
    pub retry_count: u32,
    pub failover_chain: Vec<String>,
    pub failure_reason: Option<String>,
    pub bytes: u64,
    pub ingress_latency_ms: Option<u64>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestLogQuery {
    pub client: Option<String>,
    pub provider_id: Option<String>,
    pub model: Option<String>,
    pub page: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestLogPage {
    pub items: Vec<RequestRecord>,
    pub total_count: u64,
    pub page: u32,
    pub page_size: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestProviderFilterOption {
    pub provider_id: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestModelFilterOption {
    pub provider_id: String,
    pub provider_name: String,
    pub model: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestFilterOptions {
    pub clients: Vec<String>,
    pub providers: Vec<RequestProviderFilterOption>,
    pub models: Vec<RequestModelFilterOption>,
}

const REQUEST_COLUMNS: &str = "request_id,started_at,client,protocol,request_path,model,reasoning_effort,streaming,provider,provider_name,provider_endpoint,status_code,input_tokens,output_tokens,cache_read_tokens,cache_write_tokens,reasoning_tokens,total_tokens,first_token_latency_ms,total_latency_ms,retry_count,failover_chain,failure_reason,bytes,ingress_latency_ms";
const PAGE_SIZE: u32 = 10;
const REQUEST_STORE_VERSION: u32 = 3;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageRecord {
    pub image_id: String,
    pub request_id: String,
    pub created_at: i64,
    pub client: String,
    pub provider_id: String,
    pub provider_name: String,
    pub model: String,
    pub prompt: String,
    pub size: String,
    pub quality: String,
    pub output_format: String,
    pub file_path: String,
    pub mime_type: String,
    pub bytes: i64,
    pub status: String,
    pub upstream_image_id: Option<String>,
}

#[derive(Clone)]
pub struct RequestStore {
    connection: Arc<Mutex<Connection>>,
}

impl RequestStore {
    pub fn open(path: impl AsRef<Path>) -> rusqlite::Result<Self> {
        let connection = Connection::open(path)?;
        let store = Self {
            connection: Arc::new(Mutex::new(connection)),
        };
        store.initialize()?;
        Ok(store)
    }
    pub fn open_in_memory() -> rusqlite::Result<Self> {
        let connection = Connection::open_in_memory()?;
        let store = Self {
            connection: Arc::new(Mutex::new(connection)),
        };
        store.initialize()?;
        Ok(store)
    }
    fn initialize(&self) -> rusqlite::Result<()> {
        let conn = self.connection.lock().unwrap();
        conn.execute_batch("CREATE TABLE IF NOT EXISTS request_records (request_id TEXT PRIMARY KEY, started_at TEXT NOT NULL, client TEXT NOT NULL, protocol TEXT NOT NULL, request_path TEXT NOT NULL, model TEXT, reasoning_effort TEXT, streaming INTEGER NOT NULL, provider TEXT, provider_name TEXT, provider_endpoint TEXT, status_code INTEGER, input_tokens INTEGER, output_tokens INTEGER, cache_read_tokens INTEGER, cache_write_tokens INTEGER, reasoning_tokens INTEGER, total_tokens INTEGER, first_token_latency_ms INTEGER, total_latency_ms INTEGER, retry_count INTEGER NOT NULL, failover_chain TEXT NOT NULL, failure_reason TEXT, bytes INTEGER NOT NULL, ingress_latency_ms INTEGER); CREATE INDEX IF NOT EXISTS idx_request_records_started_at ON request_records(started_at);")?;
        if !table_columns(&conn, "request_records")?
            .iter()
            .any(|column| column == "provider_name")
        {
            conn.execute(
                "ALTER TABLE request_records ADD COLUMN provider_name TEXT",
                [],
            )?;
        }
        if !table_columns(&conn, "request_records")?
            .iter()
            .any(|column| column == "ingress_latency_ms")
        {
            conn.execute(
                "ALTER TABLE request_records ADD COLUMN ingress_latency_ms INTEGER",
                [],
            )?;
        }
        conn.execute_batch("CREATE TABLE IF NOT EXISTS image_records (image_id TEXT PRIMARY KEY, request_id TEXT NOT NULL, created_at INTEGER NOT NULL, client TEXT NOT NULL, provider_id TEXT NOT NULL, provider_name TEXT NOT NULL, model TEXT NOT NULL, prompt TEXT NOT NULL, size TEXT NOT NULL, quality TEXT NOT NULL, output_format TEXT NOT NULL, file_path TEXT NOT NULL, mime_type TEXT NOT NULL, bytes INTEGER NOT NULL, status TEXT NOT NULL, upstream_image_id TEXT); CREATE INDEX IF NOT EXISTS idx_image_records_created_at ON image_records(created_at); CREATE INDEX IF NOT EXISTS idx_image_records_request_id ON image_records(request_id);")?;
        let version = conn.pragma_query_value(None, "user_version", |row| row.get::<_, u32>(0))?;
        if version < REQUEST_STORE_VERSION {
            let transaction = conn.unchecked_transaction()?;
            transaction.execute("DELETE FROM request_records", [])?;
            transaction.pragma_update(None, "user_version", REQUEST_STORE_VERSION)?;
            transaction.commit()?;
        }
        Ok(())
    }
    pub fn insert(&self, record: &RequestRecord) -> rusqlite::Result<()> {
        let conn = self.connection.lock().unwrap();
        conn.execute("INSERT OR REPLACE INTO request_records (request_id,started_at,client,protocol,request_path,model,reasoning_effort,streaming,provider,provider_name,provider_endpoint,status_code,input_tokens,output_tokens,cache_read_tokens,cache_write_tokens,reasoning_tokens,total_tokens,first_token_latency_ms,total_latency_ms,retry_count,failover_chain,failure_reason,bytes,ingress_latency_ms) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22,?23,?24,?25)", params![record.request_id,record.started_at,record.client,record.protocol,record.request_path,record.model,record.reasoning_effort,record.streaming,record.provider_id,record.provider_name,record.provider_endpoint,record.status_code,record.input_tokens,record.output_tokens,record.cache_read_tokens,record.cache_write_tokens,record.reasoning_tokens,record.total_tokens,record.first_token_latency_ms,record.total_latency_ms,record.retry_count,serde_json::to_string(&record.failover_chain).unwrap_or_else(|_| "[]".into()),record.failure_reason.as_deref().map(|s| s.chars().take(500).collect::<String>()),record.bytes,record.ingress_latency_ms])?;
        conn.execute("DELETE FROM request_records WHERE CAST(started_at AS INTEGER) < CAST(strftime('%s','now','-30 days') AS INTEGER)", [])?;
        conn.execute("DELETE FROM request_records WHERE request_id NOT IN (SELECT request_id FROM request_records ORDER BY started_at DESC LIMIT 10000)", [])?;
        Ok(())
    }
    pub fn list(&self) -> rusqlite::Result<Vec<RequestRecord>> {
        let conn = self.connection.lock().unwrap();
        let mut stmt = conn.prepare(&format!("SELECT {REQUEST_COLUMNS} FROM request_records ORDER BY started_at DESC, request_id DESC"))?;
        let rows = stmt.query_map([], request_record_from_row)?;
        rows.collect()
    }

    pub fn query(&self, query: RequestLogQuery) -> rusqlite::Result<RequestLogPage> {
        let conn = self.connection.lock().unwrap();
        let (where_clause, parameters) = request_filter_clause(&query);
        let count_sql = format!("SELECT COUNT(*) FROM request_records{where_clause}");
        let total_count: i64 =
            conn.query_row(&count_sql, params_from_iter(parameters.iter()), |row| {
                row.get(0)
            })?;
        let total_count = total_count.max(0) as u64;
        let total_pages = if total_count == 0 {
            1
        } else {
            total_count.div_ceil(PAGE_SIZE as u64) as u32
        };
        let page = query.page.max(1).min(total_pages);
        let offset = (page - 1) * PAGE_SIZE;
        let mut list_parameters = parameters;
        list_parameters.push(Value::Integer(PAGE_SIZE as i64));
        list_parameters.push(Value::Integer(offset as i64));
        let list_sql = format!(
            "SELECT {REQUEST_COLUMNS} FROM request_records{where_clause} ORDER BY started_at DESC, request_id DESC LIMIT ? OFFSET ?"
        );
        let mut statement = conn.prepare(&list_sql)?;
        let items = statement
            .query_map(
                params_from_iter(list_parameters.iter()),
                request_record_from_row,
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        Ok(RequestLogPage {
            items,
            total_count,
            page,
            page_size: PAGE_SIZE,
        })
    }

    pub fn insert_image_record(&self, record: &ImageRecord) -> rusqlite::Result<()> {
        let conn = self.connection.lock().unwrap();
        conn.execute("INSERT INTO image_records (image_id,request_id,created_at,client,provider_id,provider_name,model,prompt,size,quality,output_format,file_path,mime_type,bytes,status,upstream_image_id) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16)", params![record.image_id,record.request_id,record.created_at,record.client,record.provider_id,record.provider_name,record.model,record.prompt,record.size,record.quality,record.output_format,record.file_path,record.mime_type,record.bytes,record.status,record.upstream_image_id])?;
        Ok(())
    }

    pub fn list_image_records(&self) -> rusqlite::Result<Vec<ImageRecord>> {
        let conn = self.connection.lock().unwrap();
        let mut statement = conn.prepare("SELECT image_id,request_id,created_at,client,provider_id,provider_name,model,prompt,size,quality,output_format,file_path,mime_type,bytes,status,upstream_image_id FROM image_records ORDER BY created_at DESC, image_id DESC LIMIT 500")?;
        let rows = statement.query_map([], image_record_from_row)?;
        rows.collect()
    }

    pub fn image_record(&self, image_id: &str) -> rusqlite::Result<Option<ImageRecord>> {
        let conn = self.connection.lock().unwrap();
        let mut statement = conn.prepare("SELECT image_id,request_id,created_at,client,provider_id,provider_name,model,prompt,size,quality,output_format,file_path,mime_type,bytes,status,upstream_image_id FROM image_records WHERE image_id = ?1")?;
        let mut rows = statement.query_map(params![image_id], image_record_from_row)?;
        rows.next().transpose()
    }

    pub fn delete_image_record(&self, image_id: &str) -> rusqlite::Result<bool> {
        let conn = self.connection.lock().unwrap();
        let changed = conn.execute(
            "DELETE FROM image_records WHERE image_id = ?1",
            params![image_id],
        )?;
        Ok(changed > 0)
    }

    pub fn prune_image_records(
        &self,
        limit: usize,
        max_age_seconds: i64,
    ) -> rusqlite::Result<Vec<String>> {
        let cutoff = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| rusqlite::Error::InvalidQuery)?
            .as_secs() as i64
            - max_age_seconds;
        let conn = self.connection.lock().unwrap();
        let mut removed = Vec::new();
        {
            let mut statement = conn.prepare("SELECT image_id FROM image_records WHERE created_at < ?1 UNION ALL SELECT image_id FROM image_records ORDER BY created_at ASC, image_id ASC LIMIT -1 OFFSET ?2")?;
            let rows = statement
                .query_map(params![cutoff, limit as i64], |row| row.get::<_, String>(0))?;
            removed.extend(rows.collect::<Result<Vec<_>, _>>()?);
        }
        for image_id in removed.clone() {
            conn.execute(
                "DELETE FROM image_records WHERE image_id = ?1",
                params![image_id],
            )?;
        }
        Ok(removed)
    }

    pub fn filter_options(&self) -> rusqlite::Result<RequestFilterOptions> {
        let conn = self.connection.lock().unwrap();
        let mut statement = conn.prepare(
            "SELECT client, provider, provider_name, model
             FROM request_records
             ORDER BY started_at DESC, request_id DESC",
        )?;
        let rows = statement.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, Option<String>>(3)?,
            ))
        })?;

        let mut clients = BTreeSet::new();
        let mut latest_names = HashMap::new();
        let mut model_pairs = HashSet::new();
        for row in rows {
            let (client, provider_id, provider_name, model) = row?;
            if !client.is_empty() {
                clients.insert(client);
            }
            let Some(provider_id) = provider_id.filter(|value| !value.is_empty()) else {
                continue;
            };
            if let Some(provider_name) = provider_name.filter(|value| !value.trim().is_empty()) {
                latest_names
                    .entry(provider_id.clone())
                    .or_insert(provider_name);
            }
            if let Some(model) = model.filter(|value| !value.is_empty()) {
                model_pairs.insert((provider_id, model));
            }
        }

        let mut providers = latest_names
            .iter()
            .map(|(provider_id, name)| RequestProviderFilterOption {
                provider_id: provider_id.clone(),
                name: name.clone(),
            })
            .collect::<Vec<_>>();
        providers.sort_by(|left, right| {
            left.name
                .cmp(&right.name)
                .then(left.provider_id.cmp(&right.provider_id))
        });

        let mut models = model_pairs
            .into_iter()
            .filter_map(|(provider_id, model)| {
                latest_names
                    .get(&provider_id)
                    .map(|provider_name| RequestModelFilterOption {
                        provider_id,
                        provider_name: provider_name.clone(),
                        model,
                    })
            })
            .collect::<Vec<_>>();
        models.sort_by(|left, right| {
            left.model
                .cmp(&right.model)
                .then(left.provider_name.cmp(&right.provider_name))
        });

        Ok(RequestFilterOptions {
            clients: clients.into_iter().collect(),
            providers,
            models,
        })
    }
}

fn request_filter_clause(query: &RequestLogQuery) -> (String, Vec<Value>) {
    let mut clauses = Vec::new();
    let mut parameters = Vec::new();
    for (column, filter) in [
        ("client", query.client.as_ref()),
        ("provider", query.provider_id.as_ref()),
        ("model", query.model.as_ref()),
    ] {
        if let Some(filter) = filter.filter(|value| !value.is_empty()) {
            clauses.push(format!("{column} = ?"));
            parameters.push(Value::Text(filter.clone()));
        }
    }
    let where_clause = if clauses.is_empty() {
        String::new()
    } else {
        format!(" WHERE {}", clauses.join(" AND "))
    };
    (where_clause, parameters)
}

fn request_record_from_row(row: &Row<'_>) -> rusqlite::Result<RequestRecord> {
    let chain: String = row.get(21)?;
    Ok(RequestRecord {
        request_id: row.get(0)?,
        started_at: row.get(1)?,
        client: row.get(2)?,
        protocol: row.get(3)?,
        request_path: row.get(4)?,
        model: row.get(5)?,
        reasoning_effort: row.get(6)?,
        streaming: row.get(7)?,
        provider_id: row.get(8)?,
        provider_name: row.get(9)?,
        provider_endpoint: row.get(10)?,
        status_code: row.get(11)?,
        input_tokens: row.get(12)?,
        output_tokens: row.get(13)?,
        cache_read_tokens: row.get(14)?,
        cache_write_tokens: row.get(15)?,
        reasoning_tokens: row.get(16)?,
        total_tokens: row.get(17)?,
        first_token_latency_ms: row.get(18)?,
        total_latency_ms: row.get(19)?,
        retry_count: row.get(20)?,
        failover_chain: serde_json::from_str(&chain).unwrap_or_default(),
        failure_reason: row.get(22)?,
        bytes: row.get(23)?,
        ingress_latency_ms: row.get(24)?,
    })
}

fn image_record_from_row(row: &Row<'_>) -> rusqlite::Result<ImageRecord> {
    Ok(ImageRecord {
        image_id: row.get(0)?,
        request_id: row.get(1)?,
        created_at: row.get(2)?,
        client: row.get(3)?,
        provider_id: row.get(4)?,
        provider_name: row.get(5)?,
        model: row.get(6)?,
        prompt: row.get(7)?,
        size: row.get(8)?,
        quality: row.get(9)?,
        output_format: row.get(10)?,
        file_path: row.get(11)?,
        mime_type: row.get(12)?,
        bytes: row.get(13)?,
        status: row.get(14)?,
        upstream_image_id: row.get(15)?,
    })
}

fn table_columns(connection: &Connection, table: &str) -> rusqlite::Result<Vec<String>> {
    let mut statement = connection.prepare(&format!("PRAGMA table_info({table})"))?;
    statement.query_map([], |row| row.get(1))?.collect()
}

pub fn record_from_parts(
    id: String,
    started_at: String,
    metadata: RequestMetadata,
    provider_id: Option<String>,
    provider_name: Option<String>,
    status: Option<u16>,
    usage: UsageMetrics,
    ttft: Option<u64>,
    total: Option<u64>,
    retries: u32,
    chain: Vec<String>,
    failure: Option<String>,
    bytes: u64,
    ingress: Option<u64>,
) -> RequestRecord {
    RequestRecord {
        request_id: id,
        started_at,
        client: metadata.client,
        protocol: metadata.protocol,
        request_path: metadata.request_path,
        model: metadata.model,
        reasoning_effort: metadata.reasoning_effort,
        streaming: metadata.streaming,
        provider_id,
        provider_name,
        provider_endpoint: None,
        status_code: status,
        input_tokens: usage.input_tokens,
        output_tokens: usage.output_tokens,
        cache_read_tokens: usage.cache_read_tokens,
        cache_write_tokens: usage.cache_write_tokens,
        reasoning_tokens: usage.reasoning_tokens,
        total_tokens: usage.total_tokens,
        first_token_latency_ms: ttft,
        total_latency_ms: total,
        retry_count: retries,
        failover_chain: chain,
        failure_reason: failure,
        bytes,
        ingress_latency_ms: ingress,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const REQUEST_RECORDS_V2_SCHEMA: &str = "
        CREATE TABLE request_records (
            request_id TEXT PRIMARY KEY,
            started_at TEXT NOT NULL,
            client TEXT NOT NULL,
            protocol TEXT NOT NULL,
            request_path TEXT NOT NULL,
            model TEXT,
            reasoning_effort TEXT,
            streaming INTEGER NOT NULL,
            provider TEXT,
            provider_name TEXT,
            provider_endpoint TEXT,
            status_code INTEGER,
            input_tokens INTEGER,
            output_tokens INTEGER,
            cache_read_tokens INTEGER,
            cache_write_tokens INTEGER,
            reasoning_tokens INTEGER,
            total_tokens INTEGER,
            first_token_latency_ms INTEGER,
            total_latency_ms INTEGER,
            retry_count INTEGER NOT NULL,
            failover_chain TEXT NOT NULL,
            failure_reason TEXT,
            bytes INTEGER NOT NULL,
            ingress_latency_ms INTEGER
        );
        PRAGMA user_version = 2;
    ";

    fn sample_record(request_id: &str, started_at: &str) -> RequestRecord {
        record_from_parts(
            request_id.into(),
            started_at.into(),
            RequestMetadata {
                client: "OpenCode".into(),
                protocol: "openai".into(),
                request_path: "/v1/responses".into(),
                model: Some("gpt-5.6-sol".into()),
                reasoning_effort: None,
                streaming: true,
            },
            None,
            None,
            Some(200),
            UsageMetrics::default(),
            None,
            None,
            0,
            vec![],
            None,
            0,
            None,
        )
    }

    #[test]
    fn schema_does_not_store_prompt_or_body() {
        let store = RequestStore::open_in_memory().unwrap();
        let record = sample_record("r", "2026-01-01T00:00:00Z");
        store.insert(&record).unwrap();
        let conn = store.connection.lock().unwrap();
        let cols: Vec<String> = conn
            .prepare("PRAGMA table_info(request_records)")
            .unwrap()
            .query_map([], |row| row.get(1))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert!(!cols.iter().any(|column| {
            column.contains("prompt") || column.contains("body") || column.contains("header")
        }));
    }

    #[test]
    fn stores_and_round_trips_ingress_latency() {
        let store = RequestStore::open_in_memory().unwrap();
        let started_at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
            .to_string();
        let mut record = sample_record("ingress", &started_at);
        record.ingress_latency_ms = Some(42);
        store.insert(&record).unwrap();

        assert_eq!(store.list().unwrap()[0].ingress_latency_ms, Some(42));
    }

    #[test]
    fn migration_to_v3_clears_old_records_once_and_preserves_new_records() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let legacy = Connection::open(file.path()).unwrap();
        legacy.execute_batch(REQUEST_RECORDS_V2_SCHEMA).unwrap();
        legacy.execute(
            "INSERT INTO request_records (request_id, started_at, client, protocol, request_path, streaming, retry_count, failover_chain, bytes) VALUES ('legacy', '1', 'Codex', 'openai', '/v1/responses', 1, 0, '[]', 0)",
            [],
        ).unwrap();
        drop(legacy);

        let store = RequestStore::open(file.path()).unwrap();
        assert!(store.list().unwrap().is_empty());
        assert_eq!(
            store
                .connection
                .lock()
                .unwrap()
                .pragma_query_value(None, "user_version", |row| row.get::<_, u32>(0),)
                .unwrap(),
            3,
        );

        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
            .to_string();
        store.insert(&sample_record("new", &now)).unwrap();
        drop(store);

        let reopened = RequestStore::open(file.path()).unwrap();
        assert_eq!(reopened.list().unwrap()[0].request_id, "new");
    }

    #[test]
    fn stores_provider_identity_and_name_snapshot() {
        let store = RequestStore::open_in_memory().unwrap();
        let started_at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
            .to_string();
        let mut record = sample_record("request-1", &started_at);
        record.provider_id = Some("provider-1".into());
        record.provider_name = Some("INPUT".into());
        store.insert(&record).unwrap();
        let saved = store.list().unwrap().pop().unwrap();
        assert_eq!(saved.provider_id.as_deref(), Some("provider-1"));
        assert_eq!(saved.provider_name.as_deref(), Some("INPUT"));
    }

    #[test]
    fn queries_stable_pages_and_clamps_page_bounds() {
        let store = RequestStore::open_in_memory().unwrap();
        let base = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        for index in 0..25 {
            let started_at = if index >= 23 { base + 23 } else { base + index };
            let record = sample_record(&format!("request-{index:02}"), &started_at.to_string());
            store.insert(&record).unwrap();
        }

        let first = store
            .query(RequestLogQuery {
                page: 1,
                ..Default::default()
            })
            .unwrap();
        let second = store
            .query(RequestLogQuery {
                page: 2,
                ..Default::default()
            })
            .unwrap();
        let overflow = store
            .query(RequestLogQuery {
                page: 99,
                ..Default::default()
            })
            .unwrap();

        assert_eq!(
            (first.items.len(), second.items.len(), first.total_count),
            (10, 10, 25)
        );
        assert_eq!(overflow.page, 3);
        assert_eq!(overflow.items.len(), 5);
        assert_eq!(first.page_size, 10);
        assert!(first.items.windows(2).all(|pair| {
            (pair[0].started_at.as_str(), pair[0].request_id.as_str())
                >= (pair[1].started_at.as_str(), pair[1].request_id.as_str())
        }));
        assert_eq!(first.items[0].request_id, "request-24");
        assert_eq!(first.items[1].request_id, "request-23");
    }

    #[test]
    fn filters_by_client_provider_and_model_combination() {
        let store = RequestStore::open_in_memory().unwrap();
        let started_at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
            .to_string();
        let mut matching = sample_record("matching-request", &started_at);
        matching.provider_id = Some("provider-input".into());
        matching.provider_name = Some("INPUT".into());
        store.insert(&matching).unwrap();

        let mut other = sample_record("other-request", &started_at);
        other.client = "Codex".into();
        other.provider_id = Some("provider-other".into());
        other.provider_name = Some("Other".into());
        other.model = Some("gpt-other".into());
        store.insert(&other).unwrap();

        let page = store
            .query(RequestLogQuery {
                client: Some("OpenCode".into()),
                provider_id: Some("provider-input".into()),
                model: Some("gpt-5.6-sol".into()),
                page: 1,
            })
            .unwrap();

        assert_eq!(page.total_count, 1);
        assert_eq!(page.items[0].request_id, "matching-request");
    }

    #[test]
    fn filter_options_use_latest_recorded_snapshot_without_current_provider_lookup() {
        let store = RequestStore::open_in_memory().unwrap();
        let base = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();

        let mut old = sample_record("old", &base.to_string());
        old.provider_id = Some("provider-input".into());
        old.provider_name = Some("INPUT 旧名称".into());
        store.insert(&old).unwrap();

        let mut latest = sample_record("latest", &(base + 1).to_string());
        latest.provider_id = Some("provider-input".into());
        latest.provider_name = Some("INPUT 新快照".into());
        store.insert(&latest).unwrap();

        let mut deleted = sample_record("deleted", &(base + 2).to_string());
        deleted.provider_id = Some("provider-deleted".into());
        deleted.provider_name = Some("已删除供应商快照".into());
        deleted.model = Some("deleted-model".into());
        store.insert(&deleted).unwrap();

        let mut unknown = sample_record("unknown", &(base + 3).to_string());
        unknown.provider_id = Some("provider-unknown".into());
        unknown.provider_name = None;
        unknown.model = Some("unknown-model".into());
        store.insert(&unknown).unwrap();

        let options = store.filter_options().unwrap();

        assert_eq!(options.clients, vec!["OpenCode"]);
        assert_eq!(
            options
                .providers
                .iter()
                .find(|option| option.provider_id == "provider-input")
                .unwrap()
                .name,
            "INPUT 新快照",
        );
        assert_eq!(
            options
                .providers
                .iter()
                .find(|option| option.provider_id == "provider-deleted")
                .unwrap()
                .name,
            "已删除供应商快照",
        );
        assert!(
            !options
                .providers
                .iter()
                .any(|option| option.provider_id == "provider-unknown")
        );
        assert!(
            !options
                .models
                .iter()
                .any(|option| option.provider_id == "provider-unknown")
        );
        let model = options
            .models
            .iter()
            .find(|option| option.provider_id == "provider-input" && option.model == "gpt-5.6-sol")
            .unwrap();
        assert_eq!(model.provider_name, "INPUT 新快照");
    }
}
