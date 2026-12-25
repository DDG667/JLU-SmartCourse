//! Root eframe::App orchestrating Tokio runtime, Login -> Batch -> M3 Tokyo Night Shell.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use chrono::{DateTime, Local};
use eframe::egui::{self, Align, Color32, Frame, Layout, Margin, RichText, Stroke, Vec2};

use crate::core::api_client::{CourseApiClient, CourseQuery, JluApiClient, DEFAULT_BASE_URL};
use crate::core::conflict_engine::detect_pair_conflict;
use crate::core::grab_engine::{ConcurrentGrabEngine, GrabEvent, GrabHandle};
use crate::core::mock_client::MockCourseApiClient;
use crate::core::response_classifier::is_html_or_session_error;
use crate::core::storage::{AppSettings, AppStorage};
use crate::models::{BatchInfo, Course, GrabChannel, GrabItem, GrabMode, StudentInfo};
use crate::ui::components::{
    m3_confirm_dialog, m3_fab, m3_nav_item, m3_outlined_button, m3_snackbar, m3_status_pill,
    m3_tonal_button, M3Icon,
};
use crate::ui::theme::{apply_tokyo_night_m3_theme, apply_ui_preferences, install_cjk_fonts, TN};
use crate::ui::views::batch_view::{render_batch_view, BatchAction};
use crate::ui::views::grab_view::{render_grab_view, GrabAction, GrabViewState};
use crate::ui::views::login_view::{render_login_view, LoginAction, LoginViewState};
use crate::ui::views::overview_view::{render_overview_view, OverviewAction};
use crate::ui::views::queue_view::{
    render_queue_view, PendingQueueConfirm, QueueAction, SolverModalState,
};
use crate::ui::views::search_view::{render_search_view, SearchAction, SearchViewState};
use crate::ui::views::selected_view::{render_selected_view, SelectedAction};
use crate::ui::views::settings_view::{
    render_settings_view, SettingsAction, SettingsContext, SettingsViewState,
};
use crate::ui::views::timetable_view::{render_timetable_view, TimetableAction, TimetableViewState};

#[derive(PartialEq, Eq, Clone, Copy)]
enum Screen {
    Login,
    BatchSelect,
    Main,
}

#[derive(PartialEq, Eq, Clone, Copy)]
enum NavPage {
    Overview,
    Search,
    Queue,
    Timetable,
    Grab,
    Selected,
    Settings,
}

enum AppEvent {
    CaptchaLoaded(Result<String, String>),
    AuthSuccess {
        client: Arc<dyn CourseApiClient>,
        student: StudentInfo,
        batches: Vec<BatchInfo>,
    },
    AuthFailed(String),
    BatchReady(Result<BatchInfo, String>),
    ClockSynced(Result<f64, String>),
    SearchDone(Result<(Vec<Course>, usize, usize), String>),
    SelectedLoaded(Result<Vec<Course>, String>),
    StudentInfoLoaded(Result<Option<StudentInfo>, String>),
    FavoritesLoaded {
        auto_seed_demo: bool,
        res: Result<Vec<Course>, String>,
    },
    DemoExtraLoaded(Vec<Course>),
    FavoriteActionDone(Result<(bool, String, String), String>),
    SecretsRefreshed(Result<HashMap<String, Course>, String>),
    DropDone(Result<(bool, String, String), String>),
    AliveChecked(bool),
    Grab(GrabEvent),
}

struct Snackbar {
    text: String,
    accent: Color32,
    expires_at: Instant,
}

pub struct SmartCourseApp {
    rt: tokio::runtime::Runtime,
    tx: Sender<AppEvent>,
    rx: Receiver<AppEvent>,
    storage: AppStorage,
    settings: AppSettings,
    last_applied_zoom: f32,

    screen: Screen,
    nav: NavPage,

    live_client: Arc<JluApiClient>,
    active_client: Option<Arc<dyn CourseApiClient>>,
    student: StudentInfo,
    batches: Vec<BatchInfo>,
    current_batch: Option<BatchInfo>,
    server_offset_ms: f64,

    selected_courses: Vec<Course>,
    server_favorites: Vec<Course>,
    grab_items: Vec<GrabItem>,
    grab_handle: Option<GrabHandle>,

    login_state: LoginViewState,
    search_state: SearchViewState,
    solver_state: SolverModalState,
    timetable_state: TimetableViewState,
    grab_state: GrabViewState,
    settings_state: SettingsViewState,
    pending_drop: Option<Course>,
    pending_queue_confirm: Option<PendingQueueConfirm>,
    confirm_switch_account: bool,
    session_expired_modal: Option<String>,
    snackbar: Option<Snackbar>,

    last_keepalive: Instant,
}

impl SmartCourseApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        apply_tokyo_night_m3_theme(&cc.egui_ctx);
        let loaded_font = install_cjk_fonts(&cc.egui_ctx);

        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(4)
            .enable_all()
            .build()
            .expect("failed to start Tokio runtime");

        let (tx, rx) = mpsc::channel();
        let storage = AppStorage::default_storage();
        let mut settings = storage.load_settings();
        settings.ui_scale = settings.ui_scale.clamp(0.75, 1.60);
        settings.scroll_speed = settings.scroll_speed.clamp(0.4, 5.0);
        settings.search_page_size = settings.search_page_size.clamp(10, 100);
        settings.keepalive_interval_secs = settings.keepalive_interval_secs.clamp(30, 300);

        apply_ui_preferences(&cc.egui_ctx, settings.compact_ui, settings.always_show_scrollbar);
        cc.egui_ctx.set_zoom_factor(settings.ui_scale);

        let login_state = LoginViewState {
            remember_user: settings.remember_username,
            remember_password: settings.remember_password,
            verify_ssl: settings.verify_ssl,
            username: if settings.remember_username {
                settings.last_username.clone()
            } else {
                String::new()
            },
            password: if settings.remember_password && !settings.encrypted_password.is_empty() {
                storage.decrypt_password_from_storage(&settings.encrypted_password)
            } else {
                String::new()
            },
            loaded_font_name: loaded_font,
            ..Default::default()
        };

        let search_state = SearchViewState {
            page_size: settings.search_page_size,
            ..Default::default()
        };

        let grab_state = GrabViewState::from_config(settings.grab_config.clone());
        let settings_state = SettingsViewState::new(settings.ui_scale);
        let last_applied_zoom = settings.ui_scale;
        let live_client = Arc::new(JluApiClient::new(DEFAULT_BASE_URL, settings.verify_ssl));

        let app = Self {
            rt,
            tx,
            rx,
            storage,
            settings,
            last_applied_zoom,
            screen: Screen::Login,
            nav: NavPage::Overview,
            live_client,
            active_client: None,
            student: StudentInfo::default(),
            batches: Vec::new(),
            current_batch: None,
            server_offset_ms: 0.0,
            selected_courses: Vec::new(),
            server_favorites: Vec::new(),
            grab_items: Vec::new(),
            grab_handle: None,
            login_state,
            search_state,
            solver_state: SolverModalState::default(),
            timetable_state: TimetableViewState::default(),
            grab_state,
            settings_state,
            pending_drop: None,
            pending_queue_confirm: None,
            confirm_switch_account: false,
            session_expired_modal: None,
            snackbar: None,
            last_keepalive: Instant::now(),
        };
        app.spawn_fetch_captcha();
        app
    }

    fn notify(&mut self, text: impl Into<String>, accent: Color32) {
        self.notify_duration(text, accent, 5);
    }

    fn notify_duration(&mut self, text: impl Into<String>, accent: Color32, secs: u64) {
        self.snackbar = Some(Snackbar {
            text: text.into(),
            accent,
            expires_at: Instant::now() + Duration::from_secs(secs),
        });
    }

    fn recompute_priorities(&mut self) {
        let n = self.grab_items.len() as i32;
        for (i, it) in self.grab_items.iter_mut().enumerate() {
            it.priority = (n - i as i32) * 10;
        }
    }

    fn persist_queue(&mut self) {
        self.recompute_priorities();
        if let Some(ref b) = self.current_batch {
            let _ = self.storage.save_queue(&self.student.student_id, &b.batch_id, &self.grab_items);
        }
    }

    fn spawn_fetch_captcha(&self) {
        let client = self.live_client.clone();
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            let res = client.fetch_captcha().await.map(|(_, img)| img);
            let _ = tx.send(AppEvent::CaptchaLoaded(res));
        });
    }

    fn spawn_password_login(
        &mut self,
        username: String,
        password: String,
        captcha: String,
        remember_user: bool,
        remember_password: bool,
    ) {
        if username.trim().is_empty() || password.is_empty() || captcha.trim().is_empty() {
            self.login_state.status_msg = "请填写完整的学号、密码和验证码。".into();
            self.login_state.status_is_error = true;
            return;
        }
        self.settings.remember_username = remember_user;
        self.settings.remember_password = remember_user && remember_password;
        if remember_user {
            self.settings.last_username = username.trim().to_string();
        } else {
            self.settings.last_username.clear();
        }
        if self.settings.remember_password {
            match self.storage.encrypt_password_for_storage(&password) {
                Ok(enc) => self.settings.encrypted_password = enc,
                Err(e) => {
                    self.notify(format!("本地保存密码失败：{e}"), TN::WARNING);
                    self.settings.encrypted_password.clear();
                    self.settings.remember_password = false;
                }
            }
        } else {
            self.settings.encrypted_password.clear();
        }
        let _ = self.storage.save_settings(&self.settings);

        self.login_state.busy = true;
        self.login_state.status_msg = "正在登录选课系统…".into();
        self.login_state.status_is_error = false;
        let client = self.live_client.clone();
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            match client.login(&username, &password, &captcha).await {
                Ok((student, batches)) => {
                    let _ = tx.send(AppEvent::AuthSuccess {
                        client,
                        student,
                        batches,
                    });
                }
                Err(e) => {
                    let _ = tx.send(AppEvent::AuthFailed(e));
                }
            }
        });
    }

    fn spawn_token_login(&mut self, token: String, cookie: String) {
        if token.trim().is_empty() {
            self.login_state.status_msg = "请先粘贴 Authorization Token。".into();
            self.login_state.status_is_error = true;
            return;
        }
        self.login_state.busy = true;
        self.login_state.status_msg = "正在验证 Token 并读取批次…".into();
        self.login_state.status_is_error = false;
        let client = self.live_client.clone();
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            match client.login_with_token(&token, &cookie).await {
                Ok((student, batches)) => {
                    let _ = tx.send(AppEvent::AuthSuccess {
                        client,
                        student,
                        batches,
                    });
                }
                Err(e) => {
                    let _ = tx.send(AppEvent::AuthFailed(e));
                }
            }
        });
    }

    fn spawn_enter_demo(&mut self) {
        self.login_state.busy = true;
        self.login_state.status_msg = "正在启动离线模拟演练…".into();
        self.login_state.status_is_error = false;
        let mock = Arc::new(MockCourseApiClient::new(1.0));
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            let (student, batches) = mock.login("demo", "", "").await.unwrap();
            let _ = tx.send(AppEvent::AuthSuccess {
                client: mock,
                student,
                batches,
            });
        });
    }

    fn spawn_enter_batch(&mut self, batch: BatchInfo) {
        let Some(client) = self.active_client.clone() else {
            return;
        };
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            let res = client.set_batch(&batch).await;
            let _ = tx.send(AppEvent::BatchReady(res));
        });
    }

    fn load_batch_data(&mut self) {
        let Some(batch) = self.current_batch.clone() else {
            return;
        };
        self.search_state.set_available_types(&batch);
        if !batch.begin_time.is_empty() {
            self.grab_state.set_default_launch_time(&batch.begin_time);
        }
        self.grab_items = self.storage.load_queue(&self.student.student_id, &batch.batch_id);
        self.recompute_priorities();
        self.spawn_sync_clock();
        self.spawn_refresh_selected();
        self.spawn_refresh_student_info();
        let is_demo = self.active_client.as_ref().map(|c| c.is_demo()).unwrap_or(false);
        self.spawn_refresh_favorites(is_demo && self.grab_items.is_empty());
        self.spawn_search(
            self.search_state.active_tab.clone(),
            1,
            self.search_state.page_size,
            self.search_state.keyword.clone(),
            self.search_state.only_available,
        );
    }

    fn spawn_sync_clock(&self) {
        let Some(client) = self.active_client.clone() else { return };
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            let _ = tx.send(AppEvent::ClockSynced(client.sync_server_time().await));
        });
    }

    fn reset_session_state(&mut self) {
        if let Some(ref h) = self.grab_handle {
            h.stop();
        }
        self.grab_handle = None;
        self.grab_state.running = false;
        self.grab_state.countdown_sec = None;
        self.grab_state.snapshots.clear();
        self.active_client = None;
        self.live_client = Arc::new(JluApiClient::new(DEFAULT_BASE_URL, self.settings.verify_ssl));
        self.student = StudentInfo::default();
        self.batches.clear();
        self.current_batch = None;
        self.server_offset_ms = 0.0;
        self.selected_courses.clear();
        self.server_favorites.clear();
        self.grab_items.clear();
        self.search_state.results.clear();
        self.search_state.total = 0;
        self.timetable_state.preview_course = None;
        self.timetable_state.active_cell = None;
        self.pending_drop = None;
        self.pending_queue_confirm = None;
        self.session_expired_modal = None;
        self.solver_state.open = false;
        self.login_state.captcha.clear();
        self.login_state.token.clear();
        self.login_state.cookie.clear();
        self.screen = Screen::Login;
        self.spawn_fetch_captcha();
    }

    fn spawn_search(&mut self, class_type: String, page: usize, page_size: usize, keyword: String, only_avail: bool) {
        let Some(client) = self.active_client.clone() else { return };
        self.search_state.loading = true;
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            let q = CourseQuery {
                teaching_class_type: &class_type,
                page,
                page_size,
                keyword: &keyword,
                campus: "",
                only_available: only_avail,
                only_no_conflict: false,
            };
            let res = client
                .search_courses(&q)
                .await
                .map(|(cs, total)| (cs, total, page));
            let _ = tx.send(AppEvent::SearchDone(res));
        });
    }

    fn spawn_refresh_selected(&self) {
        let Some(client) = self.active_client.clone() else { return };
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            let _ = tx.send(AppEvent::SelectedLoaded(client.get_selected_courses().await));
        });
    }

    fn spawn_refresh_student_info(&self) {
        let Some(client) = self.active_client.clone() else { return };
        let batch_id = self
            .current_batch
            .as_ref()
            .map(|b| b.batch_id.clone())
            .unwrap_or_default();
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            let _ = tx.send(AppEvent::StudentInfoLoaded(
                client.fetch_student_info(&batch_id).await,
            ));
        });
    }

    fn spawn_refresh_favorites(&self, auto_seed_demo: bool) {
        let Some(client) = self.active_client.clone() else { return };
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            let res = client.get_server_favorites().await;
            let _ = tx.send(AppEvent::FavoritesLoaded { auto_seed_demo, res });
        });
    }

    fn spawn_add_favorite(&self, course: Course) {
        let Some(client) = self.active_client.clone() else { return };
        let tx = self.tx.clone();
        let name = course.display_name();
        self.rt.spawn(async move {
            let res = client.add_server_favorite(&course).await.map(|(ok, msg)| (ok, msg, name));
            let _ = tx.send(AppEvent::FavoriteActionDone(res));
        });
    }

    fn spawn_refresh_secrets(&mut self) {
        let Some(client) = self.active_client.clone() else { return };
        if self.grab_items.is_empty() {
            return;
        }
        let courses: Vec<Course> = self.grab_items.iter().map(|it| it.course.clone()).collect();
        self.notify("正在刷新最新 secretVal 与余量…", TN::TERTIARY);
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            let _ = tx.send(AppEvent::SecretsRefreshed(client.refresh_course_secrets(&courses).await));
        });
    }

    fn spawn_drop(&mut self, course: Course) {
        if self.settings.disable_drop_course {
            self.notify("已开启「禁用退课操作」防误退锁，已拦截本次退课请求。", TN::WARNING);
            return;
        }
        let Some(client) = self.active_client.clone() else { return };
        let tx = self.tx.clone();
        let name = course.display_name();
        self.rt.spawn(async move {
            let res = client.drop_course(&course).await.map(|(ok, msg)| (ok, msg, name));
            let _ = tx.send(AppEvent::DropDone(res));
        });
    }

    fn start_grab(&mut self, cfg: crate::models::GrabConfig) {
        if self.grab_state.running {
            return;
        }
        let Some(client) = self.active_client.clone() else { return };
        let enabled: Vec<GrabItem> = self.grab_items.iter().filter(|it| it.enabled).cloned().collect();
        if enabled.is_empty() {
            self.notify("请先在「抢课清单」中启用至少一门课程。", TN::WARNING);
            return;
        }

        // Save config
        self.settings.grab_config = cfg.clone();
        let _ = self.storage.save_settings(&self.settings);

        self.grab_state.snapshots.clear();
        self.grab_state.countdown_sec = None;
        self.grab_state.running = true;

        let tx = self.tx.clone();
        let sel = self.selected_courses.clone();
        let _guard = self.rt.enter();
        let handle = ConcurrentGrabEngine::spawn(client, cfg, enabled, sel, move |ev| {
            let _ = tx.send(AppEvent::Grab(ev));
        });
        self.grab_handle = Some(handle);
        self.nav = NavPage::Grab;
    }

    fn drain_events(&mut self, ctx: &egui::Context) {
        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                AppEvent::CaptchaLoaded(Ok(b64)) => {
                    if let Ok(bytes) = STANDARD.decode(b64.trim()) {
                        if let Ok(img) = image::load_from_memory(&bytes) {
                            let rgba = img.to_rgba8();
                            let size = [rgba.width() as usize, rgba.height() as usize];
                            let cimg = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
                            self.login_state.captcha_texture = Some(ctx.load_texture(
                                "captcha",
                                cimg,
                                egui::TextureOptions::LINEAR,
                            ));
                            self.login_state.status_msg = "请输入学号、密码和验证码登录。".into();
                            self.login_state.status_is_error = false;
                            continue;
                        }
                    }
                    self.login_state.status_msg = "验证码图片解析失败，请点击重试或改用 Token 登录。".into();
                    self.login_state.status_is_error = true;
                }
                AppEvent::CaptchaLoaded(Err(e)) => {
                    self.login_state.status_msg = format!("获取验证码失败：{e}\n可切换到「浏览器辅助 (Token)」或「离线模拟演练」。");
                    self.login_state.status_is_error = true;
                }
                AppEvent::AuthSuccess { client, student, batches } => {
                    self.login_state.busy = false;
                    self.active_client = Some(client);
                    self.student = student;
                    self.batches = batches;
                    if self.batches.is_empty() {
                        self.login_state.status_msg = "当前账号未查询到可用选课批次。".into();
                        self.login_state.status_is_error = true;
                    } else if self.batches.len() == 1 {
                        let b = self.batches[0].clone();
                        self.spawn_enter_batch(b);
                    } else {
                        self.screen = Screen::BatchSelect;
                    }
                }
                AppEvent::AuthFailed(e) => {
                    self.login_state.busy = false;
                    self.login_state.status_msg = format!("登录失败：{e}");
                    self.login_state.status_is_error = true;
                    self.login_state.captcha.clear();
                    self.spawn_fetch_captcha();
                }
                AppEvent::BatchReady(Ok(batch)) => {
                    self.current_batch = Some(batch);
                    self.screen = Screen::Main;
                    self.nav = NavPage::Overview;
                    self.load_batch_data();
                }
                AppEvent::BatchReady(Err(e)) => {
                    if is_html_or_session_error(&e) {
                        self.session_expired_modal = Some(e.clone());
                    }
                    self.notify(format!("进入选课批次失败：{e}"), TN::ERROR);
                }
                AppEvent::ClockSynced(Ok(offset)) => {
                    self.server_offset_ms = offset;
                    self.grab_state.push_log(format!("已同步服务器时钟，偏移 {offset:+.0}ms"));
                }
                AppEvent::ClockSynced(Err(e)) => {
                    self.grab_state.push_log(format!("同步时钟失败：{e}"));
                }
                AppEvent::SearchDone(Ok((courses, total, page))) => {
                    self.search_state.loading = false;
                    self.search_state.results = courses;
                    self.search_state.total = total;
                    self.search_state.page = page;
                }
                AppEvent::SearchDone(Err(e)) => {
                    self.search_state.loading = false;
                    self.notify(format!("搜索课程失败：{e}"), TN::ERROR);
                }
                AppEvent::SelectedLoaded(Ok(courses)) => {
                    self.selected_courses = courses;
                }
                AppEvent::SelectedLoaded(Err(e)) => {
                    self.notify(format!("读取已选课程失败：{e}"), TN::ERROR);
                }
                AppEvent::StudentInfoLoaded(Ok(Some(info))) => {
                    let prev = &self.student;
                    let mut merged = info;
                    if merged.student_id.is_empty() {
                        merged.student_id = prev.student_id.clone();
                    }
                    if merged.name.is_empty() {
                        merged.name = prev.name.clone();
                    }
                    if merged.college.is_empty() {
                        merged.college = prev.college.clone();
                    }
                    if merged.major.is_empty() {
                        merged.major = prev.major.clone();
                    }
                    if merged.grade.is_empty() {
                        merged.grade = prev.grade.clone();
                    }
                    if merged.campus_name.is_empty() {
                        merged.campus_name = prev.campus_name.clone();
                    }
                    self.student = merged;
                }
                AppEvent::StudentInfoLoaded(Ok(None)) => {}
                AppEvent::StudentInfoLoaded(Err(e)) => {
                    self.grab_state.push_log(format!("刷新学生学分信息失败：{e}"));
                }
                AppEvent::FavoritesLoaded { auto_seed_demo, res } => match res {
                    Ok(favs) => {
                        let fav_ids: HashSet<&str> =
                            favs.iter().map(|c| c.course_id.as_str()).collect();
                        let mut changed = false;
                        for it in &mut self.grab_items {
                            let is_fav = fav_ids.contains(it.course.course_id.as_str());
                            if it.course.is_favorited != is_fav {
                                it.course.is_favorited = is_fav;
                                changed = true;
                            }
                        }
                        if changed {
                            self.persist_queue();
                        }
                        self.server_favorites = favs.clone();
                        if auto_seed_demo && self.grab_items.is_empty() {
                            for c in favs {
                                self.grab_items.push(GrabItem::new(c, self.settings.default_channel));
                            }
                            if let Some(client) = self.active_client.clone() {
                                let tx = self.tx.clone();
                                self.rt.spawn(async move {
                                    let q = CourseQuery {
                                        teaching_class_type: "XGKC",
                                        page: 1,
                                        page_size: 30,
                                        ..Default::default()
                                    };
                                    if let Ok((list, _)) = client.search_courses(&q).await {
                                        let _ = tx.send(AppEvent::DemoExtraLoaded(list));
                                    }
                                });
                            }
                        }
                    }
                    Err(e) => self.grab_state.push_log(format!("读取官网收藏失败：{e}")),
                },
                AppEvent::DemoExtraLoaded(list) => {
                    for target_id in ["DEMO_XG_04", "DEMO_XG_05", "DEMO_XG_06", "DEMO_XG_07", "DEMO_XG_08"] {
                        if let Some(c) = list.iter().find(|x| x.course_id == target_id) {
                            if !self.grab_items.iter().any(|it| it.course.course_id == target_id) {
                                self.grab_items.push(GrabItem::new(c.clone(), GrabChannel::Direct));
                            }
                        }
                    }
                    self.persist_queue();
                    self.notify(
                        "已进入模拟演练模式：预置 4 门已选 + 8 门待抢课（含单双周、互冲收藏、重复课号、满员捡漏）。",
                        TN::TERTIARY,
                    );
                }
                AppEvent::FavoriteActionDone(Ok((ok, msg, name))) => {
                    self.notify(format!("《{name}》：{msg}"), if ok { TN::SUCCESS } else { TN::WARNING });
                    if ok {
                        self.spawn_refresh_favorites(false);
                        self.spawn_search(
                            self.search_state.active_tab.clone(),
                            self.search_state.page,
                            self.search_state.page_size,
                            self.search_state.keyword.clone(),
                            self.search_state.only_available,
                        );
                    }
                }
                AppEvent::FavoriteActionDone(Err(e)) => self.notify(format!("收藏异常：{e}"), TN::ERROR),
                AppEvent::SecretsRefreshed(Ok(map)) => {
                    let mut cnt = 0usize;
                    for it in &mut self.grab_items {
                        if let Some(fresh) = map.get(&it.course.course_id) {
                            it.course = fresh.clone();
                            cnt += 1;
                        }
                    }
                    self.persist_queue();
                    self.notify(format!("已刷新 {cnt}/{} 门课程的最新秘钥与余量。", self.grab_items.len()), TN::SUCCESS);
                }
                AppEvent::SecretsRefreshed(Err(e)) => self.notify(format!("刷新秘钥失败：{e}"), TN::ERROR),
                AppEvent::DropDone(Ok((ok, msg, name))) => {
                    self.notify(format!("退选《{name}》：{msg}"), if ok { TN::SUCCESS } else { TN::ERROR });
                    self.spawn_refresh_selected();
                    self.spawn_refresh_student_info();
                    self.spawn_search(
                        self.search_state.active_tab.clone(),
                        self.search_state.page,
                        self.search_state.page_size,
                        self.search_state.keyword.clone(),
                        self.search_state.only_available,
                    );
                }
                AppEvent::DropDone(Err(e)) => self.notify(format!("退选失败：{e}"), TN::ERROR),
                AppEvent::AliveChecked(alive) => {
                    if !alive {
                        self.notify_duration(
                            "登录态可能已失效，请点击右上角「切换账号」重新登录。",
                            TN::ERROR,
                            15,
                        );
                        self.grab_state.push_log(
                            "⚠ 心跳保活检测到登录态可能已失效，请尽快重新登录！",
                        );
                        if self.session_expired_modal.is_none() {
                            self.session_expired_modal = Some(
                                "心跳保活检测到登录态可能已失效，请重新登录或导入最新 Token。".into(),
                            );
                        }
                    }
                }
                AppEvent::Grab(gev) => match gev {
                    GrabEvent::Snapshot(snap) => self.grab_state.upsert_snapshot(snap),
                    GrabEvent::Log(line) => self.grab_state.push_log(line),
                    GrabEvent::Countdown(rem) => self.grab_state.countdown_sec = Some(rem),
                    GrabEvent::CoursesRefreshed(map) => {
                        let mut changed = false;
                        for it in &mut self.grab_items {
                            if let Some(fresh) = map.get(&it.course.course_id) {
                                it.course.merge_fresh_from(fresh);
                                changed = true;
                            }
                        }
                        if changed {
                            self.persist_queue();
                        }
                    }
                    GrabEvent::ClockUpdated(offset) => {
                        self.server_offset_ms = offset;
                    }
                    GrabEvent::SessionExpired => {
                        self.notify_duration("登录态已失效，已停止所有抢课任务！", TN::ERROR, 15);
                        self.session_expired_modal = Some(
                            "抢课或核验接口检测到登录态已失效（或返回 HTML/网关拦截页），已立即停止全部任务。请重新登录或导入最新 Token。".into(),
                        );
                    }
                    GrabEvent::Finished(_) => {
                        self.grab_state.running = false;
                        self.grab_state.countdown_sec = None;
                        self.grab_handle = None;
                        self.spawn_refresh_selected();
                        self.spawn_refresh_student_info();
                    }
                },
            }
        }
    }

    fn render_main_shell(&mut self, ctx: &egui::Context) {
        // M3 Navigation Rail (left)
        egui::SidePanel::left("m3_nav_rail")
            .resizable(false)
            .exact_width(214.0)
            .frame(
                Frame::new()
                    .fill(TN::SURFACE_LOW)
                    .stroke(Stroke::new(1.0_f32, TN::SURFACE_HIGHEST))
                    .inner_margin(Margin::symmetric(12, 16)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    m3_status_pill(ui, "JLU", TN::PRIMARY_CONTAINER, TN::PRIMARY);
                    ui.vertical(|ui| {
                        ui.label(RichText::new("SmartCourse").color(TN::ON_SURFACE_BRIGHT).size(15.5).strong());
                        ui.label(RichText::new("Tokyo Night · M3").color(TN::ON_SURFACE_MUTED).size(10.5));
                    });
                });
                ui.add_space(14.0);

                // Quick Launch / Stop Extended FAB
                let fab_clicked = if self.grab_state.running {
                    m3_fab(ui, M3Icon::Stop, "停止抢课", true).clicked()
                } else {
                    m3_fab(ui, M3Icon::Bolt, "一键开抢", false).clicked()
                };
                if fab_clicked {
                    if self.grab_state.running {
                        if let Some(ref h) = self.grab_handle {
                            h.stop();
                            self.grab_state.push_log("已发出停止指令…");
                        }
                    } else {
                        match self.grab_state.build_runtime_config(self.server_offset_ms) {
                            Ok(cfg) => self.start_grab(cfg),
                            Err(e) => self.notify(e, TN::ERROR),
                        }
                    }
                }
                ui.add_space(14.0);

                let q_badge = format!("{}", self.grab_items.iter().filter(|it| it.enabled).count());
                let s_badge = format!("{}", self.selected_courses.len());

                if m3_nav_item(ui, M3Icon::Profile, "学分总览", None, self.nav == NavPage::Overview).clicked() {
                    self.nav = NavPage::Overview;
                }
                if m3_nav_item(ui, M3Icon::Search, "课程搜索", None, self.nav == NavPage::Search).clicked() {
                    self.nav = NavPage::Search;
                }
                if m3_nav_item(ui, M3Icon::Star, "抢课清单", Some(&q_badge), self.nav == NavPage::Queue).clicked() {
                    self.nav = NavPage::Queue;
                }
                if m3_nav_item(ui, M3Icon::Calendar, "周课表冲突", None, self.nav == NavPage::Timetable).clicked() {
                    self.nav = NavPage::Timetable;
                }
                if m3_nav_item(ui, M3Icon::Bolt, "并发抢课台", None, self.nav == NavPage::Grab).clicked() {
                    self.nav = NavPage::Grab;
                }
                if m3_nav_item(ui, M3Icon::Check, "已选课程", Some(&s_badge), self.nav == NavPage::Selected).clicked() {
                    self.nav = NavPage::Selected;
                }
                ui.add_space(6.0);
                if m3_nav_item(ui, M3Icon::Settings, "系统设置", None, self.nav == NavPage::Settings).clicked() {
                    self.settings_state.draft_scale = self.settings.ui_scale;
                    self.nav = NavPage::Settings;
                }

                ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
                    Frame::new()
                        .fill(TN::SURFACE)
                        .stroke(Stroke::new(1.0_f32, TN::SURFACE_HIGHEST))
                        .corner_radius(eframe::egui::CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(12, 8))
                        .show(ui, |ui| {
                            ui.set_min_width((ui.available_width() - 24.0).max(0.0));
                            ui.label(
                                RichText::new(format!(
                                    "已选 {} 门 · 清单 {} 门\n官网收藏 {} 门",
                                    self.selected_courses.len(),
                                    self.grab_items.len(),
                                    self.server_favorites.len()
                                ))
                                .color(TN::ON_SURFACE_VARIANT)
                                .size(11.5),
                            );
                        });
                });
            });

        // M3 Top App Bar
        egui::TopBottomPanel::top("m3_top_bar")
            .exact_height(54.0)
            .frame(
                Frame::new()
                    .fill(TN::SURFACE_LOW)
                    .stroke(Stroke::new(1.0_f32, TN::SURFACE_HIGHEST))
                    .inner_margin(Margin::symmetric(16, 10)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let avatar_txt = self.student.name.chars().next().unwrap_or('学').to_string();
                    let (av_rect, _) = ui.allocate_exact_size(Vec2::new(30.0, 30.0), egui::Sense::hover());
                    ui.painter().circle_filled(av_rect.center(), 15.0, TN::PRIMARY_CONTAINER);
                    ui.painter().text(
                        av_rect.center(),
                        egui::Align2::CENTER_CENTER,
                        avatar_txt,
                        egui::FontId::proportional(13.5),
                        TN::PRIMARY,
                    );
                    ui.label(
                        RichText::new(format!("{} ({})", self.student.name, self.student.student_id))
                            .color(TN::ON_SURFACE_BRIGHT)
                            .strong(),
                    );
                    if let Some(ref b) = self.current_batch {
                        let short = if b.batch_name.chars().count() > 26 {
                            b.batch_name.chars().take(26).collect::<String>() + "…"
                        } else {
                            b.batch_name.clone()
                        };
                        if m3_tonal_button(ui, &format!("轮次：{short}")).clicked() && !self.grab_state.running {
                            self.screen = Screen::BatchSelect;
                        }
                    }
                    if self.active_client.as_ref().map(|c| c.is_demo()).unwrap_or(false) {
                        m3_status_pill(ui, "模拟演练", TN::SUCCESS_CONTAINER, TN::SUCCESS);
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if m3_outlined_button(ui, "切换账号").clicked() {
                            self.confirm_switch_account = true;
                        }
                        let server_ms = SystemTime::now()
                            .duration_since(UNIX_EPOCH)
                            .map(|d| d.as_secs_f64() * 1000.0)
                            .unwrap_or(0.0)
                            + self.server_offset_ms;
                        let secs = (server_ms / 1000.0) as i64;
                        let nsecs = (((server_ms % 1000.0).max(0.0) as u32) * 1_000_000).min(999_999_999);
                        let ts_str = DateTime::from_timestamp(secs, nsecs)
                            .map(|dt| dt.with_timezone(&Local).format("%H:%M:%S").to_string())
                            .unwrap_or_else(|| "--:--:--".into());
                        m3_status_pill(ui, &format!("服务器 {ts_str}"), TN::TERTIARY_CONTAINER, TN::TERTIARY);
                    });
                });
            });

        // Floating M3 Snackbar footer
        if let Some(ref sb) = self.snackbar {
            if Instant::now() < sb.expires_at {
                let mut dismiss = false;
                let text = sb.text.clone();
                let accent = sb.accent;
                egui::TopBottomPanel::bottom("m3_snackbar_bar")
                    .frame(Frame::new().fill(TN::BG_BASE).inner_margin(Margin::symmetric(16, 6)))
                    .show(ctx, |ui| {
                        m3_snackbar(ui, &text, accent, &mut dismiss);
                    });
                if dismiss {
                    self.snackbar = None;
                }
            } else {
                self.snackbar = None;
            }
        }

        // Main Content Canvas
        egui::CentralPanel::default()
            .frame(Frame::new().fill(TN::BG_BASE).inner_margin(Margin::same(16)))
            .show(ctx, |ui| match self.nav {
                NavPage::Overview => {
                    match render_overview_view(
                        ui,
                        &self.student,
                        self.current_batch.as_ref(),
                        &self.selected_courses,
                        &self.grab_items,
                        self.grab_state.running,
                    ) {
                        OverviewAction::None => {}
                        OverviewAction::GotoSearch => self.nav = NavPage::Search,
                        OverviewAction::GotoQueue => self.nav = NavPage::Queue,
                        OverviewAction::GotoTimetable => self.nav = NavPage::Timetable,
                        OverviewAction::SwitchBatch => {
                            if !self.grab_state.running {
                                self.screen = Screen::BatchSelect;
                            }
                        }
                        OverviewAction::RefreshInfo => {
                            self.spawn_refresh_selected();
                            self.spawn_refresh_student_info();
                            self.notify("正在刷新个人学分与已选课程…", TN::TERTIARY);
                        }
                    }
                }
                NavPage::Search => {
                    match render_search_view(ui, &mut self.search_state, &self.selected_courses, &self.grab_items) {
                        SearchAction::None => {}
                        SearchAction::Query { class_type, page, page_size, keyword, only_available } => {
                            self.spawn_search(class_type, page, page_size, keyword, only_available);
                        }
                        SearchAction::AddToQueue(c) => {
                            if !self.grab_items.iter().any(|it| it.course.course_id == c.course_id) {
                                let name = c.display_name();
                                self.grab_items.push(GrabItem::new(c, self.settings.default_channel));
                                self.persist_queue();
                                self.notify(format!("已加入本地抢课清单：《{name}》（无收藏上限）"), TN::SUCCESS);
                            }
                        }
                        SearchAction::AddToFavorite(c) => self.spawn_add_favorite(c),
                        SearchAction::PreviewOnTimetable(c) => {
                            self.timetable_state.preview_course = Some(c);
                            self.nav = NavPage::Timetable;
                        }
                    }
                }
                NavPage::Queue => {
                    match render_queue_view(
                        ui,
                        ctx,
                        &mut self.grab_items,
                        &self.selected_courses,
                        self.server_favorites.len(),
                        &mut self.solver_state,
                        &mut self.pending_queue_confirm,
                    ) {
                        QueueAction::None => {}
                        QueueAction::SyncFavorites => {
                            let existing: Vec<String> = self.grab_items.iter().map(|it| it.course.course_id.clone()).collect();
                            let mut added = 0;
                            for c in &self.server_favorites {
                                if !existing.contains(&c.course_id) {
                                    self.grab_items.push(GrabItem::new(c.clone(), self.settings.default_channel));
                                    added += 1;
                                }
                            }
                            self.persist_queue();
                            self.spawn_refresh_favorites(false);
                            self.notify(format!("已同步官网收藏，新增 {added} 门到本地清单。"), TN::SUCCESS);
                        }
                        QueueAction::RefreshSecrets => self.spawn_refresh_secrets(),
                        QueueAction::DisableSelectedConflicts => {
                            let mut cnt = 0;
                            for it in &mut self.grab_items {
                                if it.enabled && self.selected_courses.iter().any(|s| detect_pair_conflict(&it.course, s).is_some()) {
                                    it.enabled = false;
                                    cnt += 1;
                                }
                            }
                            self.persist_queue();
                            self.notify(format!("已自动暂停 {cnt} 门与已选课程冲突的清单项。"), TN::SUCCESS);
                        }
                        QueueAction::GotoTimetable => self.nav = NavPage::Timetable,
                        QueueAction::ClearAll => {
                            self.grab_items.clear();
                            self.persist_queue();
                            self.notify("已清空本地抢课清单（官网收藏不受影响）。", TN::TERTIARY);
                        }
                        QueueAction::Mutated => self.persist_queue(),
                        QueueAction::Move(cid, delta) => {
                            if let Some(pos) = self.grab_items.iter().position(|it| it.course.course_id == cid) {
                                let new_pos = (pos as i32 + delta).clamp(0, self.grab_items.len() as i32 - 1) as usize;
                                if new_pos != pos {
                                    self.grab_items.swap(pos, new_pos);
                                    self.persist_queue();
                                }
                            }
                        }
                        QueueAction::Remove(cid) => {
                            self.grab_items.retain(|it| it.course.course_id != cid);
                            self.persist_queue();
                        }
                        QueueAction::ApplyPlan(enabled_ids) => {
                            for it in &mut self.grab_items {
                                it.enabled = enabled_ids.contains(&it.course.course_id);
                            }
                            self.persist_queue();
                            self.notify(format!("已应用无冲突推荐方案，启用 {} 门课程。", enabled_ids.len()), TN::SUCCESS);
                        }
                    }
                }
                NavPage::Timetable => {
                    match render_timetable_view(
                        ui,
                        &mut self.timetable_state,
                        &self.selected_courses,
                        &self.grab_items,
                    ) {
                        TimetableAction::None => {}
                        TimetableAction::ToggleQueueItem(cid, en) => {
                            if let Some(it) = self.grab_items.iter_mut().find(|x| x.course.course_id == cid) {
                                it.enabled = en;
                            }
                            self.persist_queue();
                        }
                        TimetableAction::AddPreviewToQueue(c) => {
                            let c = *c;
                            if !self.grab_items.iter().any(|it| it.course.course_id == c.course_id) {
                                let name = c.display_name();
                                self.grab_items.push(GrabItem::new(c, self.settings.default_channel));
                                self.persist_queue();
                                self.notify(format!("已将《{name}》加入本地抢课清单。"), TN::SUCCESS);
                            }
                        }
                    }
                }
                NavPage::Grab => {
                    match render_grab_view(ui, ctx, &mut self.grab_state, self.server_offset_ms) {
                        GrabAction::None => {}
                        GrabAction::Start(cfg) => self.start_grab(cfg),
                        GrabAction::Stop => {
                            if let Some(ref h) = self.grab_handle {
                                h.stop();
                                self.grab_state.push_log("已发出停止指令…");
                            }
                        }
                        GrabAction::LiveModeChanged(mode) => {
                            if let Some(ref h) = self.grab_handle {
                                h.set_mode(mode);
                                self.grab_state.push_log(format!("运行中实时切换模式为：{}", mode.label()));
                            }
                        }
                        GrabAction::SyncClock => self.spawn_sync_clock(),
                        GrabAction::ExportLogs => {
                            match self.storage.export_logs(&self.grab_state.logs.join("\n")) {
                                Ok(path) => {
                                    self.grab_state.push_log(format!("日志已导出：{}", path.display()));
                                    self.notify(format!("日志已导出：{}", path.display()), TN::SUCCESS);
                                }
                                Err(e) => self.notify(e, TN::ERROR),
                            }
                        }
                    }
                }
                NavPage::Selected => {
                    match render_selected_view(
                        ui,
                        ctx,
                        &self.selected_courses,
                        &mut self.pending_drop,
                        self.settings.disable_drop_course,
                    ) {
                        SelectedAction::None => {}
                        SelectedAction::Refresh => self.spawn_refresh_selected(),
                        SelectedAction::Drop(c) => self.spawn_drop(*c),
                    }
                }
                NavPage::Settings => {
                    match render_settings_view(
                        ui,
                        ctx,
                        &mut self.settings_state,
                        &mut self.settings,
                        &mut self.grab_state.config,
                        SettingsContext {
                            data_dir: &self.storage.base_dir,
                            loaded_font: self.login_state.loaded_font_name.as_deref(),
                            is_grab_running: self.grab_state.running,
                        },
                    ) {
                        SettingsAction::None => {}
                        SettingsAction::Changed => {
                            self.settings.scroll_speed = self.settings.scroll_speed.clamp(0.4, 5.0);
                            self.settings.search_page_size = self.settings.search_page_size.clamp(10, 100);
                            self.settings.keepalive_interval_secs =
                                self.settings.keepalive_interval_secs.clamp(30, 300);
                            self.search_state.page_size = self.settings.search_page_size;
                            self.login_state.verify_ssl = self.settings.verify_ssl;
                            if self.settings.disable_drop_course {
                                self.pending_drop = None;
                            }
                            if self.active_client.is_none() {
                                self.live_client = Arc::new(JluApiClient::new(
                                    DEFAULT_BASE_URL,
                                    self.settings.verify_ssl,
                                ));
                            }
                            apply_ui_preferences(
                                ctx,
                                self.settings.compact_ui,
                                self.settings.always_show_scrollbar,
                            );
                            let _ = self.storage.save_settings(&self.settings);
                        }
                        SettingsAction::ApplyZoom(z) => {
                            let z = z.clamp(0.75, 1.60);
                            self.settings.ui_scale = z;
                            self.settings_state.draft_scale = z;
                            if (z - self.last_applied_zoom).abs() > 0.001 {
                                ctx.set_zoom_factor(z);
                                self.last_applied_zoom = z;
                            }
                            let _ = self.storage.save_settings(&self.settings);
                        }
                        SettingsAction::ClearSavedPassword => {
                            self.settings.remember_password = false;
                            self.settings.encrypted_password.clear();
                            self.login_state.remember_password = false;
                            self.login_state.password.clear();
                            let _ = self.storage.save_settings(&self.settings);
                            self.notify("已清除本地保存的加密密码。", TN::TERTIARY);
                        }
                        SettingsAction::OpenDataDir => {
                            if let Err(e) = open::that(&self.storage.base_dir) {
                                self.notify(format!("打开数据目录失败：{e}"), TN::ERROR);
                            }
                        }
                        SettingsAction::ResetDefaults => {
                            let defaults = AppSettings::default();
                            self.settings.ui_scale = defaults.ui_scale;
                            self.settings.scroll_speed = defaults.scroll_speed;
                            self.settings.compact_ui = defaults.compact_ui;
                            self.settings.always_show_scrollbar = defaults.always_show_scrollbar;
                            self.settings.default_channel = defaults.default_channel;
                            self.settings.search_page_size = defaults.search_page_size;
                            self.settings.keepalive_enabled = defaults.keepalive_enabled;
                            self.settings.keepalive_interval_secs = defaults.keepalive_interval_secs;
                            self.settings.verify_ssl = defaults.verify_ssl;
                            self.settings.disable_drop_course = defaults.disable_drop_course;
                            self.login_state.verify_ssl = defaults.verify_ssl;
                            self.settings.grab_config = defaults.grab_config;
                            if self.active_client.is_none() {
                                self.live_client = Arc::new(JluApiClient::new(
                                    DEFAULT_BASE_URL,
                                    self.settings.verify_ssl,
                                ));
                            }
                            if !self.grab_state.running {
                                self.grab_state.config = self.settings.grab_config.clone();
                                self.grab_state.scavenge_mode =
                                    self.grab_state.config.mode == GrabMode::Scavenge;
                            }
                            self.search_state.page_size = self.settings.search_page_size;
                            self.settings_state.draft_scale = self.settings.ui_scale;
                            if (self.settings.ui_scale - self.last_applied_zoom).abs() > 0.001 {
                                ctx.set_zoom_factor(self.settings.ui_scale);
                                self.last_applied_zoom = self.settings.ui_scale;
                            }
                            apply_ui_preferences(
                                ctx,
                                self.settings.compact_ui,
                                self.settings.always_show_scrollbar,
                            );
                            let _ = self.storage.save_settings(&self.settings);
                            self.notify(
                                "已恢复默认界面与抢课参数（已保留账号凭据与本地清单）。",
                                TN::SUCCESS,
                            );
                        }
                    }
                }
            });

        if self.confirm_switch_account {
            let msg = if self.grab_state.running {
                "当前有并发抢课任务正在运行！\n切换账号将立即停止所有任务并返回登录页，确定继续吗？"
            } else {
                "确定要退出当前账号并返回登录页吗？\n（本地抢课清单与设置已自动保存）"
            };
            if let Some(confirmed) = m3_confirm_dialog(
                ctx,
                "confirm_switch_account",
                "确认切换账号",
                msg,
                None,
                "确认切换",
            ) {
                if confirmed {
                    self.reset_session_state();
                }
                self.confirm_switch_account = false;
            }
        }
    }
}

impl eframe::App for SmartCourseApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let scroll_mult = self.settings.scroll_speed.clamp(0.4, 5.0);
        if (scroll_mult - 1.0).abs() > 0.01 {
            ctx.input_mut(|i| {
                i.smooth_scroll_delta *= scroll_mult;
            });
        }

        self.drain_events(ctx);

        // Periodic keepalive when online
        let keepalive_secs = self.settings.keepalive_interval_secs.clamp(30, 300);
        if self.settings.keepalive_enabled
            && self.screen == Screen::Main
            && !self.active_client.as_ref().map(|c| c.is_demo()).unwrap_or(true)
            && self.last_keepalive.elapsed() >= Duration::from_secs(keepalive_secs)
        {
            self.last_keepalive = Instant::now();
            if let Some(client) = self.active_client.clone() {
                let tx = self.tx.clone();
                self.rt.spawn(async move {
                    let _ = tx.send(AppEvent::AliveChecked(client.check_alive().await));
                });
            }
        }

        match self.screen {
            Screen::Login => {
                egui::CentralPanel::default()
                    .frame(Frame::new().fill(TN::BG_BASE))
                    .show(ctx, |ui| match render_login_view(ui, ctx, &mut self.login_state) {
                        LoginAction::None => {}
                        LoginAction::RefreshCaptcha => self.spawn_fetch_captcha(),
                        LoginAction::PasswordLogin { username, password, captcha, remember_user, remember_password } => {
                            self.spawn_password_login(username, password, captcha, remember_user, remember_password);
                        }
                        LoginAction::TokenLogin { token, cookie } => self.spawn_token_login(token, cookie),
                        LoginAction::ToggleVerifySsl(v) => {
                            self.settings.verify_ssl = v;
                            self.login_state.verify_ssl = v;
                            let _ = self.storage.save_settings(&self.settings);
                            self.live_client = Arc::new(JluApiClient::new(DEFAULT_BASE_URL, v));
                            self.login_state.status_msg = "已切换 HTTPS 证书校验设置，正在重新获取验证码…".into();
                            self.login_state.status_is_error = false;
                            self.spawn_fetch_captcha();
                        }
                        LoginAction::EnterDemo => self.spawn_enter_demo(),
                    });
            }
            Screen::BatchSelect => {
                egui::CentralPanel::default()
                    .frame(Frame::new().fill(TN::BG_BASE))
                    .show(ctx, |ui| {
                        let lbl = format!("{} ({}) · {}", self.student.name, self.student.student_id, self.student.college);
                        match render_batch_view(ui, &self.batches, &lbl) {
                            BatchAction::None => {}
                            BatchAction::Select(b) => self.spawn_enter_batch(*b),
                            BatchAction::BackToLogin => self.reset_session_state(),
                        }
                    });
            }
            Screen::Main => self.render_main_shell(ctx),
        }

        if let Some(reason) = self.session_expired_modal.clone() {
            if let Some(confirmed) = m3_confirm_dialog(
                ctx,
                "modal_session_expired",
                "登录态已失效",
                &format!("{reason}\n\n是否立即返回登录页重新登录或导入最新 Token？"),
                None,
                "重新登录 / 导入 Token",
            ) {
                if confirmed {
                    self.reset_session_state();
                } else {
                    self.session_expired_modal = None;
                }
            }
        }

        // Smooth repainting for clock / countdown / live grab engine
        let repaint_ms = if self.grab_state.running || self.grab_state.countdown_sec.is_some() {
            50
        } else {
            250
        };
        ctx.request_repaint_after(Duration::from_millis(repaint_ms));
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Some(ref h) = self.grab_handle {
            h.stop();
        }
        self.persist_queue();
    }
}
