//! Muse CLI (the muse.ai personal agent / Omega) plan limits. The CLI keeps the muse.ai browser
//! session in `~/.config/muse-cli/cookies.txt`; the usage screen is an undocumented Next.js server
//! action on `muse.ai/settings`. Cached for 5 minutes, keeping the last valid value on failure.

use super::cache::LimitsCache;
use super::limits_http;
use super::{CollectError, MuseLimits};
use chrono::{DateTime, Utc};
use reqwest::blocking::Client;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

pub const DEFAULT_SETTINGS_URL: &str = "https://muse.ai/settings";
pub const CACHE_TTL: Duration = Duration::from_secs(300);

const COOKIE_DOMAIN: &str = "muse.ai";
const NEXT_ACTION: &str = "40c985ea28ddf1a46e03882544f090568fddef8571";
const NEXT_ROUTER_STATE_TREE: &str = "%5B%22%22%2C%7B%22children%22%3A%5B%22(authenticated)%22%2C%7B%22children%22%3A%5B%22(shell)%22%2C%7B%22children%22%3A%5B%5B%22path%22%2C%22settings%22%2C%22oc%22%2Cnull%5D%2C%7B%22children%22%3A%5B%22__PAGE__%22%2C%7B%7D%2Cnull%2Cnull%2C0%5D%7D%2Cnull%2Cnull%2C0%5D%7D%2Cnull%2Cnull%2C0%5D%7D%2Cnull%2Cnull%2C0%5D%7D%2Cnull%2Cnull%2C16%5D";
const ACTION_BODY: &str = "[{\"includeAgreement\":true}]";

static CACHE: LimitsCache<MuseLimits> = LimitsCache::new();
static LAST_ERROR: Mutex<Option<String>> = Mutex::new(None);

pub fn default_cookies_path() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_default()
        .join(".config")
        .join("muse-cli")
        .join("cookies.txt")
}

pub fn cookies_path() -> PathBuf {
    std::env::var("CODE_USAGE_MUSE_COOKIES")
        .map(PathBuf::from)
        .unwrap_or_else(|_| default_cookies_path())
}

pub fn settings_url() -> String {
    std::env::var("CODE_USAGE_MUSE_URL").unwrap_or_else(|_| DEFAULT_SETTINGS_URL.to_string())
}

fn is_muse_domain(domain: &str) -> bool {
    domain.trim_start_matches('.') == COOKIE_DOMAIN
}

/// Builds the `Cookie` header from the Netscape file, keeping only unexpired `muse.ai` cookies.
pub fn read_cookie_header(path: &Path, now: DateTime<Utc>) -> Result<String, CollectError> {
    if !path.exists() {
        return Err(CollectError::NotFound(path.display().to_string()));
    }

    let content = std::fs::read_to_string(path)
        .map_err(|error| CollectError::Failed(format!("{}: {error}", path.display())))?;
    let now_seconds = now.timestamp();
    let mut pairs = Vec::new();

    for raw_line in content.lines() {
        let line = raw_line.strip_prefix("#HttpOnly_").unwrap_or(raw_line);
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let fields: Vec<&str> = line.split('\t').collect();
        if fields.len() < 7 || !is_muse_domain(fields[0]) {
            continue;
        }
        let expiry = fields[4].parse::<i64>().unwrap_or(0);
        if expiry != 0 && expiry <= now_seconds {
            continue;
        }
        let name = fields[5].trim();
        if name.is_empty() {
            continue;
        }
        pairs.push(format!("{name}={}", fields[6]));
    }

    if pairs.is_empty() {
        return Err(CollectError::Failed(format!(
            "{}: nenhum cookie válido do {COOKIE_DOMAIN}",
            path.display()
        )));
    }

    Ok(pairs.join("; "))
}

/// Reads the Next.js deployment id from the settings page (`data-dpl-id="dpl_…"`).
pub fn extract_deployment_id(html: &str) -> Option<String> {
    let marker = "data-dpl-id=\"";
    let start = html.find(marker)? + marker.len();
    let rest = &html[start..];
    let end = rest.find('"')?;
    let id = &rest[..end];
    id.starts_with("dpl_").then(|| id.to_string())
}

fn string_field(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

fn limits_from_subscription(subscription: &Value, now: DateTime<Utc>) -> MuseLimits {
    let usage = subscription.get("usage");
    let tier = subscription.get("tier");
    let plan = tier
        .and_then(|tier| string_field(tier, "name"))
        .or_else(|| string_field(subscription, "usageRowLabel"));
    let percent_used = usage
        .and_then(|usage| usage.get("percentUsed"))
        .and_then(Value::as_f64);
    let resets_at = usage
        .and_then(|usage| usage.get("resetsAt"))
        .and_then(Value::as_i64)
        .and_then(|seconds| DateTime::from_timestamp(seconds, 0));

    MuseLimits {
        plan,
        percent_used,
        resets_at,
        status_subtitle: string_field(subscription, "statusSubtitle"),
        state: usage.and_then(|usage| string_field(usage, "state")),
        quota_status: usage.and_then(|usage| string_field(usage, "quotaStatus")),
        topup_balance: subscription.get("topupBalance").and_then(Value::as_f64),
        topup_total: subscription.get("topupTotal").and_then(Value::as_f64),
        topup_row_label: string_field(subscription, "topupRowLabel"),
        fetched_at: now,
    }
}

/// Reads the Flight (`text/x-component`) response of `fetchSubscriptionAction`.
pub fn parse_subscription(body: &str, now: DateTime<Utc>) -> Result<MuseLimits, CollectError> {
    for line in body.lines() {
        let Some((_, json)) = line.split_once(':') else {
            continue;
        };
        let Ok(value) = serde_json::from_str::<Value>(json.trim()) else {
            continue;
        };
        if let Some(subscription) = value.get("subscription").filter(|entry| !entry.is_null()) {
            let success = value
                .get("success")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            if !success {
                return Err(CollectError::Failed(
                    "muse.ai: assinatura indisponível (success=false)".to_string(),
                ));
            }
            return Ok(limits_from_subscription(subscription, now));
        }
        if value.get("success").and_then(Value::as_bool) == Some(false) {
            let reason = value
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("falha ao ler a assinatura");
            return Err(CollectError::Failed(format!("muse.ai: {reason}")));
        }
    }

    Err(CollectError::Failed(
        "muse.ai: resposta sem assinatura".to_string(),
    ))
}

fn origin_of(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        return "https://muse.ai".to_string();
    };
    let host = rest.split('/').next().unwrap_or(rest);
    format!("{scheme}://{host}")
}

fn http_error(url: &str, status: reqwest::StatusCode) -> CollectError {
    let hint = if matches!(status.as_u16(), 401 | 403) {
        " — cookies do muse-cli expirados? rode muse-cli auth export"
    } else {
        ""
    };
    CollectError::Failed(format!("{url}: HTTP {status}{hint}"))
}

/// Fetches the settings page for its deployment id, then posts the subscription server action.
pub fn fetch_limits(
    client: &Client,
    settings_url: &str,
    cookies_path: &Path,
    now: DateTime<Utc>,
) -> Result<MuseLimits, CollectError> {
    let cookies = read_cookie_header(cookies_path, now)?;

    let page_response = client
        .get(settings_url)
        .header("Cookie", &cookies)
        .header("Accept", "text/html,application/xhtml+xml")
        .send()
        .map_err(|error| CollectError::Failed(format!("{settings_url}: {error}")))?;
    let page_status = page_response.status();
    if !page_status.is_success() {
        return Err(http_error(settings_url, page_status));
    }
    let html = page_response
        .text()
        .map_err(|error| CollectError::Failed(format!("{settings_url}: {error}")))?;
    let deployment = extract_deployment_id(&html)
        .ok_or_else(|| CollectError::Failed(format!("{settings_url}: sem data-dpl-id")))?;

    let response = client
        .post(settings_url)
        .header("Cookie", cookies)
        .header("Next-Action", NEXT_ACTION)
        .header("Next-Router-State-Tree", NEXT_ROUTER_STATE_TREE)
        .header("X-Deployment-Id", deployment)
        .header("Accept", "text/x-component")
        .header("Content-Type", "text/plain;charset=UTF-8")
        .header("Origin", origin_of(settings_url))
        .header("Referer", settings_url)
        .header("Sec-Fetch-Site", "same-origin")
        .header("Sec-Fetch-Mode", "cors")
        .header("Sec-Fetch-Dest", "empty")
        .body(ACTION_BODY)
        .send()
        .map_err(|error| CollectError::Failed(format!("{settings_url}: {error}")))?;
    let status = response.status();
    if !status.is_success() {
        return Err(http_error(settings_url, status));
    }
    let body = response
        .text()
        .map_err(|error| CollectError::Failed(format!("{settings_url}: {error}")))?;

    parse_subscription(&body, now)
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

/// Last fetch error when the cache never reached a valid value.
pub fn last_error() -> Option<String> {
    LAST_ERROR.lock().ok().and_then(|guard| guard.clone())
}

/// Last fetched limits, however old; `None` before the first successful fetch.
pub fn cached_limits() -> Option<MuseLimits> {
    CACHE.last()
}

/// Refreshes when the 5-minute cache is stale, keeping the last valid value on failure.
pub fn refresh_cache() -> Option<MuseLimits> {
    CACHE.refresh(CACHE_TTL, || {
        let fetched = limits_http::client()
            .and_then(|client| fetch_limits(&client, &settings_url(), &cookies_path(), Utc::now()));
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
    use crate::usage::test_server;
    use chrono::TimeZone;
    use std::fs;
    use tempfile::TempDir;

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
            .join("muse")
            .join(name)
    }

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 28, 13, 0, 0).unwrap()
    }

    fn test_client() -> Client {
        Client::builder().no_proxy().build().expect("test client")
    }

    #[test]
    fn builds_the_cookie_header_from_unexpired_muse_cookies() {
        let header = read_cookie_header(&fixture("cookies.txt"), now()).expect("cookies");

        assert_eq!(header, "hatch_sess=sess-value; hatch_gw=gw-value");
        assert!(!header.contains("expired"));
        assert!(!header.contains("other"));
    }

    #[test]
    fn missing_or_expired_cookies_are_reported_without_leaking_values() {
        let dir = TempDir::new().expect("temp dir");
        let missing = dir.path().join("cookies.txt");
        assert!(matches!(
            read_cookie_header(&missing, now()),
            Err(CollectError::NotFound(path)) if path.ends_with("cookies.txt")
        ));

        let expired = Utc.with_ymd_and_hms(2200, 1, 1, 0, 0, 0).unwrap();
        let error = read_cookie_header(&fixture("cookies.txt"), expired).expect_err("expired");
        assert!(matches!(error, CollectError::Failed(message) if !message.contains("sess-value")));
    }

    #[test]
    fn extracts_the_next_deployment_id_from_the_settings_page() {
        let html = fs::read_to_string(fixture("settings.html")).expect("html");

        assert_eq!(
            extract_deployment_id(&html).as_deref(),
            Some("dpl_test_deployment")
        );
        assert_eq!(extract_deployment_id("<html></html>"), None);
    }

    #[test]
    fn parses_the_captured_subscription_response() {
        let body = fs::read_to_string(fixture("subscription.txt")).expect("fixture");

        let limits = parse_subscription(&body, now()).expect("limits");

        assert_eq!(limits.plan.as_deref(), Some("Muse Free"));
        assert_eq!(limits.percent_used, Some(30.0));
        assert_eq!(
            limits.resets_at,
            Some(Utc.timestamp_opt(1_798_903_808, 0).unwrap())
        );
        assert_eq!(
            limits.status_subtitle.as_deref(),
            Some("Weekly limit resets on Jan 2")
        );
        assert_eq!(limits.state.as_deref(), Some("METERED"));
        assert_eq!(limits.quota_status.as_deref(), Some("SUFFICIENT"));
        assert_eq!(limits.topup_balance, Some(0.0));
        assert_eq!(limits.fetched_at, now());
    }

    #[test]
    fn rejects_a_subscription_failure_or_an_empty_body() {
        let error = parse_subscription(r#"1:{"success":false,"error":"nope"}"#, now())
            .expect_err("failure");
        assert!(matches!(error, CollectError::Failed(message) if message.contains("nope")));

        assert!(parse_subscription("", now()).is_err());
        assert!(parse_subscription("0:{\"a\":\"$@1\"}", now()).is_err());
    }

    #[test]
    fn fetches_the_page_then_posts_the_action_with_the_browser_headers() {
        let html = fs::read_to_string(fixture("settings.html")).expect("html");
        let body = fs::read_to_string(fixture("subscription.txt")).expect("fixture");
        let (base, requests) = test_server::spawn_capturing(vec![(200, html), (200, body)]);
        let url = format!("{base}/settings");

        let limits =
            fetch_limits(&test_client(), &url, &fixture("cookies.txt"), now()).expect("limits");

        assert_eq!(limits.plan.as_deref(), Some("Muse Free"));
        assert_eq!(limits.percent_used, Some(30.0));

        let requests = requests.lock().expect("requests");
        assert_eq!(requests.len(), 2);
        let get = requests[0].to_lowercase();
        assert!(get.starts_with("get /settings "));
        assert!(get.contains("cookie: hatch_sess=sess-value; hatch_gw=gw-value"));

        let post = requests[1].to_lowercase();
        assert!(post.starts_with("post /settings "));
        assert!(post.contains(&format!("next-action: {}", NEXT_ACTION.to_lowercase())));
        assert!(post.contains("x-deployment-id: dpl_test_deployment"));
        assert!(post.contains("sec-fetch-site: same-origin"));
        assert!(post.contains("sec-fetch-mode: cors"));
        assert!(post.contains("sec-fetch-dest: empty"));
        assert!(post.contains("accept: text/x-component"));
        assert!(post.contains("includeagreement"));
        assert!(!post.contains("expired=old-value"));
    }

    #[test]
    fn reports_an_http_failure_with_the_cookie_hint() {
        let (base, _requests) =
            test_server::spawn_capturing(vec![(403, "{\"error\":\"Forbidden\"}".to_string())]);
        let url = format!("{base}/settings");

        let error = fetch_limits(&test_client(), &url, &fixture("cookies.txt"), now())
            .expect_err("forbidden");

        assert!(
            matches!(error, CollectError::Failed(message) if message.contains("HTTP 403") && message.contains("muse-cli auth export"))
        );
    }
}
