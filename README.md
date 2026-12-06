# DiscordQuestCompleter

A standalone Windows executable (`DiscordQuestCompleter.exe`) built with Node.js and `@yao-pkg/pkg` that launches or attaches to the Discord desktop app over Chrome DevTools Protocol (port `9222`), auto-enrolls in active Discord Quests, advances quest progress, and cleanly removes all hooks and timers when the console window is closed.

> **Disclaimer:** Automating or spoofing Discord Quest activity may violate Discord's Terms of Service. Use at your own risk.

---

## Features

- **Automatic Discord Launch & CDP Attach:** Checks `http://127.0.0.1:9222/json`. If Discord is not listening on port `9222`, terminates existing `Discord.exe` processes and relaunches Discord with `--remote-debugging-port=9222`.
- **Auto-Enroll:** Automatically accepts eligible unaccepted quests (`POST /quests/{id}/enroll`).
- **Supported Quest Tasks:**
  - `WATCH_VIDEO` / `WATCH_VIDEO_ON_MOBILE`: Automatically ticks `POST /quests/{id}/video-progress` without playing the video.
  - `PLAY_ON_DESKTOP`: Spoofs the target game via `RunningGameStore` and `RUNNING_GAMES_CHANGE` until heartbeats complete.
  - `STREAM_ON_DESKTOP`: Overrides `ApplicationStreamingStore.getStreamerActiveStreamMetadata` during stream quests.
  - `PLAY_ACTIVITY`: Sends periodic `POST /quests/{id}/heartbeat` updates until complete.
- **Clean Exit Stop:** Traps `SIGINT`, `SIGTERM`, `SIGHUP`, and `SIGBREAK` (`Ctrl+C` or closing the window via `X`), stops active timers/loops inside Discord, restores original webpack store methods, and exits cleanly.

---

## Running `DiscordQuestCompleter.exe`

1. Ensure the **Discord Windows desktop app** is installed in `%LOCALAPPDATA%\Discord` and you are signed in.
2. Double-click `DiscordQuestCompleter.exe` (or run it from PowerShell / Command Prompt).
   - No separate Node.js installation is required to run the `.exe`.
   - If Windows SmartScreen warns about an unsigned executable, choose **More info** → **Run anyway**.
3. Wait for `[BOOT]` to attach to Discord and process your active quests (`[ENROLL]`, `[WATCH]`, `[GAME]`, `[STREAM]`, `[ACTIVITY]`, `[DONE]`, `[ALL_DONE]`).
4. For `STREAM_ON_DESKTOP` quests, join a voice channel with at least one other user and stream any window while the tool runs.
5. Press `Ctrl+C` or close the window (`X`) at any time to trigger `[EXIT]` cleanup and stop immediately.

---

## Building from Source

### Prerequisites

- **Node.js** (v22+ recommended; built with `@yao-pkg/pkg` targeting `node22-win-x64`)
- **npm**

### Steps

```bash
npm install
npm run build
```

This installs `ws` (`^8.18.0`), runs `npx @yao-pkg/pkg index.js --targets node22-win-x64 --output DiscordQuestCompleter.exe`, and outputs `DiscordQuestCompleter.exe` in the project root.
