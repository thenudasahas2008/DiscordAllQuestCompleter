use crate::discord::client::{DiscordApiError, DiscordClient};
use crate::discord::gateway::GatewayHandle;
use crate::discord::headers::{
    fetch_latest_build_number, SuperProperties, DEFAULT_BUILD_NUMBER,
};
use crate::discord::models::{
    parse_iso_datetime, HeartbeatPayload, NormalizedQuest, TaskType, UserProfile,
};
use crate::session::{
    clear_saved_session, discover_discord_tokens, load_preferences, load_saved_session,
    patch_discord_devtools_settings, save_preferences, save_session, session_file_path,
};
use crate::updater::{
    check_latest_release, download_and_stage_update, is_newer_version, APP_VERSION,
};
use chrono::{DateTime, Local, Utc};
use eframe::egui;
use futures_util::future::join_all;
use rand::Rng;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{mpsc, watch};

const MAX_LOG_ENTRIES: usize = 300;
const HEARTBEAT_INTERVAL_SECS: u64 = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionState {
    Connecting,
    Connected,
    NeedsLogin,
    Error,
}

#[derive(Debug, Clone)]
pub struct AvatarPixels {
    pub cache_key: String,
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogLevel {
    Info,
    Success,
    Warn,
    Error,
}

#[derive(Debug, Clone)]
pub struct LogEntry {
    pub timestamp: String,
    pub tag: String,
    pub message: String,
    pub level: LogLevel,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateStatus {
    Idle,
    Checking,
    UpToDate(String),
    Available {
        tag: String,
        html_url: String,
        exe_url: Option<String>,
    },
    Downloading(String),
    ReadyToRestart,
    Error(String),
}

#[derive(Debug, Clone)]
pub struct EngineOptions {
    pub auto_enroll: bool,
    pub concurrent_mode: bool,
    pub auto_claim: bool,
    pub auto_start: bool,
}

impl Default for EngineOptions {
    fn default() -> Self {
        Self {
            auto_enroll: true,
            concurrent_mode: false,
            auto_claim: true,
            auto_start: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SharedAppState {
    pub connection: ConnectionState,
    pub status_detail: String,
    pub gateway_connected: bool,
    pub user: Option<UserProfile>,
    pub avatar: Option<AvatarPixels>,
    pub token_source: Option<String>,
    pub session_path_hint: String,
    pub build_number: u64,
    pub quests: Vec<NormalizedQuest>,
    pub active_quest_ids: HashSet<String>,
    pub manual_claim_ids: HashSet<String>,
    pub live_seconds_done: HashMap<String, u64>,
    pub running_batch: bool,
    pub options: EngineOptions,
    pub update_status: UpdateStatus,
    pub logs: VecDeque<LogEntry>,
    pub discovery_notes: Vec<String>,
    pub devtools_notes: Vec<String>,
}

impl Default for SharedAppState {
    fn default() -> Self {
        let session_path_hint = session_file_path()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| "%LOCALAPPDATA%\\DiscordQuestCompleter\\session.json".to_string());
        let prefs = load_preferences();
        Self {
            connection: ConnectionState::Connecting,
            status_detail: "Connecting...".to_string(),
            gateway_connected: false,
            user: None,
            avatar: None,
            token_source: None,
            session_path_hint,
            build_number: DEFAULT_BUILD_NUMBER,
            quests: Vec::new(),
            active_quest_ids: HashSet::new(),
            manual_claim_ids: HashSet::new(),
            live_seconds_done: HashMap::new(),
            running_batch: false,
            options: EngineOptions {
                auto_enroll: prefs.auto_enroll,
                concurrent_mode: prefs.concurrent_mode,
                auto_claim: prefs.auto_claim,
                auto_start: prefs.auto_start,
            },
            update_status: UpdateStatus::Idle,
            logs: VecDeque::with_capacity(MAX_LOG_ENTRIES),
            discovery_notes: Vec::new(),
            devtools_notes: Vec::new(),
        }
    }
}

#[derive(Debug)]
pub enum EngineCmd {
    Bootstrap,
    RefreshQuests,
    StartAll,
    StartSingle(String),
    SkipQuest(String),
    StopAll,
    ClaimQuest(String),
    ClaimAllReady,
    RediscoverSession,
    ManualToken(String),
    UpdateOptions(EngineOptions),
    SyncBuildNumber(u64),
    CheckUpdates(bool),
    InstallUpdate,
    Shutdown,
}

#[derive(Clone)]
pub struct EngineHandle {
    tx: mpsc::UnboundedSender<EngineCmd>,
    pub state: Arc<Mutex<SharedAppState>>,
}

impl EngineHandle {
    pub fn spawn(rt: &tokio::runtime::Runtime, ctx: egui::Context) -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        let tx_clone = tx.clone();
        let state = Arc::new(Mutex::new(SharedAppState::default()));
        let state_clone = Arc::clone(&state);

        rt.spawn(async move {
            engine_loop(rx, state_clone, ctx, tx_clone).await;
        });

        let handle = Self { tx, state };
        handle.send(EngineCmd::Bootstrap);
        handle.send(EngineCmd::CheckUpdates(true));
        handle
    }

    pub fn send(&self, cmd: EngineCmd) {
        let _ = self.tx.send(cmd);
    }
}

struct ActiveContext {
    token: String,
    client: DiscordClient,
    gateway: Option<GatewayHandle>,
    super_props: SuperProperties,
}

async fn engine_loop(
    mut rx: mpsc::UnboundedReceiver<EngineCmd>,
    shared: Arc<Mutex<SharedAppState>>,
    ctx: egui::Context,
    self_tx: mpsc::UnboundedSender<EngineCmd>,
) {
    let mut active: Option<ActiveContext> = None;
    let mut batch_cancel_tx: Option<watch::Sender<bool>> = None;
    let mut quest_cancels: Arc<Mutex<HashMap<String, watch::Sender<bool>>>> =
        Arc::new(Mutex::new(HashMap::new()));
    let mut attempted_auto_claims: HashSet<String> = HashSet::new();

    while let Some(cmd) = rx.recv().await {
        match cmd {
            EngineCmd::Shutdown => {
                stop_all_tasks(&mut batch_cancel_tx, &quest_cancels);
                if let Some(act) = active.take() {
                    if let Some(gw) = act.gateway {
                        gw.clear_presence();
                        gw.shutdown();
                    }
                }
                break;
            }
            EngineCmd::CheckUpdates(silent) => {
                let sh = Arc::clone(&shared);
                let c = ctx.clone();
                tokio::spawn(async move {
                    if !silent {
                        if let Ok(mut st) = sh.lock() {
                            st.update_status = UpdateStatus::Checking;
                        }
                        c.request_repaint();
                    }
                    match check_latest_release().await {
                        Ok(info) => {
                            if is_newer_version(&info.tag, APP_VERSION) {
                                push_log(
                                    &sh,
                                    &c,
                                    "UPDATE",
                                    &format!("New release available on GitHub: {} (current v{APP_VERSION})", info.tag),
                                    LogLevel::Success,
                                );
                                if let Ok(mut st) = sh.lock() {
                                    st.update_status = UpdateStatus::Available {
                                        tag: info.tag,
                                        html_url: info.html_url,
                                        exe_url: info.exe_url,
                                    };
                                }
                            } else {
                                if !silent {
                                    push_log(
                                        &sh,
                                        &c,
                                        "UPDATE",
                                        &format!("You are up to date (v{APP_VERSION})."),
                                        LogLevel::Info,
                                    );
                                }
                                if let Ok(mut st) = sh.lock() {
                                    st.update_status = UpdateStatus::UpToDate(APP_VERSION.to_string());
                                }
                            }
                        }
                        Err(e) => {
                            if !silent {
                                push_log(
                                    &sh,
                                    &c,
                                    "UPDATE",
                                    &format!("Update check failed: {e}"),
                                    LogLevel::Warn,
                                );
                            }
                            if let Ok(mut st) = sh.lock() {
                                st.update_status = UpdateStatus::Error(e.to_string());
                            }
                        }
                    }
                    c.request_repaint();
                });
            }
            EngineCmd::InstallUpdate => {
                let target_opt = shared.lock().ok().and_then(|st| match &st.update_status {
                    UpdateStatus::Available { tag, exe_url, .. } => {
                        exe_url.clone().map(|u| (tag.clone(), u))
                    }
                    _ => None,
                });
                if let Some((tag, exe_url)) = target_opt {
                    let sh = Arc::clone(&shared);
                    let c = ctx.clone();
                    tokio::spawn(async move {
                        if let Ok(mut st) = sh.lock() {
                            st.update_status = UpdateStatus::Downloading(tag.clone());
                        }
                        c.request_repaint();
                        push_log(
                            &sh,
                            &c,
                            "UPDATE",
                            &format!("Downloading {tag} from GitHub..."),
                            LogLevel::Info,
                        );
                        match download_and_stage_update(&exe_url).await {
                            Ok(()) => {
                                if let Ok(mut st) = sh.lock() {
                                    st.update_status = UpdateStatus::ReadyToRestart;
                                }
                                push_log(
                                    &sh,
                                    &c,
                                    "UPDATE",
                                    "Update staged; restarting Quest Studio...",
                                    LogLevel::Success,
                                );
                                c.request_repaint();
                                tokio::time::sleep(Duration::from_millis(600)).await;
                                std::process::exit(0);
                            }
                            Err(e) => {
                                if let Ok(mut st) = sh.lock() {
                                    st.update_status = UpdateStatus::Error(e.to_string());
                                }
                                push_log(
                                    &sh,
                                    &c,
                                    "ERROR",
                                    &format!("Update download failed: {e}"),
                                    LogLevel::Error,
                                );
                                c.request_repaint();
                            }
                        }
                    });
                }
            }
            EngineCmd::UpdateOptions(opts) => {
                let mut prefs = load_preferences();
                prefs.auto_enroll = opts.auto_enroll;
                prefs.concurrent_mode = opts.concurrent_mode;
                prefs.auto_claim = opts.auto_claim;
                prefs.auto_start = opts.auto_start;
                save_preferences(&prefs);
                if let Ok(mut st) = shared.lock() {
                    st.options = opts;
                }
                ctx.request_repaint();
            }
            EngineCmd::SyncBuildNumber(new_num) => {
                if let Some(ref mut act) = active {
                    if act.super_props.client_build_number != new_num {
                        let updated_props = SuperProperties::desktop_default(new_num);
                        if let Ok(rebuilt) = DiscordClient::new(&act.token, updated_props.clone()) {
                            act.super_props = updated_props;
                            act.client = rebuilt;
                            if refresh_quests_inner(&act.client, &shared, &ctx).await {
                                let _ = self_tx.send(EngineCmd::RediscoverSession);
                            }
                        }
                    }
                }
            }
            EngineCmd::Bootstrap => {
                stop_all_tasks(&mut batch_cancel_tx, &quest_cancels);
                if let Some(act) = active.take() {
                    if let Some(gw) = act.gateway {
                        gw.clear_presence();
                        gw.shutdown();
                    }
                }
                active = bootstrap_session(&shared, &ctx, &self_tx, false).await;
                if let Some(ref act) = active {
                    if refresh_quests_inner(&act.client, &shared, &ctx).await {
                        let _ = self_tx.send(EngineCmd::RediscoverSession);
                    } else {
                        auto_claim_completed_if_enabled(
                            &act.client,
                            &shared,
                            &ctx,
                            &mut attempted_auto_claims,
                        )
                        .await;
                        let should_autostart =
                            shared.lock().map(|s| s.options.auto_start).unwrap_or(false);
                        if should_autostart {
                            let _ = self_tx.send(EngineCmd::StartAll);
                        }
                    }
                }
            }
            EngineCmd::RediscoverSession => {
                stop_all_tasks(&mut batch_cancel_tx, &quest_cancels);
                if let Some(act) = active.take() {
                    if let Some(gw) = act.gateway {
                        gw.clear_presence();
                        gw.shutdown();
                    }
                }
                attempted_auto_claims.clear();
                let _ = clear_saved_session();
                push_log(
                    &shared,
                    &ctx,
                    "SESSION",
                    "Cleared cached session.json; scanning Discord Desktop...",
                    LogLevel::Info,
                );
                active = bootstrap_session(&shared, &ctx, &self_tx, true).await;
                if let Some(ref act) = active {
                    if refresh_quests_inner(&act.client, &shared, &ctx).await {
                        let _ = self_tx.send(EngineCmd::RediscoverSession);
                    } else {
                        auto_claim_completed_if_enabled(
                            &act.client,
                            &shared,
                            &ctx,
                            &mut attempted_auto_claims,
                        )
                        .await;
                    }
                }
            }
            EngineCmd::ManualToken(token) => {
                stop_all_tasks(&mut batch_cancel_tx, &quest_cancels);
                if let Some(act) = active.take() {
                    if let Some(gw) = act.gateway {
                        gw.clear_presence();
                        gw.shutdown();
                    }
                }
                attempted_auto_claims.clear();
                let trimmed = token.trim().trim_matches('"').to_string();
                if trimmed.is_empty() {
                    push_log(&shared, &ctx, "AUTH", "Token cannot be empty.", LogLevel::Warn);
                    continue;
                }
                let build_num = shared
                    .lock()
                    .map(|s| s.build_number)
                    .unwrap_or(DEFAULT_BUILD_NUMBER);
                let props = SuperProperties::desktop_default(build_num);
                if let Some(act) =
                    try_connect_with_token(&trimmed, "Manual Token", props, &shared, &ctx).await
                {
                    active = Some(act);
                    if let Some(ref a) = active {
                        let _ = refresh_quests_inner(&a.client, &shared, &ctx).await;
                        auto_claim_completed_if_enabled(
                            &a.client,
                            &shared,
                            &ctx,
                            &mut attempted_auto_claims,
                        )
                        .await;
                    }
                }
            }
            EngineCmd::RefreshQuests => {
                if let Some(ref act) = active {
                    if refresh_quests_inner(&act.client, &shared, &ctx).await {
                        let _ = self_tx.send(EngineCmd::RediscoverSession);
                    } else {
                        auto_claim_completed_if_enabled(
                            &act.client,
                            &shared,
                            &ctx,
                            &mut attempted_auto_claims,
                        )
                        .await;
                    }
                }
            }
            EngineCmd::ClaimAllReady => {
                if let Some(ref act) = active {
                    let unclaimed: Vec<NormalizedQuest> = shared
                        .lock()
                        .map(|st| {
                            st.quests
                                .iter()
                                .filter(|q| {
                                    q.completed_at.is_some()
                                        && q.claimed_at.is_none()
                                        && !q.expired
                                })
                                .cloned()
                                .collect()
                        })
                        .unwrap_or_default();
                    if unclaimed.is_empty() {
                        push_log(&shared, &ctx, "CLAIM", "No unclaimed completed quests.", LogLevel::Info);
                    } else {
                        let client = act.client.clone();
                        let sh = Arc::clone(&shared);
                        let c = ctx.clone();
                        tokio::spawn(async move {
                            for uq in unclaimed {
                                try_claim_quest(&client, &uq, &sh, &c).await;
                            }
                            refresh_quests_inner(&client, &sh, &c).await;
                        });
                    }
                }
            }
            EngineCmd::ClaimQuest(quest_id) => {
                if let Some(ref act) = active {
                    let q_opt = shared
                        .lock()
                        .ok()
                        .and_then(|st| st.quests.iter().find(|q| q.id == quest_id).cloned());
                    if let Some(q) = q_opt {
                        let client = act.client.clone();
                        let sh = Arc::clone(&shared);
                        let c = ctx.clone();
                        tokio::spawn(async move {
                            try_claim_quest(&client, &q, &sh, &c).await;
                            refresh_quests_inner(&client, &sh, &c).await;
                        });
                    }
                }
            }
            EngineCmd::SkipQuest(quest_id) => {
                if let Ok(map) = quest_cancels.lock() {
                    if let Some(tx) = map.get(&quest_id) {
                        let _ = tx.send(true);
                        push_log(
                            &shared,
                            &ctx,
                            "SKIP",
                            &format!("Skipping quest {quest_id}..."),
                            LogLevel::Warn,
                        );
                    }
                }
            }
            EngineCmd::StopAll => {
                stop_all_tasks(&mut batch_cancel_tx, &quest_cancels);
                if let Some(ref act) = active {
                    if let Some(ref gw) = act.gateway {
                        gw.clear_presence();
                    }
                }
                if let Ok(mut st) = shared.lock() {
                    st.running_batch = false;
                    st.active_quest_ids.clear();
                }
                push_log(&shared, &ctx, "STOP", "Stopped active quest runner.", LogLevel::Warn);
            }
            EngineCmd::StartAll | EngineCmd::StartSingle(_) => {
                let is_running = shared.lock().map(|s| s.running_batch).unwrap_or(false);
                if is_running {
                    push_log(
                        &shared,
                        &ctx,
                        "QUEUE",
                        "Quest runner is already active.",
                        LogLevel::Warn,
                    );
                    continue;
                }
                let Some(ref act) = active else {
                    push_log(
                        &shared,
                        &ctx,
                        "ERROR",
                        "Not authenticated yet.",
                        LogLevel::Error,
                    );
                    continue;
                };

                let target_id = match cmd {
                    EngineCmd::StartSingle(id) => Some(id),
                    _ => None,
                };

                // Refresh quests before building queue
                refresh_quests_inner(&act.client, &shared, &ctx).await;

                let (quests_snapshot, opts) = {
                    let st = shared.lock().unwrap();
                    (st.quests.clone(), st.options.clone())
                };

                let mut queue: Vec<NormalizedQuest> = quests_snapshot
                    .into_iter()
                    .filter(|q| {
                        if q.completed_at.is_some() || q.claimed_at.is_some() || q.expired {
                            return false;
                        }
                        if !q.task_type.is_auto_completable() {
                            return false;
                        }
                        if let Some(ref tid) = target_id {
                            return &q.id == tid;
                        }
                        if !opts.auto_enroll && q.enrolled_at.is_none() {
                            return false;
                        }
                        true
                    })
                    .collect();

                queue.sort_by_key(|q| (q.task_type.execution_priority(), q.seconds_needed));

                // Auto-claim completed quests first when starting all
                if target_id.is_none() && opts.auto_claim {
                    let unclaimed: Vec<NormalizedQuest> = shared
                        .lock()
                        .map(|st| {
                            st.quests
                                .iter()
                                .filter(|q| {
                                    q.completed_at.is_some()
                                        && q.claimed_at.is_none()
                                        && !q.expired
                                })
                                .cloned()
                                .collect()
                        })
                        .unwrap_or_default();

                    for uq in unclaimed {
                        try_claim_quest(&act.client, &uq, &shared, &ctx).await;
                    }
                }

                if queue.is_empty() {
                    push_log(
                        &shared,
                        &ctx,
                        "IDLE",
                        "No eligible uncompleted quests in queue.",
                        LogLevel::Info,
                    );
                    continue;
                }

                let (b_tx, b_rx) = watch::channel(false);
                batch_cancel_tx = Some(b_tx);
                quest_cancels = Arc::new(Mutex::new(HashMap::new()));

                if let Ok(mut st) = shared.lock() {
                    st.running_batch = true;
                }
                ctx.request_repaint();

                let client = act.client.clone();
                let gateway = act.gateway.clone();
                let sh = Arc::clone(&shared);
                let c = ctx.clone();
                let q_cancels = Arc::clone(&quest_cancels);
                let concurrent = opts.concurrent_mode && target_id.is_none();

                push_log(
                    &sh,
                    &c,
                    "QUEUE",
                    &format!(
                        "Starting {} quest(s) in {} mode...",
                        queue.len(),
                        if concurrent { "concurrent" } else { "sequential" }
                    ),
                    LogLevel::Info,
                );

                tokio::spawn(async move {
                    if concurrent {
                        let futs = queue.into_iter().map(|q| {
                            let cl = client.clone();
                            let gw = gateway.clone();
                            let o = opts.clone();
                            let s = Arc::clone(&sh);
                            let cx = c.clone();
                            let brx = b_rx.clone();
                            let qc = Arc::clone(&q_cancels);
                            async move {
                                execute_single_quest(cl, gw, q, o, s, cx, brx, qc).await;
                            }
                        });
                        join_all(futs).await;
                    } else {
                        for q in queue {
                            if *b_rx.borrow() {
                                break;
                            }
                            execute_single_quest(
                                client.clone(),
                                gateway.clone(),
                                q,
                                opts.clone(),
                                Arc::clone(&sh),
                                c.clone(),
                                b_rx.clone(),
                                Arc::clone(&q_cancels),
                            )
                            .await;
                        }
                    }

                    if let Some(ref gw) = gateway {
                        gw.clear_presence();
                    }
                    if let Ok(mut st) = sh.lock() {
                        st.running_batch = false;
                        st.active_quest_ids.clear();
                    }
                    refresh_quests_inner(&client, &sh, &c).await;
                    push_log(&sh, &c, "DONE", "Quest queue finished.", LogLevel::Success);
                });
            }
        }
        let _ = &active.as_ref().map(|a| &a.super_props);
    }
}

fn stop_all_tasks(
    batch_cancel_tx: &mut Option<watch::Sender<bool>>,
    quest_cancels: &Arc<Mutex<HashMap<String, watch::Sender<bool>>>>,
) {
    if let Some(tx) = batch_cancel_tx.take() {
        let _ = tx.send(true);
    }
    if let Ok(map) = quest_cancels.lock() {
        for tx in map.values() {
            let _ = tx.send(true);
        }
    }
}

async fn resolve_build_number(shared: &Arc<Mutex<SharedAppState>>, ctx: &egui::Context) -> u64 {
    let probe = reqwest::Client::builder()
        .timeout(Duration::from_secs(14))
        .build();
    let num = match probe {
        Ok(http) => fetch_latest_build_number(&http)
            .await
            .unwrap_or(DEFAULT_BUILD_NUMBER),
        Err(_) => DEFAULT_BUILD_NUMBER,
    };
    if let Ok(mut st) = shared.lock() {
        st.build_number = num;
    }
    push_log(
        shared,
        ctx,
        "INIT",
        &format!("Synced Discord client build #{num}"),
        LogLevel::Info,
    );
    num
}

async fn bootstrap_session(
    shared: &Arc<Mutex<SharedAppState>>,
    ctx: &egui::Context,
    self_tx: &mpsc::UnboundedSender<EngineCmd>,
    force_rediscover: bool,
) -> Option<ActiveContext> {
    if let Ok(mut st) = shared.lock() {
        st.connection = ConnectionState::Connecting;
        st.status_detail = "Connecting...".to_string();
    }
    ctx.request_repaint();

    // Ensure Discord Desktop settings.json has DevTools enabled cleanly if missing
    let patched = patch_discord_devtools_settings();
    if !patched.is_empty() {
        push_log(
            shared,
            ctx,
            "SETTINGS",
            &format!(
                "Enabled DevTools flag in Discord settings.json: {}",
                patched.join(", ")
            ),
            LogLevel::Info,
        );
        if let Ok(mut st) = shared.lock() {
            st.devtools_notes = patched;
        }
    }

    // Sync client build number in the background and update active client if changed
    let sh_build = Arc::clone(shared);
    let ctx_build = ctx.clone();
    let tx_build = self_tx.clone();
    tokio::spawn(async move {
        if let Ok(num) = tokio::time::timeout(
            Duration::from_secs(15),
            resolve_build_number(&sh_build, &ctx_build),
        )
        .await
        {
            if num != DEFAULT_BUILD_NUMBER {
                let _ = tx_build.send(EngineCmd::SyncBuildNumber(num));
            }
        }
    });

    let current_build = shared
        .lock()
        .map(|s| s.build_number)
        .unwrap_or(DEFAULT_BUILD_NUMBER);
    let super_props = SuperProperties::desktop_default(current_build);

    // 1. Try existing encrypted session.json (without restarting Discord!)
    if !force_rediscover {
        match load_saved_session() {
            Ok(Some(saved)) => {
                if let Ok(mut st) = shared.lock() {
                    st.connection = ConnectionState::Connecting;
                    st.status_detail = "Connecting (verifying saved session)...".to_string();
                    st.user = Some(saved.user.clone());
                    st.token_source = Some(saved.source.clone());
                }
                ctx.request_repaint();

                if let Ok(client) = DiscordClient::new(&saved.token, super_props.clone()) {
                    match client.get_current_user().await {
                        Ok(fresh_user) => {
                            let _ = save_session(&saved.token, &fresh_user, &saved.source);
                            push_log(
                                shared,
                                ctx,
                                "SESSION",
                                &format!(
                                    "Loaded saved session for {} (no Discord restart needed)",
                                    fresh_user.display_name()
                                ),
                                LogLevel::Success,
                            );
                            return Some(
                                finalize_connected(
                                    client,
                                    &saved.token,
                                    fresh_user,
                                    &saved.source,
                                    super_props,
                                    shared,
                                    ctx,
                                )
                                .await,
                            );
                        }
                        Err(DiscordApiError::Unauthorized) => {
                            push_log(
                                shared,
                                ctx,
                                "SESSION",
                                "Saved token returned 401 Unauthorized; clearing session.json and re-discovering...",
                                LogLevel::Warn,
                            );
                            let _ = clear_saved_session();
                        }
                        Err(e) => {
                            push_log(
                                shared,
                                ctx,
                                "WARN",
                                &format!("Could not verify saved session ({e}); retrying discovery..."),
                                LogLevel::Warn,
                            );
                        }
                    }
                }
            }
            Ok(None) => {}
            Err(e) => {
                push_log(
                    shared,
                    ctx,
                    "SESSION",
                    &format!("Ignoring unreadable session.json ({e})"),
                    LogLevel::Warn,
                );
            }
        }
    }

    // 2. First-run / re-discovery: LevelDB + DPAPI + AES-256-GCM
    if let Ok(mut st) = shared.lock() {
        st.connection = ConnectionState::Connecting;
        st.status_detail = "Connecting (scanning Discord LevelDB)...".to_string();
        st.discovery_notes.clear();
    }
    ctx.request_repaint();

    let (candidates, notes) = discover_discord_tokens();
    for note in &notes {
        push_log(shared, ctx, "DISCOVERY", note, LogLevel::Info);
    }
    if let Ok(mut st) = shared.lock() {
        st.discovery_notes = notes;
    }

    for cand in candidates {
        if let Some(act) = try_connect_with_token(
            &cand.token,
            &cand.source,
            super_props.clone(),
            shared,
            ctx,
        )
        .await
        {
            return Some(act);
        }
    }

    if let Ok(mut st) = shared.lock() {
        st.connection = ConnectionState::NeedsLogin;
        st.status_detail = "Not Connected (paste token in Settings)".to_string();
        st.user = None;
        st.avatar = None;
        st.gateway_connected = false;
    }
    push_log(
        shared,
        ctx,
        "AUTH",
        "Auto-discovery found no active token. Log into Discord Desktop and retry, or paste a token in the Settings tab.",
        LogLevel::Warn,
    );
    None
}

async fn try_connect_with_token(
    token: &str,
    source: &str,
    super_props: SuperProperties,
    shared: &Arc<Mutex<SharedAppState>>,
    ctx: &egui::Context,
) -> Option<ActiveContext> {
    let client = DiscordClient::new(token, super_props.clone()).ok()?;
    match client.get_current_user().await {
        Ok(user) => {
            if let Err(e) = save_session(token, &user, source) {
                push_log(
                    shared,
                    ctx,
                    "WARN",
                    &format!("Authenticated, but failed to write session.json: {e}"),
                    LogLevel::Warn,
                );
            } else {
                push_log(
                    shared,
                    ctx,
                    "SESSION",
                    &format!("Encrypted session saved via {source}"),
                    LogLevel::Success,
                );
            }
            Some(
                finalize_connected(client, token, user, source, super_props, shared, ctx).await,
            )
        }
        Err(DiscordApiError::Unauthorized) => {
            push_log(
                shared,
                ctx,
                "AUTH",
                &format!("Candidate from {source} rejected (401 Unauthorized)."),
                LogLevel::Warn,
            );
            None
        }
        Err(e) => {
            push_log(
                shared,
                ctx,
                "ERROR",
                &format!("Validation failed for {source}: {e}"),
                LogLevel::Error,
            );
            if let Ok(mut st) = shared.lock() {
                st.connection = ConnectionState::Error;
                st.status_detail = format!("API error: {e}");
            }
            ctx.request_repaint();
            None
        }
    }
}

async fn finalize_connected(
    client: DiscordClient,
    token: &str,
    user: UserProfile,
    source: &str,
    super_props: SuperProperties,
    shared: &Arc<Mutex<SharedAppState>>,
    ctx: &egui::Context,
) -> ActiveContext {
    let display = user.display_name();
    let user_for_avatar = user.clone();
    if let Ok(mut st) = shared.lock() {
        st.connection = ConnectionState::Connected;
        st.status_detail = "Connected".to_string();
        st.user = Some(user);
        st.token_source = Some(source.to_string());
    }
    push_log(
        shared,
        ctx,
        "AUTH",
        &format!("Signed in as {display}"),
        LogLevel::Success,
    );

    // Fetch Discord avatar PNG asynchronously for the left sidebar profile card
    let sh_avatar = Arc::clone(shared);
    let ctx_avatar = ctx.clone();
    tokio::spawn(async move {
        if let Some(px) = fetch_user_avatar(&user_for_avatar).await {
            if let Ok(mut st) = sh_avatar.lock() {
                st.avatar = Some(px);
            }
            ctx_avatar.request_repaint();
        }
    });

    let gateway = match GatewayHandle::connect(token, &super_props).await {
        Ok(gw) => {
            if let Ok(mut st) = shared.lock() {
                st.gateway_connected = true;
            }
            push_log(
                shared,
                ctx,
                "GW",
                "Connected to Discord Desktop Gateway",
                LogLevel::Success,
            );
            Some(gw)
        }
        Err(e) => {
            if let Ok(mut st) = shared.lock() {
                st.gateway_connected = false;
            }
            push_log(
                shared,
                ctx,
                "GW",
                &format!("Gateway unavailable ({e}); continuing with REST API."),
                LogLevel::Warn,
            );
            None
        }
    };

    ActiveContext {
        token: token.to_string(),
        client,
        gateway,
        super_props,
    }
}

async fn fetch_user_avatar(user: &UserProfile) -> Option<AvatarPixels> {
    let url = match user.avatar.as_deref() {
        Some(hash) if !hash.is_empty() => format!(
            "https://cdn.discordapp.com/avatars/{}/{hash}.png?size=128",
            user.id
        ),
        _ => {
            let idx = user.id.parse::<u64>().unwrap_or(0) % 6;
            format!("https://cdn.discordapp.com/embed/avatars/{idx}.png")
        }
    };
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(8))
        .build()
        .ok()?;
    let bytes = http.get(&url).send().await.ok()?.bytes().await.ok()?;
    let img = image::load_from_memory(&bytes).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    Some(AvatarPixels {
        cache_key: url,
        width: w as usize,
        height: h as usize,
        rgba: img.into_raw(),
    })
}

/// Refreshes quests from `/quests/@me`. Returns `true` if `401 Unauthorized` occurred
/// so the engine can automatically clear `session.json` and re-discover a fresh token.
async fn refresh_quests_inner(
    client: &DiscordClient,
    shared: &Arc<Mutex<SharedAppState>>,
    ctx: &egui::Context,
) -> bool {
    match client.get_quests().await {
        Ok((raw, warnings)) => {
            for w in warnings {
                push_log(shared, ctx, "WARN", &w, LogLevel::Warn);
            }
            let now = Utc::now();
            let normalized: Vec<NormalizedQuest> =
                raw.iter().map(|q| NormalizedQuest::from_raw(q, now)).collect();
            let count = normalized.len();
            if let Ok(mut st) = shared.lock() {
                for q in &normalized {
                    if !st.active_quest_ids.contains(&q.id) {
                        st.live_seconds_done.insert(q.id.clone(), q.seconds_done);
                    }
                }
                st.quests = normalized;
            }
            push_log(
                shared,
                ctx,
                "QUESTS",
                &format!("Loaded {count} quest(s) from /quests/@me"),
                LogLevel::Info,
            );
            false
        }
        Err(DiscordApiError::Unauthorized) => {
            push_log(
                shared,
                ctx,
                "AUTH",
                "Session token expired (401); auto-reauthenticating from Discord Desktop...",
                LogLevel::Warn,
            );
            true
        }
        Err(e) => {
            push_log(
                shared,
                ctx,
                "ERROR",
                &format!("Failed to fetch quests: {e}"),
                LogLevel::Error,
            );
            false
        }
    }
}

async fn execute_single_quest(
    client: DiscordClient,
    gateway: Option<GatewayHandle>,
    mut quest: NormalizedQuest,
    opts: EngineOptions,
    shared: Arc<Mutex<SharedAppState>>,
    ctx: egui::Context,
    batch_cancel: watch::Receiver<bool>,
    quest_cancels: Arc<Mutex<HashMap<String, watch::Sender<bool>>>>,
) {
    let (q_tx, q_rx) = watch::channel(false);
    if let Ok(mut map) = quest_cancels.lock() {
        map.insert(quest.id.clone(), q_tx);
    }

    if let Ok(mut st) = shared.lock() {
        st.active_quest_ids.insert(quest.id.clone());
        st.live_seconds_done
            .insert(quest.id.clone(), quest.seconds_done);
    }
    ctx.request_repaint();

    let completed = 'run: {
        if is_cancelled(&batch_cancel, &q_rx) {
            break 'run false;
        }

        if quest.enrolled_at.is_none() {
            if !opts.auto_enroll {
                push_log(
                    &shared,
                    &ctx,
                    "SKIP",
                    &format!("Skipped unenrolled quest '{}'", quest.name),
                    LogLevel::Warn,
                );
                break 'run false;
            }
            push_log(
                &shared,
                &ctx,
                "ENROLL",
                &format!("Enrolling in '{}'...", quest.name),
                LogLevel::Info,
            );
            match client
                .enroll_quest(&quest.id, quest.traffic_metadata_sealed.as_deref())
                .await
            {
                Ok(Some(us)) => {
                    quest.enrolled_at = us
                        .enrolled_at
                        .as_deref()
                        .and_then(parse_iso_datetime)
                        .or_else(|| Some(Utc::now()));
                }
                Ok(None) => quest.enrolled_at = Some(Utc::now()),
                Err(e) => {
                    push_log(
                        &shared,
                        &ctx,
                        "ERROR",
                        &format!("Enroll failed for '{}': {e}", quest.name),
                        LogLevel::Error,
                    );
                    break 'run false;
                }
            }
            if sleep_or_cancel(Duration::from_millis(1200), &batch_cancel, &q_rx).await {
                break 'run false;
            }
        }

        match quest.task_type {
            TaskType::WatchVideo | TaskType::WatchVideoOnMobile => {
                run_video_quest(&client, &quest, &shared, &ctx, &batch_cancel, &q_rx).await
            }
            TaskType::PlayOnDesktop => {
                run_play_on_desktop(
                    &client,
                    gateway.as_ref(),
                    &quest,
                    &shared,
                    &ctx,
                    &batch_cancel,
                    &q_rx,
                )
                .await
            }
            TaskType::PlayActivity => {
                run_play_activity(
                    &client,
                    gateway.as_ref(),
                    &quest,
                    &shared,
                    &ctx,
                    &batch_cancel,
                    &q_rx,
                )
                .await
            }
            TaskType::StreamOnDesktop => {
                run_stream_on_desktop(
                    &client,
                    gateway.as_ref(),
                    &quest,
                    &shared,
                    &ctx,
                    &batch_cancel,
                    &q_rx,
                )
                .await
            }
            _ => false,
        }
    };

    if completed && opts.auto_claim && !is_cancelled(&batch_cancel, &q_rx) {
        if !sleep_or_cancel(Duration::from_millis(1400), &batch_cancel, &q_rx).await {
            try_claim_quest(&client, &quest, &shared, &ctx).await;
        }
    }

    if let Ok(mut st) = shared.lock() {
        st.active_quest_ids.remove(&quest.id);
    }
    if let Ok(mut map) = quest_cancels.lock() {
        map.remove(&quest.id);
    }
    ctx.request_repaint();
}

async fn run_video_quest(
    client: &DiscordClient,
    quest: &NormalizedQuest,
    shared: &Arc<Mutex<SharedAppState>>,
    ctx: &egui::Context,
    batch_cancel: &watch::Receiver<bool>,
    q_cancel: &watch::Receiver<bool>,
) -> bool {
    const MAX_FUTURE_SECS: i64 = 10;
    const STEP_SECS: u64 = 5;

    let enrolled_at: DateTime<Utc> = quest.enrolled_at.unwrap_or_else(Utc::now);
    let enrolled_ms = enrolled_at.timestamp_millis();
    let needed = quest.seconds_needed.max(1);
    let mut done = quest.seconds_done.min(needed);
    let mut completed = false;

    push_log(
        shared,
        ctx,
        "WATCH",
        &format!("Running video quest '{}' ({needed}s)", quest.name),
        LogLevel::Info,
    );

    while !is_cancelled(batch_cancel, q_cancel) && done < needed {
        let elapsed_secs = ((Utc::now().timestamp_millis() - enrolled_ms) / 1000).max(0);
        let max_allowed = elapsed_secs + MAX_FUTURE_SECS;
        let diff = max_allowed - (done as i64);
        let step = STEP_SECS.min((needed - done).max(1));

        if diff >= step as i64 {
            let next_ts = (done + step).min(needed);
            let jitter: f64 = rand::thread_rng().gen_range(0.0..0.9);
            let sent_ts = (next_ts as f64 + jitter).min(needed as f64);

            match client.send_video_progress(&quest.id, sent_ts).await {
                Ok(resp) => {
                    let (server_val, is_done) =
                        resp.extract_progress(quest.task_type.as_api_str());
                    done = server_val
                        .map(|v| (v.floor() as u64).max(next_ts))
                        .unwrap_or(next_ts)
                        .min(needed);
                    update_quest_live_progress(shared, ctx, &quest.id, done);
                    completed = is_done;
                    if completed || done >= needed {
                        break;
                    }
                }
                Err(DiscordApiError::RateLimited { retry_after }) => {
                    push_log(
                        shared,
                        ctx,
                        "WAIT",
                        &format!(
                            "Rate limited on '{}', waiting {retry_after:.1}s before resuming...",
                            quest.name
                        ),
                        LogLevel::Warn,
                    );
                    if sleep_or_cancel(
                        Duration::from_secs_f64(retry_after),
                        batch_cancel,
                        q_cancel,
                    )
                    .await
                    {
                        return false;
                    }
                    continue;
                }
                Err(e) => {
                    push_log(
                        shared,
                        ctx,
                        "ERROR",
                        &format!("Video progress error on '{}': {e}", quest.name),
                        LogLevel::Error,
                    );
                    return false;
                }
            }
        }

        if sleep_or_cancel(Duration::from_secs(1), batch_cancel, q_cancel).await {
            return false;
        }
    }

    if !is_cancelled(batch_cancel, q_cancel) && !completed {
        let target_ready_ms = enrolled_ms + ((needed as i64 - MAX_FUTURE_SECS).max(0) * 1000);
        let wait_ms = target_ready_ms - Utc::now().timestamp_millis();
        if wait_ms > 0 && wait_ms < 15_000 {
            if sleep_or_cancel(
                Duration::from_millis((wait_ms + 300) as u64),
                batch_cancel,
                q_cancel,
            )
            .await
            {
                return false;
            }
        }
        if let Ok(final_resp) = client.send_video_progress(&quest.id, needed as f64).await {
            let (val, is_done) = final_resp.extract_progress(quest.task_type.as_api_str());
            completed = is_done || val.unwrap_or(0.0) >= needed as f64;
        }
    }

    if completed {
        update_quest_live_progress(shared, ctx, &quest.id, needed);
        push_log(
            shared,
            ctx,
            "DONE",
            &format!("Completed video quest '{}'", quest.name),
            LogLevel::Success,
        );
    }
    completed
}

async fn run_play_on_desktop(
    client: &DiscordClient,
    gateway: Option<&GatewayHandle>,
    quest: &NormalizedQuest,
    shared: &Arc<Mutex<SharedAppState>>,
    ctx: &egui::Context,
    batch_cancel: &watch::Receiver<bool>,
    q_cancel: &watch::Receiver<bool>,
) -> bool {
    let Some(ref app_id) = quest.application_id else {
        push_log(
            shared,
            ctx,
            "ERROR",
            &format!("Missing application_id for '{}'", quest.name),
            LogLevel::Error,
        );
        return false;
    };

    let (app_name, executable_path) = if let Some((fetched_name, exe_path)) =
        client.get_application_metadata(app_id).await
    {
        let name = if quest.application_name.is_empty() {
            fetched_name
        } else {
            quest.application_name.clone()
        };
        (name, exe_path)
    } else if !quest.application_name.is_empty() {
        (quest.application_name.clone(), None)
    } else {
        (quest.name.clone(), None)
    };

    if let Some(gw) = gateway {
        gw.set_game_presence(app_id, &app_name);
        push_log(
            shared,
            ctx,
            "GAME",
            &format!("Gateway presence set: Playing {app_name} ({app_id})"),
            LogLevel::Info,
        );
    }

    let ok = run_heartbeat_loop(
        client,
        quest,
        None,
        Some(app_id.clone()),
        executable_path,
        "GAME",
        shared,
        ctx,
        batch_cancel,
        q_cancel,
    )
    .await;

    if let Some(gw) = gateway {
        gw.remove_game_presence(app_id);
    }
    ok
}

async fn run_play_activity(
    client: &DiscordClient,
    gateway: Option<&GatewayHandle>,
    quest: &NormalizedQuest,
    shared: &Arc<Mutex<SharedAppState>>,
    ctx: &egui::Context,
    batch_cancel: &watch::Receiver<bool>,
    q_cancel: &watch::Receiver<bool>,
) -> bool {
    let mut channel_id = None;
    if let Some(gw) = gateway {
        channel_id = gw.snapshot().await.fallback_channel_id;
    }
    if channel_id.is_none() {
        channel_id = client.find_activity_channel_id().await;
    }

    let Some(cid) = channel_id else {
        push_log(
            shared,
            ctx,
            "ERROR",
            &format!("No DM or voice channel available for '{}'", quest.name),
            LogLevel::Error,
        );
        return false;
    };

    let stream_key = format!("call:{cid}:1");
    push_log(
        shared,
        ctx,
        "ACTIVITY",
        &format!("Starting Activity heartbeats for '{}' ({stream_key})", quest.name),
        LogLevel::Info,
    );

    run_heartbeat_loop(
        client,
        quest,
        Some(stream_key),
        quest.application_id.clone(),
        None,
        "ACTIVITY",
        shared,
        ctx,
        batch_cancel,
        q_cancel,
    )
    .await
}

async fn run_stream_on_desktop(
    client: &DiscordClient,
    gateway: Option<&GatewayHandle>,
    quest: &NormalizedQuest,
    shared: &Arc<Mutex<SharedAppState>>,
    ctx: &egui::Context,
    batch_cancel: &watch::Receiver<bool>,
    q_cancel: &watch::Receiver<bool>,
) -> bool {
    let mut stream_key = None;
    if let Some(gw) = gateway {
        stream_key = gw.snapshot().await.active_stream_key();
    }

    if stream_key.is_none() {
        if let Some(gw) = gateway {
            push_log(
                shared,
                ctx,
                "STREAM",
                &format!(
                    "Waiting for voice channel activity for '{}' (join any VC in Discord)...",
                    quest.name
                ),
                LogLevel::Warn,
            );
            while !is_cancelled(batch_cancel, q_cancel) {
                if let Some(k) = gw.snapshot().await.active_stream_key() {
                    stream_key = Some(k);
                    break;
                }
                if sleep_or_cancel(Duration::from_secs(3), batch_cancel, q_cancel).await {
                    return false;
                }
            }
        } else {
            push_log(
                shared,
                ctx,
                "SKIP",
                &format!("Stream quest '{}' skipped (Gateway offline).", quest.name),
                LogLevel::Warn,
            );
            return false;
        }
    }

    let Some(sk) = stream_key else {
        return false;
    };

    push_log(
        shared,
        ctx,
        "STREAM",
        &format!("Streaming quest '{}' ({sk})", quest.name),
        LogLevel::Info,
    );

    run_heartbeat_loop(
        client,
        quest,
        Some(sk),
        quest.application_id.clone(),
        None,
        "STREAM",
        shared,
        ctx,
        batch_cancel,
        q_cancel,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn run_heartbeat_loop(
    client: &DiscordClient,
    quest: &NormalizedQuest,
    stream_key: Option<String>,
    application_id: Option<String>,
    executable_path: Option<String>,
    tag: &str,
    shared: &Arc<Mutex<SharedAppState>>,
    ctx: &egui::Context,
    batch_cancel: &watch::Receiver<bool>,
    q_cancel: &watch::Receiver<bool>,
) -> bool {
    let needed = quest.seconds_needed.max(1);
    let mut confirmed_done = quest.seconds_done.min(needed);
    let mut errors = 0u32;

    loop {
        if is_cancelled(batch_cancel, q_cancel) {
            return false;
        }

        let payload = HeartbeatPayload {
            stream_key: stream_key.clone(),
            application_id: application_id.clone(),
            terminal: false,
            executable_path: executable_path.clone(),
        };

        match client.send_heartbeat(&quest.id, &payload).await {
            Ok(resp) => {
                errors = 0;
                let (val, is_done) = resp.extract_progress(quest.task_type.as_api_str());
                if let Some(v) = val {
                    confirmed_done = (v.floor().max(0.0) as u64).min(needed);
                }
                update_quest_live_progress(shared, ctx, &quest.id, confirmed_done);
                push_log(
                    shared,
                    ctx,
                    tag,
                    &format!("{}: {confirmed_done}s / {needed}s", quest.name),
                    LogLevel::Info,
                );

                if is_done || confirmed_done >= needed {
                    let term = HeartbeatPayload {
                        stream_key: stream_key.clone(),
                        application_id: application_id.clone(),
                        terminal: true,
                        executable_path: executable_path.clone(),
                    };
                    let _ = client.send_heartbeat(&quest.id, &term).await;
                    update_quest_live_progress(shared, ctx, &quest.id, needed);
                    push_log(
                        shared,
                        ctx,
                        "DONE",
                        &format!("Completed '{}'", quest.name),
                        LogLevel::Success,
                    );
                    return true;
                }
            }
            Err(DiscordApiError::RateLimited { retry_after }) => {
                push_log(
                    shared,
                    ctx,
                    "WAIT",
                    &format!(
                        "{tag} rate-limited on '{}'; waiting {retry_after:.1}s before resuming...",
                        quest.name
                    ),
                    LogLevel::Warn,
                );
                if sleep_or_cancel(
                    Duration::from_secs_f64(retry_after),
                    batch_cancel,
                    q_cancel,
                )
                .await
                {
                    return false;
                }
                continue;
            }
            Err(e) => {
                errors += 1;
                push_log(
                    shared,
                    ctx,
                    "WARN",
                    &format!("{tag} heartbeat error ({errors}/5) on '{}': {e}", quest.name),
                    LogLevel::Warn,
                );
                if errors >= 5 {
                    push_log(
                        shared,
                        ctx,
                        "ERROR",
                        &format!("Aborted '{}' after 5 heartbeat errors.", quest.name),
                        LogLevel::Error,
                    );
                    return false;
                }
            }
        }

        // Smooth 1s countdown interpolation between 20s heartbeats
        let cap = confirmed_done
            .saturating_add(HEARTBEAT_INTERVAL_SECS)
            .min(needed.saturating_sub(1));
        for tick in 1..=HEARTBEAT_INTERVAL_SECS {
            if sleep_or_cancel(Duration::from_secs(1), batch_cancel, q_cancel).await {
                return false;
            }
            let interp = confirmed_done.saturating_add(tick).min(cap);
            update_quest_live_progress(shared, ctx, &quest.id, interp);
        }
    }
}

async fn auto_claim_completed_if_enabled(
    client: &DiscordClient,
    shared: &Arc<Mutex<SharedAppState>>,
    ctx: &egui::Context,
    attempted: &mut HashSet<String>,
) {
    let (auto_claim, to_claim): (bool, Vec<NormalizedQuest>) = match shared.lock() {
        Ok(st) => {
            if !st.options.auto_claim {
                (false, Vec::new())
            } else {
                let list = st
                    .quests
                    .iter()
                    .filter(|q| {
                        q.completed_at.is_some()
                            && q.claimed_at.is_none()
                            && !q.expired
                            && !attempted.contains(&q.id)
                    })
                    .cloned()
                    .collect();
                (true, list)
            }
        }
        Err(_) => (false, Vec::new()),
    };

    if !auto_claim || to_claim.is_empty() {
        return;
    }

    let mut any_claimed = false;
    for q in to_claim {
        attempted.insert(q.id.clone());
        if try_claim_quest(client, &q, shared, ctx).await {
            any_claimed = true;
        }
    }

    if any_claimed {
        let _ = refresh_quests_inner(client, shared, ctx).await;
    }
}

async fn try_claim_quest(
    client: &DiscordClient,
    quest: &NormalizedQuest,
    shared: &Arc<Mutex<SharedAppState>>,
    ctx: &egui::Context,
) -> bool {
    push_log(
        shared,
        ctx,
        "CLAIM",
        &format!("Claiming '{}' for '{}'...", quest.reward_name, quest.name),
        LogLevel::Info,
    );

    match client
        .claim_reward(
            &quest.id,
            quest.claim_platform,
            quest.traffic_metadata_sealed.as_deref(),
        )
        .await
    {
        Ok(_) => {
            if let Ok(mut st) = shared.lock() {
                st.manual_claim_ids.remove(&quest.id);
            }
            push_log(
                shared,
                ctx,
                "CLAIMED",
                &format!("Claimed '{}'!", quest.reward_name),
                LogLevel::Success,
            );
            true
        }
        Err(DiscordApiError::CaptchaRequired { .. }) => {
            if let Ok(mut st) = shared.lock() {
                st.manual_claim_ids.insert(quest.id.clone());
            }
            push_log(
                shared,
                ctx,
                "MANUAL",
                &format!(
                    "Verification/CAPTCHA required to claim '{}'. Click 'Claim in Discord' on the quest card.",
                    quest.name
                ),
                LogLevel::Warn,
            );
            false
        }
        Err(e) => {
            if let Ok(mut st) = shared.lock() {
                st.manual_claim_ids.insert(quest.id.clone());
            }
            let hint = if quest.is_orb_reward {
                "Discord Orbs often require claiming inside Discord Quests."
            } else {
                "Click 'Claim in Discord' to claim manually."
            };
            push_log(
                shared,
                ctx,
                "WARN",
                &format!("Auto-claim failed for '{}': {e} ({hint})", quest.name),
                LogLevel::Warn,
            );
            false
        }
    }
}

fn update_quest_live_progress(
    shared: &Arc<Mutex<SharedAppState>>,
    ctx: &egui::Context,
    quest_id: &str,
    seconds_done: u64,
) {
    if let Ok(mut st) = shared.lock() {
        st.live_seconds_done
            .insert(quest_id.to_string(), seconds_done);
    }
    ctx.request_repaint();
}

fn push_log(
    shared: &Arc<Mutex<SharedAppState>>,
    ctx: &egui::Context,
    tag: &str,
    message: &str,
    level: LogLevel,
) {
    if let Ok(mut st) = shared.lock() {
        if st.logs.len() >= MAX_LOG_ENTRIES {
            st.logs.pop_front();
        }
        st.logs.push_back(LogEntry {
            timestamp: Local::now().format("%H:%M:%S").to_string(),
            tag: tag.to_string(),
            message: message.to_string(),
            level,
        });
    }
    ctx.request_repaint();
}

fn is_cancelled(a: &watch::Receiver<bool>, b: &watch::Receiver<bool>) -> bool {
    *a.borrow() || *b.borrow()
}

async fn sleep_or_cancel(
    dur: Duration,
    batch_cancel: &watch::Receiver<bool>,
    q_cancel: &watch::Receiver<bool>,
) -> bool {
    if is_cancelled(batch_cancel, q_cancel) {
        return true;
    }
    let mut b_clone = batch_cancel.clone();
    let mut q_clone = q_cancel.clone();
    tokio::select! {
        _ = tokio::time::sleep(dur) => false,
        _ = b_clone.changed() => is_cancelled(batch_cancel, q_cancel),
        _ = q_clone.changed() => is_cancelled(batch_cancel, q_cancel),
    }
}
