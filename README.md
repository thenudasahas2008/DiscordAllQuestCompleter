# Discord Quest Studio (Rust Desktop App)

A standalone, dark-themed native Windows Desktop Application written in **Rust** (`eframe` / `egui`) that automatically extracts your active Discord Desktop session, tracks active **Discord Quests**, and completes eligible quests in the background—without killing or restarting Discord, relying on `--remote-debugging-port=9222`, or injecting JavaScript.

---

## Key Features

1. **Zero-Config Automatic Token & Session Discovery (First Run):**
   - Scans `%AppData%\discord`, `%AppData%\discordptb`, and `%AppData%\discordcanary` (`Local State` + `Local Storage\leveldb\*.ldb` / `*.log`).
   - Uses a read-only LevelDB SSTable parser with Snappy (`snap`) block decompression and Windows shared file access (`share_mode(0x7)`), so tokens are extracted even while Discord Desktop is running.
   - Decrypts `dQw4w9WgXcQ:<base64>` payloads using Windows DPAPI (`CryptUnprotectData`) and AES-256-GCM (`aes-gcm`), then validates against `GET https://discord.com/api/v9/users/@me`.
   - Automatically ensures `"DANGEROUS_ENABLE_DEVTOOLS_ONLY_ENABLE_IF_YOU_KNOW_WHAT_YOURE_DOING": true` is cleanly enabled in `%AppData%\discord*\settings.json`.

2. **Persistent Encrypted Session (`session.json`) & Auto-Recovery:**
   - Stores the validated token (encrypted via Windows DPAPI `CryptProtectData`) and cached profile in `%LocalAppData%\DiscordQuestCompleter\session.json`, plus UI preferences in `config.json`.
   - Subsequent launches—including after PC reboots—load `session.json` immediately and verify silently without restarting Discord. Automatically re-discovers on `401 Unauthorized` and waits/resumes on `429` rate limits.

3. **Modern Midnight Violet UI/UX (`discord-quest-completer.exe`):**
   - **4 Switchable Themes:** **Midnight Violet** (default), **Obsidian**, **Emerald Carbon**, and **Arctic Frost**.
   - **Left Sidebar Profile Card:** Displays your real Discord avatar, Display Name, `@username`, User ID, `Connecting` → `Connected` status badge, and Gateway status (`GW Live` / `REST`).
   - **Quest Dashboard:** Hero Active Quest Banner, 4 KPI summary cards, filter tabs (`Active & Ready`, `Ready to Claim`, `Claimed`, `Expired`, `All`), search, 2-column responsive quest grid with animated progress bars, percentages, and remaining time countdowns.
   - **Automation Modes & Settings:** Toggle **Auto-Enroll**, **Concurrent mode** (sequential vs. parallel), and **Auto-Claim rewards**, plus a **Manual Token Backup** field inside **Settings** and a live **Activity Log** tab + bottom status strip.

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
    ├── main.rs              # Windows GUI entrypoint (eframe + Tokio runtime ownership)
    ├── app.rs               # Midnight Violet egui UI, themes, KPI cards, 2-col quest grid, Settings & Logs
    ├── engine.rs            # Async quest runner (sequential/concurrent), 401/429 recovery, heartbeats & auto-claim
    ├── session.rs           # DPAPI, Snappy LevelDB SSTable extractor, settings.json, session.json & config.json
    └── discord/
        ├── mod.rs
        ├── client.rs        # Discord REST API v9 client (/quests/@me, /quests/@me/claimed, /enroll, /heartbeat, /video-progress, /claim-reward)
        ├── gateway.rs       # Discord Desktop Gateway WebSocket (Identify, Heartbeat, Multi-game Presence)
        ├── headers.rs       # X-Super-Properties builder, installed app version detection & buildNumber sync
        └── models.rs        # Lenient Serde Quest/Task/UserStatus models & normalization
```
