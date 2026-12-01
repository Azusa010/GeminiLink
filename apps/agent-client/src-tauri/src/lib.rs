use serde::Serialize;

#[derive(Serialize)]
struct BridgeResponse {
    status: u16,
    body: String,
}

#[tauri::command]
async fn bridge_request(
    base_url: String,
    path: String,
    method: String,
    token: Option<String>,
    body: Option<String>,
) -> Result<BridgeResponse, String> {
    if !base_url.starts_with("http://") && !base_url.starts_with("https://") {
        return Err("Bridge URL must use http or https".into());
    }

    let method = reqwest::Method::from_bytes(method.as_bytes()).unwrap_or(reqwest::Method::GET);
    let url = format!("{}{}", base_url.trim_end_matches('/'), path);
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .map_err(|error| error.to_string())?;
    let mut request = client.request(method, url).header("Accept", "application/json");

    if let Some(token) = token.filter(|value| !value.is_empty()) {
        request = request.bearer_auth(token);
    }
    if let Some(body) = body {
        request = request.header("Content-Type", "application/json").body(body);
    }

    let response = request.send().await.map_err(|error| error.to_string())?;
    let status = response.status().as_u16();
    let body = response.text().await.map_err(|error| error.to_string())?;
    Ok(BridgeResponse { status, body })
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![bridge_request])
        .run(tauri::generate_context!())
        .expect("error while running GeminiLink Agent Bridge");
}
