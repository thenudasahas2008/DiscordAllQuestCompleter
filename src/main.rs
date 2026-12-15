#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod discord;
mod engine;
mod session;
mod updater;

use engine::{EngineCmd, EngineHandle, EngineOptions, StateNotifier};
use serde::Deserialize;
use std::sync::Arc;
use std::time::Duration;
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    window::{Icon, WindowBuilder},
};
use tokio::sync::oneshot;
use tracing_subscriber::EnvFilter;
use updater::open_url_in_browser_or_discord;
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

    let notifier_proxy = proxy.clone();
    let notifier: StateNotifier = Arc::new(move || {
        let _ = notifier_proxy.send_event(UserEvent::StateDirty);
    });
    let engine = EngineHandle::spawn(&runtime, notifier);

    let window = WindowBuilder::new()
        .with_title("Discord Quest Studio")
        .with_decorations(false)
        .with_inner_size(LogicalSize::new(1080.0, 740.0))
        .with_min_inner_size(LogicalSize::new(820.0, 560.0))
        .with_window_icon(create_brand_icon())
        .build(&event_loop)?;

    let webview_dir = session::app_data_dir()
        .map(|d| d.join("webview2"))
        .unwrap_or_else(|_| std::env::temp_dir().join("DiscordQuestStudioWebView2"));
    let mut web_context = WebContext::new(Some(webview_dir));

    let ipc_proxy = proxy.clone();
    let load_proxy = proxy.clone();

    let webview = WebViewBuilder::new_with_web_context(&mut web_context)
        .with_html(UI_HTML)
        .with_background_color((9, 7, 18, 255))
        .with_devtools(false)
        .with_ipc_handler(move |req| {
            let _ = ipc_proxy.send_event(UserEvent::Ipc(req.body().to_string()));
        })
        .with_on_page_load_handler(move |evt, _| {
            if matches!(evt, PageLoadEvent::Finished) {
                let _ = load_proxy.send_event(UserEvent::StateDirty);
            }
        })
        .build(&window)?;

    let engine_ref = engine.clone();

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
                if let Ok(st) = engine_ref.state.lock() {
                    let json = st.to_ui_json();
                    let script = format!("window.__onState && window.__onState({json});");
                    let _ = webview.evaluate_script(&script);
                }
            }
            Event::UserEvent(UserEvent::Ipc(raw)) => {
                if let Ok(msg) = serde_json::from_str::<IpcMessage>(&raw) {
                    match msg.cmd.as_str() {
                        "drag_window" => {
                            let _ = window.drag_window();
                        }
                        "minimize" => window.set_minimized(true),
                        "toggle_maximize" => window.set_maximized(!window.is_maximized()),
                        "close" => {
                            shutdown_and_exit(&engine_ref, &runtime, control_flow);
                        }
                        "refresh_quests" => engine_ref.send(EngineCmd::RefreshQuests),
                        "rediscover" => engine_ref.send(EngineCmd::RediscoverSession),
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
            // Rounded square mask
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

            // 4-point star emblem in center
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
