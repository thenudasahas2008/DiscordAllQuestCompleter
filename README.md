# Discord Quest Studio

A fast, lightweight native Windows desktop application (`DiscordQuestStudio.exe`, ~205 KB) that connects cleanly to your Discord Desktop client, tracks active **Discord Quests** in real time, and completes eligible quests automatically in the background while keeping your account session safe.

---

## Direct Download

Click below to download the latest standalone Windows app (no Node.js, coding, or installation required):

### 👉 [Download DiscordQuestStudio.exe (v3.11.1 Latest)](https://github.com/thenudasahas2008/DiscordAllQuestCompleter/releases/latest/download/DiscordQuestStudio.exe)

*(Or visit the [Releases Page](https://github.com/thenudasahas2008/DiscordAllQuestCompleter/releases/latest) and download from **Assets**.)*

---

## Features & Supported Quests

- **Modern Native WPF UI:**
  - Ships with **Midnight Violet** by default, with **Obsidian**, **Emerald Carbon**, and **Arctic Frost** themes switchable anytime inside **Settings**.
  - Live pinned **Active Quest Banner** showing real-time countdown, queue remaining count, and quick **Skip** / **Stop** controls.
  - Filter tabs (`Active & Ready`, `Ready to Claim`, `Claimed`, `Expired`, `All`) and instant search.
- **Smart Priority Queue:**
  - Automatically runs quick **Video Watch** (`WATCH_VIDEO`, `WATCH_VIDEO_ON_MOBILE`) and **Activity** (`PLAY_ACTIVITY`) quests before longer 15-minute **Desktop Game** (`PLAY_ON_DESKTOP`) or **Stream** (`STREAM_ON_DESKTOP`) quests, and automatically prioritizes desktop play on `"or"` quests that also list Xbox/PlayStation.
- **Launch Quest (1-by-1 Interactive Activity Mode):**
  - Supports **Interactive Activity Quests** (`ACHIEVEMENT_IN_ACTIVITY`, such as **Dune: Part Three**, **Beat The Kobayashi Maru**, **Audible's Exoplanet**) with **Launch Quest**, real-time step tracking (`0 / 5 steps`), automatic enrollment, automatic Activity launching in Discord, and auto-claim / 1-by-1 transition once each interactive quest completes.
- **Auto-Enroll & Auto-Claim:**
  - Automatically accepts unenrolled quests and completes them in the background.
  - Automatically claims collectible rewards when supported by Discord, and opens Discord Quests in one click when Discord requires an in-client claim (such as Orbs or CAPTCHA prompts).
- **Universal Windows PC Connection:**
  - Automatically detects Discord Stable, PTB, Canary, Registry entries, and desktop/Start Menu shortcuts.
  - Attaches immediately if Discord already has a debug port open, or restarts Discord cleanly with a free local port using native `.NET` process control, `System32\taskkill` fallback, one-time UAC elevation if Discord runs as Administrator, and automatic waiting if you quit Discord from the system tray.

---

## How to Use (Step-by-Step)

1. **Download `DiscordQuestStudio.exe`:**
   - Download from the **[Latest Release](https://github.com/thenudasahas2008/DiscordAllQuestCompleter/releases/latest/download/DiscordQuestStudio.exe)** link above and save it anywhere (Desktop or Downloads).
2. **Make Sure Discord Desktop Is Installed & Signed In:**
   - Install **Discord** (Standard, PTB, or Canary) for Windows and log into your account.
3. **Run `DiscordQuestStudio.exe`:**
   - Double-click `DiscordQuestStudio.exe`.
   - If Windows SmartScreen appears because the `.exe` is unsigned, click **More info** -> **Run anyway**.
   - If Discord is running as Administrator and Windows prompts for UAC permission, click **Yes** (or right-click the Discord icon in your bottom-right system tray and click **Quit Discord** so Studio can relaunch it automatically).
4. **Start Completing Quests:**
   - Once **Connected** turns green, click **Start All Quests** (or **Run Quest** on a single card).
   - *(Only for `STREAM_ON_DESKTOP` quests: join any voice channel with 1+ person and stream any window while running.)*
5. **Claim Rewards:**
   - Rewards that support direct API claims are claimed automatically; for Orbs or CAPTCHA-protected rewards, click **Claim Reward** to jump straight to Discord Quests.
