use serde::Serialize;
use std::sync::{Mutex, OnceLock};

const MAX_RESPONSE_BYTES: usize = 1024 * 1024;
static CONFIGURED_BRIDGE: OnceLock<Mutex<Option<String>>> = OnceLock::new();

#[derive(Serialize)]
struct BridgeResponse {
    status: u16,
    body: String,
}

fn configured_bridge() -> &'static Mutex<Option<String>> {
    CONFIGURED_BRIDGE.get_or_init(|| Mutex::new(None))
}

fn normalize_origin(value: &str) -> Result<String, String> {
    let url = reqwest::Url::parse(value.trim().trim_end_matches('/'))
        .map_err(|_| "Invalid Bridge URL".to_string())?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err("Bridge URL must use http or https".into());
    }
    if !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("Bridge URL must be a plain origin".into());
    }
    Ok(url.origin().ascii_serialization())
}

fn validate_path(path: &str) -> Result<(), String> {
    if path == "/_ui/status" || path.starts_with("/api/agent/") {
        Ok(())
    } else {
        Err("Bridge path is not allowlisted".into())
    }
}

fn parse_method(method: &str) -> Result<reqwest::Method, String> {
    match method {
        "GET" => Ok(reqwest::Method::GET),
        "POST" => Ok(reqwest::Method::POST),
        _ => Err("Bridge method is not allowlisted".into()),
    }
}

fn validate_configured_origin(configured: Option<&str>, origin: &str) -> Result<(), String> {
    match configured {
        Some(configured) if configured == origin => Ok(()),
        Some(_) => Err("Bridge origin does not match the configured endpoint".into()),
        None => Err("Bridge endpoint is not configured".into()),
    }
}

// This origin check prevents accidental requests to a different bridge after the
// user changes settings. It is not an XSS security boundary: renderer code can
// invoke configure_bridge and bridge_request with the same privileges. XSS
// exposure is instead reduced by the production CSP and the narrow path/method
// allowlists. A stronger boundary needs native-owned configuration storage.
#[tauri::command]
fn configure_bridge(base_url: String) -> Result<(), String> {
    let origin = normalize_origin(&base_url)?;
    let mut configured = configured_bridge()
        .lock()
        .map_err(|_| "Bridge state lock failed".to_string())?;
    *configured = Some(origin);
    Ok(())
}

#[tauri::command]
async fn bridge_request(
    base_url: String,
    path: String,
    method: String,
    token: Option<String>,
    body: Option<String>,
) -> Result<BridgeResponse, String> {
    validate_path(&path)?;
    let origin = normalize_origin(&base_url)?;
    let configured = configured_bridge()
        .lock()
        .map_err(|_| "Bridge state lock failed".to_string())?
        .clone()
        .ok_or_else(|| "Bridge endpoint is not configured".to_string())?;
    validate_configured_origin(configured.as_deref(), &origin)?;

    let method = parse_method(&method)?;
    let url = format!("{}{}", origin, path);
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .map_err(|error| error.to_string())?;
    let mut request = client
        .request(method, url)
        .header("Accept", "application/json");

    if let Some(token) = token.filter(|value| !value.is_empty()) {
        request = request.bearer_auth(token);
    }
    if let Some(body) = body {
        request = request
            .header("Content-Type", "application/json")
            .body(body);
    }

    let mut response = request.send().await.map_err(|error| error.to_string())?;
    let status = response.status().as_u16();
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|error| error.to_string())? {
        if bytes.len() + chunk.len() > MAX_RESPONSE_BYTES {
            return Err("Bridge response exceeded the 1 MiB limit".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    let body = String::from_utf8_lossy(&bytes).to_string();
    Ok(BridgeResponse { status, body })
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![configure_bridge, bridge_request])
        .run(tauri::generate_context!())
        .expect("error while running GeminiLink Agent Bridge");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_origin_accepts_plain_http_origins() {
        assert_eq!(
            normalize_origin("http://127.0.0.1:18790/").unwrap(),
            "http://127.0.0.1:18790"
        );
    }

    #[test]
    fn normalize_origin_rejects_credentials_and_queries() {
        assert!(normalize_origin("http://user:pass@127.0.0.1:18790").is_err());
        assert!(normalize_origin("http://127.0.0.1:18790/?x=1").is_err());
    }

    #[test]
    fn path_allowlist_is_limited_to_agent_bridge_api() {
        assert!(validate_path("/_ui/status").is_ok());
        assert!(validate_path("/api/agent/events?after=0").is_ok());
        assert!(validate_path("/exec").is_err());
    }

    #[test]
    fn invalid_methods_are_rejected() {
        assert!(parse_method("GET").is_ok());
        assert!(parse_method("POST").is_ok());
        assert!(parse_method("DELETE").is_err());
    }

    #[test]
    fn configured_origin_mismatch_is_rejected() {
        assert!(
            validate_configured_origin(Some("http://127.0.0.1:18790"), "http://127.0.0.1:18790")
                .is_ok()
        );
        assert!(
            validate_configured_origin(Some("http://127.0.0.1:18790"), "http://evil.example")
                .is_err()
        );
        assert!(validate_configured_origin(None, "http://127.0.0.1:18790").is_err());
    }
}
