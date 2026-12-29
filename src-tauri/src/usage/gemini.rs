//! Gemini web (gemini.google.com) 5h + weekly quota via the gemini-webapi-mcp CLI.
//! Cached for 5 minutes, keeping the last valid value on failure. Never logs cookies.

use super::cache::LimitsCache;
use super::{CollectError, GeminiLimits, GeminiWindow};
use chrono::{DateTime, Utc};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const CACHE_TTL: Duration = Duration::from_secs(300);
pub const FETCH_TIMEOUT: Duration = Duration::from_secs(30);
pub const PLAN_LABEL: &str = "Gemini web";

const DEFAULT_MCP_REL: &str = "Desktop/Projetos/ferramentas/gemini-webapi-mcp";

static CACHE: LimitsCache<GeminiLimits> = LimitsCache::new();
static LAST_ERROR: Mutex<Option<String>> = Mutex::new(None);

const SECRET_MARKERS: &[&str] = &[
    "SID=",
    "HSID=",
    "SAPISID=",
    "OSID=",
    "__Secure-1PSID",
    "PSIDTS",
    "Cookie:",
    "access_token=",
];

pub fn default_mcp_dir() -> PathBuf {
    dirs::home_dir().unwrap_or_default().join(DEFAULT_MCP_REL)
}

pub fn mcp_dir() -> PathBuf {
    std::env::var("CODE_USAGE_GEMINI_MCP")
        .map(PathBuf::from)
        .unwrap_or_else(|_| default_mcp_dir())
}

fn uv_run(dir: &Path) -> Vec<String> {
    vec![
        "uv".to_string(),
        "run".to_string(),
        "--directory".to_string(),
        dir.display().to_string(),
        "python".to_string(),
        "-m".to_string(),
        "gemini_webapi_mcp.quota".to_string(),
    ]
}

fn which(name: &str) -> bool {
    std::env::var_os("PATH")
        .map(|paths| {
            std::env::split_paths(&paths).any(|dir| {
                let candidate = dir.join(name);
                candidate.is_file()
            })
        })
        .unwrap_or(false)
}

/// Resolves the argv that prints one quota JSON object on stdout.
pub fn quota_argv() -> Result<Vec<String>, CollectError> {
    if let Ok(raw) = std::env::var("CODE_USAGE_GEMINI_CMD") {
        let parts: Vec<String> = raw
            .split_whitespace()
            .map(str::to_string)
            .filter(|part| !part.is_empty())
            .collect();
        if parts.is_empty() {
            return Err(CollectError::Failed(
                "CODE_USAGE_GEMINI_CMD está vazio".to_string(),
            ));
        }
        return Ok(parts);
    }

    if std::env::var("CODE_USAGE_GEMINI_MCP").is_ok() {
        return Ok(uv_run(&mcp_dir()));
    }

    if which("gemini-usage") {
        return Ok(vec!["gemini-usage".to_string()]);
    }

    let dir = default_mcp_dir();
    if dir.join("pyproject.toml").is_file() || dir.join("src/gemini_webapi_mcp").is_dir() {
        return Ok(uv_run(&dir));
    }

    Err(CollectError::NotFound(dir.display().to_string()))
}

pub fn source_path() -> String {
    match quota_argv() {
        Ok(argv) => argv.join(" "),
        Err(CollectError::NotFound(path)) => path,
        Err(CollectError::Failed(message)) => message,
    }
}

fn number_field(value: &Value, key: &str) -> Option<f64> {
    value.get(key).and_then(|entry| {
        entry
            .as_f64()
            .or_else(|| entry.as_i64().map(|n| n as f64))
            .or_else(|| entry.as_u64().map(|n| n as f64))
    })
}

fn sanitize(message: &str) -> String {
    if SECRET_MARKERS.iter().any(|marker| {
        message
            .to_ascii_lowercase()
            .contains(&marker.to_ascii_lowercase())
    }) {
        return "logue no Brave em gemini.google.com".to_string();
    }
    message.to_string()
}

/// Parses the JSON object printed by `python -m gemini_webapi_mcp.quota`.
pub fn parse_quota_json(body: &str, now: DateTime<Utc>) -> Result<GeminiLimits, CollectError> {
    let value: Value = serde_json::from_str(body.trim())
        .map_err(|error| CollectError::Failed(format!("gemini-usage: JSON inválido: {error}")))?;
    if !value.is_object() {
        return Err(CollectError::Failed(format!(
            "gemini-usage: expected object, received {body}"
        )));
    }

    let meter = parse_meter(&value);
    if meter.percent_used.is_none() && meter.limit.is_none() {
        return Err(CollectError::Failed(
            "gemini-usage: resposta sem percent_used/limit".to_string(),
        ));
    }

    Ok(GeminiLimits {
        plan: Some(PLAN_LABEL.to_string()),
        percent_used: meter.percent_used,
        used: meter.used,
        remaining: meter.remaining,
        limit: meter.limit,
        resets_at: meter.resets_at,
        window: meter.window,
        weekly: value
            .get("weekly")
            .filter(|entry| entry.is_object())
            .map(parse_meter),
        fetched_at: now,
    })
}

fn parse_meter(value: &Value) -> GeminiWindow {
    GeminiWindow {
        percent_used: number_field(value, "percent_used"),
        used: number_field(value, "used"),
        remaining: number_field(value, "remaining"),
        limit: number_field(value, "limit"),
        window: value
            .get("window")
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
            .map(str::to_string),
        resets_at: value
            .get("resets_at")
            .and_then(Value::as_str)
            .and_then(|text| DateTime::parse_from_rfc3339(text).ok())
            .map(|parsed| parsed.with_timezone(&Utc))
            .or_else(|| {
                value
                    .get("resets_at_unix")
                    .and_then(Value::as_i64)
                    .and_then(|seconds| DateTime::from_timestamp(seconds, 0))
            }),
    }
}

fn wait_with_timeout(
    mut child: std::process::Child,
    timeout: Duration,
) -> Result<std::process::Output, CollectError> {
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => {
                return child
                    .wait_with_output()
                    .map_err(|error| CollectError::Failed(format!("gemini-usage: {error}")));
            }
            Ok(None) if start.elapsed() >= timeout => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(CollectError::Failed(
                    "gemini-usage: tempo esgotado".to_string(),
                ));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(error) => {
                return Err(CollectError::Failed(format!("gemini-usage: {error}")));
            }
        }
    }
}

fn gemini_browser() -> String {
    std::env::var("GEMINI_BROWSER")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "brave".to_string())
}

fn run_quota_command(argv: &[String], timeout: Duration) -> Result<String, CollectError> {
    let program = argv
        .first()
        .ok_or_else(|| CollectError::Failed("gemini-usage: comando vazio".to_string()))?;
    let mut command = Command::new(program);
    if argv.len() > 1 {
        command.args(&argv[1..]);
    }
    command.env("GEMINI_BROWSER", gemini_browser());
    let child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                CollectError::NotFound(program.clone())
            } else {
                CollectError::Failed(sanitize(&format!("gemini-usage: {error}")))
            }
        })?;

    let output = wait_with_timeout(child, timeout)?;
    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    if !output.status.success() {
        let detail = if stderr.trim().is_empty() {
            format!("saiu {}", output.status)
        } else {
            stderr.trim().to_string()
        };
        return Err(CollectError::Failed(sanitize(&detail)));
    }
    if stdout.trim().is_empty() {
        return Err(CollectError::Failed(
            "gemini-usage: stdout vazio".to_string(),
        ));
    }
    let _ = stderr;
    Ok(stdout)
}

pub fn fetch_limits(
    argv: &[String],
    timeout: Duration,
    now: DateTime<Utc>,
) -> Result<GeminiLimits, CollectError> {
    let body = run_quota_command(argv, timeout)?;
    parse_quota_json(&body, now)
}

fn describe(error: &CollectError) -> String {
    match error {
        CollectError::NotFound(path) => format!("não encontrado em {path}"),
        CollectError::Failed(message) => message.clone(),
    }
}

fn record_error(error: Option<String>) {
    if let Ok(mut guard) = LAST_ERROR.lock() {
        *guard = error;
    }
}

pub fn last_error() -> Option<String> {
    LAST_ERROR.lock().ok().and_then(|guard| guard.clone())
}

pub fn cached_limits() -> Option<GeminiLimits> {
    CACHE.last()
}

/// Refreshes when the 5-minute cache is stale, keeping the last valid value on failure.
pub fn refresh_cache() -> Option<GeminiLimits> {
    CACHE.refresh(CACHE_TTL, || {
        let fetched = quota_argv().and_then(|argv| fetch_limits(&argv, FETCH_TIMEOUT, Utc::now()));
        match fetched {
            Ok(limits) => {
                record_error(None);
                Some(limits)
            }
            Err(error) => {
                record_error(Some(describe(&error)));
                None
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use std::fs;
    use std::io::Write;
    use std::os::unix::fs::PermissionsExt;
    use tempfile::TempDir;

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
            .join("gemini")
            .join(name)
    }

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 29, 12, 0, 0).unwrap()
    }

    fn write_script(dir: &Path, body: &str) -> PathBuf {
        let path = dir.join("gemini-usage");
        let mut file = fs::File::create(&path).expect("script");
        file.write_all(body.as_bytes()).expect("write");
        drop(file);
        let mut perms = fs::metadata(&path).expect("meta").permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&path, perms).expect("chmod");
        path
    }

    #[test]
    fn parses_the_short_window_fixture() {
        let body = fs::read_to_string(fixture("quota.json")).expect("fixture");

        let limits = parse_quota_json(&body, now()).expect("limits");

        assert_eq!(limits.plan.as_deref(), Some("Gemini web"));
        assert_eq!(limits.percent_used, Some(16.0));
        assert_eq!(limits.used, Some(199.0));
        assert_eq!(limits.remaining, Some(1001.0));
        assert_eq!(limits.limit, Some(1200.0));
        assert_eq!(limits.window.as_deref(), Some("short"));
        assert_eq!(
            limits.resets_at,
            Some(Utc.with_ymd_and_hms(2026, 12, 29, 18, 0, 0).unwrap())
        );
        assert_eq!(limits.fetched_at, now());
        let weekly = limits.weekly.expect("weekly");
        assert_eq!(weekly.percent_used, Some(5.0));
        assert_eq!(weekly.used, Some(1140.0));
        assert_eq!(weekly.remaining, Some(23052.0));
        assert_eq!(weekly.limit, Some(24192.0));
        assert_eq!(weekly.window.as_deref(), Some("weekly"));
        assert_eq!(
            weekly.resets_at,
            Some(Utc.with_ymd_and_hms(2026, 12, 30, 22, 51, 58).unwrap())
        );
    }

    #[test]
    fn ignores_a_null_weekly_window() {
        let limits = parse_quota_json(
            r#"{"percent_used":16,"limit":1200,"window":"short","weekly":null}"#,
            now(),
        )
        .expect("limits");
        assert!(limits.weekly.is_none());
    }

    #[test]
    fn rejects_a_payload_without_usage_fields() {
        let error = parse_quota_json("{\"weekly\":null}", now()).expect_err("empty");
        assert!(matches!(
            error,
            CollectError::Failed(message) if message.contains("percent_used")
        ));
    }

    #[test]
    fn quota_argv_uses_the_override_command() {
        let _guard = ENV_LOCK.lock().expect("env lock");
        std::env::set_var("CODE_USAGE_GEMINI_CMD", "/tmp/fake-gemini --json");
        std::env::remove_var("CODE_USAGE_GEMINI_MCP");

        let argv = quota_argv().expect("argv");

        std::env::remove_var("CODE_USAGE_GEMINI_CMD");
        assert_eq!(argv, vec!["/tmp/fake-gemini", "--json"]);
    }

    #[test]
    fn fetches_limits_from_a_fake_cli() {
        let dir = TempDir::new().expect("temp dir");
        let script = write_script(
            dir.path(),
            "#!/bin/sh\ncat <<'EOF'\n{\"percent_used\":16,\"used\":199,\"remaining\":1001,\"limit\":1200,\"resets_at\":\"2026-12-29T18:00:00Z\",\"window\":\"short\",\"weekly\":null}\nEOF\n",
        );

        let limits = fetch_limits(
            &[script.display().to_string()],
            Duration::from_secs(2),
            now(),
        )
        .expect("limits");

        assert_eq!(limits.percent_used, Some(16.0));
        assert_eq!(limits.limit, Some(1200.0));
        assert_eq!(limits.plan.as_deref(), Some("Gemini web"));
    }

    #[test]
    fn times_out_a_hung_cli() {
        let dir = TempDir::new().expect("temp dir");
        let script = write_script(dir.path(), "#!/bin/sh\nsleep 5\n");

        let error = fetch_limits(
            &[script.display().to_string()],
            Duration::from_millis(80),
            now(),
        )
        .expect_err("timeout");

        assert!(matches!(
            error,
            CollectError::Failed(message) if message.contains("tempo esgotado")
        ));
    }

    #[test]
    fn sanitizes_cookie_secrets_from_cli_errors() {
        let dir = TempDir::new().expect("temp dir");
        let script = write_script(
            dir.path(),
            "#!/bin/sh\necho 'Cookie: SID=secret-sid; SAPISID=nope' >&2\nexit 1\n",
        );

        let error = fetch_limits(
            &[script.display().to_string()],
            Duration::from_secs(2),
            now(),
        )
        .expect_err("failed");

        match error {
            CollectError::Failed(message) => {
                assert!(!message.contains("secret-sid"));
                assert!(!message.contains("SAPISID"));
                assert!(message.contains("gemini.google.com"));
            }
            other => panic!("expected Failed, got {other:?}"),
        }
    }

    #[test]
    fn fetch_sets_brave_browser_for_the_cli() {
        let _guard = ENV_LOCK.lock().expect("env lock");
        std::env::remove_var("GEMINI_BROWSER");
        let dir = TempDir::new().expect("temp dir");
        let script = write_script(
            dir.path(),
            "#!/bin/sh\nif [ \"$GEMINI_BROWSER\" != \"brave\" ]; then echo \"got ${GEMINI_BROWSER:-empty}\" >&2; exit 1; fi\ncat <<'EOF'\n{\"percent_used\":6,\"used\":72,\"remaining\":1128,\"limit\":1200,\"window\":\"short\"}\nEOF\n",
        );

        let limits = fetch_limits(
            &[script.display().to_string()],
            Duration::from_secs(2),
            now(),
        )
        .expect("limits");

        assert_eq!(limits.percent_used, Some(6.0));
        assert_eq!(limits.limit, Some(1200.0));
    }

    #[test]
    fn keeps_quota_error_when_stderr_mentions_access_token_key() {
        let dir = TempDir::new().expect("temp dir");
        let script = write_script(
            dir.path(),
            "#!/bin/sh\necho 'Patched client access_token field' >&2\necho 'CheckGeminiQuota recusou a sessão (permissão recusada, código 7).' >&2\nexit 1\n",
        );

        let error = fetch_limits(
            &[script.display().to_string()],
            Duration::from_secs(2),
            now(),
        )
        .expect_err("failed");

        match error {
            CollectError::Failed(message) => {
                assert!(
                    message.contains("código 7"),
                    "expected the quota error, got {message}"
                );
                assert!(!message.contains("logue no Brave"));
            }
            other => panic!("expected Failed, got {other:?}"),
        }
    }

    static ENV_LOCK: Mutex<()> = Mutex::new(());
}
