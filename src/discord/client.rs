use crate::discord::headers::{build_api_headers, SuperProperties};
use crate::discord::models::{
    GuildChannel, GuildSummary, HeartbeatPayload, PrivateChannel, ProgressResponse,
    PublicApplication, Quest, UserProfile, UserStatus,
};
use reqwest::{Client, Method, StatusCode};
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::Value;
use std::time::Duration;
use thiserror::Error;
use tracing::{debug, warn};

const API_BASE: &str = "https://discord.com/api/v9";
const MAX_RATE_LIMIT_RETRIES: usize = 5;

#[derive(Debug, Error)]
pub enum DiscordApiError {
    #[error("Unauthorized (401): Discord token is invalid or expired.")]
    Unauthorized,

    #[error("CAPTCHA verification required by Discord: {message}")]
    CaptchaRequired { message: String },

    #[error("Rate limited by Discord (retry after {retry_after:.1}s)")]
    RateLimited { retry_after: f64 },

    #[error("Discord API error ({status}): {message}")]
    Api {
        status: u16,
        code: Option<u64>,
        message: String,
    },

    #[error("HTTP request failed: {0}")]
    Http(#[from] reqwest::Error),

    #[error("Failed to parse Discord API response: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Clone)]
pub struct DiscordClient {
    http: Client,
}

impl DiscordClient {
    pub fn new(token: &str, super_props: SuperProperties) -> anyhow::Result<Self> {
        let headers = build_api_headers(token, &super_props)?;
        let http = Client::builder()
            .default_headers(headers)
            .timeout(Duration::from_secs(20))
            .build()?;

        Ok(Self { http })
    }

    async fn request_json<B, R>(
        &self,
        method: Method,
        path: &str,
        body: Option<&B>,
    ) -> Result<R, DiscordApiError>
    where
        B: Serialize + ?Sized,
        R: DeserializeOwned,
    {
        let url = format!("{API_BASE}{path}");

        for attempt in 0..=MAX_RATE_LIMIT_RETRIES {
            let mut req = self.http.request(method.clone(), &url);
            if let Some(b) = body {
                req = req.json(b);
            }

            let resp = req.send().await?;
            let status = resp.status();
            let retry_header = resp
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.parse::<f64>().ok());

            let text = resp.text().await?;
            debug!(%method, %path, %status, "Discord API response");

            if status == StatusCode::UNAUTHORIZED {
                return Err(DiscordApiError::Unauthorized);
            }

            if status == StatusCode::TOO_MANY_REQUESTS {
                let parsed: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
                let retry_after = parsed
                    .get("retry_after")
                    .and_then(|v| v.as_f64())
                    .or(retry_header)
                    .unwrap_or(5.0)
                    .clamp(1.0, 120.0);

                if attempt < MAX_RATE_LIMIT_RETRIES {
                    warn!(retry_after, %path, "Rate limited by Discord; sleeping before retry");
                    tokio::time::sleep(Duration::from_secs_f64(retry_after)).await;
                    continue;
                }
                return Err(DiscordApiError::RateLimited { retry_after });
            }

            if !status.is_success() {
                let parsed: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
                let message = parsed
                    .get("message")
                    .and_then(|v| v.as_str())
                    .unwrap_or(&text)
                    .to_string();
                let code = parsed.get("code").and_then(|v| v.as_u64());

                let has_captcha = parsed.get("captcha_key").is_some()
                    || parsed.get("captcha_sitekey").is_some()
                    || message.to_ascii_lowercase().contains("captcha");

                if has_captcha {
                    return Err(DiscordApiError::CaptchaRequired { message });
                }

                return Err(DiscordApiError::Api {
                    status: status.as_u16(),
                    code,
                    message,
                });
            }

            if text.trim().is_empty() {
                return Ok(serde_json::from_str("null")?);
            }
            return Ok(serde_json::from_str(&text)?);
        }

        Err(DiscordApiError::RateLimited { retry_after: 5.0 })
    }

    pub async fn get_current_user(&self) -> Result<UserProfile, DiscordApiError> {
        self.request_json::<(), UserProfile>(Method::GET, "/users/@me", None)
            .await
    }

    pub async fn get_quests(&self) -> Result<(Vec<Quest>, Vec<String>), DiscordApiError> {
        let mut quests = Vec::new();
        let mut parse_warnings = Vec::new();
        let mut seen_ids = std::collections::HashSet::new();

        let resp: Value = self
            .request_json::<(), Value>(Method::GET, "/quests/@me", None)
            .await?;

        if let Some(arr) = resp.get("quests").and_then(|v| v.as_array()) {
            for item in arr {
                let qid = item
                    .get("id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("unknown")
                    .to_string();
                match serde_json::from_value::<Quest>(item.clone()) {
                    Ok(q) => {
                        if seen_ids.insert(q.id.clone()) {
                            quests.push(q);
                        }
                    }
                    Err(e) => {
                        parse_warnings.push(format!("Skipped quest {qid}: {e}"));
                    }
                }
            }
        }

        // Also fetch claimed quests from /quests/@me/claimed so the Claimed tab is populated
        if let Ok(claimed_resp) = self
            .request_json::<(), Value>(Method::GET, "/quests/@me/claimed", None)
            .await
        {
            if let Some(arr) = claimed_resp.get("quests").and_then(|v| v.as_array()) {
                for item in arr {
                    if let Ok(q) = serde_json::from_value::<Quest>(item.clone()) {
                        if seen_ids.insert(q.id.clone()) {
                            quests.push(q);
                        }
                    }
                }
            }
        }

        Ok((quests, parse_warnings))
    }

    pub async fn enroll_quest(
        &self,
        quest_id: &str,
        traffic_metadata_sealed: Option<&str>,
    ) -> Result<Option<UserStatus>, DiscordApiError> {
        let body = serde_json::json!({
            "location": 11,
            "is_targeted": false,
            "metadata_raw": null,
            "metadata_sealed": null,
            "traffic_metadata_sealed": traffic_metadata_sealed
        });
        let path = format!("/quests/{quest_id}/enroll");
        let resp: Value = self.request_json(Method::POST, &path, Some(&body)).await?;
        if let Some(us) = resp.get("user_status").cloned().or_else(|| {
            if resp.get("enrolled_at").is_some() {
                Some(resp.clone())
            } else {
                None
            }
        }) {
            return Ok(serde_json::from_value(us).ok());
        }
        Ok(None)
    }

    pub async fn send_video_progress(
        &self,
        quest_id: &str,
        timestamp: f64,
    ) -> Result<ProgressResponse, DiscordApiError> {
        let body = serde_json::json!({ "timestamp": timestamp });
        let path = format!("/quests/{quest_id}/video-progress");
        let resp: Option<ProgressResponse> =
            self.request_json(Method::POST, &path, Some(&body)).await?;
        Ok(resp.unwrap_or_default())
    }

    pub async fn send_heartbeat(
        &self,
        quest_id: &str,
        payload: &HeartbeatPayload,
    ) -> Result<ProgressResponse, DiscordApiError> {
        let path = format!("/quests/{quest_id}/heartbeat");
        let resp: Option<ProgressResponse> =
            self.request_json(Method::POST, &path, Some(payload)).await?;
        Ok(resp.unwrap_or_default())
    }

    pub async fn claim_reward(
        &self,
        quest_id: &str,
        platform: i64,
        traffic_metadata_sealed: Option<&str>,
    ) -> Result<Option<String>, DiscordApiError> {
        let body = serde_json::json!({
            "platform": platform,
            "location": 11,
            "is_targeted": false,
            "metadata_sealed": null,
            "traffic_metadata_sealed": traffic_metadata_sealed
        });
        let path = format!("/quests/{quest_id}/claim-reward");
        let resp: Value = self.request_json(Method::POST, &path, Some(&body)).await?;

        if let Some(errors) = resp.get("errors").and_then(|e| e.as_array()) {
            if let Some(first) = errors.first() {
                let msg = first
                    .get("message")
                    .and_then(|m| m.as_str())
                    .map(str::to_string)
                    .unwrap_or_else(|| first.to_string());
                return Err(DiscordApiError::Api {
                    status: 400,
                    code: None,
                    message: msg,
                });
            }
        }

        let claimed_at = resp
            .get("claimed_at")
            .and_then(|v| v.as_str())
            .or_else(|| {
                resp.get("user_status")
                    .and_then(|u| u.get("claimed_at"))
                    .and_then(|v| v.as_str())
            })
            .map(str::to_string);

        Ok(claimed_at)
    }

    pub async fn get_application_metadata(&self, application_id: &str) -> Option<(String, Option<String>)> {
        let path = format!("/applications/public?application_ids={application_id}");
        let apps: Vec<PublicApplication> = self
            .request_json::<(), Vec<PublicApplication>>(Method::GET, &path, None)
            .await
            .ok()?;
        let app = apps.into_iter().next()?;
        let exe_name = app
            .executables
            .into_iter()
            .find(|e| e.os.as_deref() == Some("win32"))
            .and_then(|e| e.name)
            .map(|n| n.replace('>', ""));
        let exe_path = exe_name.map(|exe| {
            format!(
                "c:/program files/{}/{}",
                app.name.to_ascii_lowercase(),
                exe.to_ascii_lowercase()
            )
        });
        Some((app.name, exe_path))
    }

    /// Resolves a private DM channel ID or guild voice channel ID for PLAY_ACTIVITY heartbeats.
    pub async fn find_activity_channel_id(&self) -> Option<String> {
        if let Ok(dms) = self
            .request_json::<(), Vec<PrivateChannel>>(Method::GET, "/users/@me/channels", None)
            .await
        {
            if let Some(dm) = dms.first() {
                return Some(dm.id.clone());
            }
        }

        if let Ok(guilds) = self
            .request_json::<(), Vec<GuildSummary>>(Method::GET, "/users/@me/guilds", None)
            .await
        {
            for guild in guilds.into_iter().take(10) {
                let path = format!("/guilds/{}/channels", guild.id);
                if let Ok(channels) = self
                    .request_json::<(), Vec<GuildChannel>>(Method::GET, &path, None)
                    .await
                {
                    // type 2 = GUILD_VOICE, type 13 = GUILD_STAGE_VOICE
                    if let Some(vc) = channels.into_iter().find(|c| c.channel_type == 2) {
                        return Some(vc.id);
                    }
                }
            }
        }

        None
    }
}
