use serde_json::Value;
use std::fs;
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::time::Duration;

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const GITHUB_REPO_URL: &str = "https://github.com/thenudasahas2008/DiscordAllQuestCompleter";
pub const GITHUB_RELEASES_PAGE: &str =
    "https://github.com/thenudasahas2008/DiscordAllQuestCompleter/releases/latest";
const GITHUB_RELEASES_ATOM: &str =
    "https://github.com/thenudasahas2008/DiscordAllQuestCompleter/releases.atom";
const GITHUB_LATEST_API: &str =
    "https://api.github.com/repos/thenudasahas2008/DiscordAllQuestCompleter/releases/latest";

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone)]
pub struct ReleaseInfo {
    pub tag: String,
    pub html_url: String,
    pub exe_url: Option<String>,
}

/// Checks GitHub Releases without relying solely on rate-limited GitHub REST API:
/// 1) `/releases/latest` HTTP redirect URL, 2) `releases.atom` feed, 3) GitHub REST API fallback.
pub async fn check_latest_release() -> anyhow::Result<ReleaseInfo> {
    let no_redirect = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(10))
        .user_agent("DiscordQuestStudio-Rust")
        .build()?;

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(12))
        .user_agent("DiscordQuestStudio-Rust")
        .build()?;

    // 1. Check redirect location of /releases/latest (avoids GitHub API 403 rate limits)
    if let Ok(resp) = no_redirect.get(GITHUB_RELEASES_PAGE).send().await {
        if let Some(loc) = resp.headers().get("location").and_then(|v| v.to_str().ok()) {
            if let Some(tag) = extract_tag_from_url(loc) {
                let html_url = if loc.starts_with("http") {
                    loc.to_string()
                } else {
                    format!("https://github.com{loc}")
                };
                let exe_url = Some(format!(
                    "{GITHUB_REPO_URL}/releases/download/{tag}/discord-quest-completer.exe"
                ));
                return Ok(ReleaseInfo {
                    tag,
                    html_url,
                    exe_url,
                });
            }
        }
    }

    // 2. Atom feed fallback
    if let Ok(resp) = client.get(GITHUB_RELEASES_ATOM).send().await {
        if resp.status().is_success() {
            if let Ok(xml) = resp.text().await {
                if let Some(tag) = extract_tag_from_atom(&xml) {
                    let html_url = format!("{GITHUB_REPO_URL}/releases/tag/{tag}");
                    let exe_url = Some(format!(
                        "{GITHUB_REPO_URL}/releases/download/{tag}/discord-quest-completer.exe"
                    ));
                    return Ok(ReleaseInfo {
                        tag,
                        html_url,
                        exe_url,
                    });
                }
            }
        }
    }

    // 3. GitHub REST API fallback
    let json_text = client.get(GITHUB_LATEST_API).send().await?.text().await?;
    let val: Value = serde_json::from_str(&json_text)?;
    let tag = val["tag_name"]
        .as_str()
        .ok_or_else(|| anyhow::anyhow!("Missing tag_name in GitHub release response"))?
        .to_string();
    let html_url = val["html_url"]
        .as_str()
        .unwrap_or(GITHUB_RELEASES_PAGE)
        .to_string();

    let mut exe_url = None;
    if let Some(assets) = val["assets"].as_array() {
        for a in assets {
            let name = a["name"].as_str().unwrap_or("");
            if name.eq_ignore_ascii_case("discord-quest-completer.exe")
                || name.to_ascii_lowercase().ends_with(".exe")
            {
                if let Some(dl) = a["browser_download_url"].as_str() {
                    exe_url = Some(dl.to_string());
                    if name.eq_ignore_ascii_case("discord-quest-completer.exe") {
                        break;
                    }
                }
            }
        }
    }

    Ok(ReleaseInfo {
        tag,
        html_url,
        exe_url,
    })
}

pub fn is_newer_version(latest_tag: &str, current_version: &str) -> bool {
    parse_version_tuple(latest_tag) > parse_version_tuple(current_version)
}

pub fn parse_version_tuple(raw: &str) -> (u64, u64, u64) {
    let cleaned = raw.trim().trim_start_matches(['v', 'V']);
    let core = cleaned.split(['-', '+']).next().unwrap_or(cleaned);
    let mut parts = core.split('.').map(|p| p.parse::<u64>().unwrap_or(0));
    (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    )
}

fn extract_tag_from_url(url: &str) -> Option<String> {
    let idx = url.find("/releases/tag/")?;
    let rest = &url[idx + "/releases/tag/".len()..];
    let tag = rest.split(['?', '#', '/']).next()?.trim();
    if tag.is_empty() {
        None
    } else {
        Some(tag.to_string())
    }
}

fn extract_tag_from_atom(xml: &str) -> Option<String> {
    let idx = xml.find("/releases/tag/")?;
    let rest = &xml[idx + "/releases/tag/".len()..];
    let tag = rest.split(['"', '\'', '<', '?', '#']).next()?.trim();
    if tag.is_empty() {
        None
    } else {
        Some(tag.to_string())
    }
}

/// Downloads the updated `.exe`, verifies the PE `MZ` header, stages `.exe.new`,
/// spawns a background cmd swap script, and returns `Ok(())` so the caller can exit cleanly.
pub async fn download_and_stage_update(exe_url: &str) -> anyhow::Result<()> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(90))
        .user_agent("DiscordQuestStudio-Rust")
        .build()?;

    let resp = client.get(exe_url).send().await?;
    if !resp.status().is_success() {
        anyhow::bail!("GitHub download returned HTTP {}", resp.status());
    }
    let bytes = resp.bytes().await?;
    if bytes.len() < 100_000 || bytes[0] != b'M' || bytes[1] != b'Z' {
        anyhow::bail!("Downloaded file is not a valid Windows executable");
    }

    let current_exe = std::env::current_exe()?;
    let staged_exe = current_exe.with_extension("exe.new");
    fs::write(&staged_exe, &bytes)?;

    let cur_str = current_exe.display().to_string();
    let stg_str = staged_exe.display().to_string();
    let script = format!(
        "timeout /t 2 /nobreak >nul & move /y \"{stg_str}\" \"{cur_str}\" >nul & start \"\" \"{cur_str}\""
    );

    Command::new("cmd")
        .args(["/C", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()?;

    Ok(())
}

pub fn open_url_in_browser_or_discord(target: &str) {
    let _ = Command::new("cmd")
        .args(["/C", "start", "", target])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_semver_tags_correctly() {
        assert!(is_newer_version("v4.1.0", "4.0.0"));
        assert!(is_newer_version("4.0.1", "4.0.0"));
        assert!(!is_newer_version("v3.11.3", "4.0.0"));
        assert!(!is_newer_version("v4.0.0", "4.0.0"));
    }

    #[test]
    fn extracts_tags_from_redirect_and_atom() {
        assert_eq!(
            extract_tag_from_url(
                "https://github.com/thenudasahas2008/DiscordAllQuestCompleter/releases/tag/v4.1.0"
            ),
            Some("v4.1.0".to_string())
        );
        let atom = r#"<entry><link rel="alternate" href="https://github.com/thenudasahas2008/DiscordAllQuestCompleter/releases/tag/v4.2.1"/></entry>"#;
        assert_eq!(extract_tag_from_atom(atom), Some("v4.2.1".to_string()));
    }
}
