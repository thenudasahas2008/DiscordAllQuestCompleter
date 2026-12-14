use base64::{engine::general_purpose::STANDARD, Engine as _};
use reqwest::header::{
    HeaderMap, HeaderValue, ACCEPT, ACCEPT_LANGUAGE, AUTHORIZATION, CONTENT_TYPE, ORIGIN, REFERER,
    USER_AGENT,
};
use serde::Serialize;
use std::fs;

pub const DEFAULT_CLIENT_VERSION: &str = "1.0.9273";
pub const DEFAULT_BUILD_NUMBER: u64 = 694462;

pub fn detect_installed_client_version() -> String {
    if let Some(local) = dirs::data_local_dir() {
        let discord_dir = local.join("Discord");
        if let Ok(entries) = fs::read_dir(discord_dir) {
            let mut versions: Vec<String> = entries
                .flatten()
                .filter_map(|e| {
                    let name = e.file_name().to_string_lossy().to_string();
                    name.strip_prefix("app-").map(str::to_string)
                })
                .collect();
            versions.sort();
            if let Some(latest) = versions.pop() {
                if !latest.is_empty() {
                    return latest;
                }
            }
        }
    }
    DEFAULT_CLIENT_VERSION.to_string()
}

pub fn build_desktop_user_agent(client_version: &str) -> String {
    format!(
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) discord/{client_version} Chrome/134.0.6998.179 Electron/35.1.5 Safari/537.36"
    )
}

#[derive(Debug, Clone, Serialize)]
pub struct SuperProperties {
    pub os: &'static str,
    pub browser: &'static str,
    pub release_channel: &'static str,
    pub client_version: String,
    pub os_version: &'static str,
    pub os_arch: &'static str,
    pub app_arch: &'static str,
    pub system_locale: &'static str,
    pub browser_user_agent: String,
    pub browser_version: &'static str,
    pub os_sdk_version: &'static str,
    pub client_build_number: u64,
    pub native_build_number: u64,
    pub client_event_source: Option<String>,
}

impl SuperProperties {
    pub fn desktop_default(build_number: u64) -> Self {
        let client_version = detect_installed_client_version();
        let ua = build_desktop_user_agent(&client_version);
        Self {
            os: "Windows",
            browser: "Discord Client",
            release_channel: "stable",
            client_version,
            os_version: "10.0.22631",
            os_arch: "x64",
            app_arch: "x64",
            system_locale: "en-US",
            browser_user_agent: ua,
            browser_version: "35.1.5",
            os_sdk_version: "22631",
            client_build_number: build_number,
            native_build_number: 64200,
            client_event_source: None,
        }
    }

    pub fn to_base64(&self) -> anyhow::Result<String> {
        let json = serde_json::to_string(self)?;
        Ok(STANDARD.encode(json.as_bytes()))
    }
}

/// Fetches the latest Discord `client_build_number` from `discord.com/app` main `web.*.js` bundle.
pub async fn fetch_latest_build_number(http: &reqwest::Client) -> Option<u64> {
    let ua = build_desktop_user_agent(DEFAULT_CLIENT_VERSION);
    let html = http
        .get("https://discord.com/app")
        .header(USER_AGENT, &ua)
        .send()
        .await
        .ok()?
        .text()
        .await
        .ok()?;

    let mut asset_paths = Vec::new();
    let mut search_from = 0;
    while let Some(idx) = html[search_from..].find("/assets/") {
        let abs = search_from + idx;
        let rest = &html[abs..];
        if let Some(end) = rest.find('"').or_else(|| rest.find('\'')) {
            let candidate = &rest[..end];
            if candidate.ends_with(".js") && !asset_paths.contains(&candidate.to_string()) {
                asset_paths.push(candidate.to_string());
            }
            search_from = abs + end;
        } else {
            break;
        }
    }

    // Prioritize `/assets/web.*.js` since Discord puts `buildNumber` in the main web chunk
    asset_paths.sort_by_key(|p| !p.contains("/assets/web."));

    for asset in asset_paths.into_iter().take(4) {
        let url = format!("https://discord.com{asset}");
        let Ok(resp) = http.get(&url).header(USER_AGENT, &ua).send().await else {
            continue;
        };
        let Ok(js) = resp.text().await else {
            continue;
        };
        if let Some(num) = extract_build_number_from_js(&js) {
            return Some(num);
        }
    }

    None
}

pub fn extract_build_number_from_js(js: &str) -> Option<u64> {
    for marker in ["buildNumber:\"", "\"buildNumber\",\"", "BUILD_NUMBER\",\""] {
        if let Some(idx) = js.find(marker) {
            let start = idx + marker.len();
            let digits: String = js[start..]
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            if digits.len() >= 5 {
                if let Ok(parsed) = digits.parse::<u64>() {
                    return Some(parsed);
                }
            }
        }
    }
    None
}

pub fn build_api_headers(token: &str, super_props: &SuperProperties) -> anyhow::Result<HeaderMap> {
    let mut headers = HeaderMap::new();
    let encoded_props = super_props.to_base64()?;

    headers.insert(AUTHORIZATION, HeaderValue::from_str(token)?);
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    headers.insert(ACCEPT, HeaderValue::from_static("*/*"));
    headers.insert(ACCEPT_LANGUAGE, HeaderValue::from_static("en-US"));
    headers.insert(ORIGIN, HeaderValue::from_static("https://discord.com"));
    headers.insert(
        REFERER,
        HeaderValue::from_static("https://discord.com/quest-home"),
    );
    headers.insert(
        USER_AGENT,
        HeaderValue::from_str(&super_props.browser_user_agent)?,
    );
    headers.insert("X-Discord-Locale", HeaderValue::from_static("en-US"));
    headers.insert("X-Discord-Timezone", HeaderValue::from_static("UTC"));
    headers.insert("X-Super-Properties", HeaderValue::from_str(&encoded_props)?);

    Ok(headers)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_super_properties_as_valid_base64_json() {
        let props = SuperProperties::desktop_default(694462);
        let encoded = props.to_base64().expect("base64 encode");
        let decoded = STANDARD.decode(encoded).expect("base64 decode");
        let parsed: serde_json::Value = serde_json::from_slice(&decoded).expect("json parse");

        assert_eq!(parsed["os"], "Windows");
        assert_eq!(parsed["browser"], "Discord Client");
        assert_eq!(parsed["client_build_number"], 694462);
    }

    #[test]
    fn extracts_build_number_from_bundle_markers() {
        let snippet1 = r#"e.exports={"buildNumber","694462","releaseChannel":"stable"}"#;
        assert_eq!(extract_build_number_from_js(snippet1), Some(694462));

        let snippet2 = r#"RELEASE_CHANNEL,buildNumber:"694462",versionHash:"abc""#;
        assert_eq!(extract_build_number_from_js(snippet2), Some(694462));

        assert_eq!(extract_build_number_from_js("no build number here"), None);
    }
}
