//! OpenCode Go plan limits from `opencode.ai/zen/go/v1/usage`. OpenCode v2 keeps the live key
//! in `opencode.db` (`credential`); `auth.json` is the v1 fallback. Cached for 5 minutes.

use super::cache::LimitsCache;
use super::limits_http::{self, get_bearer_json};
use super::{CollectError, OpenCodeGoLimits, OpenCodeGoWindow};
use chrono::{DateTime, Utc};
use rusqlite::{Connection, OpenFlags};
use serde_json::Value;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const DEFAULT_USAGE_URL: &str = "https://opencode.ai/zen/go/v1/usage";
pub const CACHE_TTL: Duration = Duration::from_secs(300);

static CACHE: LimitsCache<OpenCodeGoLimits> = LimitsCache::new();

pub fn default_auth_path() -> PathBuf {
    super::opencode::default_db_path()
        .parent()
        .unwrap_or(Path::new("."))
        .join("auth.json")
}

pub fn auth_path() -> PathBuf {
    std::env::var("CODE_USAGE_OPENCODE_AUTH")
        .map(PathBuf::from)
        .unwrap_or_else(|_| default_auth_path())
}

pub fn usage_url() -> String {
    std::env::var("CODE_USAGE_OPENCODE_GO_URL").unwrap_or_else(|_| DEFAULT_USAGE_URL.to_string())
}

fn json_key(value: &Value) -> Option<String> {
    value
        .get("key")
        .or_else(|| value.get("token"))
        .and_then(Value::as_str)
        .filter(|key| !key.is_empty())
        .map(str::to_string)
}

fn auth_keys(path: &Path) -> Vec<(bool, String)> {
    let Ok(content) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let Ok(value) = serde_json::from_str::<Value>(&content) else {
        return Vec::new();
    };
    ["opencode-go", "opencode"]
        .into_iter()
        .filter_map(|service| {
            json_key(value.get(service)?).map(|key| (service == "opencode-go", key))
        })
        .collect()
}

fn db_keys(db: &Path) -> Vec<(bool, bool, String)> {
    if !db.exists() {
        return Vec::new();
    }
    let Ok(connection) = Connection::open_with_flags(
        db,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) else {
        return Vec::new();
    };
    let Ok(mut statement) = connection.prepare(
        "SELECT integration_id, active, value FROM credential
         WHERE integration_id IN ('opencode-go', 'opencode')",
    ) else {
        return Vec::new();
    };
    let Ok(rows) = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, Option<i64>>(1)?,
            row.get::<_, String>(2)?,
        ))
    }) else {
        return Vec::new();
    };

    rows.filter_map(|row| {
        let (integration, active, value) = row.ok()?;
        let parsed: Value = serde_json::from_str(&value).ok()?;
        Some((
            active == Some(1),
            integration == "opencode-go",
            json_key(&parsed)?,
        ))
    })
    .collect()
}

fn unique_keys(keys: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut seen = HashSet::new();
    keys.into_iter()
        .filter(|key| seen.insert(key.clone()))
        .collect()
}

/// Live key first: active SQLite `opencode-go` / `opencode`, then `auth.json`, then inactive SQLite.
fn candidate_keys(auth: &Path) -> Vec<String> {
    let sqlite = db_keys(&auth.with_file_name("opencode.db"));
    let file = auth_keys(auth);
    let mut ordered = Vec::new();
    for want_go in [true, false] {
        for (active, go, key) in &sqlite {
            if *active && *go == want_go {
                ordered.push(key.clone());
            }
        }
    }
    for want_go in [true, false] {
        for (go, key) in &file {
            if *go == want_go {
                ordered.push(key.clone());
            }
        }
    }
    for want_go in [true, false] {
        for (active, go, key) in &sqlite {
            if !*active && *go == want_go {
                ordered.push(key.clone());
            }
        }
    }
    unique_keys(ordered)
}

fn missing_key(path: &Path) -> CollectError {
    if path.exists() || path.with_file_name("opencode.db").exists() {
        CollectError::Failed(format!("{}: sem api key", path.display()))
    } else {
        CollectError::NotFound(path.display().to_string())
    }
}

pub fn read_api_key(path: &Path) -> Result<String, CollectError> {
    candidate_keys(path)
        .into_iter()
        .next()
        .ok_or_else(|| missing_key(path))
}

/// OpenCode credential the app bills against, shown on the panel avatar. The CLI stores no
/// email, so the key pair in `auth.json` is the closest thing to an account.
pub fn read_account(path: &Path) -> Option<String> {
    let content = std::fs::read_to_string(path).ok()?;
    let value: Value = serde_json::from_str(&content).ok()?;
    let credentials = value.as_object()?;

    if credentials.contains_key("opencode-go") {
        return Some("OpenCode Go".to_string());
    }
    credentials
        .contains_key("opencode")
        .then(|| "OpenCode Zen".to_string())
}

fn parse_window(value: Option<&Value>) -> Option<OpenCodeGoWindow> {
    let value = value?;
    let percent = value.get("percent").and_then(|percent| percent.as_f64())?;
    let resets_at = value
        .get("resetsAt")
        .and_then(|reset| reset.as_str())
        .and_then(|reset| DateTime::parse_from_rfc3339(reset).ok())
        .map(|reset| reset.with_timezone(&Utc))?;

    Some(OpenCodeGoWindow {
        percent: percent.clamp(0.0, 100.0),
        status: value
            .get("status")
            .and_then(|status| status.as_str())
            .map(str::to_string),
        resets_at,
    })
}

/// Reads the rolling / weekly / monthly windows out of one usage payload.
pub fn parse_usage(body: &str, now: DateTime<Utc>) -> Result<OpenCodeGoLimits, CollectError> {
    let payload: Value = serde_json::from_str(body)
        .map_err(|error| CollectError::Failed(format!("zen/go/usage inválido: {error}")))?;
    let usage = payload
        .get("usage")
        .filter(|usage| !usage.is_null())
        .ok_or_else(|| {
            let keys = payload
                .as_object()
                .map(|object| object.keys().cloned().collect::<Vec<_>>())
                .unwrap_or_default();
            CollectError::Failed(format!("zen/go/usage sem \"usage\" (chaves: {keys:?})"))
        })?;

    Ok(OpenCodeGoLimits {
        rolling: parse_window(usage.get("rolling")),
        weekly: parse_window(usage.get("weekly")),
        monthly: parse_window(usage.get("monthly")),
        fetched_at: now,
    })
}

/// Fetches the usage endpoint and parses it (see `parse_usage`).
pub fn fetch_limits(
    client: &reqwest::blocking::Client,
    url: &str,
    api_key: &str,
    now: DateTime<Utc>,
) -> Result<OpenCodeGoLimits, CollectError> {
    let body = get_bearer_json(client, url, api_key)?;

    parse_usage(&body, now)
}

fn fetch_with_keys(
    client: &reqwest::blocking::Client,
    url: &str,
    auth: &Path,
    now: DateTime<Utc>,
) -> Result<OpenCodeGoLimits, CollectError> {
    let keys = candidate_keys(auth);
    if keys.is_empty() {
        return Err(missing_key(auth));
    }

    let mut last = missing_key(auth);
    for key in keys {
        match fetch_limits(client, url, &key, now) {
            Ok(limits) => return Ok(limits),
            Err(error) => last = error,
        }
    }
    Err(last)
}

/// Last fetched limits, however old; `None` before the first successful fetch.
pub fn cached_limits() -> Option<OpenCodeGoLimits> {
    CACHE.last()
}

/// Drops the cached limits; the next refresh fetches them for whatever account is live then.
pub fn forget_limits() {
    CACHE.forget();
}

/// Refreshes when the 5-minute cache is stale, keeping the last value on failure.
pub fn refresh_cache() -> Option<OpenCodeGoLimits> {
    CACHE.refresh(CACHE_TTL, || {
        let client = limits_http::client().ok()?;
        fetch_with_keys(&client, &usage_url(), &auth_path(), Utc::now()).ok()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usage::test_server;
    use std::fs;
    use tempfile::TempDir;

    fn test_client() -> reqwest::blocking::Client {
        reqwest::blocking::Client::builder()
            .no_proxy()
            .build()
            .expect("test client")
    }

    fn fixture(name: &str) -> String {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
            .join("opencode-go")
            .join(name);
        fs::read_to_string(path).expect("fixture is readable")
    }

    fn fixed_now() -> DateTime<Utc> {
        Utc::now()
    }

    #[test]
    fn parses_the_three_usage_windows() {
        let limits = parse_usage(&fixture("usage.json"), fixed_now()).expect("payload is parsed");

        let rolling = limits.rolling.expect("rolling window");
        assert_eq!(rolling.percent, 11.0);
        assert_eq!(rolling.status.as_deref(), Some("ok"));
        assert_eq!(
            rolling.resets_at.to_rfc3339(),
            "2026-09-18T02:40:19.375+00:00"
        );

        let weekly = limits.weekly.expect("weekly window");
        assert_eq!(weekly.percent, 21.0);
        assert_eq!(weekly.resets_at.to_rfc3339(), "2026-09-21T00:00:00+00:00");

        let monthly = limits.monthly.expect("monthly window");
        assert_eq!(monthly.percent, 10.0);
        assert_eq!(monthly.resets_at.to_rfc3339(), "2026-10-16T12:54:30+00:00");
    }

    #[test]
    fn drops_windows_missing_percent_or_reset() {
        let limits = parse_usage(
            r#"{"usage":{"rolling":{"percent":5},"weekly":{"resetsAt":"2026-09-21T00:00:00Z"}}}"#,
            fixed_now(),
        )
        .expect("payload is parsed");

        assert!(limits.rolling.is_none());
        assert!(limits.weekly.is_none());
        assert!(limits.monthly.is_none());
    }

    #[test]
    fn clamps_percent_to_the_zero_to_hundred_range() {
        let limits = parse_usage(
            r#"{"usage":{"rolling":{"percent":140,"resetsAt":"2026-09-21T00:00:00Z"}}}"#,
            fixed_now(),
        )
        .expect("payload is parsed");

        assert_eq!(limits.rolling.expect("rolling window").percent, 100.0);
    }

    #[test]
    fn rejects_payloads_without_usage() {
        let error = parse_usage("{\"usage\":null}", fixed_now()).expect_err("usage is required");

        assert!(matches!(error, CollectError::Failed(_)));
    }

    #[test]
    fn reads_the_opencode_go_key_from_auth_json() {
        let dir = TempDir::new().expect("temp dir");
        let path = dir.path().join("auth.json");
        fs::write(&path, fixture("auth.json")).expect("writes fixture");

        assert_eq!(read_api_key(&path).expect("api key"), "go-fixture-key");
        assert!(matches!(
            read_api_key(&dir.path().join("missing.json")),
            Err(CollectError::NotFound(_))
        ));
    }

    fn write_credential_db(dir: &Path, rows: &[(&str, Option<i64>, &str)]) {
        let db = dir.join("opencode.db");
        let conn = rusqlite::Connection::open(&db).expect("create credential db");
        conn.execute_batch(
            "CREATE TABLE credential (
                id TEXT PRIMARY KEY,
                integration_id TEXT,
                label TEXT NOT NULL,
                value TEXT NOT NULL,
                connector_id TEXT,
                method_id TEXT,
                active INTEGER,
                time_created INTEGER NOT NULL,
                time_updated INTEGER NOT NULL
            );",
        )
        .expect("create credential table");
        for (index, (integration, active, key)) in rows.iter().enumerate() {
            conn.execute(
                "INSERT INTO credential (id, integration_id, label, value, active, time_created, time_updated)
                 VALUES (?1, ?2, 'API key', ?3, ?4, 1, 1)",
                rusqlite::params![
                    format!("cred-{index}"),
                    integration,
                    format!(r#"{{"type":"key","key":"{key}"}}"#),
                    active,
                ],
            )
            .expect("insert credential");
        }
    }

    #[test]
    fn prefers_the_active_sqlite_opencode_key_over_stale_auth_json() {
        let dir = TempDir::new().expect("temp dir");
        let path = dir.path().join("auth.json");
        fs::write(&path, fixture("auth.json")).expect("writes fixture");
        write_credential_db(
            dir.path(),
            &[
                ("opencode-go", None, "expired-go-key"),
                ("opencode", Some(0), "expired-zen-key"),
                ("opencode", Some(1), "oc-live-key"),
            ],
        );

        assert_eq!(read_api_key(&path).expect("api key"), "oc-live-key");
    }

    #[test]
    fn skips_an_expired_key_and_uses_the_next_one() {
        let dir = TempDir::new().expect("temp dir");
        let path = dir.path().join("auth.json");
        fs::write(
            &path,
            r#"{"opencode-go":{"type":"api","key":"expired-go-key"},"opencode":{"type":"api","key":"live-zen-key"}}"#,
        )
        .expect("writes auth");
        let base = test_server::spawn(vec![
            (401, r#"{"error":{"code":"api_key_expired"}}"#.to_string()),
            (200, fixture("usage.json")),
        ]);

        let limits = fetch_with_keys(&test_client(), &base, &path, fixed_now()).expect("limits");

        assert_eq!(limits.rolling.expect("rolling window").percent, 11.0);
    }

    #[test]
    fn reads_the_account_label_from_the_auth_file() {
        let dir = TempDir::new().expect("temp dir");
        let path = dir.path().join("auth.json");
        fs::write(&path, fixture("auth.json")).expect("writes fixture");

        assert_eq!(read_account(&path).as_deref(), Some("OpenCode Go"));

        fs::write(
            &path,
            r#"{"opencode":{"type":"api","key":"zen-fixture-key"}}"#,
        )
        .expect("writes auth file");
        assert_eq!(read_account(&path).as_deref(), Some("OpenCode Zen"));

        assert_eq!(read_account(&dir.path().join("missing.json")), None);
    }

    #[test]
    fn fetches_and_parses_the_usage_endpoint() {
        let base = test_server::spawn(vec![(200, fixture("usage.json"))]);

        let limits = fetch_limits(&test_client(), &base, "go-key", fixed_now()).expect("limits");

        assert_eq!(limits.rolling.expect("rolling window").percent, 11.0);
    }

    #[test]
    fn reports_an_endpoint_failure_with_its_url() {
        let base = test_server::spawn(vec![(401, "{}".to_string())]);

        let error =
            fetch_limits(&test_client(), &base, "go-key", fixed_now()).expect_err("http error");

        assert!(matches!(error, CollectError::Failed(message) if message.contains("HTTP 401")));
    }
}
