# DiscordQuestCompleter

A standalone Windows tool (`DiscordQuestCompleter.exe`) that automatically enrolls in and completes your active **Discord Quests** — including **Video Watch Quests** (without needing to open or watch the video player) — and cleanly stops everything the moment you close the window.

---

## Direct Download (No GitHub Knowledge Needed)

Click the link below to download the app directly onto your Windows PC (no Node.js, coding, or GitHub account required):

### 👉 [Download DiscordQuestCompleter.exe (Latest)](https://github.com/thenudasahas2008/DiscordAllQuestCompleter/releases/latest/download/DiscordQuestCompleter.exe)

*(Or visit the [Releases Page](https://github.com/thenudasahas2008/DiscordAllQuestCompleter/releases/latest) and click `DiscordQuestCompleter.exe` under **Assets**.)*

---

## Supported Quests (What It Completes Automatically)

- **Video Watch Quests (`WATCH_VIDEO` & `WATCH_VIDEO_ON_MOBILE`):**
  - Automatically accepts (enrolls in) the quest if you haven't accepted it yet.
  - Advances the watch timer automatically in the background without opening or playing the video.
- **Play on Desktop Quests (`PLAY_ON_DESKTOP`):**
  - Automatically simulates the required game session via Discord's internal game tracker until the required time completes.
- **Stream on Desktop Quests (`STREAM_ON_DESKTOP`):**
  - Spoofs the required game stream metadata (requires streaming any window in a voice channel with at least 1 other person).
- **Play Activity Quests (`PLAY_ACTIVITY`):**
  - Automatically sends quest activity heartbeats until completed.

---

## How to Download and Use (Step-by-Step)

1. **Download the `.exe`:**
   - Click **[Download DiscordQuestCompleter.exe (Latest)](https://github.com/thenudasahas2008/DiscordAllQuestCompleter/releases/latest/download/DiscordQuestCompleter.exe)** above and save it anywhere (for example, your Desktop or Downloads folder).
2. **Open & Sign In to Discord:**
   - Make sure the **Discord Windows Desktop App** (Standard, PTB, or Canary) is installed and you are logged into your Discord account.
3. **Run `DiscordQuestCompleter.exe`:**
   - Double-click **`DiscordQuestCompleter.exe`**.
   - *Note:* If Windows shows a blue **"Windows protected your PC"** (SmartScreen) popup because the `.exe` is unsigned, click **More info** → **Run anyway**.
4. **Let It Run:**
   - A black command window will open (`[BOOT]`). The tool automatically restarts Discord with a free remote debugging port (if Discord is running as Administrator, accept the one-time Windows UAC prompt to let it restart cleanly) and attaches to it.
   - It will scan for active quests, auto-enroll (`[ENROLL]`), and show live progress in seconds (`[WATCH]`, `[GAME]`, `[STREAM]`, `[ACTIVITY]`).
   - *(Only if you have a `STREAM_ON_DESKTOP` quest: join a voice channel with at least 1 other person and stream any window while it runs.)*
5. **Claim Your Rewards:**
   - Once you see `[ALL_DONE]` (or `[DONE]` for each quest), open Discord → **Quests** and claim your rewards.
6. **Stop Anytime (Clean Exit):**
   - Simply close the window (`X` button) or press `Ctrl+C`. It immediately stops all timers, restores Discord's original functions, and exits cleanly (`[EXIT]`).

---

## Disclaimer

> Automating or spoofing Discord Quest progress may violate Discord's Terms of Service. Use at your own discretion and risk.

