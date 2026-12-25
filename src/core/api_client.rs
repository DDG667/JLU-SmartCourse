//! Async reqwest HTTP client for JLU icourses.jlu.edu.cn with urlmaps & Token login.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use chrono::{DateTime, FixedOffset, NaiveDateTime, TimeZone, Utc};
use once_cell::sync::Lazy;
use regex::Regex;
use reqwest::cookie::Jar;
use reqwest::header::{HeaderMap, HeaderValue, ACCEPT, AUTHORIZATION, ORIGIN, REFERER, USER_AGENT};
use reqwest::Url;
use serde_json::{json, Value};
use tokio::sync::{Mutex, RwLock};

use crate::core::crypto::{encrypt_password, extract_aes_key, extract_default_batch_json};
use crate::core::response_classifier::{is_html_or_session_error, is_session_expired_msg};
use crate::models::{AttemptResult, BatchInfo, Course, GrabChannel, StudentInfo};

pub const DEFAULT_BASE_URL: &str = "https://icourses.jlu.edu.cn";
const DEFAULT_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36";

static URLMAPS_BLOCK_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?s)urlmaps\s*=\s*(\{[^}]+\})").unwrap());
static URLMAPS_PAIR_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"["']?(/[a-zA-Z0-9_/\-]+)["']?\s*:\s*["'](/[a-zA-Z0-9_/\-]+)["']"#).unwrap()
});
static MENU_ITEM_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#""teachingClassType"\s*:\s*"([^"]+)"[^{}]*?"displayName"\s*:\s*"([^"]+)""#).unwrap()
});
static MENU_ITEM_REV_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#""displayName"\s*:\s*"([^"]+)"[^{}]*?"teachingClassType"\s*:\s*"([^"]+)""#).unwrap()
});
static CAMPUS_OBJ_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"currentCampus\s*=\s*(\{[^}]+\})"#).unwrap()
});

pub fn parse_urlmaps(html: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let Some(caps) = URLMAPS_BLOCK_RE.captures(html) else {
        return map;
    };
    let block = caps.get(1).map(|m| m.as_str()).unwrap_or("");
    for pair in URLMAPS_PAIR_RE.captures_iter(block) {
        if let (Some(k), Some(v)) = (pair.get(1), pair.get(2)) {
            map.insert(k.as_str().to_string(), v.as_str().to_string());
        }
    }
    map
}

/// Decode JSON string escapes such as `\u63A8\u8350\u8BFE\u7A0B` emitted by Thymeleaf/JS.
fn decode_json_string_escapes(raw: &str) -> String {
    if !raw.contains('\\') {
        return raw.to_string();
    }
    serde_json::from_str::<String>(&format!("\"{raw}\"")).unwrap_or_else(|_| raw.to_string())
}

/// Extract `(teachingClassType, displayName)` menu tabs from grablessons HTML.
/// Skips `YXKC` and `SCKC` which already have dedicated sidebar views.
pub fn parse_menu_list(html: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut push_unique = |code: &str, name: &str| {
        let c = decode_json_string_escapes(code);
        let n = decode_json_string_escapes(name);
        let c = c.trim();
        let n = n.trim();
        if c.is_empty() || matches!(c, "YXKC" | "SCKC") {
            return;
        }
        if !out.iter().any(|(ex, _)| ex == c) {
            out.push((c.to_string(), n.to_string()));
        }
    };
    for caps in MENU_ITEM_RE.captures_iter(html) {
        if let (Some(c), Some(n)) = (caps.get(1), caps.get(2)) {
            push_unique(c.as_str(), n.as_str());
        }
    }
    for caps in MENU_ITEM_REV_RE.captures_iter(html) {
        if let (Some(n), Some(c)) = (caps.get(1), caps.get(2)) {
            push_unique(c.as_str(), n.as_str());
        }
    }
    out
}

/// Extract currentCampus code from grablessons HTML if present.
pub fn parse_current_campus(html: &str) -> Option<String> {
    let caps = CAMPUS_OBJ_RE.captures(html)?;
    let block = caps.get(1)?.as_str();
    let v: Value = serde_json::from_str(block).ok()?;
    let code = v.get("code")?.as_str()?.trim();
    if code.is_empty() {
        None
    } else {
        Some(code.to_string())
    }
}

pub fn parse_course_rows(rows: &[Value], default_type: &str) -> Vec<Course> {
    let mut out = Vec::new();
    for row in rows {
        if !row.is_object() {
            continue;
        }
        if let Some(tc_arr) = row.get("tcList").and_then(|v| v.as_array()) {
            if !tc_arr.is_empty() {
                for tc in tc_arr {
                    if tc.is_object() {
                        out.push(Course::from_jlu_json(tc, Some(row), default_type));
                    }
                }
                continue;
            }
        }
        out.push(Course::from_jlu_json(row, None, default_type));
    }
    out
}

#[derive(Debug, Clone, Default)]
pub struct CourseQuery<'a> {
    pub teaching_class_type: &'a str,
    pub page: usize,
    pub page_size: usize,
    pub keyword: &'a str,
    pub campus: &'a str,
    pub only_available: bool,
    pub only_no_conflict: bool,
}

fn strip_matching_quotes(s: &str) -> &str {
    let t = s.trim();
    if t.len() >= 2
        && ((t.starts_with('"') && t.ends_with('"')) || (t.starts_with('\'') && t.ends_with('\'')))
    {
        t[1..t.len() - 1].trim()
    } else {
        t
    }
}

fn sanitize_token(raw: &str) -> Result<String, String> {
    let no_crlf: String = raw.chars().filter(|c| !matches!(c, '\r' | '\n')).collect();
    let mut s = strip_matching_quotes(&no_crlf);
    if s.len() >= 7 && s[..7].eq_ignore_ascii_case("bearer ") {
        s = strip_matching_quotes(&s[7..]);
    }
    if s.is_empty() {
        return Err("Token 不能为空".to_string());
    }
    HeaderValue::from_str(s).map_err(|_| "Token 包含非法 HTTP 头字符".to_string())?;
    Ok(s.to_string())
}

fn sanitize_header_line(raw: &str) -> Result<String, String> {
    let s: String = raw.chars().filter(|c| !matches!(c, '\r' | '\n')).collect();
    let trimmed = s.trim().to_string();
    if !trimmed.is_empty() {
        HeaderValue::from_str(&trimmed).map_err(|_| "Cookie 包含非法 HTTP 头字符".to_string())?;
    }
    Ok(trimmed)
}

fn parse_server_time_ms(val: &Value) -> Option<f64> {
    match val {
        Value::Number(n) => {
            let num = n.as_f64()?;
            if !num.is_finite() {
                return None;
            }
            Some(if num > 1e12 { num } else { num * 1000.0 })
        }
        Value::String(s) => {
            let t = s.trim();
            if t.is_empty() {
                return None;
            }
            if t.chars().all(|c| c.is_ascii_digit() || c == '.') && t.matches('.').count() <= 1 {
                let num = t.parse::<f64>().ok()?;
                if !num.is_finite() {
                    return None;
                }
                return Some(if num > 1e12 { num } else { num * 1000.0 });
            }
            for fmt in ["%Y-%m-%d %H:%M:%S%.f", "%Y-%m-%d %H:%M:%S", "%Y/%m/%d %H:%M:%S"] {
                if let Ok(naive) = NaiveDateTime::parse_from_str(t, fmt) {
                    if let Some(cst) = FixedOffset::east_opt(8 * 3600) {
                        if let Some(dt) = cst.from_local_datetime(&naive).single() {
                            return Some(dt.timestamp_millis() as f64);
                        }
                    }
                    if let Some(local_dt) = naive.and_local_timezone(chrono::Local).single() {
                        return Some(local_dt.timestamp_millis() as f64);
                    }
                    return Some(naive.and_utc().timestamp_millis() as f64);
                }
            }
            None
        }
        _ => None,
    }
}

fn now_epoch_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64() * 1000.0)
        .unwrap_or(0.0)
}

/// Parse an HTTP `Retry-After` header value (delta-seconds or RFC 2822 HTTP-date) relative to `now`.
pub fn parse_retry_after_at(raw: &str, now: DateTime<Utc>) -> Option<f64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(secs) = trimmed.parse::<f64>() {
        if secs.is_finite() && secs >= 0.0 {
            return Some(secs);
        }
        return None;
    }
    if let Ok(target) = DateTime::parse_from_rfc2822(trimmed) {
        let delta_ms = (target.with_timezone(&Utc) - now).num_milliseconds().max(0);
        return Some(delta_ms as f64 / 1000.0);
    }
    None
}

pub fn parse_retry_after(raw: &str) -> Option<f64> {
    parse_retry_after_at(raw, Utc::now())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SelectFormMeta {
    pub use_fav: bool,
    pub has_batch_id: bool,
    pub has_choose_volunteer: bool,
    pub has_confirm: bool,
    pub missing_batch_id_on_direct: bool,
}

pub type SelectForm<'a> = (Vec<(&'a str, &'a str)>, SelectFormMeta);

/// Pure form builder for course selection requests (never inserts silent `"XGKC"` fallback).
pub fn build_select_form<'a>(
    course: &'a Course,
    channel: GrabChannel,
    confirm: bool,
    is_pre_batch: bool,
    batch_id: &'a str,
) -> Result<SelectForm<'a>, String> {
    let ctype = course.teaching_class_type.trim();
    if ctype.is_empty() {
        return Err("缺少 teaching_class_type，拒绝提交直选请求".to_string());
    }
    // 301 confirmations require `/elective/clazz/add` with `isConfirm=1`.
    let use_fav = !confirm
        && (matches!(channel, GrabChannel::Favorite)
            || (matches!(channel, GrabChannel::Auto) && course.is_favorited));
    let mut form: Vec<(&'a str, &'a str)> = vec![
        ("clazzType", ctype),
        ("clazzId", &course.course_id),
        ("secretVal", &course.secret_val),
    ];
    if !course.test_clazz_id.is_empty() {
        form.push(("testClazzId", &course.test_clazz_id));
    }
    let has_confirm = confirm && !use_fav;
    if has_confirm {
        form.push(("isConfirm", "1"));
    }
    let bid = batch_id.trim();
    let has_batch_id =
        !use_fav && (is_pre_batch || !course.test_clazz_id.is_empty()) && !bid.is_empty();
    if has_batch_id {
        form.push(("batchId", bid));
    }
    let has_choose_volunteer = !use_fav && is_pre_batch;
    if has_choose_volunteer {
        form.push(("chooseVolunteer", "1"));
    }
    let missing_batch_id_on_direct = !use_fav && bid.is_empty();
    Ok((
        form,
        SelectFormMeta {
            use_fav,
            has_batch_id,
            has_choose_volunteer,
            has_confirm,
            missing_batch_id_on_direct,
        },
    ))
}

/// Sanitized log summary for a selection request (never logs `secretVal` or `token`).
pub fn format_select_request_summary(
    course_id: &str,
    channel: GrabChannel,
    meta: &SelectFormMeta,
) -> String {
    let endpoint = if meta.use_fav {
        "/sc/clazz/addxk"
    } else {
        "/elective/clazz/add"
    };
    format!(
        "course={course_id} channel={} endpoint={endpoint} batchId={} chooseVolunteer={} isConfirm={}",
        channel.label(),
        meta.has_batch_id,
        meta.has_choose_volunteer,
        meta.has_confirm
    )
}

#[async_trait]
pub trait CourseApiClient: Send + Sync {
    fn is_demo(&self) -> bool {
        false
    }
    async fn fetch_captcha(&self) -> Result<(String, String), String>;
    async fn login(&self, username: &str, password: &str, captcha: &str) -> Result<(StudentInfo, Vec<BatchInfo>), String>;
    async fn login_with_token(&self, token: &str, cookie: &str) -> Result<(StudentInfo, Vec<BatchInfo>), String>;
    async fn set_batch(&self, batch: &BatchInfo) -> Result<BatchInfo, String>;
    async fn sync_server_time(&self) -> Result<f64, String>;
    async fn search_courses(&self, query: &CourseQuery<'_>) -> Result<(Vec<Course>, usize), String>;
    async fn get_selected_courses(&self) -> Result<Vec<Course>, String>;
    async fn get_server_favorites(&self) -> Result<Vec<Course>, String>;
    async fn add_server_favorite(&self, course: &Course) -> Result<(bool, String), String>;
    async fn remove_server_favorite(&self, course: &Course) -> Result<(bool, String), String>;
    async fn select_course_once(&self, course: &Course, channel: GrabChannel, confirm: bool) -> AttemptResult;
    async fn drop_course(&self, course: &Course) -> Result<(bool, String), String>;
    async fn refresh_course_secrets(&self, courses: &[Course]) -> Result<HashMap<String, Course>, String>;
    async fn fetch_student_info(&self, _batch_id: &str) -> Result<Option<StudentInfo>, String> {
        Ok(None)
    }
    async fn current_batch_context(&self) -> (String, bool) {
        (String::new(), false)
    }
    async fn check_alive(&self) -> bool;
}

struct SessionState {
    uuid: String,
    aes_key: String,
    default_batch_id: String,
    token: String,
    campus_code: String,
    discovered_menus: Vec<(String, String)>,
    current_batch: Option<BatchInfo>,
    urlmaps: HashMap<String, String>,
}

#[derive(Clone)]
pub struct JluApiClient {
    base_url: String,
    http: reqwest::Client,
    cookie_jar: Arc<Jar>,
    state: Arc<RwLock<SessionState>>,
    refresh_throttle: Arc<Mutex<Option<std::time::Instant>>>,
}

impl JluApiClient {
    pub fn new(base_url: &str, verify_ssl: bool) -> Self {
        let cookie_jar = Arc::new(Jar::default());
        let http = reqwest::Client::builder()
            .cookie_provider(cookie_jar.clone())
            .danger_accept_invalid_certs(!verify_ssl)
            .connect_timeout(Duration::from_secs(4))
            .timeout(Duration::from_secs(6))
            .pool_max_idle_per_host(64)
            .user_agent(DEFAULT_UA)
            .build()
            .expect("failed to build reqwest client");

        let mut urlmaps = HashMap::new();
        urlmaps.insert("/elective/clazz/list".to_string(), "/elective/jlu/clazz/list".to_string());

        Self {
            base_url: base_url.trim_end_matches('/').to_string(),
            http,
            cookie_jar,
            state: Arc::new(RwLock::new(SessionState {
                uuid: String::new(),
                aes_key: String::new(),
                default_batch_id: String::new(),
                token: String::new(),
                campus_code: String::new(),
                discovered_menus: Vec::new(),
                current_batch: None,
                urlmaps,
            })),
            refresh_throttle: Arc::new(Mutex::new(None)),
        }
    }

    fn sync_auth_cookie(&self, token: &str) {
        let Ok(url) = Url::parse(&self.base_url) else {
            return;
        };
        let secure = if url.scheme() == "https" { "; Secure" } else { "" };
        let cookie = if token.is_empty() {
            format!("Authorization=; Path=/; Max-Age=0{secure}")
        } else {
            format!("Authorization={token}; Path=/{secure}")
        };
        self.cookie_jar.add_cookie_str(&cookie, &url);
    }

    fn apply_custom_cookies(&self, raw_cookie: &str) {
        let Ok(url) = Url::parse(&self.base_url) else {
            return;
        };
        for part in raw_cookie.split(';') {
            let pair = part.trim();
            if pair.is_empty() || !pair.contains('=') {
                continue;
            }
            self.cookie_jar.add_cookie_str(&format!("{pair}; Path=/"), &url);
        }
    }

    async fn send_with_retry<F, Fut>(
        &self,
        max_attempts: usize,
        err_prefix: &str,
        mut make_req: F,
    ) -> Result<reqwest::Response, String>
    where
        F: FnMut() -> Fut,
        Fut: std::future::Future<Output = Result<reqwest::Response, reqwest::Error>>,
    {
        let attempts = max_attempts.max(1);
        let mut last_err = String::new();
        for attempt in 1..=attempts {
            match make_req().await {
                Ok(resp) => {
                    let code = resp.status().as_u16();
                    if matches!(code, 502..=504) && attempt < attempts {
                        last_err = format!("{err_prefix}（HTTP {code}）");
                        tokio::time::sleep(Duration::from_millis(200 * attempt as u64)).await;
                        continue;
                    }
                    return Ok(resp);
                }
                Err(e) => {
                    last_err = format!("{err_prefix}: {e}");
                    if attempt < attempts {
                        tokio::time::sleep(Duration::from_millis(200 * attempt as u64)).await;
                    }
                }
            }
        }
        Err(last_err)
    }

    async fn build_headers(&self, referer: Option<String>, include_batch: bool) -> HeaderMap {
        let st = self.state.read().await;
        let mut h = HeaderMap::new();
        h.insert(ACCEPT, HeaderValue::from_static("application/json, text/plain, */*"));
        h.insert(USER_AGENT, HeaderValue::from_static(DEFAULT_UA));
        if let Ok(ov) = HeaderValue::from_str(&self.base_url) {
            h.insert(ORIGIN, ov);
        }
        let ref_url = referer.unwrap_or_else(|| format!("{}/xsxk/profile/index.html", self.base_url));
        if let Ok(rv) = HeaderValue::from_str(&ref_url) {
            h.insert(REFERER, rv);
        }
        if !st.token.is_empty() {
            if let Ok(av) = HeaderValue::from_str(&st.token) {
                h.insert(AUTHORIZATION, av);
            }
        }
        if include_batch {
            if let Some(ref b) = st.current_batch {
                if !b.batch_id.is_empty() {
                    if let Ok(bv) = HeaderValue::from_str(&b.batch_id) {
                        h.insert("batchId", bv);
                    }
                }
            }
        }
        h
    }

    async fn grab_referer(&self) -> String {
        let st = self.state.read().await;
        if let Some(ref b) = st.current_batch {
            if !b.batch_id.is_empty() {
                return format!("{}/xsxk/elective/grablessons?batchId={}", self.base_url, b.batch_id);
            }
        }
        format!("{}/xsxk/profile/index.html", self.base_url)
    }

    async fn resolve_url(&self, logical_path: &str) -> String {
        let st = self.state.read().await;
        let mapped = st
            .urlmaps
            .get(logical_path)
            .map(|s| s.as_str())
            .unwrap_or(logical_path);
        let slash = if mapped.starts_with('/') { "" } else { "/" };
        format!("{}/xsxk{slash}{mapped}", self.base_url)
    }

    async fn ensure_profile_metadata(&self) -> Result<(), String> {
        let url = format!("{}/xsxk/profile/index.html", self.base_url);
        let headers = self.build_headers(None, false).await;
        let html = self
            .send_with_retry(3, "连接选课登录页失败", || {
                self.http.get(&url).headers(headers.clone()).send()
            })
            .await?
            .text()
            .await
            .map_err(|e| format!("读取登录页失败: {e}"))?;
        let mut st = self.state.write().await;
        if let Ok(k) = extract_aes_key(&html) {
            st.aes_key = k;
        }
        if let Some(bj) = extract_default_batch_json(&html) {
            if let Ok(v) = serde_json::from_str::<Value>(&bj) {
                if let Some(code) = v.get("code").and_then(|c| c.as_str()) {
                    st.default_batch_id = code.to_string();
                }
            }
        }
        Ok(())
    }

    fn parse_json(text: &str, action: &str) -> Result<Value, String> {
        if text.trim_start().starts_with('<') {
            return Err(format!(
                "{action}失败：服务器返回 HTML 页面（可能登录失效或触发网关/WAF 拦截）"
            ));
        }
        serde_json::from_str::<Value>(text).map_err(|e| format!("{action}失败：非合法 JSON ({e})"))
    }

    fn parse_student_and_batches(payload: &Value) -> (StudentInfo, Vec<BatchInfo>) {
        let student_val = payload.get("student").cloned().unwrap_or(Value::Null);
        let student = StudentInfo::from_jlu_json(&student_val);
        let mut batches = Vec::new();
        for key in ["electiveBatchList", "expElectiveBatchList"] {
            if let Some(arr) = student_val.get(key).and_then(|v| v.as_array()) {
                for item in arr {
                    if item.is_object() {
                        batches.push(BatchInfo::from_jlu_json(item));
                    }
                }
            }
        }
        (student, batches)
    }

    fn code_of(v: &Value) -> i64 {
        v.get("code")
            .and_then(|c| c.as_i64().or_else(|| c.as_str().and_then(|s| s.parse().ok())))
            .unwrap_or(0)
    }
}

#[async_trait]
impl CourseApiClient for JluApiClient {
    async fn fetch_captcha(&self) -> Result<(String, String), String> {
        let _ = self.ensure_profile_metadata().await;
        let headers = self.build_headers(None, false).await;
        let url = format!("{}/xsxk/auth/captcha", self.base_url);
        let resp = self
            .send_with_retry(3, "获取验证码请求失败", || {
                self.http
                    .post(&url)
                    .headers(headers.clone())
                    .form(&Vec::<(&str, &str)>::new())
                    .send()
            })
            .await?;
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(format!("获取验证码失败（HTTP {}）", status.as_u16()));
        }
        let v = Self::parse_json(&text, "获取验证码")?;
        let data = v.get("data").unwrap_or(&Value::Null);
        let uuid = data.get("uuid").and_then(|x| x.as_str()).unwrap_or("").to_string();
        let raw_img = data.get("captcha").and_then(|x| x.as_str()).unwrap_or("");
        let img = raw_img.split_once(',').map(|(_, b)| b).unwrap_or(raw_img).to_string();
        if img.is_empty() {
            return Err("服务器未返回验证码图片".to_string());
        }
        self.state.write().await.uuid = uuid.clone();
        Ok((uuid, img))
    }

    async fn login(&self, username: &str, password: &str, captcha: &str) -> Result<(StudentInfo, Vec<BatchInfo>), String> {
        if self.state.read().await.aes_key.is_empty() {
            self.ensure_profile_metadata().await?;
        }
        let (aes_key, uuid) = {
            let st = self.state.read().await;
            (st.aes_key.clone(), st.uuid.clone())
        };
        if aes_key.is_empty() {
            return Err("无法提取 AES 密钥，请改用「浏览器辅助登录 (Token 导入)」".to_string());
        }
        let enc_pwd = encrypt_password(password, &aes_key)?;
        let headers = self.build_headers(None, false).await;
        let url = format!("{}/xsxk/auth/login", self.base_url);
        let resp = self
            .http
            .post(&url)
            .headers(headers)
            .form(&[
                ("loginname", username.trim()),
                ("password", enc_pwd.as_str()),
                ("captcha", captcha.trim()),
                ("uuid", uuid.as_str()),
            ])
            .send()
            .await
            .map_err(|e| format!("登录请求失败: {e}"))?;
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(format!("登录失败（HTTP {}）", status.as_u16()));
        }
        let v = Self::parse_json(&text, "登录")?;
        if Self::code_of(&v) != 200 || v.get("data").is_none() {
            let msg = v.get("msg").and_then(|x| x.as_str()).unwrap_or("登录失败");
            return Err(msg.to_string());
        }
        let payload = &v["data"];
        let token = payload.get("token").and_then(|x| x.as_str()).unwrap_or("").to_string();
        let (student, batches) = Self::parse_student_and_batches(payload);
        self.sync_auth_cookie(&token);
        {
            let mut st = self.state.write().await;
            st.token = token;
            if !student.campus_code.is_empty() {
                st.campus_code = student.campus_code.clone();
            }
        }
        Ok((student, batches))
    }

    async fn login_with_token(&self, token: &str, cookie: &str) -> Result<(StudentInfo, Vec<BatchInfo>), String> {
        let cleaned = sanitize_token(token)?;
        let cleaned_cookie = sanitize_header_line(cookie)?;
        self.apply_custom_cookies(&cleaned_cookie);
        self.sync_auth_cookie(&cleaned);
        {
            let mut st = self.state.write().await;
            st.token = cleaned;
        }
        let _ = self.ensure_profile_metadata().await;

        let default_bid = self.state.read().await.default_batch_id.clone();
        let mut candidates = vec![String::new()];
        if !default_bid.is_empty() {
            candidates.insert(0, default_bid);
        }

        let mut last_err = "Token 验证失败".to_string();
        for bid in candidates {
            let headers = self.build_headers(None, false).await;
            let url = format!("{}/xsxk/elective/user", self.base_url);
            let form_data: Vec<(&str, &str)> = if bid.is_empty() {
                vec![]
            } else {
                vec![("batchId", bid.as_str())]
            };
            let resp = match self.http.post(&url).headers(headers).form(&form_data).send().await {
                Ok(r) => r,
                Err(e) => {
                    last_err = e.to_string();
                    continue;
                }
            };
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            if !status.is_success() {
                last_err = format!("HTTP {}", status.as_u16());
                continue;
            }
            let v = match Self::parse_json(&text, "Token 登录") {
                Ok(v) => v,
                Err(e) => {
                    last_err = e;
                    continue;
                }
            };
            if Self::code_of(&v) == 200 {
                if let Some(payload) = v.get("data") {
                    if payload.is_object() {
                        let (student, batches) = Self::parse_student_and_batches(payload);
                        if !student.campus_code.is_empty() {
                            self.state.write().await.campus_code = student.campus_code.clone();
                        }
                        return Ok((student, batches));
                    }
                }
            }
            if let Some(m) = v.get("msg").and_then(|x| x.as_str()) {
                last_err = m.to_string();
            }
        }
        self.state.write().await.token.clear();
        self.sync_auth_cookie("");
        Err(format!("Token 登录失败：{last_err}"))
    }

    async fn set_batch(&self, batch: &BatchInfo) -> Result<BatchInfo, String> {
        let headers = self.build_headers(None, false).await;
        let url = format!("{}/xsxk/elective/user", self.base_url);
        let resp = self
            .send_with_retry(3, "设置选课批次失败", || {
                self.http
                    .post(&url)
                    .headers(headers.clone())
                    .form(&[("batchId", batch.batch_id.as_str())])
                    .send()
            })
            .await?;
        let text = resp.text().await.unwrap_or_default();
        let v = Self::parse_json(&text, "设置选课批次")?;
        if Self::code_of(&v) != 200 {
            let msg = v.get("msg").and_then(|x| x.as_str()).unwrap_or("设置批次失败");
            return Err(msg.to_string());
        }

        let mut enriched = batch.clone();
        let token_snapshot = self.state.read().await.token.clone();
        if !token_snapshot.is_empty() {
            self.sync_auth_cookie(&token_snapshot);
        }
        self.state.write().await.current_batch = Some(enriched.clone());

        if enriched.batch_type != "02" && enriched.need_confirm && !enriched.is_confirmed {
            let confirm_url = format!("{}/xsxk/elective/batch/confirm", self.base_url);
            let ch = self.build_headers(None, false).await;
            let cresp = self
                .send_with_retry(3, "确认轮次须知失败", || {
                    self.http
                        .post(&confirm_url)
                        .headers(ch.clone())
                        .form(&[("batchId", enriched.batch_id.as_str())])
                        .send()
                })
                .await?;
            let ctext = cresp.text().await.unwrap_or_default();
            let cv = Self::parse_json(&ctext, "确认轮次须知")?;
            if Self::code_of(&cv) != 200 {
                let msg = cv.get("msg").and_then(|x| x.as_str()).unwrap_or("轮次须知确认失败");
                return Err(format!("轮次须知确认失败：{msg}"));
            }
            enriched.is_confirmed = true;
            self.state.write().await.current_batch = Some(enriched.clone());
        }

        let grab_url = format!("{}/xsxk/elective/grablessons?batchId={}", self.base_url, batch.batch_id);
        let headers2 = self.build_headers(None, true).await;
        let r = self
            .send_with_retry(3, "拉取选课页面失败", || {
                self.http.get(&grab_url).headers(headers2.clone()).send()
            })
            .await?;
        let status = r.status();
        if matches!(status.as_u16(), 401 | 403) {
            return Err(format!(
                "SESSION_EXPIRED: 拉取选课页面失败（HTTP {}），登录态已失效，请重新登录或导入最新 Token",
                status.as_u16()
            ));
        }
        if !status.is_success() {
            return Err(format!(
                "拉取选课页面失败（HTTP {}），无法获取选课路由映射",
                status.as_u16()
            ));
        }
        if !r.url().path().contains("grablessons") {
            return Err(format!(
                "SESSION_EXPIRED: 选课页面被重定向至 {}，登录态已失效，请重新登录或导入最新 Token",
                r.url().path()
            ));
        }
        let html = r.text().await.map_err(|e| format!("读取选课页面失败: {e}"))?;
        let extracted = parse_urlmaps(&html);
        let menus = parse_menu_list(&html);
        let campus = parse_current_campus(&html);

        {
            let mut st = self.state.write().await;
            if !extracted.is_empty() {
                st.urlmaps.extend(extracted);
            }
            if let Some(code) = campus {
                st.campus_code = code;
            }
            if !menus.is_empty() {
                st.discovered_menus = menus.clone();
            }
        }

        for (code, name) in menus {
            if !enriched.clazz_type_list.iter().any(|c| c == &code) {
                enriched.clazz_type_list.push(code.clone());
            }
            if !name.is_empty() {
                enriched.custom_type_names.insert(code, name);
            }
        }
        self.state.write().await.current_batch = Some(enriched.clone());
        Ok(enriched)
    }

    async fn sync_server_time(&self) -> Result<f64, String> {
        let ref_url = self.grab_referer().await;
        let headers = self.build_headers(Some(ref_url), false).await;
        let url = format!("{}/xsxk/web/now", self.base_url);
        let t0 = now_epoch_ms();
        let resp = self
            .send_with_retry(3, "同步服务器时间失败", || {
                self.http
                    .post(&url)
                    .headers(headers.clone())
                    .form(&Vec::<(&str, &str)>::new())
                    .send()
            })
            .await?;
        let text = resp.text().await.unwrap_or_default();
        let t1 = now_epoch_ms();
        let v = Self::parse_json(&text, "同步服务器时间")?;
        let raw_t = v
            .get("data")
            .and_then(|d| d.get("currentTime"))
            .ok_or_else(|| "服务器未返回时间字段".to_string())?;
        let server_ms = parse_server_time_ms(raw_t).ok_or_else(|| "服务器时间格式无法解析".to_string())?;
        Ok(server_ms - (t0 + t1) / 2.0)
    }

    async fn search_courses(&self, query: &CourseQuery<'_>) -> Result<(Vec<Course>, usize), String> {
        let mut payload = json!({
            "teachingClassType": query.teaching_class_type,
            "pageNumber": query.page,
            "pageSize": query.page_size,
            "orderBy": ""
        });
        if let Some(obj) = payload.as_object_mut() {
            if !query.keyword.trim().is_empty() {
                obj.insert("KEY".into(), Value::String(query.keyword.trim().to_string()));
            }
            if query.teaching_class_type != "ALLKC" {
                let eff_campus = if !query.campus.trim().is_empty() {
                    query.campus.trim().to_string()
                } else {
                    self.state.read().await.campus_code.clone()
                };
                if !eff_campus.is_empty() {
                    obj.insert("campus".into(), Value::String(eff_campus));
                }
            }
            if query.only_available {
                obj.insert("SFYM".into(), Value::String("0".into()));
            }
            if query.only_no_conflict {
                obj.insert("SFCT".into(), Value::String("0".into()));
            }
        }

        let primary_url = self.resolve_url("/elective/clazz/list").await;
        let ref_url = self.grab_referer().await;
        let headers = self.build_headers(Some(ref_url.clone()), true).await;
        let mut resp = self
            .http
            .post(&primary_url)
            .headers(headers)
            .json(&payload)
            .send()
            .await
            .map_err(|e| format!("查询课程失败: {e}"))?;

        if resp.status().as_u16() == 404 && primary_url.contains("/elective/jlu/clazz/list") {
            let fallback_url = format!("{}/xsxk/elective/clazz/list", self.base_url);
            let h2 = self.build_headers(Some(ref_url), true).await;
            resp = self
                .http
                .post(&fallback_url)
                .headers(h2)
                .json(&payload)
                .send()
                .await
                .map_err(|e| format!("查询课程(回退)失败: {e}"))?;
            if resp.status().is_success() {
                self.state
                    .write()
                    .await
                    .urlmaps
                    .insert("/elective/clazz/list".into(), "/elective/clazz/list".into());
            }
        }

        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(format!("查询课程失败（HTTP {}）", status.as_u16()));
        }
        let v = Self::parse_json(&text, "查询课程")?;
        if Self::code_of(&v) != 200 {
            return Err(v.get("msg").and_then(|x| x.as_str()).unwrap_or("查询失败").to_string());
        }
        let data = v.get("data").unwrap_or(&Value::Null);
        let rows = data.get("rows").and_then(|x| x.as_array()).map(|a| a.as_slice()).unwrap_or(&[]);
        let total = data
            .get("total")
            .and_then(|x| x.as_u64())
            .map(|n| n as usize)
            .unwrap_or(rows.len());
        Ok((parse_course_rows(rows, query.teaching_class_type), total))
    }

    async fn get_selected_courses(&self) -> Result<Vec<Course>, String> {
        let headers = self.build_headers(Some(self.grab_referer().await), true).await;
        let url = format!("{}/xsxk/elective/select", self.base_url);
        let resp = self
            .send_with_retry(3, "读取已选课程失败", || {
                self.http
                    .post(&url)
                    .headers(headers.clone())
                    .form(&Vec::<(&str, &str)>::new())
                    .send()
            })
            .await?;
        let status = resp.status();
        if matches!(status.as_u16(), 401 | 403) {
            return Err(format!(
                "SESSION_EXPIRED: 读取已选课程失败（HTTP {}），请重新登录或导入最新 Token",
                status.as_u16()
            ));
        }
        let text = resp.text().await.unwrap_or_default();
        let v = Self::parse_json(&text, "读取已选课程")?;
        if Self::code_of(&v) != 200 {
            return Err(v.get("msg").and_then(|x| x.as_str()).unwrap_or("读取失败").to_string());
        }
        let rows = v.get("data").and_then(|x| x.as_array()).map(|a| a.as_slice()).unwrap_or(&[]);
        let mut courses = parse_course_rows(rows, "");
        for c in &mut courses {
            c.is_selected = true;
        }
        Ok(courses)
    }

    async fn get_server_favorites(&self) -> Result<Vec<Course>, String> {
        let headers = self.build_headers(Some(self.grab_referer().await), true).await;
        let url = format!("{}/xsxk/sc/clazz/list", self.base_url);
        let resp = self
            .send_with_retry(3, "读取官网收藏失败", || {
                self.http
                    .post(&url)
                    .headers(headers.clone())
                    .form(&Vec::<(&str, &str)>::new())
                    .send()
            })
            .await?;
        let status = resp.status();
        if matches!(status.as_u16(), 401 | 403) {
            return Err(format!(
                "SESSION_EXPIRED: 读取官网收藏失败（HTTP {}），请重新登录或导入最新 Token",
                status.as_u16()
            ));
        }
        let text = resp.text().await.unwrap_or_default();
        let v = Self::parse_json(&text, "读取官网收藏")?;
        if Self::code_of(&v) != 200 {
            return Err(v.get("msg").and_then(|x| x.as_str()).unwrap_or("读取失败").to_string());
        }
        let rows = v.get("data").and_then(|x| x.as_array()).map(|a| a.as_slice()).unwrap_or(&[]);
        let mut courses = parse_course_rows(rows, "");
        for c in &mut courses {
            c.is_favorited = true;
        }
        Ok(courses)
    }

    async fn add_server_favorite(&self, course: &Course) -> Result<(bool, String), String> {
        let ctype = course.teaching_class_type.trim();
        if ctype.is_empty() {
            return Err("缺少 teaching_class_type，拒绝提交请求（请先刷新课程信息）".to_string());
        }
        let headers = self.build_headers(Some(self.grab_referer().await), true).await;
        let url = format!("{}/xsxk/sc/clazz/add", self.base_url);
        let mut form = vec![
            ("clazzId", course.course_id.as_str()),
            ("secretVal", course.secret_val.as_str()),
            ("clazzType", ctype),
        ];
        if !course.test_clazz_id.is_empty() {
            form.push(("testClazzId", course.test_clazz_id.as_str()));
        }
        let text = self
            .http
            .post(&url)
            .headers(headers)
            .form(&form)
            .send()
            .await
            .map_err(|e| format!("收藏请求失败: {e}"))?
            .text()
            .await
            .unwrap_or_default();
        let v = Self::parse_json(&text, "收藏")?;
        let ok = Self::code_of(&v) == 200;
        let msg = v
            .get("msg")
            .and_then(|x| x.as_str())
            .unwrap_or(if ok { "收藏成功" } else { "收藏失败" })
            .to_string();
        Ok((ok, msg))
    }

    async fn remove_server_favorite(&self, course: &Course) -> Result<(bool, String), String> {
        let ctype = course.teaching_class_type.trim();
        if ctype.is_empty() {
            return Err("缺少 teaching_class_type，拒绝提交请求（请先刷新课程信息）".to_string());
        }
        let headers = self.build_headers(Some(self.grab_referer().await), true).await;
        let url = format!("{}/xsxk/sc/clazz/del", self.base_url);
        let text = self
            .http
            .post(&url)
            .headers(headers)
            .form(&[
                ("clazzId", course.course_id.as_str()),
                ("secretVal", course.secret_val.as_str()),
                ("clazzType", ctype),
            ])
            .send()
            .await
            .map_err(|e| format!("取消收藏失败: {e}"))?
            .text()
            .await
            .unwrap_or_default();
        let v = Self::parse_json(&text, "取消收藏")?;
        let ok = Self::code_of(&v) == 200;
        let msg = v
            .get("msg")
            .and_then(|x| x.as_str())
            .unwrap_or(if ok { "已取消收藏" } else { "取消失败" })
            .to_string();
        Ok((ok, msg))
    }

    async fn select_course_once(&self, course: &Course, channel: GrabChannel, confirm: bool) -> AttemptResult {
        let (batch_id, is_pre_batch) = self.current_batch_context().await;
        let (form, meta) = match build_select_form(course, channel, confirm, is_pre_batch, &batch_id) {
            Ok(res) => res,
            Err(err) => {
                return AttemptResult {
                    status_code: None,
                    body: String::new(),
                    error: Some(err),
                    retry_after_sec: None,
                };
            }
        };
        let url = if meta.use_fav {
            format!("{}/xsxk/sc/clazz/addxk", self.base_url)
        } else {
            self.resolve_url("/elective/clazz/add").await
        };

        let headers = self.build_headers(Some(self.grab_referer().await), true).await;
        let mut resp = match self.http.post(&url).headers(headers.clone()).form(&form).send().await {
            Ok(r) => r,
            Err(e) => {
                return AttemptResult {
                    status_code: None,
                    body: String::new(),
                    error: Some(e.to_string()),
                    retry_after_sec: None,
                };
            }
        };

        if !meta.use_fav && resp.status().as_u16() == 404 && url.ends_with("/xsxk/elective/clazz/add") {
            let fallback_url = format!("{}/xsxk/elective/jlu/clazz/add", self.base_url);
            if let Ok(r2) = self.http.post(&fallback_url).headers(headers).form(&form).send().await {
                if r2.status().as_u16() != 404 {
                    self.state
                        .write()
                        .await
                        .urlmaps
                        .insert("/elective/clazz/add".into(), "/elective/jlu/clazz/add".into());
                }
                resp = r2;
            }
        }

        let status = resp.status().as_u16();
        let retry_after = resp
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .and_then(parse_retry_after);
        let body = resp.text().await.unwrap_or_default();
        AttemptResult {
            status_code: Some(status),
            body,
            error: None,
            retry_after_sec: retry_after,
        }
    }

    async fn drop_course(&self, course: &Course) -> Result<(bool, String), String> {
        let ctype = course.teaching_class_type.trim();
        if ctype.is_empty() {
            return Err("缺少 teaching_class_type，拒绝提交请求（请先刷新课程信息）".to_string());
        }
        let url = self.resolve_url("/elective/clazz/del").await;
        let headers = self.build_headers(Some(self.grab_referer().await), true).await;
        let text = self
            .http
            .post(&url)
            .headers(headers)
            .form(&[
                ("clazzType", ctype),
                ("clazzId", course.course_id.as_str()),
                ("secretVal", course.secret_val.as_str()),
            ])
            .send()
            .await
            .map_err(|e| format!("退课请求失败: {e}"))?
            .text()
            .await
            .unwrap_or_default();
        let v = Self::parse_json(&text, "退课")?;
        let ok = Self::code_of(&v) == 200;
        let msg = v
            .get("msg")
            .and_then(|x| x.as_str())
            .unwrap_or(if ok { "退课成功" } else { "退课失败" })
            .to_string();
        Ok((ok, msg))
    }

    async fn refresh_course_secrets(&self, courses: &[Course]) -> Result<HashMap<String, Course>, String> {
        let mut out = HashMap::new();
        let fav_res = self.get_server_favorites().await;
        if let Err(ref e) = fav_res {
            if is_html_or_session_error(e) {
                return Err(e.clone());
            }
        }
        let fav_ok = fav_res.is_ok();
        let fav_map: HashMap<String, Course> = fav_res
            .unwrap_or_default()
            .into_iter()
            .map(|c| (c.course_id.clone(), c))
            .collect();
        let mut cache: HashMap<(String, String), Vec<Course>> = HashMap::new();
        let mut throttled = false;
        let mut any_search_succeeded = false;
        let mut had_search_error: Option<String> = None;
        let min_cooldown = Duration::from_millis(if cfg!(test) { 0 } else { 800 });

        for c in courses {
            if let Some(f) = fav_map.get(&c.course_id) {
                let mut fresh = f.clone();
                fresh.is_favorited = true;
                out.insert(c.course_id.clone(), fresh);
                continue;
            }
            let ctype = if c.teaching_class_type.is_empty() {
                "ALLKC".to_string()
            } else {
                c.teaching_class_type.clone()
            };
            let kw = if !c.course_code.is_empty() {
                c.course_code.clone()
            } else {
                c.course_name.clone()
            };
            if kw.is_empty() {
                continue;
            }
            if !throttled && !min_cooldown.is_zero() {
                let wait = {
                    let mut last = self.refresh_throttle.lock().await;
                    let now = std::time::Instant::now();
                    let rem = last
                        .and_then(|t| min_cooldown.checked_sub(now.saturating_duration_since(t)))
                        .unwrap_or(Duration::ZERO);
                    *last = Some(now + rem);
                    rem
                };
                if !wait.is_zero() {
                    tokio::time::sleep(wait).await;
                }
                throttled = true;
            }
            let key = (ctype.clone(), kw.clone());
            if !cache.contains_key(&key) {
                let q = CourseQuery {
                    teaching_class_type: &ctype,
                    page: 1,
                    page_size: 100,
                    keyword: &kw,
                    ..Default::default()
                };
                match self.search_courses(&q).await {
                    Ok((cs, _)) => {
                        any_search_succeeded = true;
                        cache.insert(key.clone(), cs);
                    }
                    Err(e) => {
                        if is_html_or_session_error(&e) {
                            return Err(e);
                        }
                        had_search_error = Some(e);
                        cache.insert(key.clone(), Vec::new());
                    }
                }
            }
            let mut hit = cache
                .get(&key)
                .and_then(|list| list.iter().find(|x| x.course_id == c.course_id))
                .cloned();
            if hit.is_none() && ctype != "ALLKC" {
                let all_key = ("ALLKC".to_string(), kw.clone());
                if !cache.contains_key(&all_key) {
                    let q = CourseQuery {
                        teaching_class_type: "ALLKC",
                        page: 1,
                        page_size: 100,
                        keyword: &kw,
                        ..Default::default()
                    };
                    match self.search_courses(&q).await {
                        Ok((cs, _)) => {
                            any_search_succeeded = true;
                            cache.insert(all_key.clone(), cs);
                        }
                        Err(e) => {
                            if is_html_or_session_error(&e) {
                                return Err(e);
                            }
                            had_search_error = Some(e);
                            cache.insert(all_key.clone(), Vec::new());
                        }
                    }
                }
                hit = cache
                    .get(&all_key)
                    .and_then(|list| list.iter().find(|x| x.course_id == c.course_id))
                    .cloned();
            }
            if let Some(mut fresh) = hit {
                if fav_ok {
                    fresh.is_favorited = false;
                }
                out.insert(c.course_id.clone(), fresh);
            }
        }
        if out.is_empty() && !any_search_succeeded {
            if let Some(err) = had_search_error {
                return Err(err);
            }
        }
        Ok(out)
    }

    async fn current_batch_context(&self) -> (String, bool) {
        let st = self.state.read().await;
        let bid = st
            .current_batch
            .as_ref()
            .map(|b| b.batch_id.clone())
            .unwrap_or_default();
        let pre = st
            .current_batch
            .as_ref()
            .map(|b| b.type_code == "01")
            .unwrap_or(false);
        (bid, pre)
    }

    async fn fetch_student_info(&self, batch_id: &str) -> Result<Option<StudentInfo>, String> {
        let headers = self.build_headers(None, false).await;
        let url = format!("{}/xsxk/elective/user", self.base_url);
        let form: Vec<(&str, &str)> = if batch_id.is_empty() {
            vec![]
        } else {
            vec![("batchId", batch_id)]
        };
        let resp = self
            .send_with_retry(3, "获取学生学分信息失败", || {
                self.http.post(&url).headers(headers.clone()).form(&form).send()
            })
            .await?;
        let text = resp.text().await.unwrap_or_default();
        let v = Self::parse_json(&text, "获取学生学分信息")?;
        if Self::code_of(&v) != 200 {
            let msg = v.get("msg").and_then(|x| x.as_str()).unwrap_or("获取失败");
            return Err(msg.to_string());
        }
        let student_val = v.get("data").and_then(|d| d.get("student"));
        Ok(student_val.map(StudentInfo::from_jlu_json))
    }

    async fn check_alive(&self) -> bool {
        let headers = self.build_headers(Some(self.grab_referer().await), true).await;
        let url = format!("{}/xsxk/sc/clazz/list", self.base_url);
        let Ok(resp) = self
            .http
            .post(&url)
            .headers(headers)
            .form(&Vec::<(&str, &str)>::new())
            .send()
            .await
        else {
            return true;
        };
        let status = resp.status().as_u16();
        if matches!(status, 401 | 403) {
            return false;
        }
        if !resp.status().is_success() {
            // Treat transient 5xx / gateway errors as alive to avoid false logout banners.
            return true;
        }
        let text = resp.text().await.unwrap_or_default();
        if text.trim_start().starts_with('<') {
            return false;
        }
        match serde_json::from_str::<Value>(&text) {
            Ok(v) => {
                if matches!(Self::code_of(&v), 401..=403) {
                    return false;
                }
                if let Some(msg) = v.get("msg").and_then(|x| x.as_str()) {
                    if is_session_expired_msg(msg) {
                        return false;
                    }
                }
                true
            }
            Err(_) => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn spawn_mock_server() -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 8192];
                    let Ok(n) = sock.read(&mut buf).await else {
                        return;
                    };
                    if n == 0 {
                        return;
                    }
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let first_line = req.lines().next().unwrap_or("");
                    let path = first_line.split_whitespace().nth(1).unwrap_or("/");
                    let (ctype, body) = if path.starts_with("/xsxk/profile/index.html") {
                        (
                            "text/html",
                            r#"<script>loginVue.loginForm.aesKey = "MWMqg2tPcDkxcm11"; var batch = {"code":"B1"};</script>"#.to_string(),
                        )
                    } else if path.starts_with("/xsxk/elective/user") {
                        (
                            "application/json",
                            json!({
                                "code": 200,
                                "data": {
                                    "student": {
                                        "XH": "20240001",
                                        "XM": "测试同学",
                                        "YXMC": "软件学院",
                                        "electiveBatchList": [
                                            {"code":"B1","name":"正选批次","canSelect":"1","typeCode":"02"}
                                        ]
                                    }
                                }
                            }).to_string(),
                        )
                    } else if path.starts_with("/xsxk/elective/grablessons") {
                        (
                            "text/html",
                            r#"urlmaps = {"/elective/clazz/list": "/elective/custom/list", "/elective/clazz/add": "/elective/custom/add"};"#.to_string(),
                        )
                    } else if path.starts_with("/xsxk/elective/custom/list") {
                        (
                            "application/json",
                            json!({
                                "code": 200,
                                "data": {
                                    "total": 2,
                                    "rows": [
                                        {
                                            "KCH": "9001",
                                            "KCM": "嵌套课程",
                                            "XF": 2,
                                            "tcList": [{
                                                "JXBID": "J1", "KXH": "01", "SKJS": "张老师",
                                                "KRL": 50, "YXRS": 40, "secretVal": "sec1",
                                                "YPSJDD": "1-16周 星期二 第5-6节 逸夫楼101"
                                            }]
                                        },
                                        {
                                            "JXBID": "J2", "KCH": "9002", "KCM": "扁平课程",
                                            "KXH": "02", "SKJS": "李老师", "KRL": 60, "YXRS": 60,
                                            "secretVal": "sec2", "YPSJDD": "1-16周 星期四 第3-4节 经信楼202"
                                        }
                                    ]
                                }
                            }).to_string(),
                        )
                    } else if path.starts_with("/xsxk/elective/custom/add") {
                        ("application/json", json!({"code": 200, "msg": "直选成功"}).to_string())
                    } else if path.starts_with("/xsxk/sc/clazz/addxk") {
                        ("application/json", json!({"code": 200, "msg": "收藏通道成功"}).to_string())
                    } else if path.starts_with("/xsxk/web/now") {
                        ("application/json", json!({"code": 200, "data": {"currentTime": "2026-12-30 09:00:00"}}).to_string())
                    } else {
                        ("application/json", json!({"code": 404, "msg": "not found"}).to_string())
                    };
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: {ctype}; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                });
            }
        });
        format!("http://{addr}")
    }

    #[tokio::test]
    async fn test_token_urlmaps_search_and_channels() {
        let base = spawn_mock_server().await;
        let client = JluApiClient::new(&base, false);
        let (st, batches) = client.login_with_token("tok123", "").await.unwrap();
        assert_eq!(st.student_id, "20240001");
        assert_eq!(batches.len(), 1);

        client.set_batch(&batches[0]).await.unwrap();
        let q = CourseQuery {
            teaching_class_type: "XGKC",
            page: 1,
            page_size: 30,
            keyword: "课程",
            ..Default::default()
        };
        let (courses, total) = client.search_courses(&q).await.unwrap();
        assert_eq!(total, 2);
        assert_eq!(courses.len(), 2);
        assert_eq!(courses[0].course_id, "J1");
        assert!(courses[1].is_full());

        let r1 = client.select_course_once(&courses[0], GrabChannel::Direct, false).await;
        assert!(r1.body.contains("直选成功"));
        let r2 = client.select_course_once(&courses[1], GrabChannel::Favorite, false).await;
        assert!(r2.body.contains("收藏通道成功"));
        // 301 confirm must route to /elective/clazz/add even for favorited courses.
        let mut fav_course = courses[1].clone();
        fav_course.is_favorited = true;
        let r3 = client.select_course_once(&fav_course, GrabChannel::Favorite, true).await;
        assert!(r3.body.contains("直选成功"));
        let _offset = client.sync_server_time().await.unwrap();
    }

    #[test]
    fn test_token_sanitization_and_decimal_time() {
        assert_eq!(sanitize_token("  Bearer \"tok\r\n123\"  ").unwrap(), "tok123");
        assert_eq!(sanitize_token("'abc'").unwrap(), "abc");
        assert!(sanitize_token("   ").is_err());
        assert_eq!(sanitize_header_line("sid=1\r\n; a=2").unwrap(), "sid=1; a=2");
        assert!(parse_server_time_ms(&json!("1735123456.789")).is_some());
    }

    #[test]
    fn test_parse_menu_list_and_campus() {
        let html = r#"
            var currentCampus = {"code":"01","name":"前卫校区"};
            menuList = [
                {"teachingClassType":"TJKC","displayName":"\u63A8\u8350\u8BFE\u7A0B"},
                {"teachingClassType":"TSJYHXKC","displayName":"\u901A\u8BC6\u6559\u80B2\u6838\u5FC3\u8BFE"},
                {"displayName":"\u7F8E\u80B2\u7C7B\u8BFE\u7A0B","teachingClassType":"MYLKC"},
                {"teachingClassType":"YXKC","displayName":"已选课程"},
                {"teachingClassType":"SCKC","displayName":"收藏课程"}
            ];
        "#;
        let menus = parse_menu_list(html);
        assert_eq!(menus.len(), 3);
        assert_eq!(menus[0], ("TJKC".into(), "推荐课程".into()));
        assert_eq!(menus[1], ("TSJYHXKC".into(), "通识教育核心课".into()));
        assert_eq!(menus[2], ("MYLKC".into(), "美育类课程".into()));
        assert_eq!(parse_current_campus(html).as_deref(), Some("01"));
    }

    #[tokio::test]
    async fn test_batch_confirm_auth_cookie_add_fallback_and_check_alive() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let saw_auth_cookie = Arc::new(AtomicBool::new(false));
        let confirm_called = Arc::new(AtomicBool::new(false));
        let jlu_add_called = Arc::new(AtomicBool::new(false));

        let c_cookie = saw_auth_cookie.clone();
        let c_confirm = confirm_called.clone();
        let c_jlu = jlu_add_called.clone();

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let c_cookie = c_cookie.clone();
                let c_confirm = c_confirm.clone();
                let c_jlu = c_jlu.clone();
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 8192];
                    let Ok(n) = sock.read(&mut buf).await else {
                        return;
                    };
                    if n == 0 {
                        return;
                    }
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let first_line = req.lines().next().unwrap_or("");
                    let path = first_line.split_whitespace().nth(1).unwrap_or("/");
                    let (status_line, ctype, body) = if path.starts_with("/xsxk/profile/index.html") {
                        (
                            "200 OK",
                            "text/html",
                            r#"<script>loginVue.loginForm.aesKey = "MWMqg2tPcDkxcm11"; var batch = {"code":"B2"};</script>"#.to_string(),
                        )
                    } else if path.starts_with("/xsxk/elective/user") {
                        (
                            "200 OK",
                            "application/json",
                            json!({
                                "code": 200,
                                "data": {
                                    "student": {
                                        "XH": "20240002",
                                        "XM": "验证同学",
                                        "electiveBatchList": [
                                            {"code":"B2","name":"需确认批次","canSelect":"1","typeCode":"02","batchType":"01","needConfirm":"1","isConfirmed":"0"}
                                        ]
                                    }
                                }
                            }).to_string(),
                        )
                    } else if path.starts_with("/xsxk/elective/batch/confirm") {
                        c_confirm.store(true, Ordering::SeqCst);
                        ("200 OK", "application/json", json!({"code": 200, "msg": "ok"}).to_string())
                    } else if path.starts_with("/xsxk/elective/grablessons") {
                        let has_cookie = req.lines().any(|l| {
                            l.to_ascii_lowercase().starts_with("cookie:")
                                && l.contains("Authorization=tok999")
                        });
                        if has_cookie {
                            c_cookie.store(true, Ordering::SeqCst);
                        }
                        ("200 OK", "text/html", "<html>grablessons</html>".to_string())
                    } else if path.starts_with("/xsxk/elective/clazz/add") {
                        ("404 Not Found", "application/json", json!({"code": 404, "msg": "not found"}).to_string())
                    } else if path.starts_with("/xsxk/elective/jlu/clazz/add") {
                        c_jlu.store(true, Ordering::SeqCst);
                        ("200 OK", "application/json", json!({"code": 200, "msg": "已进入选课队列"}).to_string())
                    } else if path.starts_with("/xsxk/sc/clazz/list") {
                        ("200 OK", "application/json", json!({"code": 500, "msg": "Token已失效"}).to_string())
                    } else {
                        ("200 OK", "application/json", json!({"code": 404, "msg": "not found"}).to_string())
                    };
                    let resp = format!(
                        "HTTP/1.1 {status_line}\r\nContent-Type: {ctype}; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                });
            }
        });

        let client = JluApiClient::new(&format!("http://{addr}"), false);
        let (_st, batches) = client.login_with_token("tok999", "route=sticky123").await.unwrap();
        let enriched = client.set_batch(&batches[0]).await.unwrap();
        assert!(confirm_called.load(Ordering::SeqCst));
        assert!(enriched.is_confirmed);
        assert!(saw_auth_cookie.load(Ordering::SeqCst));

        let course = Course {
            course_id: "JX1".into(),
            teaching_class_type: "XGKC".into(),
            secret_val: "sec".into(),
            ..Default::default()
        };
        let r = client.select_course_once(&course, GrabChannel::Direct, false).await;
        assert!(jlu_add_called.load(Ordering::SeqCst));
        assert_eq!(r.status_code, Some(200));
        assert!(r.body.contains("已进入选课队列"));

        assert!(!client.check_alive().await);
    }

    #[test]
    fn test_retry_after_delta_and_http_date() {
        let now = Utc.with_ymd_and_hms(2026, 12, 25, 10, 0, 0).unwrap();
        assert_eq!(parse_retry_after_at("3", now), Some(3.0));
        assert_eq!(parse_retry_after_at("12.5", now), Some(12.5));
        assert_eq!(parse_retry_after_at("0", now), Some(0.0));
        assert_eq!(parse_retry_after_at("-1", now), None);
        assert_eq!(parse_retry_after_at("invalid", now), None);

        let future = (now + chrono::Duration::seconds(30)).to_rfc2822();
        let parsed = parse_retry_after_at(&future, now).unwrap();
        assert!((parsed - 30.0).abs() < 0.05);

        let past = (now - chrono::Duration::seconds(15)).to_rfc2822();
        assert_eq!(parse_retry_after_at(&past, now), Some(0.0));
    }

    #[test]
    fn test_build_select_form_validation_and_redaction() {
        let empty_type = Course {
            course_id: "C1".into(),
            teaching_class_type: "  ".into(),
            secret_val: "TOP_SECRET_VAL".into(),
            ..Default::default()
        };
        assert!(build_select_form(&empty_type, GrabChannel::Direct, false, false, "B1").is_err());

        let fav_course = Course {
            course_id: "C2".into(),
            teaching_class_type: "TJKC".into(),
            secret_val: "TOP_SECRET_VAL".into(),
            is_favorited: true,
            ..Default::default()
        };
        let (form, meta) = build_select_form(&fav_course, GrabChannel::Auto, true, true, "B1").unwrap();
        assert!(!meta.use_fav);
        assert!(meta.has_confirm);
        assert!(meta.has_batch_id);
        assert!(meta.has_choose_volunteer);
        assert!(!meta.missing_batch_id_on_direct);
        assert!(form.iter().any(|(k, v)| *k == "isConfirm" && *v == "1"));
        assert!(form.iter().any(|(k, v)| *k == "chooseVolunteer" && *v == "1"));
        assert!(form.iter().any(|(k, v)| *k == "batchId" && *v == "B1"));

        let summary = format_select_request_summary("C2", GrabChannel::Auto, &meta);
        assert!(!summary.contains("TOP_SECRET_VAL"));
        assert!(summary.contains("isConfirm=true"));

        let (_, no_bid) = build_select_form(&fav_course, GrabChannel::Direct, false, false, "").unwrap();
        assert!(no_bid.missing_batch_id_on_direct);

        let err = JluApiClient::parse_json("<!DOCTYPE html><html>waf</html>", "查询").unwrap_err();
        assert!(err.contains("服务器返回 HTML 页面"));
    }

    #[tokio::test]
    async fn test_set_batch_rejects_redirect_401_and_500() {
        let mode = Arc::new(std::sync::atomic::AtomicU8::new(0));
        let m_srv = mode.clone();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let m = m_srv.clone();
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 8192];
                    let Ok(n) = sock.read(&mut buf).await else {
                        return;
                    };
                    if n == 0 {
                        return;
                    }
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let path = req.lines().next().unwrap_or("").split_whitespace().nth(1).unwrap_or("/");
                    let resp = if path.starts_with("/xsxk/elective/user") {
                        let body = json!({"code": 200, "data": {"student": {"XH": "1", "electiveBatchList": [{"code": "B1"}]}}}).to_string();
                        format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
                    } else if path.starts_with("/xsxk/elective/grablessons") {
                        match m.load(std::sync::atomic::Ordering::SeqCst) {
                            0 => "HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string(),
                            1 => "HTTP/1.1 302 Found\r\nLocation: /xsxk/profile/index.html\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string(),
                            _ => "HTTP/1.1 500 Internal Server Error\r\nContent-Length: 3\r\nConnection: close\r\n\r\nerr".to_string(),
                        }
                    } else {
                        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 10\r\nConnection: close\r\n\r\n<html>ok</".to_string()
                    };
                    let _ = sock.write_all(resp.as_bytes()).await;
                });
            }
        });

        let client = JluApiClient::new(&format!("http://{addr}"), false);
        let batch = BatchInfo { batch_id: "B1".into(), ..Default::default() };

        mode.store(0, std::sync::atomic::Ordering::SeqCst);
        let e401 = client.set_batch(&batch).await.unwrap_err();
        assert!(is_html_or_session_error(&e401));

        mode.store(1, std::sync::atomic::Ordering::SeqCst);
        let eredir = client.set_batch(&batch).await.unwrap_err();
        assert!(is_html_or_session_error(&eredir));

        mode.store(2, std::sync::atomic::Ordering::SeqCst);
        let e500 = client.set_batch(&batch).await.unwrap_err();
        assert!(e500.contains("500"));

        let empty_course = Course { course_id: "X".into(), teaching_class_type: "".into(), ..Default::default() };
        assert!(client.add_server_favorite(&empty_course).await.is_err());
        assert!(client.remove_server_favorite(&empty_course).await.is_err());
        assert!(client.drop_course(&empty_course).await.is_err());
    }
}
