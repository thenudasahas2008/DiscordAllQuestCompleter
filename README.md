# Discord Quest Studio (Rust Desktop App)

A standalone, dark-themed native Windows Desktop Application written in **Rust** (`tao` + `wry` Edge WebView2 Glassmorphism UI) that automatically discovers your logged-in Discord Desktop accounts, tracks active **Discord Quests**, and completes eligible quests in the background—without killing or restarting Discord, relying on `--remote-debugging-port=9222`, or injecting JavaScript.

### 👉 [Download `discord-quest-completer.exe` (v4.0.0 Latest)](https://github.com/thenudasahas2008/DiscordAllQuestCompleter/releases/latest/download/discord-quest-completer.exe)

Or browse all releases on the **[GitHub Releases Page](https://github.com/thenudasahas2008/DiscordAllQuestCompleter/releases/latest)**.

---

## Key Features

1. **Zero-Config Multi-Account Discovery & One-Click Switcher:**
   - Scans `%AppData%\discord`, `%AppData%\discordptb`, and `%AppData%\discordcanary` (`Local State` + `Local Storage\leveldb\*.ldb` / `*.log`).
   - Uses a read-only LevelDB SSTable parser with Snappy (`snap`) block decompression, reverse WAL `.log` scanning, and Windows shared file access (`share_mode(0x7)`), so tokens are extracted safely while Discord Desktop is running.
   - Decrypts `dQw4w9WgXcQ:<base64>` payloads using Windows DPAPI (`CryptUnprotectData`) and AES-256-GCM (`aes-gcm`), validates every discovered account against `GET https://discord.com/api/v9/users/@me`, and provides **one-click account switching** in the sidebar & Settings (plus cycling **`Switch / Re-Scan`**).
   - Automatically ensures `"DANGEROUS_ENABLE_DEVTOOLS_ONLY_ENABLE_IF_YOU_KNOW_WHAT_YOURE_DOING": true` is cleanly enabled in `%AppData%\discord*\settings.json`.

2. **Persistent Encrypted Session (`session.json`) & Auto-Recovery:**
   - Stores validated account tokens (encrypted via Windows DPAPI `CryptProtectData`) and cached profiles in `%LocalAppData%\DiscordQuestCompleter\session.json`, plus UI preferences in `config.json`.
   - Subsequent launches—including after PC reboots—load `session.json` immediately and verify silently without restarting Discord. Automatically re-discovers on `401 Unauthorized` and waits/resumes on `429` rate limits.

3. **Modern Glassmorphism UI/UX (`discord-quest-completer.exe` v4.0.0):**
   - **Native Dark DWM Titlebar & 6 Themes:** **Midnight Violet** (default), **Obsidian Blurple**, **Emerald Cyber**, **Arctic Aurora**, **Crimson Phantom**, and **Royal Gold** (persisted in `config.json`).
   - **Left Sidebar Profile Card & Switcher:** Displays your real Discord avatar, Display Name, `@username`, User ID, `Connecting` → `Connected` status badge, Gateway status (`GW Live` / `REST`), and multi-account quick-switch pills.
   - **Quest Dashboard:** Hero Active Quest Banner, 4 KPI summary cards, filter tabs (`Active & Ready`, `Ready to Claim`, `Claimed`, `Expired`, `All`), search, `Grid` / `List` view switcher, animated progress bars, percentages, and remaining time countdowns.
   - **Auto-Claim & GitHub Auto-Updater:** Automatically claims completed rewards (with `Claim All Ready` and one-click `Claim in Discord` fallback for CAPTCHA/Orbs), supports `Auto-Start on Launch`, and checks GitHub Releases (`thenudasahas2008/DiscordAllQuestCompleter`) for newer versions with one-click in-app **Download & Update**.

---

## Build & Run

```bash
cargo test
cargo build --release
```

The standalone Windows GUI binary (compiled with `windows_subsystem = "windows"`, so no console window opens) is written to:

```text
target\release\discord-quest-completer.exe
```

Double-click `discord-quest-completer.exe` to launch.

---

## Project Structure

```text
├── Cargo.toml
├── README.md
└── src/
    ├── main.rs              # Windows GUI entrypoint (tao + wry WebView2 + custom brand icon)
    ├── ui/index.html        # Embedded Glassmorphism HTML/CSS/JS frontend (6 themes, Grid/List, Settings, Logs)
    ├── engine.rs            # Async quest runner (sequential/concurrent), 401/429 recovery, auto-claim & updater
    ├── session.rs           # DPAPI, Snappy LevelDB SSTable extractor, settings.json, session.json & config.json
    ├── updater.rs           # GitHub Releases update checker (redirect/Atom/API) & Windows self-updater
    └── discord/
        ├── mod.rs
        ├── client.rs        # Discord REST API v9 client (/quests/@me, /quests/@me/claimed, /enroll, /heartbeat, /video-progress, /claim-reward)
        ├── gateway.rs       # Discord Desktop Gateway WebSocket (Identify, Heartbeat, Multi-game Presence)
        ├── headers.rs       # X-Super-Properties builder, installed app version detection & buildNumber sync
        └── models.rs        # Lenient Serde Quest/Task/UserStatus models & normalization
```
