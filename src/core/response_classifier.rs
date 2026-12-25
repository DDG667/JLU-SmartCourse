//! Classify JLU icourses HTTP responses into grab engine retry/stop decisions.

use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::Value;

use crate::models::{AttemptResult, GrabMode};

static HTML_TAG_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"<[^>]+>").unwrap());
static WS_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"\s+").unwrap());
static SENSITIVE_BEARER_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)\bbearer\s+[a-z0-9\-._~+/=]{6,}").unwrap());
static SENSITIVE_KV_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?i)("?(?:authorization|token|secretval|secret_val|password)"?\s*[:=]\s*)("[^"]*"|'[^']*'|[^\s,;}\]]+)"#).unwrap()
});

const CAPACITY_FULL: &[&str] = &["课容量已满", "容量已满", "人数已满", "已满员"];
const NEGATIVE_SUCCESS_HINTS: &[&str] = &[
    "失败",
    "未成功",
    "不成功",
    "未选课成功",
    "选课失败",
    "错误",
    "异常",
    "无效",
    "拒绝",
    "不可选",
    "未在选课结果中",
    "不在选课结果中",
];
const QUEUED_EDGE_HINTS: &[&str] = &[
    "已进入选课队列",
    "已加入选课队列",
    "进入选课队列",
    "已提交选课队列",
];
const RATE_LIMIT: &[&str] = &["请求过于频繁", "操作频繁", "稍后再试", "访问频繁"];
const SECRET_INVALID: &[&str] = &["参数校验不通过", "secretVal", "秘钥无效", "签名错误", "签名无效"];
const TEMP_UNAVAILABLE: &[&str] = &[
    "该教学班不可选",
    "尚未开始",
    "暂未开始",
    "未到选课时间",
    "不在选课时间",
    "非选课时间",
    "未到开放时间",
    "尚未开放",
    "暂未开放",
    "选课未开始",
    "选课尚未开始",
    "当前时间不可选",
    "请稍后",
    "请稍候",
    "排队",
    "人数较多",
    "服务器忙",
    "拥挤",
    "系统繁忙",
    "系统异常",
    "正在处理",
    "处理中",
    "队列",
];
const PERMANENT_FAIL: &[&str] = &[
    "时间冲突",
    "不符合",
    "无效",
    "批次已结束",
    "选课已结束",
    "已结束",
    "资格不符",
    "无选课资格",
    "没有选课资格",
    "不具备选课资格",
    "学分上限",
    "超过学分",
    "已超出",
    "重复选课",
    "不能重复",
    "已修读",
    "已修过",
    "先修",
    "限制选课",
    "不允许选课",
    "非本专业",
    "跨校区",
    "不可跨",
    "不面向",
];
const SESSION_EXPIRED: &[&str] = &[
    "未登录",
    "登录超时",
    "登录已过期",
    "登录失效",
    "重新登录",
    "token无效",
    "TOKEN",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResponseDecision {
    Success,
    NeedConfirm,
    NeedSecretRefresh,
    Retry,
    RateLimited,
    TerminalFailure,
    SessionExpired,
}

#[derive(Debug, Clone)]
pub struct Classification {
    pub decision: ResponseDecision,
    pub reason: String,
    pub is_unknown: bool,
    pub is_queued_async: bool,
    pub force_verify: bool,
    pub retry_after_sec: Option<f64>,
}

fn contains_any(text: &str, patterns: &[&str]) -> bool {
    patterns.iter().any(|p| text.contains(p))
}

/// Redact tokens, authorization headers, secretVal, and passwords from logs/error text.
pub fn redact_sensitive(text: &str) -> String {
    let step1 = SENSITIVE_BEARER_RE.replace_all(text, "Bearer [REDACTED]");
    SENSITIVE_KV_RE
        .replace_all(&step1, "${1}[REDACTED]")
        .into_owned()
}

fn is_token_expired(msg: &str) -> bool {
    let lower = msg.to_lowercase();
    lower.contains("token")
        && (msg.contains("无效")
            || msg.contains("失效")
            || msg.contains("过期")
            || msg.contains("错误")
            || lower.contains("invalid")
            || lower.contains("expired"))
}

/// Shared check for session/token expiration messages (used by classifier and keepalive).
pub fn is_session_expired_msg(msg: &str) -> bool {
    contains_any(msg, SESSION_EXPIRED) || is_token_expired(msg)
}

/// Shared check for HTML gateway/login responses or session-expired errors.
pub fn is_html_or_session_error(err: &str) -> bool {
    is_session_expired_msg(err)
        || err.contains("SESSION_EXPIRED")
        || err.contains("服务器返回 HTML 页面")
        || err.contains("登录态已过期")
        || err.contains("登录态已失效")
}

fn summarize(text: &str) -> String {
    if text.trim().is_empty() {
        return "空响应".to_string();
    }
    let no_tags = HTML_TAG_RE.replace_all(text, " ");
    let clean = WS_RE.replace_all(&no_tags, " ");
    let redacted = redact_sensitive(clean.trim());
    if redacted.is_empty() {
        return "无法识别的服务器响应".to_string();
    }
    let mut chars = redacted.chars();
    let head: String = chars.by_ref().take(120).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

pub fn classify_attempt(attempt: &AttemptResult, mode: GrabMode) -> Classification {
    if let Some(ref err) = attempt.error {
        let decision = if err.contains("缺少 teaching_class_type") {
            ResponseDecision::TerminalFailure
        } else {
            ResponseDecision::Retry
        };
        return Classification {
            decision,
            reason: redact_sensitive(err),
            is_unknown: false,
            is_queued_async: false,
            force_verify: false,
            retry_after_sec: None,
        };
    }

    let body = attempt.body.as_str();
    let status = attempt.status_code;
    let parsed: Option<Value> = serde_json::from_str::<Value>(body)
        .ok()
        .filter(|v| v.is_object());

    let msg = parsed
        .as_ref()
        .and_then(|v| v.get("msg"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let code: Option<i64> = parsed.as_ref().and_then(|v| v.get("code")).and_then(|v| {
        v.as_i64()
            .or_else(|| v.as_str().and_then(|s| s.parse::<i64>().ok()))
    });

    if matches!(status, Some(401 | 403)) || matches!(code, Some(401..=403)) {
        return Classification {
            decision: ResponseDecision::SessionExpired,
            reason: if msg.is_empty() {
                format!(
                    "登录态失效 ({})",
                    code.map(|c| c.to_string())
                        .or_else(|| status.map(|s| s.to_string()))
                        .unwrap_or_default()
                )
            } else {
                redact_sensitive(msg)
            },
            is_unknown: false,
            is_queued_async: false,
            force_verify: false,
            retry_after_sec: None,
        };
    }

    // Check HTTP 404 before HTML sniffing so 404 error pages trigger channel-level error handling.
    if status == Some(404) {
        let reason = if !msg.trim().is_empty() {
            format!("选课接口不存在 (HTTP 404): {}", redact_sensitive(msg))
        } else {
            "选课接口不存在 (HTTP 404)".to_string()
        };
        return Classification {
            decision: ResponseDecision::TerminalFailure,
            reason,
            is_unknown: false,
            is_queued_async: false,
            force_verify: false,
            retry_after_sec: None,
        };
    }

    if parsed.is_none() && body.trim_start().starts_with('<') {
        let lower = body.to_lowercase();
        let reason = if lower.contains("login") || lower.contains("xsxkapp") || body.contains("登录") {
            "返回登录页，登录态已失效".to_string()
        } else {
            "服务器返回 HTML 页面（可能登录失效或触发网关/WAF 拦截）".to_string()
        };
        return Classification {
            decision: ResponseDecision::SessionExpired,
            reason,
            is_unknown: false,
            is_queued_async: false,
            force_verify: false,
            retry_after_sec: None,
        };
    }

    let cap_src = if parsed.is_some() { msg } else { body };
    if contains_any(cap_src, CAPACITY_FULL) {
        return Classification {
            decision: if mode == GrabMode::Scavenge {
                ResponseDecision::Retry
            } else {
                ResponseDecision::TerminalFailure
            },
            reason: if msg.is_empty() {
                "课容量已满".to_string()
            } else {
                redact_sensitive(msg)
            },
            is_unknown: false,
            is_queued_async: false,
            force_verify: false,
            retry_after_sec: None,
        };
    }

    if parsed.is_some() {
        if matches!(code, Some(200 | 500))
            && msg.contains("已在选课结果中")
            && !contains_any(msg, NEGATIVE_SUCCESS_HINTS)
        {
            return Classification {
                decision: ResponseDecision::Success,
                reason: redact_sensitive(msg),
                is_unknown: false,
                is_queued_async: false,
                force_verify: false,
                retry_after_sec: None,
            };
        }
        if code == Some(200)
            && !contains_any(msg, NEGATIVE_SUCCESS_HINTS)
            && !is_session_expired_msg(msg)
            && !contains_any(msg, SECRET_INVALID)
            && !contains_any(msg, RATE_LIMIT)
            && !contains_any(msg, PERMANENT_FAIL)
        {
            let queued = if msg.contains("队列")
                || msg.contains("请稍后")
                || msg.contains("请稍候")
                || msg.contains("操作成功")
                || msg.trim().is_empty()
            {
                true
            } else {
                !msg.contains("选课成功")
            };
            return Classification {
                decision: ResponseDecision::Success,
                reason: if msg.is_empty() {
                    "已进入选课队列/选课成功".to_string()
                } else {
                    redact_sensitive(msg)
                },
                is_unknown: false,
                is_queued_async: queued,
                force_verify: false,
                retry_after_sec: None,
            };
        }
        if code != Some(200)
            && contains_any(msg, QUEUED_EDGE_HINTS)
            && !contains_any(msg, NEGATIVE_SUCCESS_HINTS)
            && !contains_any(msg, PERMANENT_FAIL)
            && !is_session_expired_msg(msg)
        {
            return Classification {
                decision: ResponseDecision::Success,
                reason: redact_sensitive(msg),
                is_unknown: false,
                is_queued_async: true,
                force_verify: true,
                retry_after_sec: None,
            };
        }
        if code == Some(301) {
            return Classification {
                decision: ResponseDecision::NeedConfirm,
                reason: if msg.is_empty() {
                    "需要二次确认 (301，仅在直选通道执行)".to_string()
                } else {
                    redact_sensitive(msg)
                },
                is_unknown: false,
                is_queued_async: false,
                force_verify: false,
                retry_after_sec: None,
            };
        }
        if is_session_expired_msg(msg) {
            return Classification {
                decision: ResponseDecision::SessionExpired,
                reason: redact_sensitive(msg),
                is_unknown: false,
                is_queued_async: false,
                force_verify: false,
                retry_after_sec: None,
            };
        }
        if contains_any(msg, SECRET_INVALID) {
            return Classification {
                decision: ResponseDecision::NeedSecretRefresh,
                reason: redact_sensitive(msg),
                is_unknown: false,
                is_queued_async: false,
                force_verify: false,
                retry_after_sec: None,
            };
        }
        if contains_any(msg, RATE_LIMIT) {
            return Classification {
                decision: ResponseDecision::RateLimited,
                reason: redact_sensitive(msg),
                is_unknown: false,
                is_queued_async: false,
                force_verify: false,
                retry_after_sec: attempt.retry_after_sec,
            };
        }
        if contains_any(msg, TEMP_UNAVAILABLE) {
            return Classification {
                decision: ResponseDecision::Retry,
                reason: redact_sensitive(msg),
                is_unknown: false,
                is_queued_async: false,
                force_verify: false,
                retry_after_sec: None,
            };
        }
        if contains_any(msg, PERMANENT_FAIL) {
            return Classification {
                decision: ResponseDecision::TerminalFailure,
                reason: redact_sensitive(msg),
                is_unknown: false,
                is_queued_async: false,
                force_verify: false,
                retry_after_sec: None,
            };
        }
    }

    if status == Some(429) {
        return Classification {
            decision: ResponseDecision::RateLimited,
            reason: "请求受限 (429)".to_string(),
            is_unknown: false,
            is_queued_async: false,
            force_verify: false,
            retry_after_sec: attempt.retry_after_sec,
        };
    }
    if status == Some(408) {
        return Classification {
            decision: ResponseDecision::Retry,
            reason: "请求超时 (408)".to_string(),
            is_unknown: false,
            is_queued_async: false,
            force_verify: false,
            retry_after_sec: None,
        };
    }
    if let Some(s) = status {
        if (500..=599).contains(&s) {
            return Classification {
                decision: ResponseDecision::Retry,
                reason: format!("服务器暂时不可用 ({s})"),
                is_unknown: false,
                is_queued_async: false,
                force_verify: false,
                retry_after_sec: None,
            };
        }
    }

    Classification {
        decision: ResponseDecision::Retry,
        reason: summarize(if parsed.is_some() { msg } else { body }),
        is_unknown: true,
        is_queued_async: false,
        force_verify: false,
        retry_after_sec: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk(code: i32, msg: &str) -> AttemptResult {
        AttemptResult {
            status_code: Some(200),
            body: serde_json::json!({"code": code, "msg": msg}).to_string(),
            error: None,
            retry_after_sec: None,
        }
    }

    #[test]
    fn test_decisions() {
        let queued = classify_attempt(&mk(200, "已进入选课队列"), GrabMode::Rush);
        assert_eq!(queued.decision, ResponseDecision::Success);
        assert!(queued.is_queued_async);

        let queued_mock = classify_attempt(&mk(200, "已进入选课队列并选课成功（模拟）"), GrabMode::Rush);
        assert_eq!(queued_mock.decision, ResponseDecision::Success);
        assert!(queued_mock.is_queued_async);

        let already = classify_attempt(&mk(500, "已在选课结果中"), GrabMode::Rush);
        assert_eq!(already.decision, ResponseDecision::Success);
        assert!(!already.is_queued_async);

        let confirmed = classify_attempt(&mk(200, "选课成功"), GrabMode::Rush);
        assert_eq!(confirmed.decision, ResponseDecision::Success);
        assert!(!confirmed.is_queued_async);

        let empty_200 = classify_attempt(&mk(200, ""), GrabMode::Rush);
        assert_eq!(empty_200.decision, ResponseDecision::Success);
        assert!(empty_200.is_queued_async);

        assert_eq!(classify_attempt(&mk(301, "跨院系"), GrabMode::Rush).decision, ResponseDecision::NeedConfirm);
        assert_eq!(classify_attempt(&mk(500, "参数校验不通过"), GrabMode::Rush).decision, ResponseDecision::NeedSecretRefresh);
        assert_eq!(classify_attempt(&mk(500, "不在选课时间内"), GrabMode::Rush).decision, ResponseDecision::Retry);
        assert!(!classify_attempt(&mk(500, "不在选课时间内"), GrabMode::Rush).is_unknown);
        assert_eq!(classify_attempt(&mk(500, "当前时间不可选"), GrabMode::Rush).decision, ResponseDecision::Retry);
        assert!(!classify_attempt(&mk(500, "当前时间不可选"), GrabMode::Rush).is_unknown);
        assert_eq!(classify_attempt(&mk(500, "课容量已满"), GrabMode::Rush).decision, ResponseDecision::TerminalFailure);
        assert_eq!(classify_attempt(&mk(500, "课容量已满"), GrabMode::Scavenge).decision, ResponseDecision::Retry);
        assert_eq!(classify_attempt(&mk(500, "时间冲突"), GrabMode::Scavenge).decision, ResponseDecision::TerminalFailure);
        assert_eq!(classify_attempt(&mk(500, "限制选课"), GrabMode::Rush).decision, ResponseDecision::TerminalFailure);
        let r429 = AttemptResult { status_code: Some(429), body: String::new(), error: None, retry_after_sec: Some(1.5) };
        assert_eq!(classify_attempt(&r429, GrabMode::Rush).decision, ResponseDecision::RateLimited);
        let r503 = AttemptResult { status_code: Some(503), body: "gw".into(), error: None, retry_after_sec: None };
        assert_eq!(classify_attempt(&r503, GrabMode::Rush).decision, ResponseDecision::Retry);
        let html = AttemptResult { status_code: Some(200), body: "<html>login xsxkapp</html>".into(), error: None, retry_after_sec: None };
        assert_eq!(classify_attempt(&html, GrabMode::Rush).decision, ResponseDecision::SessionExpired);
        assert_eq!(classify_attempt(&mk(500, "Token已失效"), GrabMode::Rush).decision, ResponseDecision::SessionExpired);
        assert_eq!(classify_attempt(&mk(500, "Invalid token"), GrabMode::Rush).decision, ResponseDecision::SessionExpired);
        assert!(is_session_expired_msg("Token已失效"));
        assert!(!is_session_expired_msg("课容量已满"));
    }

    #[test]
    fn test_hardened_success_and_html_classification() {
        assert_ne!(
            classify_attempt(&mk(500, "未选课成功"), GrabMode::Rush).decision,
            ResponseDecision::Success
        );
        assert_ne!(
            classify_attempt(&mk(400, "选课成功但参数异常"), GrabMode::Rush).decision,
            ResponseDecision::Success
        );
        assert_ne!(
            classify_attempt(&mk(200, "未选课成功"), GrabMode::Rush).decision,
            ResponseDecision::Success
        );
        assert_eq!(
            classify_attempt(&mk(500, "该课程已在选课结果中"), GrabMode::Rush).decision,
            ResponseDecision::Success
        );
        assert_ne!(
            classify_attempt(&mk(500, "该课程未在选课结果中"), GrabMode::Rush).decision,
            ResponseDecision::Success
        );
        assert_ne!(
            classify_attempt(&mk(400, "该课程已在选课结果中"), GrabMode::Rush).decision,
            ResponseDecision::Success
        );

        let q200 = classify_attempt(&mk(200, "已进入选课队列"), GrabMode::Rush);
        assert_eq!(q200.decision, ResponseDecision::Success);
        assert!(q200.is_queued_async);
        assert!(!q200.force_verify);

        let q500 = classify_attempt(&mk(500, "已进入选课队列"), GrabMode::Rush);
        assert_eq!(q500.decision, ResponseDecision::Success);
        assert!(q500.is_queued_async);
        assert!(q500.force_verify);

        let waf_html = AttemptResult {
            status_code: Some(200),
            body: "<!DOCTYPE html><html><body>WAF blocked</body></html>".into(),
            error: None,
            retry_after_sec: None,
        };
        assert_eq!(classify_attempt(&waf_html, GrabMode::Rush).decision, ResponseDecision::SessionExpired);

        let r404_html = AttemptResult {
            status_code: Some(404),
            body: "<html><body>404 Not Found</body></html>".into(),
            error: None,
            retry_after_sec: None,
        };
        let c404 = classify_attempt(&r404_html, GrabMode::Rush);
        assert_eq!(c404.decision, ResponseDecision::TerminalFailure);
        assert!(c404.reason.contains("404"));

        let missing_type = AttemptResult {
            status_code: None,
            body: String::new(),
            error: Some("缺少 teaching_class_type，拒绝提交直选请求".into()),
            retry_after_sec: None,
        };
        assert_eq!(classify_attempt(&missing_type, GrabMode::Rush).decision, ResponseDecision::TerminalFailure);

        let redacted = redact_sensitive("Bearer abcdefgh12345 secretVal=topsecret123 token=xyz");
        assert!(!redacted.contains("abcdefgh12345"));
        assert!(!redacted.contains("topsecret123"));
        assert!(!redacted.contains("=xyz"));
        assert!(redacted.contains("[REDACTED]"));
        assert!(is_html_or_session_error("SESSION_EXPIRED: please relogin"));
        assert!(is_html_or_session_error("读取失败：服务器返回 HTML 页面（可能登录失效）"));
    }
}
