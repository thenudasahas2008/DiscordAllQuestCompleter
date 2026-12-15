use crate::discord::models::{NormalizedQuest, QuestState, TaskType};
use crate::engine::{
    ConnectionState, EngineCmd, EngineHandle, LogLevel, SharedAppState, UpdateStatus,
};
use crate::session::{load_preferences, save_preferences};
use crate::updater::{open_url_in_browser_or_discord, APP_VERSION, GITHUB_RELEASES_PAGE};
use eframe::egui::{
    self, Align, Color32, ColorImage, FontId, Label, Layout, Margin, RichText, Rounding, Stroke,
    TextureHandle, TextureOptions, Vec2,
};

const TEXT_PRIMARY: Color32 = Color32::from_rgb(241, 245, 255);
const TEXT_MUTED: Color32 = Color32::from_rgb(138, 150, 178);
const ACCENT_GREEN: Color32 = Color32::from_rgb(34, 197, 94);
const ACCENT_CYAN: Color32 = Color32::from_rgb(56, 189, 248);
const ACCENT_AMBER: Color32 = Color32::from_rgb(245, 158, 11);
const ACCENT_RED: Color32 = Color32::from_rgb(239, 68, 68);

#[derive(Debug, Clone, Copy)]
struct ThemePalette {
    name: &'static str,
    bg_root: Color32,
    bg_sidebar: Color32,
    bg_panel: Color32,
    bg_card: Color32,
    border: Color32,
    accent: Color32,
    accent_secondary: Color32,
}

const THEMES: &[ThemePalette] = &[
    ThemePalette {
        name: "Midnight Violet",
        bg_root: Color32::from_rgb(10, 7, 17),
        bg_sidebar: Color32::from_rgb(15, 11, 28),
        bg_panel: Color32::from_rgb(22, 16, 40),
        bg_card: Color32::from_rgb(29, 22, 52),
        border: Color32::from_rgb(49, 38, 84),
        accent: Color32::from_rgb(139, 92, 246),
        accent_secondary: Color32::from_rgb(236, 72, 153),
    },
    ThemePalette {
        name: "Obsidian",
        bg_root: Color32::from_rgb(9, 11, 17),
        bg_sidebar: Color32::from_rgb(13, 16, 26),
        bg_panel: Color32::from_rgb(19, 24, 38),
        bg_card: Color32::from_rgb(24, 31, 48),
        border: Color32::from_rgb(39, 49, 75),
        accent: Color32::from_rgb(88, 101, 242),
        accent_secondary: Color32::from_rgb(56, 189, 248),
    },
    ThemePalette {
        name: "Emerald Carbon",
        bg_root: Color32::from_rgb(6, 12, 10),
        bg_sidebar: Color32::from_rgb(10, 19, 16),
        bg_panel: Color32::from_rgb(15, 28, 24),
        bg_card: Color32::from_rgb(20, 38, 32),
        border: Color32::from_rgb(33, 61, 51),
        accent: Color32::from_rgb(16, 185, 129),
        accent_secondary: Color32::from_rgb(45, 212, 191),
    },
    ThemePalette {
        name: "Arctic Frost",
        bg_root: Color32::from_rgb(9, 14, 22),
        bg_sidebar: Color32::from_rgb(14, 21, 32),
        bg_panel: Color32::from_rgb(20, 30, 45),
        bg_card: Color32::from_rgb(27, 40, 60),
        border: Color32::from_rgb(44, 63, 92),
        accent: Color32::from_rgb(59, 130, 246),
        accent_secondary: Color32::from_rgb(56, 189, 248),
    },
    ThemePalette {
        name: "Crimson Pulse",
        bg_root: Color32::from_rgb(16, 8, 12),
        bg_sidebar: Color32::from_rgb(24, 11, 17),
        bg_panel: Color32::from_rgb(33, 16, 24),
        bg_card: Color32::from_rgb(44, 21, 32),
        border: Color32::from_rgb(78, 36, 56),
        accent: Color32::from_rgb(244, 63, 94),
        accent_secondary: Color32::from_rgb(251, 146, 60),
    },
    ThemePalette {
        name: "Amber Dusk",
        bg_root: Color32::from_rgb(15, 11, 8),
        bg_sidebar: Color32::from_rgb(22, 16, 11),
        bg_panel: Color32::from_rgb(31, 23, 15),
        bg_card: Color32::from_rgb(41, 30, 20),
        border: Color32::from_rgb(74, 54, 34),
        accent: Color32::from_rgb(245, 158, 11),
        accent_secondary: Color32::from_rgb(234, 88, 12),
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveTab {
    Dashboard,
    Settings,
    Logs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum QuestFilter {
    Active,
    Completed,
    Claimed,
    Expired,
    All,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ViewLayout {
    Grid,
    List,
}

pub struct QuestStudioApp {
    _runtime: tokio::runtime::Runtime,
    engine: EngineHandle,
    theme_idx: usize,
    active_tab: ActiveTab,
    filter: QuestFilter,
    layout_mode: ViewLayout,
    search: String,
    manual_token_input: String,
    avatar_texture: Option<(String, TextureHandle)>,
}

impl QuestStudioApp {
    pub fn new(cc: &eframe::CreationContext<'_>, rt: tokio::runtime::Runtime) -> Self {
        let prefs = load_preferences();
        let theme_idx = prefs.theme_idx.min(THEMES.len().saturating_sub(1));
        apply_theme(&cc.egui_ctx, THEMES[theme_idx]);
        let engine = EngineHandle::spawn(&rt, cc.egui_ctx.clone());
        Self {
            _runtime: rt,
            engine,
            theme_idx,
            active_tab: ActiveTab::Dashboard,
            filter: QuestFilter::Active,
            layout_mode: ViewLayout::Grid,
            search: String::new(),
            manual_token_input: String::new(),
            avatar_texture: None,
        }
    }

    fn theme(&self) -> ThemePalette {
        THEMES[self.theme_idx]
    }

    fn sync_avatar_texture(&mut self, ctx: &egui::Context, st: &SharedAppState) {
        let Some(ref px) = st.avatar else {
            if st.user.is_none() {
                self.avatar_texture = None;
            }
            return;
        };
        if let Some((ref key, _)) = self.avatar_texture {
            if key == &px.cache_key {
                return;
            }
        }
        let img = ColorImage::from_rgba_unmultiplied([px.width, px.height], &px.rgba);
        let tex = ctx.load_texture(&px.cache_key, img, TextureOptions::LINEAR);
        self.avatar_texture = Some((px.cache_key.clone(), tex));
    }
}

impl eframe::App for QuestStudioApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let snapshot = self
            .engine
            .state
            .lock()
            .map(|s| s.clone())
            .unwrap_or_default();

        self.sync_avatar_texture(ctx, &snapshot);

        if !snapshot.active_quest_ids.is_empty()
            || snapshot.running_batch
            || snapshot.connection == ConnectionState::Connecting
        {
            ctx.request_repaint_after(std::time::Duration::from_millis(350));
        }

        let theme = self.theme();

        // Left Sidebar (Brand + Profile/Connection Card + Nav + Primary Actions)
        egui::SidePanel::left("left_sidebar")
            .resizable(false)
            .exact_width(244.0)
            .frame(
                egui::Frame::none()
                    .fill(theme.bg_sidebar)
                    .inner_margin(Margin::symmetric(14.0, 14.0))
                    .stroke(Stroke::new(1.0_f32, theme.border)),
            )
            .show(ctx, |ui| {
                self.render_sidebar(ui, &snapshot, theme);
            });

        // Bottom Live Status Strip
        egui::TopBottomPanel::bottom("status_strip")
            .frame(
                egui::Frame::none()
                    .fill(theme.bg_sidebar)
                    .inner_margin(Margin::symmetric(16.0, 7.0))
                    .stroke(Stroke::new(1.0_f32, theme.border)),
            )
            .show(ctx, |ui| {
                self.render_bottom_status_strip(ui, &snapshot, theme);
            });

        // Top Header inside Main Area
        egui::TopBottomPanel::top("main_topbar")
            .frame(
                egui::Frame::none()
                    .fill(theme.bg_root)
                    .inner_margin(Margin::symmetric(20.0, 12.0))
                    .stroke(Stroke::new(1.0_f32, theme.border)),
            )
            .show(ctx, |ui| {
                self.render_topbar(ui, &snapshot, theme);
            });

        // Central View
        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(theme.bg_root)
                    .inner_margin(Margin::symmetric(20.0, 14.0)),
            )
            .show(ctx, |ui| match self.active_tab {
                ActiveTab::Dashboard => {
                    if snapshot.connection == ConnectionState::NeedsLogin {
                        self.render_login_onboarding(ui, &snapshot, theme);
                    } else {
                        self.render_dashboard(ui, &snapshot, theme);
                    }
                }
                ActiveTab::Settings => {
                    self.render_settings_view(ctx, ui, &snapshot, theme);
                }
                ActiveTab::Logs => {
                    self.render_logs_view(ui, &snapshot, theme);
                }
            });
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.engine.send(EngineCmd::Shutdown);
    }
}

impl QuestStudioApp {
    fn render_sidebar(&mut self, ui: &mut egui::Ui, st: &SharedAppState, t: ThemePalette) {
        // Brand Header
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(38.0), egui::Sense::hover());
            ui.painter().rect_filled(rect, Rounding::same(10.0), t.accent);
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "QS",
                FontId::proportional(15.0),
                Color32::WHITE,
            );
            ui.add_space(4.0);
            ui.vertical(|ui| {
                ui.label(
                    RichText::new("Quest Studio")
                        .size(16.0)
                        .strong()
                        .color(TEXT_PRIMARY),
                );
                ui.label(
                    RichText::new(format!("v{APP_VERSION} • Rust Native"))
                        .size(11.0)
                        .color(TEXT_MUTED),
                );
            });
        });

        ui.add_space(12.0);

        // Connection & Profile Card
        egui::Frame::none()
            .fill(t.bg_panel)
            .rounding(Rounding::same(10.0))
            .stroke(Stroke::new(1.0_f32, t.border))
            .inner_margin(Margin::same(11.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (dot_col, bg_col, text) = match st.connection {
                        ConnectionState::Connecting => {
                            (ACCENT_AMBER, Color32::from_rgb(56, 40, 18), "Connecting")
                        }
                        ConnectionState::Connected => {
                            (ACCENT_GREEN, Color32::from_rgb(20, 56, 36), "Connected")
                        }
                        ConnectionState::NeedsLogin => {
                            (ACCENT_AMBER, Color32::from_rgb(56, 40, 18), "Not Connected")
                        }
                        ConnectionState::Error => {
                            (ACCENT_RED, Color32::from_rgb(58, 22, 26), "Error")
                        }
                    };
                    pill(ui, &format!("● {text}"), bg_col, dot_col);

                    if st.connection == ConnectionState::Connected {
                        if st.gateway_connected {
                            pill(ui, "GW Live", Color32::from_rgb(20, 56, 36), ACCENT_GREEN);
                        } else {
                            pill(ui, "REST", t.bg_card, ACCENT_AMBER);
                        }
                    }
                });

                ui.add_space(8.0);
                if let Some(ref user) = st.user {
                    ui.horizontal(|ui| {
                        let avatar_size = Vec2::splat(36.0);
                        if let Some((_, ref tex)) = self.avatar_texture {
                            ui.add(
                                egui::Image::new(tex)
                                    .fit_to_exact_size(avatar_size)
                                    .rounding(Rounding::same(18.0)),
                            );
                        } else {
                            let initials: String = user
                                .display_name()
                                .chars()
                                .filter(|c| c.is_alphanumeric())
                                .take(2)
                                .collect::<String>()
                                .to_uppercase();
                            let (rect, _) =
                                ui.allocate_exact_size(avatar_size, egui::Sense::hover());
                            ui.painter().circle_filled(rect.center(), 18.0, t.accent);
                            ui.painter().text(
                                rect.center(),
                                egui::Align2::CENTER_CENTER,
                                if initials.is_empty() { "D" } else { &initials },
                                FontId::proportional(13.5),
                                Color32::WHITE,
                            );
                        }

                        ui.vertical(|ui| {
                            let title = user
                                .global_name
                                .as_deref()
                                .filter(|s| !s.is_empty())
                                .unwrap_or(&user.username);
                            ui.label(
                                RichText::new(truncate(title, 17))
                                    .strong()
                                    .size(13.5)
                                    .color(TEXT_PRIMARY),
                            );
                            ui.label(
                                RichText::new(format!("@{}", user.username))
                                    .size(11.5)
                                    .color(TEXT_MUTED),
                            );
                        });
                    });
                    ui.add_space(3.0);
                    ui.label(
                        RichText::new(format!("ID: {}", user.id))
                            .size(10.5)
                            .color(TEXT_MUTED),
                    );
                } else {
                    ui.label(
                        RichText::new(&st.status_detail)
                            .size(12.0)
                            .color(TEXT_MUTED),
                    );
                }
            });

        ui.add_space(14.0);

        // Navigation Items
        let eligible_count = st
            .quests
            .iter()
            .filter(|q| matches!(q.state, QuestState::Ready | QuestState::Enrolled))
            .count();

        sidebar_nav_item(
            ui,
            &mut self.active_tab,
            ActiveTab::Dashboard,
            "Dashboard",
            &eligible_count.to_string(),
            t,
        );
        ui.add_space(6.0);
        let settings_badge = if matches!(st.update_status, UpdateStatus::Available { .. }) {
            "NEW"
        } else {
            ""
        };
        sidebar_nav_item(
            ui,
            &mut self.active_tab,
            ActiveTab::Settings,
            "Settings",
            settings_badge,
            t,
        );
        ui.add_space(6.0);
        sidebar_nav_item(
            ui,
            &mut self.active_tab,
            ActiveTab::Logs,
            "Activity Log",
            &st.logs.len().to_string(),
            t,
        );

        // Bottom Primary Actions inside Sidebar
        ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
            if st.connection == ConnectionState::Connected {
                if ui
                    .add_sized(
                        [ui.available_width(), 32.0],
                        egui::Button::new(RichText::new("Refresh Quests").color(TEXT_PRIMARY))
                            .fill(t.bg_card)
                            .stroke(Stroke::new(1.0_f32, t.border))
                            .rounding(Rounding::same(8.0)),
                    )
                    .clicked()
                {
                    self.engine.send(EngineCmd::RefreshQuests);
                }
                ui.add_space(6.0);

                if st.running_batch || !st.active_quest_ids.is_empty() {
                    if ui
                        .add_sized(
                            [ui.available_width(), 36.0],
                            egui::Button::new(
                                RichText::new("⏹ Stop All Quests")
                                    .strong()
                                    .color(Color32::WHITE),
                            )
                            .fill(ACCENT_RED)
                            .rounding(Rounding::same(8.0)),
                        )
                        .clicked()
                    {
                        self.engine.send(EngineCmd::StopAll);
                    }
                } else if ui
                    .add_sized(
                        [ui.available_width(), 36.0],
                        egui::Button::new(
                            RichText::new("▶ Start All Quests")
                                .strong()
                                .color(Color32::WHITE),
                        )
                        .fill(t.accent)
                        .rounding(Rounding::same(8.0)),
                    )
                    .clicked()
                {
                    self.active_tab = ActiveTab::Dashboard;
                    self.engine.send(EngineCmd::StartAll);
                }
            } else if ui
                .add_sized(
                    [ui.available_width(), 34.0],
                    egui::Button::new(
                        RichText::new("Re-Scan Session")
                            .strong()
                            .color(Color32::WHITE),
                    )
                    .fill(t.accent)
                    .rounding(Rounding::same(8.0)),
                )
                .clicked()
            {
                self.engine.send(EngineCmd::RediscoverSession);
            }
        });
    }

    fn render_topbar(&mut self, ui: &mut egui::Ui, st: &SharedAppState, t: ThemePalette) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                let title = match self.active_tab {
                    ActiveTab::Dashboard => "Quest Dashboard",
                    ActiveTab::Settings => "Settings & Session",
                    ActiveTab::Logs => "Activity Log",
                };
                ui.label(
                    RichText::new(title)
                        .size(18.0)
                        .strong()
                        .color(TEXT_PRIMARY),
                );
                let sub = if let Some(ref src) = st.token_source {
                    format!("{} • {} • Build #{}", st.status_detail, src, st.build_number)
                } else {
                    format!("{} • Build #{}", st.status_detail, st.build_number)
                };
                ui.label(RichText::new(sub).size(11.5).color(TEXT_MUTED));
            });

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add(
                        egui::Button::new(RichText::new("Switch / Re-Scan").color(TEXT_PRIMARY))
                            .fill(t.bg_card)
                            .stroke(Stroke::new(1.0_f32, t.border))
                            .rounding(Rounding::same(7.0)),
                    )
                    .clicked()
                {
                    self.engine.send(EngineCmd::RediscoverSession);
                }

                if st.connection == ConnectionState::Connected
                    && ui
                        .add(
                            egui::Button::new(RichText::new("Refresh").color(TEXT_PRIMARY))
                                .fill(t.bg_card)
                                .stroke(Stroke::new(1.0_f32, t.border))
                                .rounding(Rounding::same(7.0)),
                        )
                        .clicked()
                {
                    self.engine.send(EngineCmd::RefreshQuests);
                }
            });
        });
    }

    fn render_dashboard(&mut self, ui: &mut egui::Ui, st: &SharedAppState, t: ThemePalette) {
        // Update Available Banner (when a newer GitHub release is detected)
        if let UpdateStatus::Available {
            ref tag,
            ref html_url,
            ref exe_url,
        } = st.update_status
        {
            egui::Frame::none()
                .fill(Color32::from_rgb(20, 56, 36))
                .rounding(Rounding::same(10.0))
                .stroke(Stroke::new(1.0_f32, ACCENT_GREEN))
                .inner_margin(Margin::symmetric(14.0, 9.0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        pill(ui, "UPDATE", ACCENT_GREEN, Color32::WHITE);
                        ui.label(
                            RichText::new(format!(
                                "New Quest Studio version {tag} is available on GitHub (current v{APP_VERSION})."
                            ))
                            .strong()
                            .size(12.5)
                            .color(TEXT_PRIMARY),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Release Notes")
                                            .size(11.5)
                                            .color(TEXT_PRIMARY),
                                    )
                                    .fill(t.bg_card)
                                    .rounding(Rounding::same(6.0)),
                                )
                                .clicked()
                            {
                                open_url_in_browser_or_discord(html_url);
                            }
                            if exe_url.is_some()
                                && ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("Update Now")
                                                .strong()
                                                .size(11.5)
                                                .color(Color32::WHITE),
                                        )
                                        .fill(ACCENT_GREEN)
                                        .rounding(Rounding::same(6.0)),
                                    )
                                    .clicked()
                            {
                                self.engine.send(EngineCmd::InstallUpdate);
                            }
                        });
                    });
                });
            ui.add_space(10.0);
        }

        // Hero Active Quest Banner
        if let Some(active_id) = st.active_quest_ids.iter().next() {
            if let Some(aq) = st.quests.iter().find(|q| &q.id == active_id) {
                self.render_hero_banner(ui, aq, st, t);
                ui.add_space(12.0);
            }
        }

        // KPI Summary Row (even 4-column layout using egui::Ui::columns)
        let eligible = st
            .quests
            .iter()
            .filter(|q| matches!(q.state, QuestState::Ready | QuestState::Enrolled))
            .count();
        let ready_claim = st
            .quests
            .iter()
            .filter(|q| q.state == QuestState::Completed)
            .count();
        let claimed = st
            .quests
            .iter()
            .filter(|q| q.state == QuestState::Claimed)
            .count();

        let runner_label = if !st.active_quest_ids.is_empty() {
            "Running"
        } else if st.connection == ConnectionState::Connected {
            "Idle"
        } else {
            "Connecting"
        };
        let runner_sub = if !st.active_quest_ids.is_empty() {
            format!("{} active", st.active_quest_ids.len())
        } else if eligible > 0 {
            "Ready to start".to_string()
        } else {
            "All caught up".to_string()
        };
        let runner_col = if !st.active_quest_ids.is_empty() {
            t.accent_secondary
        } else {
            TEXT_PRIMARY
        };

        ui.columns(4, |cols| {
            kpi_card(
                &mut cols[0],
                "ELIGIBLE",
                &eligible.to_string(),
                "Auto-completable",
                t.accent,
                t,
            );
            kpi_card(
                &mut cols[1],
                "READY TO CLAIM",
                &ready_claim.to_string(),
                "Completed rewards",
                ACCENT_GREEN,
                t,
            );
            kpi_card(
                &mut cols[2],
                "CLAIMED",
                &claimed.to_string(),
                "Collected rewards",
                ACCENT_CYAN,
                t,
            );
            kpi_card(
                &mut cols[3],
                "RUNNER STATE",
                runner_label,
                &runner_sub,
                runner_col,
                t,
            );
        });

        ui.add_space(12.0);

        // Filter & Toggles Bar
        egui::Frame::none()
            .fill(t.bg_panel)
            .rounding(Rounding::same(10.0))
            .stroke(Stroke::new(1.0_f32, t.border))
            .inner_margin(Margin::symmetric(12.0, 9.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let c_active = st
                        .quests
                        .iter()
                        .filter(|q| {
                            matches!(
                                q.state,
                                QuestState::Ready | QuestState::Enrolled | QuestState::Interactive
                            )
                        })
                        .count();
                    let c_all = st.quests.len();
                    let c_exp = st
                        .quests
                        .iter()
                        .filter(|q| q.state == QuestState::Expired)
                        .count();

                    filter_tab(
                        ui,
                        &mut self.filter,
                        QuestFilter::Active,
                        &format!("Active & Ready ({c_active})"),
                        t,
                    );
                    filter_tab(
                        ui,
                        &mut self.filter,
                        QuestFilter::Completed,
                        &format!("Ready to Claim ({ready_claim})"),
                        t,
                    );
                    filter_tab(
                        ui,
                        &mut self.filter,
                        QuestFilter::Claimed,
                        &format!("Claimed ({claimed})"),
                        t,
                    );
                    filter_tab(
                        ui,
                        &mut self.filter,
                        QuestFilter::Expired,
                        &format!("Expired ({c_exp})"),
                        t,
                    );
                    filter_tab(
                        ui,
                        &mut self.filter,
                        QuestFilter::All,
                        &format!("All ({c_all})"),
                        t,
                    );

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let list_sel = self.layout_mode == ViewLayout::List;
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("List")
                                        .size(11.5)
                                        .color(if list_sel { Color32::WHITE } else { TEXT_MUTED }),
                                )
                                .fill(if list_sel { t.accent } else { t.bg_card })
                                .stroke(Stroke::new(1.0_f32, t.border))
                                .rounding(Rounding::same(6.0)),
                            )
                            .clicked()
                        {
                            self.layout_mode = ViewLayout::List;
                        }
                        let grid_sel = self.layout_mode == ViewLayout::Grid;
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("Grid")
                                        .size(11.5)
                                        .color(if grid_sel { Color32::WHITE } else { TEXT_MUTED }),
                                )
                                .fill(if grid_sel { t.accent } else { t.bg_card })
                                .stroke(Stroke::new(1.0_f32, t.border))
                                .rounding(Rounding::same(6.0)),
                            )
                            .clicked()
                        {
                            self.layout_mode = ViewLayout::Grid;
                        }

                        ui.add(
                            egui::TextEdit::singleline(&mut self.search)
                                .hint_text("Search quests...")
                                .desired_width(160.0),
                        );
                    });
                });

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let mut opts = st.options.clone();
                    let mut changed = false;
                    changed |= ui
                        .checkbox(&mut opts.auto_enroll, "Auto-Enroll new quests")
                        .changed();
                    ui.add_space(10.0);
                    changed |= ui
                        .checkbox(&mut opts.concurrent_mode, "Concurrent mode")
                        .changed();
                    ui.add_space(10.0);
                    changed |= ui
                        .checkbox(&mut opts.auto_claim, "Auto-Claim rewards")
                        .changed();
                    if changed {
                        self.engine.send(EngineCmd::UpdateOptions(opts));
                    }

                    if ready_claim > 0 {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(format!("Claim All Ready ({ready_claim})"))
                                            .strong()
                                            .size(12.0)
                                            .color(Color32::WHITE),
                                    )
                                    .fill(ACCENT_GREEN)
                                    .rounding(Rounding::same(6.0)),
                                )
                                .clicked()
                            {
                                self.engine.send(EngineCmd::ClaimAllReady);
                            }
                        });
                    }
                });
            });

        ui.add_space(10.0);

        // Filter and sort quests (running -> fast video/activity -> desktop/stream -> interactive -> completed -> claimed)
        let query = self.search.trim().to_ascii_lowercase();
        let mut filtered: Vec<&NormalizedQuest> = st
            .quests
            .iter()
            .filter(|q| {
                let matches_tab = match self.filter {
                    QuestFilter::All => true,
                    QuestFilter::Active => matches!(
                        q.state,
                        QuestState::Ready | QuestState::Enrolled | QuestState::Interactive
                    ),
                    QuestFilter::Completed => q.state == QuestState::Completed,
                    QuestFilter::Claimed => q.state == QuestState::Claimed,
                    QuestFilter::Expired => q.state == QuestState::Expired,
                };
                if !matches_tab {
                    return false;
                }
                if query.is_empty() {
                    return true;
                }
                q.name.to_ascii_lowercase().contains(&query)
                    || q.application_name.to_ascii_lowercase().contains(&query)
                    || q.reward_name.to_ascii_lowercase().contains(&query)
                    || q.task_type.as_api_str().to_ascii_lowercase().contains(&query)
            })
            .collect();

        filtered.sort_by_key(|q| {
            let is_running = st.active_quest_ids.contains(&q.id);
            let group = if is_running {
                0
            } else if q.completed_at.is_none() && !q.expired && q.task_type.is_auto_completable() {
                1 + q.task_type.execution_priority()
            } else if q.completed_at.is_none() && !q.expired && q.task_type.is_interactive() {
                6
            } else if q.state == QuestState::Completed {
                7
            } else if q.state == QuestState::Claimed {
                8
            } else {
                9
            };
            (group, q.seconds_needed)
        });

        if filtered.is_empty() {
            ui.centered_and_justified(|ui| {
                let msg = if st.connection == ConnectionState::Connecting {
                    "Connecting to Discord Desktop & fetching quests..."
                } else if st.quests.is_empty() {
                    "No Discord Quests found on this account."
                } else {
                    "No quests match this filter."
                };
                ui.label(RichText::new(msg).size(14.5).color(TEXT_MUTED));
            });
            return;
        }

        let use_two_cols =
            self.layout_mode == ViewLayout::Grid && ui.available_width() >= 700.0;

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if use_two_cols {
                    for pair in filtered.chunks(2) {
                        ui.columns(2, |cols| {
                            self.render_quest_card(&mut cols[0], pair[0], st, t, true);
                            if let Some(q2) = pair.get(1) {
                                self.render_quest_card(&mut cols[1], q2, st, t, true);
                            }
                        });
                        ui.add_space(10.0);
                    }
                } else {
                    for q in filtered {
                        self.render_quest_card(ui, q, st, t, false);
                        ui.add_space(8.0);
                    }
                }
            });
    }

    fn render_hero_banner(
        &mut self,
        ui: &mut egui::Ui,
        q: &NormalizedQuest,
        st: &SharedAppState,
        t: ThemePalette,
    ) {
        let live_done = st
            .live_seconds_done
            .get(&q.id)
            .copied()
            .unwrap_or(q.seconds_done)
            .min(q.seconds_needed);
        let frac = q.progress_fraction(Some(live_done));
        let pct = q.progress_percent_with(Some(live_done));
        let rem = q.seconds_needed.saturating_sub(live_done);

        egui::Frame::none()
            .fill(t.bg_panel)
            .rounding(Rounding::same(12.0))
            .stroke(Stroke::new(1.5_f32, t.accent))
            .inner_margin(Margin::symmetric(16.0, 12.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    pill(ui, "ACTIVE QUEST", t.accent, Color32::WHITE);
                    pill(ui, short_task_label(&q.task_type), t.bg_card, ACCENT_CYAN);
                    if st.active_quest_ids.len() > 1 {
                        pill(
                            ui,
                            &format!("+{} concurrent", st.active_quest_ids.len() - 1),
                            t.bg_card,
                            t.accent_secondary,
                        );
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(RichText::new("Stop").color(Color32::WHITE))
                                    .fill(ACCENT_RED)
                                    .rounding(Rounding::same(7.0)),
                            )
                            .clicked()
                        {
                            self.engine.send(EngineCmd::StopAll);
                        }
                        if ui
                            .add(
                                egui::Button::new(RichText::new("Skip").color(TEXT_PRIMARY))
                                    .fill(t.bg_card)
                                    .stroke(Stroke::new(1.0_f32, t.border))
                                    .rounding(Rounding::same(7.0)),
                            )
                            .clicked()
                        {
                            self.engine.send(EngineCmd::SkipQuest(q.id.clone()));
                        }
                    });
                });

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(&q.name)
                            .size(16.0)
                            .strong()
                            .color(TEXT_PRIMARY),
                    );
                    if !q.reward_name.is_empty() {
                        ui.label(
                            RichText::new(format!("• Reward: {}", q.reward_name))
                                .size(12.0)
                                .color(t.accent_secondary),
                        );
                    }
                });

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let bw = (ui.available_width() - 165.0).max(160.0);
                    ui.add_sized(
                        [bw, 12.0],
                        egui::ProgressBar::new(frac)
                            .fill(t.accent)
                            .animate(true)
                            .rounding(Rounding::same(6.0)),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!("{pct:.1}% • {} left", format_duration(rem)))
                                .strong()
                                .size(12.5)
                                .color(TEXT_PRIMARY),
                        );
                    });
                });
            });
    }

    fn render_quest_card(
        &mut self,
        ui: &mut egui::Ui,
        q: &NormalizedQuest,
        st: &SharedAppState,
        t: ThemePalette,
        fixed_card_height: bool,
    ) {
        let is_running = st.active_quest_ids.contains(&q.id);
        let live_done = st
            .live_seconds_done
            .get(&q.id)
            .copied()
            .unwrap_or(q.seconds_done);
        let effective_done = if q.completed_at.is_some() || q.claimed_at.is_some() {
            q.seconds_needed
        } else {
            live_done.min(q.seconds_needed)
        };
        let fraction = q.progress_fraction(Some(live_done));
        let pct = q.progress_percent_with(Some(live_done));

        let frame = egui::Frame::none()
            .fill(t.bg_card)
            .rounding(Rounding::same(11.0))
            .stroke(Stroke::new(
                if is_running { 1.5_f32 } else { 1.0_f32 },
                if is_running { t.accent } else { t.border },
            ))
            .inner_margin(Margin::symmetric(14.0, 12.0));

        frame.show(ui, |ui| {
            let full_w = ui.available_width();
            ui.set_min_width(full_w);
            if fixed_card_height {
                ui.set_min_height(126.0);
            }

            // Row 1: Title (left, single-line truncated) + State Pill (right)
            ui.horizontal(|ui| {
                let title_w = (full_w - 115.0).max(120.0);
                ui.allocate_ui_with_layout(
                    Vec2::new(title_w, 22.0),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.add(
                            Label::new(
                                RichText::new(&q.name)
                                    .size(14.5)
                                    .strong()
                                    .color(TEXT_PRIMARY),
                            )
                            .truncate(),
                        );
                    },
                );

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (st_text, st_bg, st_fg) = if is_running {
                        ("RUNNING", t.accent, Color32::WHITE)
                    } else {
                        match q.state {
                            QuestState::Claimed => ("CLAIMED", t.bg_panel, TEXT_MUTED),
                            QuestState::Completed => (
                                "COMPLETED",
                                Color32::from_rgb(20, 56, 36),
                                ACCENT_GREEN,
                            ),
                            QuestState::Enrolled => (
                                "ENROLLED",
                                Color32::from_rgb(20, 46, 66),
                                ACCENT_CYAN,
                            ),
                            QuestState::Ready => {
                                ("READY", Color32::from_rgb(20, 56, 36), ACCENT_GREEN)
                            }
                            QuestState::Interactive => (
                                "INTERACTIVE",
                                Color32::from_rgb(56, 40, 18),
                                ACCENT_AMBER,
                            ),
                            QuestState::Expired => {
                                ("EXPIRED", Color32::from_rgb(58, 22, 26), ACCENT_RED)
                            }
                            QuestState::Unsupported => {
                                ("UNSUPPORTED", Color32::from_rgb(58, 22, 26), ACCENT_RED)
                            }
                        }
                    };
                    pill(ui, st_text, st_bg, st_fg);
                });
            });

            // Subtitle (App / Game name)
            if !q.application_name.is_empty() && q.application_name != q.name {
                ui.add(
                    Label::new(
                        RichText::new(&q.application_name)
                            .size(11.5)
                            .color(TEXT_MUTED),
                    )
                    .truncate(),
                );
            } else {
                ui.add_space(2.0);
            }

            ui.add_space(6.0);

            // Row 2: Strictly single-line horizontal metadata chips (never vertical!)
            ui.horizontal(|ui| {
                pill(ui, short_task_label(&q.task_type), t.bg_panel, ACCENT_CYAN);
                pill(
                    ui,
                    &truncate(&q.reward_name, 22),
                    t.bg_panel,
                    t.accent_secondary,
                );
                if let Some(exp) = q.expires_at {
                    pill(
                        ui,
                        &format!("Exp {}", exp.format("%m/%d")),
                        t.bg_panel,
                        TEXT_MUTED,
                    );
                }
            });

            ui.add_space(10.0);

            // Row 3: Sleek Progress Bar
            let bar_color = if q.completed_at.is_some() || q.claimed_at.is_some() {
                ACCENT_GREEN
            } else {
                t.accent
            };
            ui.add_sized(
                [full_w, 9.0],
                egui::ProgressBar::new(fraction)
                    .fill(bar_color)
                    .animate(is_running)
                    .rounding(Rounding::same(4.5)),
            );

            ui.add_space(8.0);

            // Row 4: Progress stats (left) + Action button (right)
            let remaining_secs = q.seconds_needed.saturating_sub(effective_done);
            let prog_label = if q.completed_at.is_some() || q.claimed_at.is_some() {
                if q.task_type.is_interactive() {
                    format!("100% • {}/{} steps", q.seconds_needed, q.seconds_needed)
                } else {
                    format!("100% • {}/{}s", q.seconds_needed, q.seconds_needed)
                }
            } else if q.task_type.is_interactive() {
                format!("{pct:.0}% • {effective_done}/{} steps", q.seconds_needed)
            } else if q.seconds_needed > 0 {
                format!(
                    "{pct:.0}% • {effective_done}/{}s • {} left",
                    q.seconds_needed,
                    format_duration(remaining_secs)
                )
            } else {
                format!("{pct:.0}%")
            };

            ui.horizontal(|ui| {
                ui.label(RichText::new(prog_label).size(11.5).color(TEXT_MUTED));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if is_running {
                        if ui
                            .add(
                                egui::Button::new(RichText::new("Skip").color(TEXT_PRIMARY))
                                    .fill(t.bg_panel)
                                    .stroke(Stroke::new(1.0_f32, t.border))
                                    .rounding(Rounding::same(6.0)),
                            )
                            .clicked()
                        {
                            self.engine.send(EngineCmd::SkipQuest(q.id.clone()));
                        }
                    } else if q.state == QuestState::Completed {
                        if st.manual_claim_ids.contains(&q.id) {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Claim in Discord")
                                            .strong()
                                            .color(Color32::WHITE),
                                    )
                                    .fill(ACCENT_AMBER)
                                    .rounding(Rounding::same(6.0)),
                                )
                                .clicked()
                            {
                                open_url_in_browser_or_discord("discord://-/quest-home");
                            }
                        } else if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("Claim Reward")
                                        .strong()
                                        .color(Color32::WHITE),
                                )
                                .fill(ACCENT_GREEN)
                                .rounding(Rounding::same(6.0)),
                            )
                            .clicked()
                        {
                            self.engine.send(EngineCmd::ClaimQuest(q.id.clone()));
                        }
                    } else if q.task_type.is_auto_completable()
                        && !q.expired
                        && q.claimed_at.is_none()
                        && !st.running_batch
                        && ui
                            .add(
                                egui::Button::new(
                                    RichText::new("▶ Run Quest")
                                        .strong()
                                        .color(Color32::WHITE),
                                )
                                .fill(t.accent)
                                .rounding(Rounding::same(6.0)),
                            )
                            .clicked()
                    {
                        self.engine.send(EngineCmd::StartSingle(q.id.clone()));
                    }
                });
            });
        });
    }

    fn render_login_onboarding(&mut self, ui: &mut egui::Ui, st: &SharedAppState, t: ThemePalette) {
        ui.centered_and_justified(|ui| {
            egui::Frame::none()
                .fill(t.bg_card)
                .rounding(Rounding::same(12.0))
                .stroke(Stroke::new(1.0_f32, t.border))
                .inner_margin(Margin::same(24.0))
                .show(ui, |ui| {
                    ui.set_max_width(540.0);
                    ui.label(
                        RichText::new("Discord Session Not Found")
                            .size(19.0)
                            .strong()
                            .color(TEXT_PRIMARY),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(
                            "Could not find a logged-in Discord token in LevelDB. Make sure Discord Desktop is signed in and click Retry Auto-Discovery, or paste a token in the Settings tab.",
                        )
                        .color(TEXT_MUTED),
                    );

                    if !st.discovery_notes.is_empty() {
                        ui.add_space(10.0);
                        egui::Frame::none()
                            .fill(t.bg_panel)
                            .rounding(Rounding::same(8.0))
                            .inner_margin(Margin::same(10.0))
                            .show(ui, |ui| {
                                for note in &st.discovery_notes {
                                    ui.label(
                                        RichText::new(format!("• {note}"))
                                            .size(12.0)
                                            .color(TEXT_MUTED),
                                    );
                                }
                            });
                    }

                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("Retry Auto-Discovery")
                                        .strong()
                                        .color(Color32::WHITE),
                                )
                                .fill(t.accent)
                                .min_size(Vec2::new(175.0, 32.0))
                                .rounding(Rounding::same(7.0)),
                            )
                            .clicked()
                        {
                            self.engine.send(EngineCmd::RediscoverSession);
                        }

                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("Open Settings (Manual Token)")
                                        .color(TEXT_PRIMARY),
                                )
                                .fill(t.bg_panel)
                                .stroke(Stroke::new(1.0_f32, t.border))
                                .min_size(Vec2::new(195.0, 32.0))
                                .rounding(Rounding::same(7.0)),
                            )
                            .clicked()
                        {
                            self.active_tab = ActiveTab::Settings;
                        }
                    });
                });
        });
    }

    fn render_settings_view(
        &mut self,
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        st: &SharedAppState,
        t: ThemePalette,
    ) {
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                // Theme Switcher
                egui::Frame::none()
                    .fill(t.bg_card)
                    .rounding(Rounding::same(11.0))
                    .stroke(Stroke::new(1.0_f32, t.border))
                    .inner_margin(Margin::same(16.0))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(
                            RichText::new("Studio Theme")
                                .size(15.5)
                                .strong()
                                .color(TEXT_PRIMARY),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("Switch color theme instantly across the entire application.")
                                .size(12.0)
                                .color(TEXT_MUTED),
                        );
                        ui.add_space(10.0);
                        for chunk_start in (0..THEMES.len()).step_by(3) {
                            ui.columns(3, |cols| {
                                for offset in 0..3 {
                                    let idx = chunk_start + offset;
                                    if idx >= THEMES.len() {
                                        continue;
                                    }
                                    let pal = THEMES[idx];
                                    let selected = self.theme_idx == idx;
                                    let ui_col = &mut cols[offset];
                                    let resp = egui::Frame::none()
                                        .fill(if selected { pal.bg_card } else { pal.bg_panel })
                                        .rounding(Rounding::same(8.0))
                                        .stroke(Stroke::new(
                                            if selected { 1.8_f32 } else { 1.0_f32 },
                                            if selected { pal.accent } else { pal.border },
                                        ))
                                        .inner_margin(Margin::symmetric(12.0, 10.0))
                                        .show(ui_col, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.horizontal(|ui| {
                                                let (r1, _) = ui.allocate_exact_size(
                                                    Vec2::splat(14.0),
                                                    egui::Sense::hover(),
                                                );
                                                ui.painter().circle_filled(r1.center(), 7.0, pal.accent);
                                                let (r2, _) = ui.allocate_exact_size(
                                                    Vec2::splat(14.0),
                                                    egui::Sense::hover(),
                                                );
                                                ui.painter().circle_filled(
                                                    r2.center(),
                                                    7.0,
                                                    pal.accent_secondary,
                                                );
                                                ui.add_space(4.0);
                                                ui.label(
                                                    RichText::new(pal.name)
                                                        .strong()
                                                        .size(12.5)
                                                        .color(TEXT_PRIMARY),
                                                );
                                            });
                                        })
                                        .response
                                        .interact(egui::Sense::click());

                                    if resp.clicked() {
                                        self.theme_idx = idx;
                                        apply_theme(ctx, pal);
                                        let mut prefs = load_preferences();
                                        prefs.theme_idx = idx;
                                        save_preferences(&prefs);
                                    }
                                }
                            });
                            ui.add_space(8.0);
                        }
                    });

                ui.add_space(12.0);

                // Session & Manual Token Backup
                egui::Frame::none()
                    .fill(t.bg_card)
                    .rounding(Rounding::same(11.0))
                    .stroke(Stroke::new(1.0_f32, t.border))
                    .inner_margin(Margin::same(16.0))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(
                            RichText::new("Discord Account & Session")
                                .size(15.5)
                                .strong()
                                .color(TEXT_PRIMARY),
                        );
                        ui.add_space(6.0);

                        if let Some(ref user) = st.user {
                            ui.label(
                                RichText::new(format!(
                                    "Signed in as: {} (ID: {})",
                                    user.display_name(),
                                    user.id
                                ))
                                .color(ACCENT_GREEN),
                            );
                        } else {
                            ui.label(RichText::new("Not signed in yet.").color(ACCENT_AMBER));
                        }

                        if let Some(ref src) = st.token_source {
                            ui.label(
                                RichText::new(format!("Token source: {src}"))
                                    .size(12.0)
                                    .color(TEXT_MUTED),
                            );
                        }
                        ui.label(
                            RichText::new(format!("Encrypted session.json: {}", st.session_path_hint))
                                .size(12.0)
                                .color(TEXT_MUTED),
                        );
                        if !st.devtools_notes.is_empty() {
                            ui.label(
                                RichText::new(format!(
                                    "DevTools settings.json enabled: {}",
                                    st.devtools_notes.join(", ")
                                ))
                                .size(12.0)
                                .color(ACCENT_CYAN),
                            );
                        }

                        ui.add_space(10.0);
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("Re-Scan Discord Desktop (LevelDB + DPAPI)")
                                        .strong()
                                        .color(Color32::WHITE),
                                )
                                .fill(t.accent)
                                .rounding(Rounding::same(7.0)),
                            )
                            .clicked()
                        {
                            self.engine.send(EngineCmd::RediscoverSession);
                        }

                        ui.add_space(12.0);
                        ui.separator();
                        ui.add_space(10.0);

                        ui.label(
                            RichText::new("Manual Token Backup (if Discord Desktop is not installed)")
                                .strong()
                                .color(TEXT_PRIMARY),
                        );
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            let resp = ui.add(
                                egui::TextEdit::singleline(&mut self.manual_token_input)
                                    .password(true)
                                    .hint_text("Paste Discord user token...")
                                    .desired_width(380.0),
                            );
                            let submit = ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Save & Connect")
                                            .strong()
                                            .color(Color32::WHITE),
                                    )
                                    .fill(ACCENT_GREEN)
                                    .rounding(Rounding::same(7.0)),
                                )
                                .clicked()
                                || (resp.lost_focus()
                                    && ui.input(|i| i.key_pressed(egui::Key::Enter)));

                            if submit && !self.manual_token_input.trim().is_empty() {
                                let tok = self.manual_token_input.clone();
                                self.manual_token_input.clear();
                                self.engine.send(EngineCmd::ManualToken(tok));
                                self.active_tab = ActiveTab::Dashboard;
                            }
                        });
                    });

                ui.add_space(12.0);

                // Automation Settings
                egui::Frame::none()
                    .fill(t.bg_card)
                    .rounding(Rounding::same(11.0))
                    .stroke(Stroke::new(1.0_f32, t.border))
                    .inner_margin(Margin::same(16.0))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(
                            RichText::new("Quest Runner Preferences")
                                .size(15.5)
                                .strong()
                                .color(TEXT_PRIMARY),
                        );
                        ui.add_space(8.0);

                        let mut opts = st.options.clone();
                        let mut changed = false;
                        changed |= ui
                            .checkbox(&mut opts.auto_enroll, "Auto-Enroll new quests automatically")
                            .changed();
                        changed |= ui
                            .checkbox(
                                &mut opts.concurrent_mode,
                                "Run eligible quests concurrently (parallel tasks)",
                            )
                            .changed();
                        changed |= ui
                            .checkbox(
                                &mut opts.auto_claim,
                                "Auto-Claim rewards upon 100% completion",
                            )
                            .changed();
                        changed |= ui
                            .checkbox(
                                &mut opts.auto_start,
                                "Auto-Start eligible quests automatically on launch",
                            )
                            .changed();

                        if changed {
                            self.engine.send(EngineCmd::UpdateOptions(opts));
                        }
                    });

                ui.add_space(12.0);

                // GitHub Updates & Auto-Updater
                egui::Frame::none()
                    .fill(t.bg_card)
                    .rounding(Rounding::same(11.0))
                    .stroke(Stroke::new(1.0_f32, t.border))
                    .inner_margin(Margin::same(16.0))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(
                            RichText::new("Application Updates (GitHub Releases)")
                                .size(15.5)
                                .strong()
                                .color(TEXT_PRIMARY),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(format!("Installed version: v{APP_VERSION}"))
                                .size(12.0)
                                .color(TEXT_MUTED),
                        );
                        ui.add_space(6.0);

                        let (status_msg, status_col) = match &st.update_status {
                            UpdateStatus::Idle => (
                                "Click 'Check for Updates' to check GitHub for newer releases."
                                    .to_string(),
                                TEXT_MUTED,
                            ),
                            UpdateStatus::Checking => {
                                ("Checking GitHub Releases...".to_string(), ACCENT_CYAN)
                            }
                            UpdateStatus::UpToDate(v) => {
                                (format!("Up to date (v{v})."), ACCENT_GREEN)
                            }
                            UpdateStatus::Available { tag, .. } => (
                                format!("New release available: {tag} (current v{APP_VERSION})!"),
                                ACCENT_GREEN,
                            ),
                            UpdateStatus::Downloading(tag) => {
                                (format!("Downloading {tag}..."), ACCENT_CYAN)
                            }
                            UpdateStatus::ReadyToRestart => (
                                "Update downloaded; applying and restarting...".to_string(),
                                ACCENT_GREEN,
                            ),
                            UpdateStatus::Error(e) => {
                                (format!("Update check error: {e}"), ACCENT_AMBER)
                            }
                        };
                        ui.label(RichText::new(status_msg).color(status_col));
                        ui.add_space(10.0);

                        ui.horizontal(|ui| {
                            let checking = matches!(
                                st.update_status,
                                UpdateStatus::Checking | UpdateStatus::Downloading(_)
                            );
                            if ui
                                .add_enabled(
                                    !checking,
                                    egui::Button::new(
                                        RichText::new("Check for Updates").color(TEXT_PRIMARY),
                                    )
                                    .fill(t.bg_panel)
                                    .stroke(Stroke::new(1.0_f32, t.border))
                                    .rounding(Rounding::same(7.0)),
                                )
                                .clicked()
                            {
                                self.engine.send(EngineCmd::CheckUpdates(false));
                            }

                            if let UpdateStatus::Available {
                                html_url, exe_url, ..
                            } = &st.update_status
                            {
                                if exe_url.is_some()
                                    && ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new("Download & Update")
                                                    .strong()
                                                    .color(Color32::WHITE),
                                            )
                                            .fill(ACCENT_GREEN)
                                            .rounding(Rounding::same(7.0)),
                                        )
                                        .clicked()
                                {
                                    self.engine.send(EngineCmd::InstallUpdate);
                                }
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("Open Release Page").color(TEXT_PRIMARY),
                                        )
                                        .fill(t.bg_panel)
                                        .stroke(Stroke::new(1.0_f32, t.border))
                                        .rounding(Rounding::same(7.0)),
                                    )
                                    .clicked()
                                {
                                    open_url_in_browser_or_discord(html_url);
                                }
                            } else if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Open GitHub Releases").color(TEXT_PRIMARY),
                                    )
                                    .fill(t.bg_panel)
                                    .stroke(Stroke::new(1.0_f32, t.border))
                                    .rounding(Rounding::same(7.0)),
                                )
                                .clicked()
                            {
                                open_url_in_browser_or_discord(GITHUB_RELEASES_PAGE);
                            }
                        });
                    });
            });
    }

    fn render_logs_view(&mut self, ui: &mut egui::Ui, st: &SharedAppState, t: ThemePalette) {
        egui::Frame::none()
            .fill(t.bg_panel)
            .rounding(Rounding::same(10.0))
            .stroke(Stroke::new(1.0_f32, t.border))
            .inner_margin(Margin::same(12.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                egui::ScrollArea::vertical()
                    .stick_to_bottom(true)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if st.logs.is_empty() {
                            ui.label(RichText::new("No activity logs yet.").color(TEXT_MUTED));
                        }
                        for entry in &st.logs {
                            let tag_color = match entry.level {
                                LogLevel::Info => ACCENT_CYAN,
                                LogLevel::Success => ACCENT_GREEN,
                                LogLevel::Warn => ACCENT_AMBER,
                                LogLevel::Error => ACCENT_RED,
                            };
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new(&entry.timestamp)
                                        .monospace()
                                        .size(11.5)
                                        .color(TEXT_MUTED),
                                );
                                ui.label(
                                    RichText::new(format!("[{}]", entry.tag))
                                        .monospace()
                                        .strong()
                                        .size(11.5)
                                        .color(tag_color),
                                );
                                ui.label(
                                    RichText::new(&entry.message)
                                        .size(12.0)
                                        .color(TEXT_PRIMARY),
                                );
                            });
                        }
                    });
            });
    }

    fn render_bottom_status_strip(
        &mut self,
        ui: &mut egui::Ui,
        st: &SharedAppState,
        t: ThemePalette,
    ) {
        ui.horizontal(|ui| {
            if let Some(last) = st.logs.back() {
                let tag_col = match last.level {
                    LogLevel::Info => ACCENT_CYAN,
                    LogLevel::Success => ACCENT_GREEN,
                    LogLevel::Warn => ACCENT_AMBER,
                    LogLevel::Error => ACCENT_RED,
                };
                ui.label(
                    RichText::new(format!("[{}]", last.tag))
                        .monospace()
                        .strong()
                        .size(11.5)
                        .color(tag_col),
                );
                ui.label(
                    RichText::new(truncate(&last.message, 90))
                        .size(11.5)
                        .color(TEXT_MUTED),
                );
            } else {
                ui.label(
                    RichText::new("Starting Quest Studio engine...")
                        .size(11.5)
                        .color(TEXT_MUTED),
                );
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new(format!("Activity Log ({})", st.logs.len()))
                                .size(11.5)
                                .color(TEXT_PRIMARY),
                        )
                        .fill(t.bg_card)
                        .stroke(Stroke::new(1.0_f32, t.border))
                        .rounding(Rounding::same(5.0)),
                    )
                    .clicked()
                {
                    self.active_tab = ActiveTab::Logs;
                }
            });
        });
    }
}

fn short_task_label(task: &TaskType) -> &str {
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
        TaskType::Unknown(s) => s.as_str(),
    }
}

fn sidebar_nav_item(
    ui: &mut egui::Ui,
    active: &mut ActiveTab,
    target: ActiveTab,
    label: &str,
    badge_text: &str,
    t: ThemePalette,
) {
    let selected = *active == target;
    let fill = if selected { t.accent } else { t.bg_panel };
    let stroke = if selected {
        Stroke::NONE
    } else {
        Stroke::new(1.0_f32, t.border)
    };
    let resp = egui::Frame::none()
        .fill(fill)
        .stroke(stroke)
        .rounding(Rounding::same(8.0))
        .inner_margin(Margin::symmetric(12.0, 8.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(label)
                        .strong()
                        .size(13.0)
                        .color(if selected { Color32::WHITE } else { TEXT_PRIMARY }),
                );
                if !badge_text.is_empty() {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        pill(
                            ui,
                            badge_text,
                            if selected {
                                Color32::from_rgba_unmultiplied(255, 255, 255, 45)
                            } else {
                                t.bg_card
                            },
                            Color32::WHITE,
                        );
                    });
                }
            });
        })
        .response
        .interact(egui::Sense::click());

    if resp.clicked() {
        *active = target;
    }
}

fn kpi_card(
    ui: &mut egui::Ui,
    label: &str,
    value: &str,
    sub: &str,
    value_color: Color32,
    t: ThemePalette,
) {
    egui::Frame::none()
        .fill(t.bg_panel)
        .rounding(Rounding::same(10.0))
        .stroke(Stroke::new(1.0_f32, t.border))
        .inner_margin(Margin::symmetric(12.0, 10.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(label).size(10.0).strong().color(TEXT_MUTED));
            ui.add_space(2.0);
            ui.label(RichText::new(value).size(19.0).strong().color(value_color));
            ui.label(RichText::new(sub).size(11.0).color(TEXT_MUTED));
        });
}

fn pill(ui: &mut egui::Ui, text: &str, bg: Color32, fg: Color32) {
    egui::Frame::none()
        .fill(bg)
        .rounding(Rounding::same(5.0))
        .inner_margin(Margin::symmetric(7.0, 2.0))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(11.0).strong().color(fg));
        });
}

fn filter_tab(
    ui: &mut egui::Ui,
    active: &mut QuestFilter,
    target: QuestFilter,
    label: &str,
    t: ThemePalette,
) {
    let selected = *active == target;
    let fill = if selected { t.accent } else { t.bg_card };
    let text_col = if selected { Color32::WHITE } else { TEXT_MUTED };
    if ui
        .add(
            egui::Button::new(RichText::new(label).size(12.0).color(text_col))
                .fill(fill)
                .stroke(Stroke::new(1.0_f32, t.border))
                .rounding(Rounding::same(6.0)),
        )
        .clicked()
    {
        *active = target;
    }
}

fn truncate(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        return s.to_string();
    }
    let prefix: String = s.chars().take(max_chars.saturating_sub(3)).collect();
    format!("{prefix}...")
}

fn format_duration(total_secs: u64) -> String {
    let mins = total_secs / 60;
    let secs = total_secs % 60;
    if mins > 0 {
        format!("{mins}m {secs:02}s")
    } else {
        format!("{secs}s")
    }
}

fn apply_theme(ctx: &egui::Context, t: ThemePalette) {
    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = t.bg_root;
    visuals.panel_fill = t.bg_panel;
    visuals.faint_bg_color = t.bg_card;
    visuals.extreme_bg_color = t.bg_sidebar;
    visuals.widgets.noninteractive.bg_fill = t.bg_card;
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.inactive.bg_fill = t.bg_card;
    visuals.widgets.hovered.bg_fill = t.border;
    visuals.widgets.active.bg_fill = t.accent;
    visuals.selection.bg_fill = t.accent;
    visuals.window_rounding = Rounding::same(10.0);
    ctx.set_visuals(visuals);
}
