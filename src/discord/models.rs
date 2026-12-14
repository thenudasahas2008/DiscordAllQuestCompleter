use chrono::{DateTime, Utc};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::fmt;

pub const TASK_PRIORITY: &[&str] = &[
    "WATCH_VIDEO",
    "WATCH_VIDEO_ON_MOBILE",
    "PLAY_ACTIVITY",
    "PLAY_ON_DESKTOP",
    "STREAM_ON_DESKTOP",
    "ACHIEVEMENT_IN_ACTIVITY",
    "ACHIEVEMENT_IN_GAME",
    "ACHIEVEMENT_IN_PLATFORM",
    "PLAY_ON_XBOX",
    "PLAY_ON_PLAYSTATION",
];

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum TaskType {
    WatchVideo,
    WatchVideoOnMobile,
    PlayOnDesktop,
    StreamOnDesktop,
    PlayActivity,
    AchievementInActivity,
    AchievementInGame,
    AchievementInPlatform,
    PlayOnXbox,
    PlayOnPlaystation,
    Unknown(String),
}

impl TaskType {
    pub fn from_api_str(s: &str) -> Self {
        match s {
            "WATCH_VIDEO" => Self::WatchVideo,
            "WATCH_VIDEO_ON_MOBILE" => Self::WatchVideoOnMobile,
            "PLAY_ON_DESKTOP" => Self::PlayOnDesktop,
            "STREAM_ON_DESKTOP" => Self::StreamOnDesktop,
            "PLAY_ACTIVITY" => Self::PlayActivity,
            "ACHIEVEMENT_IN_ACTIVITY" => Self::AchievementInActivity,
            "ACHIEVEMENT_IN_GAME" => Self::AchievementInGame,
            "ACHIEVEMENT_IN_PLATFORM" => Self::AchievementInPlatform,
            "PLAY_ON_XBOX" => Self::PlayOnXbox,
            "PLAY_ON_PLAYSTATION" => Self::PlayOnPlaystation,
            other => Self::Unknown(other.to_string()),
        }
    }

    pub fn as_api_str(&self) -> &str {
        match self {
            Self::WatchVideo => "WATCH_VIDEO",
            Self::WatchVideoOnMobile => "WATCH_VIDEO_ON_MOBILE",
            Self::PlayOnDesktop => "PLAY_ON_DESKTOP",
            Self::StreamOnDesktop => "STREAM_ON_DESKTOP",
            Self::PlayActivity => "PLAY_ACTIVITY",
            Self::AchievementInActivity => "ACHIEVEMENT_IN_ACTIVITY",
            Self::AchievementInGame => "ACHIEVEMENT_IN_GAME",
            Self::AchievementInPlatform => "ACHIEVEMENT_IN_PLATFORM",
            Self::PlayOnXbox => "PLAY_ON_XBOX",
            Self::PlayOnPlaystation => "PLAY_ON_PLAYSTATION",
            Self::Unknown(s) => s.as_str(),
        }
    }

    pub fn is_auto_completable(&self) -> bool {
        matches!(
            self,
            Self::WatchVideo
                | Self::WatchVideoOnMobile
                | Self::PlayOnDesktop
                | Self::StreamOnDesktop
                | Self::PlayActivity
        )
    }

    pub fn is_interactive(&self) -> bool {
        matches!(self, Self::AchievementInActivity)
    }

    /// Execution priority: fast video & activity quests run before 15-minute desktop/stream quests.
    pub fn execution_priority(&self) -> u8 {
        match self {
            Self::WatchVideo | Self::WatchVideoOnMobile => 0,
            Self::PlayActivity => 1,
            Self::PlayOnDesktop => 2,
            Self::StreamOnDesktop => 3,
            _ => 4,
        }
    }
}

impl fmt::Display for TaskType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_api_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuestState {
    Claimed,
    Completed,
    Expired,
    Enrolled,
    Ready,
    Interactive,
    Unsupported,
}

impl fmt::Display for QuestState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let label = match self {
            Self::Claimed => "CLAIMED",
            Self::Completed => "COMPLETED",
            Self::Expired => "EXPIRED",
            Self::Enrolled => "ENROLLED",
            Self::Ready => "READY",
            Self::Interactive => "INTERACTIVE",
            Self::Unsupported => "UNSUPPORTED",
        };
        f.write_str(label)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserProfile {
    pub id: String,
    pub username: String,
    pub global_name: Option<String>,
    pub discriminator: Option<String>,
    pub avatar: Option<String>,
}

impl UserProfile {
    pub fn display_name(&self) -> String {
        if let Some(ref global) = self.global_name {
            if !global.is_empty() {
                return format!("{global} (@{})", self.username);
            }
        }
        match self.discriminator.as_deref() {
            Some(d) if d != "0" && !d.is_empty() => format!("{}#{d}", self.username),
            _ => self.username.clone(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Quest {
    pub id: String,
    pub config: QuestConfig,
    #[serde(alias = "userStatus")]
    pub user_status: Option<UserStatus>,
    #[serde(alias = "trafficMetadataSealed")]
    pub traffic_metadata_sealed: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct QuestConfig {
    pub application: Option<QuestApplication>,
    #[serde(alias = "expiresAt")]
    pub expires_at: Option<String>,
    pub messages: Option<QuestMessages>,
    #[serde(alias = "taskConfig")]
    pub task_config: Option<TaskConfig>,
    #[serde(alias = "taskConfigV2")]
    pub task_config_v2: Option<TaskConfig>,
    #[serde(alias = "rewardsConfig")]
    pub rewards_config: Option<RewardsConfig>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct QuestApplication {
    pub id: Option<String>,
    pub name: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct QuestMessages {
    #[serde(alias = "questName")]
    pub quest_name: Option<String>,
    #[serde(alias = "rewardName")]
    pub reward_name: Option<String>,
    #[serde(alias = "gameTitle")]
    pub game_title: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TaskConfig {
    #[serde(default)]
    pub tasks: HashMap<String, Option<TaskDetail>>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TaskDetail {
    #[serde(default, deserialize_with = "deserialize_u64_lenient")]
    pub target: u64,
    pub applications: Option<Vec<TaskApplication>>,
}

fn deserialize_u64_lenient<'de, D>(deserializer: D) -> Result<u64, D::Error>
where
    D: Deserializer<'de>,
{
    let v = Option::<Value>::deserialize(deserializer)?;
    Ok(match v {
        Some(Value::Number(n)) => n
            .as_u64()
            .or_else(|| n.as_f64().map(|f| f.max(0.0).round() as u64))
            .unwrap_or(0),
        Some(Value::String(s)) => s.parse::<u64>().unwrap_or(0),
        _ => 0,
    })
}

#[derive(Debug, Clone, Deserialize)]
pub struct TaskApplication {
    pub id: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RewardsConfig {
    #[serde(default)]
    pub rewards: Vec<Option<Reward>>,
    #[serde(default)]
    pub platforms: Vec<Option<i64>>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Reward {
    #[serde(rename = "type")]
    pub reward_type: Option<i64>,
    pub name: Option<String>,
    pub messages: Option<RewardMessages>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RewardMessages {
    pub name: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UserStatus {
    #[serde(alias = "enrolledAt")]
    pub enrolled_at: Option<String>,
    #[serde(alias = "completedAt")]
    pub completed_at: Option<String>,
    #[serde(alias = "claimedAt")]
    pub claimed_at: Option<String>,
    #[serde(alias = "streamProgressSeconds")]
    pub stream_progress_seconds: Option<f64>,
    #[serde(default)]
    pub progress: HashMap<String, Option<TaskProgress>>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TaskProgress {
    #[serde(default, deserialize_with = "deserialize_f64_lenient")]
    pub value: f64,
}

fn deserialize_f64_lenient<'de, D>(deserializer: D) -> Result<f64, D::Error>
where
    D: Deserializer<'de>,
{
    let v = Option::<Value>::deserialize(deserializer)?;
    Ok(match v {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0),
        Some(Value::String(s)) => s.parse::<f64>().unwrap_or(0.0),
        _ => 0.0,
    })
}

#[derive(Debug, Clone)]
pub struct NormalizedQuest {
    pub id: String,
    pub name: String,
    pub application_id: Option<String>,
    pub application_name: String,
    pub reward_name: String,
    pub claim_platform: i64,
    pub is_orb_reward: bool,
    pub task_type: TaskType,
    pub seconds_needed: u64,
    pub seconds_done: u64,
    pub enrolled_at: Option<DateTime<Utc>>,
    pub completed_at: Option<DateTime<Utc>>,
    pub claimed_at: Option<DateTime<Utc>>,
    pub expires_at: Option<DateTime<Utc>>,
    pub expired: bool,
    pub state: QuestState,
    pub traffic_metadata_sealed: Option<String>,
}

impl NormalizedQuest {
    pub fn from_raw(quest: &Quest, now: DateTime<Utc>) -> Self {
        let task_config = quest
            .config
            .task_config_v2
            .as_ref()
            .filter(|tc| tc.tasks.values().any(Option::is_some))
            .or(quest.config.task_config.as_ref());

        let (task_key, task_detail) = match task_config {
            Some(tc) => {
                if let Some(preferred) = TASK_PRIORITY
                    .iter()
                    .find(|k| tc.tasks.get(**k).and_then(|v| v.as_ref()).is_some())
                {
                    (
                        (*preferred).to_string(),
                        tc.tasks.get(*preferred).and_then(|v| v.as_ref()),
                    )
                } else if let Some((k, v)) =
                    tc.tasks.iter().find_map(|(k, v)| v.as_ref().map(|d| (k, d)))
                {
                    (k.clone(), Some(v))
                } else {
                    ("UNKNOWN".to_string(), None)
                }
            }
            None => ("UNKNOWN".to_string(), None),
        };

        let task_type = TaskType::from_api_str(&task_key);
        let seconds_needed = task_detail.map(|t| t.target).unwrap_or(0);

        let user_status = quest.user_status.as_ref();
        let raw_progress = user_status
            .and_then(|us| {
                us.progress
                    .get(&task_key)
                    .and_then(|p| p.as_ref())
                    .map(|p| p.value)
                    .or(us.stream_progress_seconds)
            })
            .unwrap_or(0.0);

        let enrolled_at = user_status
            .and_then(|us| us.enrolled_at.as_deref())
            .and_then(parse_iso_datetime);
        let completed_at = user_status
            .and_then(|us| us.completed_at.as_deref())
            .and_then(parse_iso_datetime);
        let claimed_at = user_status
            .and_then(|us| us.claimed_at.as_deref())
            .and_then(parse_iso_datetime);
        let expires_at = quest
            .config
            .expires_at
            .as_deref()
            .and_then(parse_iso_datetime);

        let expired = expires_at.map(|exp| exp <= now).unwrap_or(false);

        let seconds_done = if completed_at.is_some() {
            seconds_needed
        } else {
            let floored = raw_progress.max(0.0).floor() as u64;
            if seconds_needed > 0 {
                floored.min(seconds_needed)
            } else {
                floored
            }
        };

        let supported = task_type.is_auto_completable();
        let interactive = task_type.is_interactive();

        let state = if claimed_at.is_some() {
            QuestState::Claimed
        } else if completed_at.is_some() {
            QuestState::Completed
        } else if expired {
            QuestState::Expired
        } else if !supported && interactive {
            QuestState::Interactive
        } else if !supported {
            QuestState::Unsupported
        } else if enrolled_at.is_some() {
            QuestState::Enrolled
        } else {
            QuestState::Ready
        };

        let application_name = quest
            .config
            .application
            .as_ref()
            .and_then(|a| a.name.clone())
            .unwrap_or_default();

        let application_id = quest
            .config
            .application
            .as_ref()
            .and_then(|a| a.id.clone())
            .or_else(|| {
                task_detail
                    .and_then(|t| t.applications.as_ref())
                    .and_then(|apps| apps.first())
                    .and_then(|a| a.id.clone())
            });

        let name = quest
            .config
            .messages
            .as_ref()
            .and_then(|m| m.quest_name.clone().or_else(|| m.game_title.clone()))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                if application_name.is_empty() {
                    format!("Quest {}", quest.id)
                } else {
                    application_name.clone()
                }
            });

        let rewards_cfg = quest.config.rewards_config.as_ref();
        let is_orb_reward = rewards_cfg
            .map(|rc| {
                rc.rewards
                    .iter()
                    .flatten()
                    .any(|r| r.reward_type == Some(4))
            })
            .unwrap_or(false);
        let claim_platform = if is_orb_reward {
            0
        } else {
            rewards_cfg
                .and_then(|rc| rc.platforms.iter().flatten().next().copied())
                .unwrap_or(0)
        };
        let reward_name = quest
            .config
            .messages
            .as_ref()
            .and_then(|m| m.reward_name.clone())
            .or_else(|| {
                rewards_cfg.and_then(|rc| {
                    rc.rewards.iter().flatten().next().and_then(|r| {
                        r.messages
                            .as_ref()
                            .and_then(|m| m.name.clone())
                            .or_else(|| r.name.clone())
                    })
                })
            })
            .unwrap_or_else(|| "Quest Reward".to_string());

        Self {
            id: quest.id.clone(),
            name,
            application_id,
            application_name,
            reward_name,
            claim_platform,
            is_orb_reward,
            task_type,
            seconds_needed,
            seconds_done,
            enrolled_at,
            completed_at,
            claimed_at,
            expires_at,
            expired,
            state,
            traffic_metadata_sealed: quest.traffic_metadata_sealed.clone(),
        }
    }

    pub fn progress_percent_with(&self, override_done: Option<u64>) -> f64 {
        if self.completed_at.is_some() || self.claimed_at.is_some() {
            return 100.0;
        }
        if self.seconds_needed == 0 {
            return 0.0;
        }
        let done = override_done.unwrap_or(self.seconds_done).min(self.seconds_needed);
        ((done as f64 / self.seconds_needed as f64) * 100.0).clamp(0.0, 100.0)
    }

    pub fn progress_fraction(&self, override_done: Option<u64>) -> f32 {
        (self.progress_percent_with(override_done) as f32 / 100.0).clamp(0.0, 1.0)
    }

    #[cfg(test)]
    pub fn progress_percent(&self) -> f64 {
        self.progress_percent_with(None)
    }
}

pub fn parse_iso_datetime(s: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|dt| dt.with_timezone(&Utc))
}

#[derive(Debug, Clone, Serialize)]
pub struct HeartbeatPayload {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stream_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub application_id: Option<String>,
    pub terminal: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub executable_path: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ProgressResponse {
    pub completed_at: Option<String>,
    #[serde(default)]
    pub progress: HashMap<String, Option<TaskProgress>>,
    pub user_status: Option<UserStatus>,
}

impl ProgressResponse {
    pub fn extract_progress(&self, task_key: &str) -> (Option<f64>, bool) {
        let completed = self.completed_at.is_some()
            || self
                .user_status
                .as_ref()
                .and_then(|u| u.completed_at.as_ref())
                .is_some();

        let value = self
            .progress
            .get(task_key)
            .and_then(|p| p.as_ref())
            .map(|p| p.value)
            .or_else(|| {
                self.user_status.as_ref().and_then(|u| {
                    u.progress
                        .get(task_key)
                        .and_then(|p| p.as_ref())
                        .map(|p| p.value)
                })
            });

        (value, completed)
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct AppExecutable {
    pub os: Option<String>,
    pub name: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PublicApplication {
    pub name: String,
    #[serde(default)]
    pub executables: Vec<AppExecutable>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PrivateChannel {
    pub id: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GuildSummary {
    pub id: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GuildChannel {
    pub id: String,
    #[serde(rename = "type")]
    pub channel_type: i64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn prioritizes_desktop_over_console_in_or_quests() {
        let json = serde_json::json!({
            "id": "12345",
            "config": {
                "application": { "id": "999", "name": "TestGame" },
                "expires_at": "2099-01-01T00:00:00+00:00",
                "messages": { "quest_name": "Play TestGame" },
                "task_config_v2": {
                    "tasks": {
                        "PLAY_ON_XBOX": { "target": 900 },
                        "PLAY_ON_DESKTOP": { "target": 900 }
                    }
                },
                "rewards_config": {
                    "platforms": [0],
                    "rewards": [{ "type": 4, "messages": { "name": "700 Orbs" } }]
                }
            },
            "user_status": null
        });

        let quest: Quest = serde_json::from_value(json).expect("valid quest json");
        let now = Utc.with_ymd_and_hms(2026, 12, 15, 0, 0, 0).unwrap();
        let norm = NormalizedQuest::from_raw(&quest, now);

        assert_eq!(norm.task_type, TaskType::PlayOnDesktop);
        assert_eq!(norm.seconds_needed, 900);
        assert_eq!(norm.state, QuestState::Ready);
        assert!(norm.is_orb_reward);
        assert_eq!(norm.reward_name, "700 Orbs");
    }

    #[test]
    fn calculates_progress_percent_and_claimed_state() {
        let json = serde_json::json!({
            "id": "67890",
            "config": {
                "expires_at": "2099-01-01T00:00:00+00:00",
                "messages": { "quest_name": "Watch Trailer" },
                "task_config": {
                    "tasks": {
                        "WATCH_VIDEO": { "target": 120 }
                    }
                }
            },
            "user_status": {
                "enrolled_at": "2026-12-14T10:00:00+00:00",
                "progress": {
                    "WATCH_VIDEO": { "value": 60.4 }
                }
            }
        });

        let quest: Quest = serde_json::from_value(json).expect("valid quest json");
        let now = Utc.with_ymd_and_hms(2026, 12, 15, 0, 0, 0).unwrap();
        let norm = NormalizedQuest::from_raw(&quest, now);

        assert_eq!(norm.state, QuestState::Enrolled);
        assert_eq!(norm.seconds_done, 60);
        assert!((norm.progress_percent() - 50.0).abs() < 0.01);
    }

    #[test]
    fn handles_null_task_entries_and_float_targets_in_task_config_v2() {
        let json = serde_json::json!({
            "id": "99999",
            "config": {
                "application": { "id": "111", "name": "Warframe" },
                "expires_at": "2099-01-01T00:00:00+00:00",
                "messages": { "quest_name": "Warframe Tau Play Quest" },
                "task_config_v2": {
                    "tasks": {
                        "WATCH_VIDEO": null,
                        "PLAY_ON_DESKTOP": { "target": 900.0 }
                    }
                },
                "rewards_config": {
                    "platforms": [0, null],
                    "rewards": [null, { "type": 4, "messages": { "name": "700 Orbs" } }]
                }
            },
            "user_status": null
        });

        let quest: Quest = serde_json::from_value(json).expect("should handle null entries");
        let now = Utc.with_ymd_and_hms(2026, 12, 15, 0, 0, 0).unwrap();
        let norm = NormalizedQuest::from_raw(&quest, now);

        assert_eq!(norm.task_type, TaskType::PlayOnDesktop);
        assert_eq!(norm.seconds_needed, 900);
        assert_eq!(norm.state, QuestState::Ready);
        assert!(norm.is_orb_reward);
        assert_eq!(norm.reward_name, "700 Orbs");
    }

    #[test]
    fn handles_empty_and_nested_progress_responses() {
        let empty: Option<ProgressResponse> = serde_json::from_str("null").unwrap();
        let prog = empty.unwrap_or_default();
        assert_eq!(prog.extract_progress("WATCH_VIDEO"), (None, false));

        let nested: ProgressResponse = serde_json::from_value(serde_json::json!({
            "user_status": {
                "completed_at": "2026-12-15T00:00:00+00:00",
                "progress": {
                    "WATCH_VIDEO": { "value": 30.0 },
                    "PLAY_ON_DESKTOP": null
                }
            }
        }))
        .unwrap();
        assert_eq!(nested.extract_progress("WATCH_VIDEO"), (Some(30.0), true));
        assert_eq!(nested.extract_progress("PLAY_ON_DESKTOP"), (None, true));
    }
}
