#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod discord;
mod engine;
mod session;
mod updater;

use engine::{EngineCmd, EngineHandle, EngineOptions, StateNotifier};
use serde::Deserialize;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    platform::windows::WindowExtWindows,
    window::{Icon, Window, WindowBuilder},
};
use tokio::sync::oneshot;
use tracing_subscriber::EnvFilter;
use updater::open_url_in_browser_or_discord;
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use wry::{PageLoadEvent, WebContext, WebViewBuilder};

const UI_HTML: &str = include_str!("ui/index.html");

#[derive(Debug)]
enum UserEvent {
    StateDirty,
    Ipc(String),
}

#[derive(Debug, Deserialize)]
struct IpcMessage {
    cmd: String,
    id: Option<String>,
    token: Option<String>,
    index: Option<usize>,
    url: Option<String>,
    options: Option<IpcOptions>,
}

#[derive(Debug, Deserialize)]
struct IpcOptions {
    auto_enroll: bool,
    concurrent_mode: bool,
    auto_claim: bool,
    auto_start: bool,
}

fn main() -> anyhow::Result<()> {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .try_init();

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let dirty_pending = Arc::new(AtomicBool::new(false));
    let dirty_flag_for_notifier = Arc::clone(&dirty_pending);
    let notifier_proxy = proxy.clone();
    let notifier: StateNotifier = Arc::new(move || {
        if !dirty_flag_for_notifier.swap(true, Ordering::AcqRel) {
            let _ = notifier_proxy.send_event(UserEvent::StateDirty);
        }
    });
    let engine = EngineHandle::spawn(&runtime, notifier);

    let window = WindowBuilder::new()
        .with_title("Discord Quest Studio")
        .with_decorations(true)
        .with_inner_size(LogicalSize::new(1080.0, 740.0))
        .with_min_inner_size(LogicalSize::new(820.0, 560.0))
        .with_window_icon(create_brand_icon())
        .build(&event_loop)?;

    enable_dark_titlebar(&window);

    let webview_dir = session::app_data_dir()
        .map(|d| d.join("webview2"))
        .unwrap_or_else(|_| std::env::temp_dir().join("DiscordQuestStudioWebView2"));
    let mut web_context = WebContext::new(Some(webview_dir));

    let ipc_proxy = proxy.clone();
    let load_proxy = proxy.clone();
    let dirty_for_load = Arc::clone(&dirty_pending);

    let webview = WebViewBuilder::new_with_web_context(&mut web_context)
        .with_custom_protocol("queststudio".into(), |_id, _req| {
            wry::http::Response::builder()
                .status(200)
                .header("Content-Type", "text/html; charset=utf-8")
                .header("Cache-Control", "no-store")
                .body(std::borrow::Cow::Borrowed(UI_HTML.as_bytes()))
                .unwrap_or_else(|_| wry::http::Response::new(std::borrow::Cow::Borrowed(b"")))
        })
        .with_url("queststudio://localhost/")
        .with_background_color((9, 7, 18, 255))
        .with_devtools(false)
        .with_ipc_handler(move |req| {
            let _ = ipc_proxy.send_event(UserEvent::Ipc(req.body().to_string()));
        })
        .with_on_page_load_handler(move |evt, _| {
            if matches!(evt, PageLoadEvent::Finished) {
                dirty_for_load.store(true, Ordering::Release);
                let _ = load_proxy.send_event(UserEvent::StateDirty);
            }
        })
        .build(&window)?;

    let engine_ref = engine.clone();
    let mut ui_ready = false;

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;

        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                shutdown_and_exit(&engine_ref, &runtime, control_flow);
            }
            Event::UserEvent(UserEvent::StateDirty) => {
                dirty_pending.store(false, Ordering::Release);
                if ui_ready {
                    push_state_to_webview(&engine_ref, &webview);
                }
            }
            Event::UserEvent(UserEvent::Ipc(raw)) => {
                if let Ok(msg) = serde_json::from_str::<IpcMessage>(&raw) {
                    match msg.cmd.as_str() {
                        "ui_ready" => {
                            ui_ready = true;
                            dirty_pending.store(false, Ordering::Release);
                            push_state_to_webview(&engine_ref, &webview);
                        }
                        "refresh_quests" => engine_ref.send(EngineCmd::RefreshQuests),
                        "rediscover" => engine_ref.send(EngineCmd::RediscoverSession),
                        "switch_account" => {
                            if let Some(id) = msg.id {
                                engine_ref.send(EngineCmd::SwitchAccount(id));
                            }
                        }
                        "start_all" => engine_ref.send(EngineCmd::StartAll),
                        "stop_all" => engine_ref.send(EngineCmd::StopAll),
                        "start_single" => {
                            if let Some(id) = msg.id {
                                engine_ref.send(EngineCmd::StartSingle(id));
                            }
                        }
                        "skip_quest" => {
                            if let Some(id) = msg.id {
                                engine_ref.send(EngineCmd::SkipQuest(id));
                            }
                        }
                        "claim_quest" => {
                            if let Some(id) = msg.id {
                                engine_ref.send(EngineCmd::ClaimQuest(id));
                            }
                        }
                        "claim_all_ready" => engine_ref.send(EngineCmd::ClaimAllReady),
                        "manual_token" => {
                            if let Some(tok) = msg.token {
                                engine_ref.send(EngineCmd::ManualToken(tok));
                            }
                        }
                        "set_theme" => {
                            if let Some(idx) = msg.index {
                                engine_ref.send(EngineCmd::SetTheme(idx));
                            }
                        }
                        "update_options" => {
                            if let Some(o) = msg.options {
                                engine_ref.send(EngineCmd::UpdateOptions(EngineOptions {
                                    auto_enroll: o.auto_enroll,
                                    concurrent_mode: o.concurrent_mode,
                                    auto_claim: o.auto_claim,
                                    auto_start: o.auto_start,
                                }));
                            }
                        }
                        "clear_logs" => engine_ref.send(EngineCmd::ClearLogs),
                        "check_updates" => engine_ref.send(EngineCmd::CheckUpdates(false)),
                        "install_update" => engine_ref.send(EngineCmd::InstallUpdate),
                        "open_url" => {
                            if let Some(url) = msg.url {
                                open_url_in_browser_or_discord(&url);
                            }
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    });
}

fn push_state_to_webview(engine: &EngineHandle, webview: &wry::WebView) {
    if let Ok(st) = engine.state.lock() {
        let json = st
            .to_ui_json()
            .replace('\u{2028}', "\\u2028")
            .replace('\u{2029}', "\\u2029");
        let script = format!("window.__onState && window.__onState({json});");
        let _ = webview.evaluate_script(&script);
    }
}

fn enable_dark_titlebar(window: &Window) {
    let hwnd = window.hwnd() as *mut c_void;
    let use_dark: i32 = 1;
    // DWMWA_USE_IMMERSIVE_DARK_MODE = 20 (Windows 11 / Win10 20H1+)
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            20,
            (&use_dark as *const i32).cast(),
            std::mem::size_of::<i32>() as u32,
        );
        // DWMWA_CAPTION_COLOR = 35 (COLORREF 0x00BBGGRR for #0e0a1c)
        let caption_color: u32 = 0x001c_0a0e;
        let _ = DwmSetWindowAttribute(
            hwnd,
            35,
            (&caption_color as *const u32).cast(),
            std::mem::size_of::<u32>() as u32,
        );
    }
}

fn shutdown_and_exit(
    engine: &EngineHandle,
    runtime: &tokio::runtime::Runtime,
    control_flow: &mut ControlFlow,
) {
    let (ack_tx, ack_rx) = oneshot::channel();
    engine.send(EngineCmd::Shutdown(Some(ack_tx)));
    runtime.block_on(async {
        let _ = tokio::time::timeout(Duration::from_millis(1000), ack_rx).await;
    });
    *control_flow = ControlFlow::Exit;
    std::process::exit(0);
}

fn create_brand_icon() -> Option<Icon> {
    const SIZE: u32 = 32;
    let mut rgba = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let fx = x as f32 / (SIZE - 1) as f32;
            let fy = y as f32 / (SIZE - 1) as f32;
            let cx = (x as f32 - 15.5).abs();
            let cy = (y as f32 - 15.5).abs();
            let inside = if cx > 11.5 && cy > 11.5 {
                let dx = cx - 11.5;
                let dy = cy - 11.5;
                dx * dx + dy * dy <= 4.0 * 4.0
            } else {
                cx <= 15.5 && cy <= 15.5
            };

            if !inside {
                rgba.extend_from_slice(&[0, 0, 0, 0]);
                continue;
            }

            let sx = (x as f32 - 15.5).abs() / 10.5;
            let sy = (y as f32 - 15.5).abs() / 10.5;
            let is_star = sx.powf(0.58) + sy.powf(0.58) <= 0.92;

            if is_star {
                rgba.extend_from_slice(&[248, 250, 255, 255]);
            } else {
                let t = (fx + fy) * 0.5;
                let r = (139.0 + (236.0 - 139.0) * t) as u8;
                let g = (92.0 + (72.0 - 92.0) * t) as u8;
                let b = (246.0 + (153.0 - 246.0) * t) as u8;
                rgba.extend_from_slice(&[r, g, b, 255]);
            }
        }
    }
    Icon::from_rgba(rgba, SIZE, SIZE).ok()
}
