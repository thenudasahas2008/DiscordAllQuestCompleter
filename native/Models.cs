using System;
using System.Collections.Generic;

namespace DiscordQuestStudio
{
	public class QuestItem
	{
		public string Id { get; set; }
		public string QuestName { get; set; }
		public string ApplicationName { get; set; }
		public string RewardName { get; set; }
		public int ClaimPlatform { get; set; }
		public string TaskName { get; set; }
		public string TaskTitle { get; set; }
		public string TaskDescription { get; set; }
		public bool Supported { get; set; }
		public bool Interactive { get; set; }
		public bool IsStepTask { get; set; }
		public int SecondsNeeded { get; set; }
		public int SecondsDone { get; set; }
		public string EnrolledAt { get; set; }
		public string CompletedAt { get; set; }
		public string ClaimedAt { get; set; }
		public string ExpiresAt { get; set; }
		public bool Expired { get; set; }
		public string State { get; set; }
	}

	public class RunnerOptions
	{
		public bool AutoStart { get; set; }
		public bool AutoEnroll { get; set; }
		public bool AutoClaim { get; set; }
		public bool AutoLaunchActivities { get; set; }
		public List<string> EnabledTasks { get; set; }

		public RunnerOptions()
		{
			AutoStart = false;
			AutoEnroll = true;
			AutoClaim = true;
			AutoLaunchActivities = true;
			EnabledTasks = new List<string>
			{
				"WATCH_VIDEO",
				"WATCH_VIDEO_ON_MOBILE",
				"PLAY_ON_DESKTOP",
				"STREAM_ON_DESKTOP",
				"PLAY_ACTIVITY",
				"ACHIEVEMENT_IN_ACTIVITY"
			};
		}
	}

	public class LogEntry
	{
		public DateTime Timestamp { get; set; }
		public string Tag { get; set; }
		public string Text { get; set; }
	}

	public class DebugTarget
	{
		public string Type { get; set; }
		public string Url { get; set; }
		public string WebSocketDebuggerUrl { get; set; }
	}

	public class DiscordSessionInfo
	{
		public int Port { get; set; }
		public string Channel { get; set; }
		public DebugTarget Page { get; set; }
	}
}
