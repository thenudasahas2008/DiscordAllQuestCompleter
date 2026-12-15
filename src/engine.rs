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
    LoadedAccount,
};
use crate::updater::{
    check_latest_release, download_and_stage_update, is_newer_version, APP_VERSION,
};
use chrono::{DateTime, Local, Utc};
use futures_util::future::join_all;
use rand::Rng;
use serde::Serialize;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{mpsc, oneshot, watch};

const MAX_LOG_ENTRIES: usize = 300;
const HEARTBEAT_INTERVAL_SECS: u64 = 20;

pub type StateNotifier = Arc<dyn Fn() + Send + Sync>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionState {
    Connecting,
    Connected,
    NeedsLogin,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LogLevel {
    Info,
    Success,
    Warn,
    Error,
}

#[derive(Debug, Clone, Serialize)]
pub struct LogEntry {
    pub timestamp: String,
    pub tag: String,
    pub message: String,
    pub level: LogLevel,
}

#[derive(Debug, Clone, Serialize)]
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum UpdateStatus {
    Idle,
    Checking,
    UpToDate {
        version: String,
    },
    Available {
        tag: String,
        html_url: String,
        has_exe: bool,
    },
    Downloading {
        tag: String,
    },
    ReadyToRestart,
    Error {
        message: String,
    },
}

#[derive(Debug, Clone)]
pub struct SharedAppState {
    pub connection: ConnectionState,
    pub status_detail: String,
    pub gateway_connected: bool,
    pub is_refreshing: bool,
    pub user: Option<UserProfile>,
    pub accounts: Vec<LoadedAccount>,
    pub token_source: Option<String>,
    pub session_path_hint: String,
    pub build_number: u64,
    pub theme_idx: usize,
    pub quests: Vec<NormalizedQuest>,
    pub active_quest_ids: HashSet<String>,
    pub manual_claim_ids: HashSet<String>,
    pub live_seconds_done: HashMap<String, u64>,
    pub running_batch: bool,
    pub options: EngineOptions,
    pub update_status: UpdateStatus,
    pub update_exe_url: Option<String>,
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
            is_refreshing: false,
            user: None,
            accounts: Vec::new(),
            token_source: None,
            session_path_hint,
            build_number: DEFAULT_BUILD_NUMBER,
            theme_idx: prefs.theme_idx.min(5),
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
            update_exe_url: None,
            logs: VecDeque::with_capacity(MAX_LOG_ENTRIES),
            discovery_notes: Vec::new(),
            devtools_notes: Vec::new(),
        }
    }
}

#[derive(Serialize)]
struct UiAccountDto<'a> {
    id: &'a str,
    username: &'a str,
    display_name: String,
    avatar_url: String,
    source: &'a str,
    is_active: bool,
}

#[derive(Serialize)]
struct UiUserDto<'a> {
    id: &'a str,
    username: &'a str,
    display_name: String,
    avatar_url: String,
}

#[derive(Serialize)]
struct UiQuestDto<'a> {
    id: &'a str,
    name: &'a str,
    application_name: &'a str,
    reward_name: &'a str,
    task_key: &'a str,
    task_label: &'a str,
    seconds_needed: u64,
    seconds_done: u64,
    progress_percent: f64,
    state: String,
    expires_at: Option<String>,
    expired: bool,
    auto_completable: bool,
    interactive: bool,
    is_running: bool,
    manual_claim_required: bool,
}

#[derive(Serialize)]
struct UiSnapshotDto<'a> {
    app_version: &'static str,
    connection: ConnectionState,
    status_detail: &'a str,
    gateway_connected: bool,
    is_refreshing: bool,
    user: Option<UiUserDto<'a>>,
    accounts: Vec<UiAccountDto<'a>>,
    token_source: Option<&'a str>,
    session_path_hint: &'a str,
    build_number: u64,
    theme_idx: usize,
    running_batch: bool,
    active_count: usize,
    options: &'a EngineOptions,
    update_status: &'a UpdateStatus,
    quests: Vec<UiQuestDto<'a>>,
    logs: Vec<&'a LogEntry>,
    discovery_notes: &'a [String],
    devtools_notes: &'a [String],
}

fn avatar_url_for(u: &UserProfile) -> String {
    match u.avatar.as_deref() {
        Some(hash) if !hash.is_empty() => format!(
            "https://cdn.discordapp.com/avatars/{}/{hash}.png?size=128",
            u.id
        ),
        _ => {
            let idx = u.id.parse::<u64>().unwrap_or(0) % 6;
            format!("https://cdn.discordapp.com/embed/avatars/{idx}.png")
        }
    }
}

impl SharedAppState {
    pub fn to_ui_json(&self) -> String {
        let active_id = self.user.as_ref().map(|u| u.id.as_str());
        let user_dto = self.user.as_ref().map(|u| {
            let title = u
                .global_name
                .as_deref()
                .filter(|s| !s.is_empty())
                .unwrap_or(&u.username)
                .to_string();
            UiUserDto {
                id: &u.id,
                username: &u.username,
                display_name: title,
                avatar_url: avatar_url_for(u),
            }
        });
        let accounts_dto: Vec<UiAccountDto<'_>> = self
            .accounts
            .iter()
            .map(|a| {
                let title = a
                    .user
                    .global_name
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&a.user.username)
                    .to_string();
                UiAccountDto {
                    id: &a.user.id,
                    username: &a.user.username,
                    display_name: title,
                    avatar_url: avatar_url_for(&a.user),
                    source: &a.source,
                    is_active: active_id == Some(a.user.id.as_str()),
                }
            })
            .collect();

        let mut quests_dto: Vec<UiQuestDto<'_>> = self
            .quests
            .iter()
            .map(|q| {
                let is_running = self.active_quest_ids.contains(&q.id);
                let live_done = self
                    .live_seconds_done
                    .get(&q.id)
                    .copied()
                    .unwrap_or(q.seconds_done);
                let effective_done = if q.completed_at.is_some() || q.claimed_at.is_some() {
                    q.seconds_needed
                } else {
                    live_done.min(q.seconds_needed)
                };
                let pct = q.progress_percent_with(Some(effective_done));
                let state_str = if is_running {
                    "running".to_string()
                } else {
                    q.state.to_string().to_ascii_lowercase()
                };
                UiQuestDto {
                    id: &q.id,
                    name: &q.name,
                    application_name: &q.application_name,
                    reward_name: &q.reward_name,
                    task_key: q.task_type.as_api_str(),
                    task_label: short_task_label(&q.task_type),
                    seconds_needed: q.seconds_needed,
                    seconds_done: effective_done,
                    progress_percent: pct,
                    state: state_str,
                    expires_at: q.expires_at.map(|d| d.format("%b %d").to_string()),
                    expired: q.expired,
                    auto_completable: q.task_type.is_auto_completable(),
                    interactive: q.task_type.is_interactive(),
                    is_running,
                    manual_claim_required: self.manual_claim_ids.contains(&q.id),
                }
            })
            .collect();

        quests_dto.sort_by_key(|q| {
            let prio = if q.is_running {
                0
            } else if q.state == "ready" || q.state == "enrolled" {
                match q.task_key {
                    "WATCH_VIDEO" | "WATCH_VIDEO_ON_MOBILE" => 1,
                    "PLAY_ACTIVITY" => 2,
                    "PLAY_ON_DESKTOP" => 3,
                    "STREAM_ON_DESKTOP" => 4,
                    _ => 5,
                }
            } else if q.state == "interactive" {
                6
            } else if q.state == "completed" {
                7
            } else if q.state == "claimed" {
                8
            } else {
                9
            };
            (prio, q.seconds_needed)
        });

        let snapshot = UiSnapshotDto {
            app_version: APP_VERSION,
            connection: self.connection,
            status_detail: &self.status_detail,
            gateway_connected: self.gateway_connected,
            is_refreshing: self.is_refreshing,
            user: user_dto,
            accounts: accounts_dto,
            token_source: self.token_source.as_deref(),
            session_path_hint: &self.session_path_hint,
            build_number: self.build_number,
            theme_idx: self.theme_idx,
            running_batch: self.running_batch,
            active_count: self.active_quest_ids.len(),
            options: &self.options,
            update_status: &self.update_status,
            quests: quests_dto,
            logs: self.logs.iter().collect(),
            discovery_notes: &self.discovery_notes,
            devtools_notes: &self.devtools_notes,
        };

        serde_json::to_string(&snapshot).unwrap_or_else(|_| "{}".to_string())
    }
}

fn short_task_label(task: &TaskType) -> &'static str {
    match task {
        TaskType::WatchVideo => "Video",
        TaskType::WatchVideoOnMobile => "Mobile Video",
        TaskType::PlayOnDesktop => "Desktop Game",
        TaskType::StreamOnDesktop => "Stream",
        TaskType::PlayActivity => "Activity",
        TaskType::AchievementInActivity => "Interactive",
        TaskType::AchievementInGame => "In-Game",
        TaskType::AchievementInPlatform => "Platform",
        TaskType::PlayOnXbox => "Xbox",
        TaskType::PlayOnPlaystation => "PlayStation",
        TaskType::Unknown(_) => "Other",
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
    SwitchAccount(String),
    MergeAccounts(Vec<LoadedAccount>),
    ManualToken(String),
    UpdateOptions(EngineOptions),
    SetTheme(usize),
    ClearLogs,
    SyncBuildNumber(u64),
    CheckUpdates(bool),
    InstallUpdate,
    Shutdown(Option<oneshot::Sender<()>>),
}

#[derive(Clone)]
pub struct EngineHandle {
    tx: mpsc::UnboundedSender<EngineCmd>,
    pub state: Arc<Mutex<SharedAppState>>,
}

impl EngineHandle {
    pub fn spawn(rt: &tokio::runtime::Runtime, notifier: StateNotifier) -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        let tx_clone = tx.clone();
        let state = Arc::new(Mutex::new(SharedAppState::default()));
        let state_clone = Arc::clone(&state);

        rt.spawn(async move {
            engine_loop(rx, state_clone, notifier, tx_clone).await;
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
    notify: StateNotifier,
    self_tx: mpsc::UnboundedSender<EngineCmd>,
) {
    let mut active: Option<ActiveContext> = None;
    let mut known_accounts: Vec<LoadedAccount> = Vec::new();
    let mut batch_cancel_tx: Option<watch::Sender<bool>> = None;
    let mut quest_cancels: Arc<Mutex<HashMap<String, watch::Sender<bool>>>> =
        Arc::new(Mutex::new(HashMap::new()));
    let attempted_auto_claims: Arc<tokio::sync::Mutex<HashSet<String>>> =
        Arc::new(tokio::sync::Mutex::new(HashSet::new()));
    let batch_gen = Arc::new(AtomicU64::new(0));

    while let Some(cmd) = rx.recv().await {
        match cmd {
            EngineCmd::Shutdown(ack) => {
                batch_gen.fetch_add(1, Ordering::SeqCst);
                stop_all_tasks(&mut batch_cancel_tx, &quest_cancels);
                if let Some(act) = active.take() {
                    if let Some(gw) = act.gateway {
                        gw.close_cleanly().await;
                    }
                }
                if let Some(tx) = ack {
                    let _ = tx.send(());
                }
                break;
            }
            EngineCmd::ClearLogs => {
                if let Ok(mut st) = shared.lock() {
                    st.logs.clear();
                }
                notify();
            }
            EngineCmd::SetTheme(idx) => {
                let clamped = idx.min(5);
                let mut prefs = load_preferences();
                prefs.theme_idx = clamped;
                save_preferences(&prefs);
                if let Ok(mut st) = shared.lock() {
                    st.theme_idx = clamped;
                }
                notify();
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
                notify();
            }
            EngineCmd::CheckUpdates(silent) => {
                let sh = Arc::clone(&shared);
                let nf = Arc::clone(&notify);
                tokio::spawn(async move {
                    if !silent {
                        if let Ok(mut st) = sh.lock() {
                            st.update_status = UpdateStatus::Checking;
                        }
                        nf();
                    }
                    match check_latest_release().await {
                        Ok(info) => {
                            if is_newer_version(&info.tag, APP_VERSION) {
                                push_log(
                                    &sh,
                                    &nf,
                                    "UPDATE",
                                    &format!(
                                        "New release available on GitHub: {} (current v{APP_VERSION})",
                                        info.tag
                                    ),
                                    LogLevel::Success,
                                );
                                if let Ok(mut st) = sh.lock() {
                                    let has_exe = info.exe_url.is_some();
                                    st.update_exe_url = info.exe_url;
                                    st.update_status = UpdateStatus::Available {
                                        tag: info.tag,
                                        html_url: info.html_url,
                                        has_exe,
                                    };
                                }
                            } else {
                                if !silent {
                                    push_log(
                                        &sh,
                                        &nf,
                                        "UPDATE",
                                        &format!("You are up to date (v{APP_VERSION})."),
                                        LogLevel::Info,
                                    );
                                }
                                if let Ok(mut st) = sh.lock() {
                                    st.update_exe_url = None;
                                    st.update_status = UpdateStatus::UpToDate {
                                        version: APP_VERSION.to_string(),
                                    };
                                }
                            }
                        }
                        Err(e) => {
                            if !silent {
                                push_log(
                                    &sh,
                                    &nf,
                                    "UPDATE",
                                    &format!("Update check failed: {e}"),
                                    LogLevel::Warn,
                                );
                            }
                            if let Ok(mut st) = sh.lock() {
                                st.update_status = UpdateStatus::Error {
                                    message: e.to_string(),
                                };
                            }
                        }
                    }
                    nf();
                });
            }
            EngineCmd::InstallUpdate => {
                let target_opt = shared.lock().ok().and_then(|st| match &st.update_status {
                    UpdateStatus::Available { tag, .. } => {
                        st.update_exe_url.clone().map(|u| (tag.clone(), u))
                    }
                    _ => None,
                });
                if let Some((tag, exe_url)) = target_opt {
                    let sh = Arc::clone(&shared);
                    let nf = Arc::clone(&notify);
                    tokio::spawn(async move {
                        if let Ok(mut st) = sh.lock() {
                            st.update_status = UpdateStatus::Downloading { tag: tag.clone() };
                        }
                        nf();
                        push_log(
                            &sh,
                            &nf,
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
                                    &nf,
                                    "UPDATE",
                                    "Update staged; restarting Quest Studio...",
                                    LogLevel::Success,
                                );
                                nf();
                                tokio::time::sleep(Duration::from_millis(600)).await;
                                std::process::exit(0);
                            }
                            Err(e) => {
                                if let Ok(mut st) = sh.lock() {
                                    st.update_status = UpdateStatus::Error {
                                        message: e.to_string(),
                                    };
                                }
                                push_log(
                                    &sh,
                                    &nf,
                                    "ERROR",
                                    &format!("Update download failed: {e}"),
                                    LogLevel::Error,
                                );
                                nf();
                            }
                        }
                    });
                }
            }
            EngineCmd::SyncBuildNumber(new_num) => {
                if let Some(ref mut act) = active {
                    if act.super_props.client_build_number != new_num {
                        let updated_props = SuperProperties::desktop_default(new_num);
                        if let Ok(rebuilt) = DiscordClient::new(&act.token, updated_props.clone()) {
                            act.super_props = updated_props;
                            act.client = rebuilt;
                            let _ = self_tx.send(EngineCmd::RefreshQuests);
                        }
                    }
                }
            }
            EngineCmd::Bootstrap => {
                batch_gen.fetch_add(1, Ordering::SeqCst);
                stop_all_tasks(&mut batch_cancel_tx, &quest_cancels);
                if let Some(act) = active.take() {
                    if let Some(gw) = act.gateway {
                        gw.close_cleanly().await;
                    }
                }
                active = bootstrap_session(
                    &shared,
                    &notify,
                    &self_tx,
                    &mut known_accounts,
                    None,
                    false,
                )
                .await;
                if let Some(ref act) = active {
                    let cl = act.client.clone();
                    let sh = Arc::clone(&shared);
                    let nf = Arc::clone(&notify);
                    let tx = self_tx.clone();
                    let att = Arc::clone(&attempted_auto_claims);
                    let props = act.super_props.clone();
                    let need_secondary_scan = known_accounts.len() <= 1;
                    tokio::spawn(async move {
                        if refresh_quests_inner(&cl, &sh, &nf).await {
                            let _ = tx.send(EngineCmd::RediscoverSession);
                        } else {
                            auto_claim_completed_if_enabled(&cl, &sh, &nf, &att).await;
                            let should_autostart =
                                sh.lock().map(|s| s.options.auto_start).unwrap_or(false);
                            if should_autostart {
                                let _ = tx.send(EngineCmd::StartAll);
                            }
                        }
                        if need_secondary_scan {
                            let extra = validate_leveldb_accounts_silently(&props).await;
                            if !extra.is_empty() {
                                let _ = tx.send(EngineCmd::MergeAccounts(extra));
                            }
                        }
                    });
                }
            }
            EngineCmd::RediscoverSession => {
                let prev_user_id = shared
                    .lock()
                    .ok()
                    .and_then(|s| s.user.as_ref().map(|u| u.id.clone()));
                batch_gen.fetch_add(1, Ordering::SeqCst);
                stop_all_tasks(&mut batch_cancel_tx, &quest_cancels);
                if let Some(act) = active.take() {
                    if let Some(gw) = act.gateway {
                        gw.close_cleanly().await;
                    }
                }
                attempted_auto_claims.lock().await.clear();
                known_accounts.retain(|a| a.source == "Manual Token");
                let _ = clear_saved_session();
                push_log(
                    &shared,
                    &notify,
                    "SESSION",
                    "Scanning Discord Desktop accounts...",
                    LogLevel::Info,
                );
                active = bootstrap_session(
                    &shared,
                    &notify,
                    &self_tx,
                    &mut known_accounts,
                    prev_user_id.as_deref(),
                    true,
                )
                .await;
                if active.is_some() {
                    let _ = self_tx.send(EngineCmd::RefreshQuests);
                }
            }
            EngineCmd::SwitchAccount(target_id) => {
                let already_active = shared
                    .lock()
                    .ok()
                    .and_then(|s| s.user.as_ref().map(|u| u.id == target_id))
                    .unwrap_or(false);
                if already_active && active.is_some() {
                    continue;
                }
                let Some(target) = known_accounts
                    .iter()
                    .find(|a| a.user.id == target_id)
                    .cloned()
                else {
                    push_log(
                        &shared,
                        &notify,
                        "AUTH",
                        "Selected account not in cache; scanning Discord Desktop...",
                        LogLevel::Info,
                    );
                    let _ = self_tx.send(EngineCmd::RediscoverSession);
                    continue;
                };

                batch_gen.fetch_add(1, Ordering::SeqCst);
                stop_all_tasks(&mut batch_cancel_tx, &quest_cancels);
                if let Some(act) = active.take() {
                    if let Some(gw) = act.gateway {
                        gw.close_cleanly().await;
                    }
                }
                attempted_auto_claims.lock().await.clear();
                if let Ok(mut st) = shared.lock() {
                    st.connection = ConnectionState::Connecting;
                    st.status_detail = format!("Switching to @{}...", target.user.username);
                    st.quests.clear();
                    st.live_seconds_done.clear();
                    st.active_quest_ids.clear();
                    st.manual_claim_ids.clear();
                    st.running_batch = false;
                }
                notify();

                let build_num = shared
                    .lock()
                    .map(|s| s.build_number)
                    .unwrap_or(DEFAULT_BUILD_NUMBER);
                let props = SuperProperties::desktop_default(build_num);
                if let Some(act) = try_connect_with_token(
                    &target.token,
                    &target.source,
                    props,
                    &mut known_accounts,
                    &shared,
                    &notify,
                )
                .await
                {
                    active = Some(act);
                    let _ = self_tx.send(EngineCmd::RefreshQuests);
                } else {
                    known_accounts.retain(|a| a.user.id != target_id);
                    sync_accounts_to_shared(&known_accounts, &shared);
                    notify();
                    let _ = self_tx.send(EngineCmd::RediscoverSession);
                }
            }
            EngineCmd::MergeAccounts(extra) => {
                let before = known_accounts.len();
                merge_into_accounts(&mut known_accounts, extra, &shared);
                if known_accounts.len() > before {
                    if let Some(ref act) = active {
                        if let Some(cur_user) = shared.lock().ok().and_then(|s| s.user.clone()) {
                            let src = shared
                                .lock()
                                .ok()
                                .and_then(|s| s.token_source.clone())
                                .unwrap_or_else(|| "Discord LevelDB".to_string());
                            let _ = save_session(&act.token, &cur_user, &src, &known_accounts);
                        }
                    }
                    notify();
                }
            }
            EngineCmd::ManualToken(token) => {
                batch_gen.fetch_add(1, Ordering::SeqCst);
                stop_all_tasks(&mut batch_cancel_tx, &quest_cancels);
                if let Some(act) = active.take() {
                    if let Some(gw) = act.gateway {
                        gw.close_cleanly().await;
                    }
                }
                attempted_auto_claims.lock().await.clear();
                let trimmed = token.trim().trim_matches('"').to_string();
                if trimmed.is_empty() {
                    push_log(
                        &shared,
                        &notify,
                        "AUTH",
                        "Token cannot be empty.",
                        LogLevel::Warn,
                    );
                    continue;
                }
                let build_num = shared
                    .lock()
                    .map(|s| s.build_number)
                    .unwrap_or(DEFAULT_BUILD_NUMBER);
                let props = SuperProperties::desktop_default(build_num);
                if let Some(act) = try_connect_with_token(
                    &trimmed,
                    "Manual Token",
                    props,
                    &mut known_accounts,
                    &shared,
                    &notify,
                )
                .await
                {
                    active = Some(act);
                    let _ = self_tx.send(EngineCmd::RefreshQuests);
                }
            }
            EngineCmd::RefreshQuests => {
                let Some(ref act) = active else {
                    push_log(
                        &shared,
                        &notify,
                        "REFRESH",
                        "Still connecting — scanning session first...",
                        LogLevel::Info,
                    );
                    continue;
                };
                let cl = act.client.clone();
                let sh = Arc::clone(&shared);
                let nf = Arc::clone(&notify);
                let tx = self_tx.clone();
                let att = Arc::clone(&attempted_auto_claims);
                tokio::spawn(async move {
                    if refresh_quests_inner(&cl, &sh, &nf).await {
                        let _ = tx.send(EngineCmd::RediscoverSession);
                    } else {
                        auto_claim_completed_if_enabled(&cl, &sh, &nf, &att).await;
                    }
                });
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
                        push_log(
                            &shared,
                            &notify,
                            "CLAIM",
                            "No unclaimed completed quests.",
                            LogLevel::Info,
                        );
                    } else {
                        let client = act.client.clone();
                        let sh = Arc::clone(&shared);
                        let nf = Arc::clone(&notify);
                        tokio::spawn(async move {
                            for uq in unclaimed {
                                try_claim_quest(&client, &uq, &sh, &nf).await;
                            }
                            let _ = refresh_quests_inner(&client, &sh, &nf).await;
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
                        let nf = Arc::clone(&notify);
                        tokio::spawn(async move {
                            try_claim_quest(&client, &q, &sh, &nf).await;
                            let _ = refresh_quests_inner(&client, &sh, &nf).await;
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
                            &notify,
                            "SKIP",
                            &format!("Skipping quest {quest_id}..."),
                            LogLevel::Warn,
                        );
                    }
                }
            }
            EngineCmd::StopAll => {
                batch_gen.fetch_add(1, Ordering::SeqCst);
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
                notify();
                push_log(
                    &shared,
                    &notify,
                    "STOP",
                    "Stopped active quest runner & cleared Discord presence.",
                    LogLevel::Warn,
                );
            }
            EngineCmd::StartAll | EngineCmd::StartSingle(_) => {
                let is_running = shared.lock().map(|s| s.running_batch).unwrap_or(false);
                if is_running {
                    push_log(
                        &shared,
                        &notify,
                        "QUEUE",
                        "Quest runner is already active.",
                        LogLevel::Warn,
                    );
                    continue;
                }
                let Some(ref act) = active else {
                    push_log(
                        &shared,
                        &notify,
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

                if refresh_quests_inner(&act.client, &shared, &notify).await {
                    let _ = self_tx.send(EngineCmd::RediscoverSession);
                    continue;
                }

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

                if target_id.is_none() && opts.auto_claim {
                    auto_claim_completed_if_enabled(
                        &act.client,
                        &shared,
                        &notify,
                        &attempted_auto_claims,
                    )
                    .await;
                }

                if queue.is_empty() {
                    push_log(
                        &shared,
                        &notify,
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
                notify();

                let client = act.client.clone();
                let gateway = act.gateway.clone();
                let sh = Arc::clone(&shared);
                let nf = Arc::clone(&notify);
                let q_cancels = Arc::clone(&quest_cancels);
                let concurrent = opts.concurrent_mode && target_id.is_none();

                push_log(
                    &sh,
                    &nf,
                    "QUEUE",
                    &format!(
                        "Starting {} quest(s) in {} mode...",
                        queue.len(),
                        if concurrent { "concurrent" } else { "sequential" }
                    ),
                    LogLevel::Info,
                );

                let my_gen = batch_gen.fetch_add(1, Ordering::SeqCst) + 1;
                let gen_ref = Arc::clone(&batch_gen);

                tokio::spawn(async move {
                    if concurrent {
                        let futs = queue.into_iter().map(|q| {
                            let cl = client.clone();
                            let gw = gateway.clone();
                            let o = opts.clone();
                            let s = Arc::clone(&sh);
                            let n = Arc::clone(&nf);
                            let brx = b_rx.clone();
                            let qc = Arc::clone(&q_cancels);
                            async move {
                                execute_single_quest(cl, gw, q, o, s, n, brx, qc).await;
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
                                Arc::clone(&nf),
                                b_rx.clone(),
                                Arc::clone(&q_cancels),
                            )
                            .await;
                        }
                    }

                    if gen_ref.load(Ordering::SeqCst) == my_gen && !*b_rx.borrow() {
                        if let Some(ref gw) = gateway {
                            gw.clear_presence();
                        }
                        if let Ok(mut st) = sh.lock() {
                            st.running_batch = false;
                            st.active_quest_ids.clear();
                        }
                        let _ = refresh_quests_inner(&client, &sh, &nf).await;
                        push_log(&sh, &nf, "DONE", "Quest queue finished.", LogLevel::Success);
                    }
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

async fn resolve_build_number(shared: &Arc<Mutex<SharedAppState>>, notify: &StateNotifier) -> u64 {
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
        notify,
        "INIT",
        &format!("Synced Discord client build #{num}"),
        LogLevel::Info,
    );
    num
}

fn sync_accounts_to_shared(accounts: &[LoadedAccount], shared: &Arc<Mutex<SharedAppState>>) {
    if let Ok(mut st) = shared.lock() {
        st.accounts = accounts.to_vec();
    }
}

fn merge_into_accounts(
    known: &mut Vec<LoadedAccount>,
    incoming: Vec<LoadedAccount>,
    shared: &Arc<Mutex<SharedAppState>>,
) {
    for acc in incoming {
        if let Some(existing) = known.iter_mut().find(|x| x.user.id == acc.user.id) {
            existing.token = acc.token;
            existing.user = acc.user;
            existing.source = acc.source;
        } else {
            known.push(acc);
        }
    }
    sync_accounts_to_shared(known, shared);
}

async fn validate_leveldb_accounts_silently(super_props: &SuperProperties) -> Vec<LoadedAccount> {
    let (candidates, _) = tokio::task::spawn_blocking(discover_discord_tokens)
        .await
        .unwrap_or_else(|_| (Vec::new(), Vec::new()));
    let futs = candidates.into_iter().map(|cand| {
        let props = super_props.clone();
        async move {
            let client = DiscordClient::new(&cand.token, props).ok()?;
            let user = client.get_current_user().await.ok()?;
            Some(LoadedAccount {
                token: cand.token,
                user,
                source: cand.source,
            })
        }
    });
    join_all(futs).await.into_iter().flatten().collect()
}

async fn bootstrap_session(
    shared: &Arc<Mutex<SharedAppState>>,
    notify: &StateNotifier,
    self_tx: &mpsc::UnboundedSender<EngineCmd>,
    known_accounts: &mut Vec<LoadedAccount>,
    previous_user_id: Option<&str>,
    force_rediscover: bool,
) -> Option<ActiveContext> {
    if let Ok(mut st) = shared.lock() {
        st.connection = ConnectionState::Connecting;
        st.status_detail = "Connecting...".to_string();
    }
    notify();

    let patched = patch_discord_devtools_settings();
    if !patched.is_empty() {
        push_log(
            shared,
            notify,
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

    let sh_build = Arc::clone(shared);
    let nf_build = Arc::clone(notify);
    let tx_build = self_tx.clone();
    tokio::spawn(async move {
        if let Ok(num) = tokio::time::timeout(
            Duration::from_secs(15),
            resolve_build_number(&sh_build, &nf_build),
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

    if !force_rediscover {
        match load_saved_session() {
            Ok(Some(saved)) => {
                merge_into_accounts(known_accounts, saved.accounts.clone(), shared);
                if let Ok(mut st) = shared.lock() {
                    st.connection = ConnectionState::Connecting;
                    st.status_detail = "Verifying saved session...".to_string();
                    st.user = Some(saved.user.clone());
                    st.token_source = Some(saved.source.clone());
                }
                notify();

                if let Ok(client) = DiscordClient::new(&saved.token, super_props.clone()) {
                    match client.get_current_user().await {
                        Ok(fresh_user) => {
                            merge_into_accounts(
                                known_accounts,
                                vec![LoadedAccount {
                                    token: saved.token.clone(),
                                    user: fresh_user.clone(),
                                    source: saved.source.clone(),
                                }],
                                shared,
                            );
                            let _ = save_session(
                                &saved.token,
                                &fresh_user,
                                &saved.source,
                                known_accounts,
                            );
                            push_log(
                                shared,
                                notify,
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
                                    notify,
                                )
                                .await,
                            );
                        }
                        Err(DiscordApiError::Unauthorized) => {
                            push_log(
                                shared,
                                notify,
                                "SESSION",
                                "Saved token returned 401 Unauthorized; re-discovering...",
                                LogLevel::Warn,
                            );
                            known_accounts.retain(|a| a.user.id != saved.user.id);
                            sync_accounts_to_shared(known_accounts, shared);
                            let _ = clear_saved_session();
                        }
                        Err(e) => {
                            push_log(
                                shared,
                                notify,
                                "WARN",
                                &format!(
                                    "Could not verify saved session ({e}); retrying discovery..."
                                ),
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
                    notify,
                    "SESSION",
                    &format!("Ignoring unreadable session.json ({e})"),
                    LogLevel::Warn,
                );
            }
        }
    }

    if let Ok(mut st) = shared.lock() {
        st.connection = ConnectionState::Connecting;
        st.status_detail = "Scanning Discord Desktop LevelDB...".to_string();
        st.discovery_notes.clear();
    }
    notify();

    let (candidates, notes) = tokio::task::spawn_blocking(discover_discord_tokens)
        .await
        .unwrap_or_else(|e| (Vec::new(), vec![format!("Discovery task failed: {e}")]));
    for note in &notes {
        push_log(shared, notify, "DISCOVERY", note, LogLevel::Info);
    }
    if let Ok(mut st) = shared.lock() {
        st.discovery_notes = notes;
    }

    // Validate ALL unique LevelDB candidate tokens in parallel so multi-account switcher discovers every account.
    let futs = candidates.into_iter().map(|cand| {
        let props = super_props.clone();
        async move {
            let client = match DiscordClient::new(&cand.token, props) {
                Ok(c) => c,
                Err(e) => return Err((cand.source, false, e.to_string())),
            };
            match client.get_current_user().await {
                Ok(user) => Ok((cand, user, client)),
                Err(DiscordApiError::Unauthorized) => {
                    Err((cand.source, true, "401 Unauthorized".to_string()))
                }
                Err(e) => Err((cand.source, false, e.to_string())),
            }
        }
    });
    let validated = join_all(futs).await;

    let mut discovered_valid: Vec<(LoadedAccount, DiscordClient)> = Vec::new();
    let mut last_api_err: Option<String> = None;
    for item in validated {
        match item {
            Ok((cand, user, client)) => {
                if !discovered_valid.iter().any(|(a, _)| a.user.id == user.id) {
                    discovered_valid.push((
                        LoadedAccount {
                            token: cand.token,
                            user,
                            source: cand.source,
                        },
                        client,
                    ));
                }
            }
            Err((src, true, _)) => {
                push_log(
                    shared,
                    notify,
                    "AUTH",
                    &format!("Candidate from {src} rejected (401 Unauthorized)."),
                    LogLevel::Warn,
                );
            }
            Err((src, false, msg)) => {
                last_api_err = Some(format!("Validation failed for {src}: {msg}"));
            }
        }
    }

    let leveldb_accounts: Vec<LoadedAccount> =
        discovered_valid.iter().map(|(a, _)| a.clone()).collect();
    merge_into_accounts(known_accounts, leveldb_accounts, shared);

    if !known_accounts.is_empty() {
        // Choose target account:
        // If re-scanning from a previous account and another valid account exists, switch to it
        // cleanly even if Discord Desktop hasn't flushed its updated active `token` key to disk yet.
        let chosen_idx = if let Some(prev_id) = previous_user_id {
            if let Some(pos) = known_accounts.iter().position(|a| a.user.id == prev_id) {
                if known_accounts.len() > 1 {
                    (pos + 1) % known_accounts.len()
                } else {
                    0
                }
            } else {
                0
            }
        } else {
            0
        };

        let chosen = known_accounts[chosen_idx].clone();
        let client = discovered_valid
            .into_iter()
            .find(|(a, _)| a.user.id == chosen.user.id)
            .map(|(_, c)| c)
            .or_else(|| DiscordClient::new(&chosen.token, super_props.clone()).ok());

        if let Some(client) = client {
            if let Err(e) = save_session(
                &chosen.token,
                &chosen.user,
                &chosen.source,
                known_accounts,
            ) {
                push_log(
                    shared,
                    notify,
                    "WARN",
                    &format!("Authenticated, but failed to write session.json: {e}"),
                    LogLevel::Warn,
                );
            } else {
                push_log(
                    shared,
                    notify,
                    "SESSION",
                    &format!(
                        "Connected @{} ({} account(s) ready)",
                        chosen.user.username,
                        known_accounts.len()
                    ),
                    LogLevel::Success,
                );
            }
            return Some(
                finalize_connected(
                    client,
                    &chosen.token,
                    chosen.user,
                    &chosen.source,
                    super_props,
                    shared,
                    notify,
                )
                .await,
            );
        }
    }

    if let Some(err_msg) = last_api_err {
        push_log(shared, notify, "ERROR", &err_msg, LogLevel::Error);
    }

    if let Ok(mut st) = shared.lock() {
        st.connection = ConnectionState::NeedsLogin;
        st.status_detail = "Not Connected (paste token in Settings)".to_string();
        st.user = None;
        st.gateway_connected = false;
    }
    push_log(
        shared,
        notify,
        "AUTH",
        "Auto-discovery found no active token. Log into Discord Desktop and retry, or paste a token in Settings.",
        LogLevel::Warn,
    );
    None
}

async fn try_connect_with_token(
    token: &str,
    source: &str,
    super_props: SuperProperties,
    known_accounts: &mut Vec<LoadedAccount>,
    shared: &Arc<Mutex<SharedAppState>>,
    notify: &StateNotifier,
) -> Option<ActiveContext> {
    let client = DiscordClient::new(token, super_props.clone()).ok()?;
    match client.get_current_user().await {
        Ok(user) => {
            merge_into_accounts(
                known_accounts,
                vec![LoadedAccount {
                    token: token.to_string(),
                    user: user.clone(),
                    source: source.to_string(),
                }],
                shared,
            );
            if let Err(e) = save_session(token, &user, source, known_accounts) {
                push_log(
                    shared,
                    notify,
                    "WARN",
                    &format!("Authenticated, but failed to write session.json: {e}"),
                    LogLevel::Warn,
                );
            } else {
                push_log(
                    shared,
                    notify,
                    "SESSION",
                    &format!("Encrypted session saved via {source}"),
                    LogLevel::Success,
                );
            }
            Some(
                finalize_connected(client, token, user, source, super_props, shared, notify).await,
            )
        }
        Err(DiscordApiError::Unauthorized) => {
            push_log(
                shared,
                notify,
                "AUTH",
                &format!("Candidate from {source} rejected (401 Unauthorized)."),
                LogLevel::Warn,
            );
            None
        }
        Err(e) => {
            push_log(
                shared,
                notify,
                "ERROR",
                &format!("Validation failed for {source}: {e}"),
                LogLevel::Error,
            );
            if let Ok(mut st) = shared.lock() {
                st.connection = ConnectionState::Error;
                st.status_detail = format!("API error: {e}");
            }
            notify();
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
    notify: &StateNotifier,
) -> ActiveContext {
    let display = user.display_name();
    if let Ok(mut st) = shared.lock() {
        st.connection = ConnectionState::Connected;
        st.status_detail = "Connected".to_string();
        st.user = Some(user);
        st.token_source = Some(source.to_string());
    }
    push_log(
        shared,
        notify,
        "AUTH",
        &format!("Signed in as {display}"),
        LogLevel::Success,
    );

    let gateway = match GatewayHandle::connect(token, &super_props).await {
        Ok(gw) => {
            if let Ok(mut st) = shared.lock() {
                st.gateway_connected = true;
            }
            push_log(
                shared,
                notify,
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
                notify,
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

async fn refresh_quests_inner(
    client: &DiscordClient,
    shared: &Arc<Mutex<SharedAppState>>,
    notify: &StateNotifier,
) -> bool {
    if let Ok(mut st) = shared.lock() {
        st.is_refreshing = true;
    }
    notify();

    let result = client.get_quests().await;

    if let Ok(mut st) = shared.lock() {
        st.is_refreshing = false;
    }

    match result {
        Ok((raw, warnings)) => {
            for w in warnings {
                push_log(shared, notify, "WARN", &w, LogLevel::Warn);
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
                notify,
                "QUESTS",
                &format!("Loaded {count} quest(s) from /quests/@me"),
                LogLevel::Info,
            );
            false
        }
        Err(DiscordApiError::Unauthorized) => {
            push_log(
                shared,
                notify,
                "AUTH",
                "Session token expired (401); auto-reauthenticating from Discord Desktop...",
                LogLevel::Warn,
            );
            true
        }
        Err(e) => {
            push_log(
                shared,
                notify,
                "ERROR",
                &format!("Failed to fetch quests: {e}"),
                LogLevel::Error,
            );
            false
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn execute_single_quest(
    client: DiscordClient,
    gateway: Option<GatewayHandle>,
    mut quest: NormalizedQuest,
    opts: EngineOptions,
    shared: Arc<Mutex<SharedAppState>>,
    notify: StateNotifier,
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
    notify();

    let completed = 'run: {
        if is_cancelled(&batch_cancel, &q_rx) {
            break 'run false;
        }

        if quest.enrolled_at.is_none() {
            if !opts.auto_enroll {
                push_log(
                    &shared,
                    &notify,
                    "SKIP",
                    &format!("Skipped unenrolled quest '{}'", quest.name),
                    LogLevel::Warn,
                );
                break 'run false;
            }
            push_log(
                &shared,
                &notify,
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
                        &notify,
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
                run_video_quest(&client, &quest, &shared, &notify, &batch_cancel, &q_rx).await
            }
            TaskType::PlayOnDesktop => {
                run_play_on_desktop(
                    &client,
                    gateway.as_ref(),
                    &quest,
                    &shared,
                    &notify,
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
                    &notify,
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
                    &notify,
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
            try_claim_quest(&client, &quest, &shared, &notify).await;
        }
    }

    if let Ok(mut st) = shared.lock() {
        st.active_quest_ids.remove(&quest.id);
    }
    if let Ok(mut map) = quest_cancels.lock() {
        map.remove(&quest.id);
    }
    notify();
}

async fn run_video_quest(
    client: &DiscordClient,
    quest: &NormalizedQuest,
    shared: &Arc<Mutex<SharedAppState>>,
    notify: &StateNotifier,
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
        notify,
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
                    update_quest_live_progress(shared, notify, &quest.id, done);
                    completed = is_done;
                    if completed || done >= needed {
                        break;
                    }
                }
                Err(DiscordApiError::RateLimited { retry_after }) => {
                    push_log(
                        shared,
                        notify,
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
                        notify,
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
        update_quest_live_progress(shared, notify, &quest.id, needed);
        push_log(
            shared,
            notify,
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
    notify: &StateNotifier,
    batch_cancel: &watch::Receiver<bool>,
    q_cancel: &watch::Receiver<bool>,
) -> bool {
    let Some(ref app_id) = quest.application_id else {
        push_log(
            shared,
            notify,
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
            notify,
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
        notify,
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
    notify: &StateNotifier,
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
            notify,
            "ERROR",
            &format!("No DM or voice channel available for '{}'", quest.name),
            LogLevel::Error,
        );
        return false;
    };

    let stream_key = format!("call:{cid}:1");
    push_log(
        shared,
        notify,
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
        notify,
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
    notify: &StateNotifier,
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
                notify,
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
                notify,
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
        notify,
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
        notify,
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
    notify: &StateNotifier,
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
                update_quest_live_progress(shared, notify, &quest.id, confirmed_done);
                push_log(
                    shared,
                    notify,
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
                    update_quest_live_progress(shared, notify, &quest.id, needed);
                    push_log(
                        shared,
                        notify,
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
                    notify,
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
                    notify,
                    "WARN",
                    &format!("{tag} heartbeat error ({errors}/5) on '{}': {e}", quest.name),
                    LogLevel::Warn,
                );
                if errors >= 5 {
                    push_log(
                        shared,
                        notify,
                        "ERROR",
                        &format!("Aborted '{}' after 5 heartbeat errors.", quest.name),
                        LogLevel::Error,
                    );
                    return false;
                }
            }
        }

        let cap = confirmed_done
            .saturating_add(HEARTBEAT_INTERVAL_SECS)
            .min(needed.saturating_sub(1));
        for tick in 1..=HEARTBEAT_INTERVAL_SECS {
            if sleep_or_cancel(Duration::from_secs(1), batch_cancel, q_cancel).await {
                return false;
            }
            let interp = confirmed_done.saturating_add(tick).min(cap);
            update_quest_live_progress(shared, notify, &quest.id, interp);
        }
    }
}

async fn auto_claim_completed_if_enabled(
    client: &DiscordClient,
    shared: &Arc<Mutex<SharedAppState>>,
    notify: &StateNotifier,
    attempted: &Arc<tokio::sync::Mutex<HashSet<String>>>,
) {
    let mut att = attempted.lock().await;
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
                            && !att.contains(&q.id)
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
        att.insert(q.id.clone());
        if try_claim_quest(client, &q, shared, notify).await {
            any_claimed = true;
        }
    }
    drop(att);

    if any_claimed {
        let _ = refresh_quests_inner(client, shared, notify).await;
    }
}

async fn try_claim_quest(
    client: &DiscordClient,
    quest: &NormalizedQuest,
    shared: &Arc<Mutex<SharedAppState>>,
    notify: &StateNotifier,
) -> bool {
    push_log(
        shared,
        notify,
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
                notify,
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
                notify,
                "MANUAL",
                &format!(
                    "Verification/CAPTCHA required to claim '{}'. Click 'Claim in Discord' on the card.",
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
                notify,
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
    notify: &StateNotifier,
    quest_id: &str,
    seconds_done: u64,
) {
    if let Ok(mut st) = shared.lock() {
        st.live_seconds_done
            .insert(quest_id.to_string(), seconds_done);
    }
    notify();
}

fn push_log(
    shared: &Arc<Mutex<SharedAppState>>,
    notify: &StateNotifier,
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
    notify();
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
