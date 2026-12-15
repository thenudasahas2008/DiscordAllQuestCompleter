use crate::discord::headers::SuperProperties;
use chrono::Utc;
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, oneshot, RwLock};
use tokio_tungstenite::{connect_async, tungstenite::Message};
use tracing::{debug, info, warn};

const GATEWAY_URL: &str = "wss://gateway.discord.gg/?v=9&encoding=json";

#[derive(Debug, Clone, Default)]
pub struct GatewaySnapshot {
    pub user_id: Option<String>,
    pub fallback_channel_id: Option<String>,
    pub active_voice_guild_id: Option<String>,
    pub active_voice_channel_id: Option<String>,
}

impl GatewaySnapshot {
    pub fn active_stream_key(&self) -> Option<String> {
        let user_id = self.user_id.as_deref()?;
        if let (Some(guild_id), Some(channel_id)) = (
            self.active_voice_guild_id.as_deref(),
            self.active_voice_channel_id.as_deref(),
        ) {
            return Some(format!("guild:{guild_id}:{channel_id}:{user_id}"));
        }
        if let Some(channel_id) = self.active_voice_channel_id.as_deref() {
            return Some(format!("call:{channel_id}:{user_id}"));
        }
        None
    }
}

#[derive(Debug)]
enum GatewayCmd {
    SetPresence { app_id: String, app_name: String },
    RemovePresence { app_id: String },
    ClearPresence,
    ClearAndShutdown(oneshot::Sender<()>),
}

#[derive(Clone)]
pub struct GatewayHandle {
    tx: mpsc::UnboundedSender<GatewayCmd>,
    snapshot: Arc<RwLock<GatewaySnapshot>>,
}

impl GatewayHandle {
    pub async fn connect(token: &str, props: &SuperProperties) -> anyhow::Result<Self> {
        let (ws_stream, _) = connect_async(GATEWAY_URL).await?;
        let (mut write, mut read) = ws_stream.split();

        // Wait for OP 10 Hello
        let hello_interval_ms = loop {
            match tokio::time::timeout(Duration::from_secs(10), read.next()).await {
                Ok(Some(Ok(Message::Text(text)))) => {
                    let v: Value = serde_json::from_str(&text)?;
                    if v.get("op").and_then(|o| o.as_u64()) == Some(10) {
                        let interval = v["d"]["heartbeat_interval"].as_u64().unwrap_or(41250);
                        break interval;
                    }
                }
                Ok(Some(Ok(_))) => continue,
                Ok(Some(Err(e))) => return Err(e.into()),
                Ok(None) => anyhow::bail!("Gateway closed before Hello"),
                Err(_) => anyhow::bail!("Timed out waiting for Gateway Hello"),
            }
        };

        // Send OP 2 Identify as Discord Desktop Client
        let identify = json!({
            "op": 2,
            "d": {
                "token": token,
                "capabilities": 30717,
                "properties": {
                    "os": props.os,
                    "browser": props.browser,
                    "device": "",
                    "system_locale": props.system_locale,
                    "browser_user_agent": props.browser_user_agent,
                    "browser_version": props.browser_version,
                    "os_version": props.os_version,
                    "release_channel": props.release_channel,
                    "client_build_number": props.client_build_number,
                    "client_event_source": null
                },
                "presence": {
                    "status": "online",
                    "since": 0,
                    "activities": [],
                    "afk": false
                },
                "compress": false,
                "client_state": {
                    "guild_versions": {}
                }
            }
        });
        write.send(Message::Text(identify.to_string())).await?;

        let snapshot = Arc::new(RwLock::new(GatewaySnapshot::default()));
        let snapshot_clone = Arc::clone(&snapshot);
        let seq = Arc::new(AtomicI64::new(-1));
        let seq_clone = Arc::clone(&seq);

        let (cmd_tx, mut cmd_rx) = mpsc::unbounded_channel::<GatewayCmd>();
        let (ready_tx, ready_rx) = oneshot::channel::<()>();
        let mut ready_tx_opt = Some(ready_tx);

        tokio::spawn(async move {
            let mut hb_ticker = tokio::time::interval(Duration::from_millis(hello_interval_ms));
            hb_ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            // Consume immediate first tick
            hb_ticker.tick().await;
            let mut active_games: HashMap<String, (String, i64)> = HashMap::new();

            loop {
                tokio::select! {
                    _ = hb_ticker.tick() => {
                        let s = seq_clone.load(Ordering::Relaxed);
                        let d_val = if s >= 0 { json!(s) } else { Value::Null };
                        let hb = json!({ "op": 1, "d": d_val });
                        if let Err(e) = write.send(Message::Text(hb.to_string())).await {
                            debug!("Gateway heartbeat send failed: {e}");
                            break;
                        }
                    }
                    Some(cmd) = cmd_rx.recv() => {
                        match cmd {
                            GatewayCmd::SetPresence { app_id, app_name } => {
                                let now_ms = Utc::now().timestamp_millis();
                                active_games.entry(app_id).or_insert((app_name, now_ms));
                                if let Err(e) = send_presence_update(&mut write, &active_games).await {
                                    warn!("Failed to update Gateway presence: {e}");
                                    break;
                                }
                            }
                            GatewayCmd::RemovePresence { app_id } => {
                                active_games.remove(&app_id);
                                if let Err(e) = send_presence_update(&mut write, &active_games).await {
                                    debug!("Failed to remove Gateway presence: {e}");
                                }
                            }
                            GatewayCmd::ClearPresence => {
                                active_games.clear();
                                let _ = send_presence_update(&mut write, &active_games).await;
                                let _ = write.flush().await;
                            }
                            GatewayCmd::ClearAndShutdown(ack) => {
                                active_games.clear();
                                let _ = send_presence_update(&mut write, &active_games).await;
                                let _ = write.flush().await;
                                let _ = write.close().await;
                                let _ = ack.send(());
                                break;
                            }
                        }
                    }
                    incoming = read.next() => {
                        match incoming {
                            Some(Ok(Message::Text(text))) => {
                                if let Ok(v) = serde_json::from_str::<Value>(&text) {
                                    if let Some(s) = v.get("s").and_then(|x| x.as_i64()) {
                                        seq_clone.store(s, Ordering::Relaxed);
                                    }
                                    let op = v.get("op").and_then(|x| x.as_u64()).unwrap_or(99);
                                    if op == 1 {
                                        let s = seq_clone.load(Ordering::Relaxed);
                                        let d_val = if s >= 0 { json!(s) } else { Value::Null };
                                        let _ = write.send(Message::Text(json!({"op": 1, "d": d_val}).to_string())).await;
                                    } else if op == 0 {
                                        let evt = v.get("t").and_then(|x| x.as_str()).unwrap_or("");
                                        if evt == "READY" {
                                            update_from_ready(&snapshot_clone, &v["d"]).await;
                                            if let Some(tx) = ready_tx_opt.take() {
                                                let _ = tx.send(());
                                            }
                                        } else if evt == "VOICE_STATE_UPDATE" {
                                            update_from_voice_state(&snapshot_clone, &v["d"]).await;
                                        }
                                    } else if op == 7 || op == 9 {
                                        debug!(op, "Gateway requested reconnect or invalidated session");
                                        break;
                                    }
                                }
                            }
                            Some(Ok(Message::Close(_))) | None => break,
                            Some(Ok(_)) => {}
                            Some(Err(e)) => {
                                debug!("Gateway read error: {e}");
                                break;
                            }
                        }
                    }
                }
            }
        });

        // Wait briefly for READY so we get user_id & channels if available
        let _ = tokio::time::timeout(Duration::from_secs(6), ready_rx).await;
        info!("Connected to Discord Desktop Gateway");

        Ok(Self {
            tx: cmd_tx,
            snapshot,
        })
    }

    pub fn set_game_presence(&self, app_id: &str, app_name: &str) {
        let _ = self.tx.send(GatewayCmd::SetPresence {
            app_id: app_id.to_string(),
            app_name: app_name.to_string(),
        });
    }

    pub fn remove_game_presence(&self, app_id: &str) {
        let _ = self.tx.send(GatewayCmd::RemovePresence {
            app_id: app_id.to_string(),
        });
    }

    pub fn clear_presence(&self) {
        let _ = self.tx.send(GatewayCmd::ClearPresence);
    }

    pub async fn snapshot(&self) -> GatewaySnapshot {
        self.snapshot.read().await.clone()
    }

    pub async fn close_cleanly(&self) {
        let (ack_tx, ack_rx) = oneshot::channel();
        if self.tx.send(GatewayCmd::ClearAndShutdown(ack_tx)).is_ok() {
            let _ = tokio::time::timeout(Duration::from_millis(800), ack_rx).await;
        }
    }
}

async fn send_presence_update<S>(
    write: &mut S,
    active_games: &HashMap<String, (String, i64)>,
) -> Result<(), tokio_tungstenite::tungstenite::Error>
where
    S: futures_util::Sink<Message, Error = tokio_tungstenite::tungstenite::Error> + Unpin,
{
    let activities: Vec<Value> = active_games
        .iter()
        .map(|(app_id, (app_name, start_ms))| {
            json!({
                "name": app_name,
                "type": 0,
                "application_id": app_id,
                "timestamps": { "start": start_ms }
            })
        })
        .collect();
    let since = active_games
        .values()
        .map(|(_, start)| *start)
        .min();

    let payload = json!({
        "op": 3,
        "d": {
            "since": since,
            "activities": activities,
            "status": "online",
            "afk": false
        }
    });
    write.send(Message::Text(payload.to_string())).await
}

async fn update_from_ready(snapshot: &RwLock<GatewaySnapshot>, d: &Value) {
    let mut guard = snapshot.write().await;
    let user_id = d["user"]["id"].as_str().map(str::to_string);
    guard.user_id = user_id.clone();

    if let Some(dms) = d["private_channels"].as_array() {
        if let Some(first_dm) = dms.first().and_then(|c| c["id"].as_str()) {
            guard.fallback_channel_id = Some(first_dm.to_string());
        }
    }

    if let Some(guilds) = d["guilds"].as_array() {
        for g in guilds {
            if guard.fallback_channel_id.is_none() {
                if let Some(channels) = g["channels"].as_array() {
                    if let Some(vc) = channels.iter().find(|c| c["type"].as_i64() == Some(2)) {
                        if let Some(cid) = vc["id"].as_str() {
                            guard.fallback_channel_id = Some(cid.to_string());
                        }
                    }
                }
            }
            if let (Some(uid), Some(voice_states)) =
                (user_id.as_deref(), g["voice_states"].as_array())
            {
                if let Some(vs) = voice_states
                    .iter()
                    .find(|vs| vs["user_id"].as_str() == Some(uid))
                {
                    guard.active_voice_guild_id = g["id"].as_str().map(str::to_string);
                    guard.active_voice_channel_id = vs["channel_id"].as_str().map(str::to_string);
                }
            }
        }
    }
}

async fn update_from_voice_state(snapshot: &RwLock<GatewaySnapshot>, d: &Value) {
    let mut guard = snapshot.write().await;
    if guard.user_id.as_deref() == d["user_id"].as_str() {
        guard.active_voice_guild_id = d["guild_id"].as_str().map(str::to_string);
        guard.active_voice_channel_id = d["channel_id"].as_str().map(str::to_string);
    }
}
