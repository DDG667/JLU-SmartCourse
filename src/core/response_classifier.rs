//! Classify JLU icourses HTTP responses into grab engine retry/stop decisions.

use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::Value;

use crate::models::{AttemptResult, GrabMode};

static HTML_TAG_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"<[^>]+>").unwrap());
static WS_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"\s+").unwrap());

const CAPACITY_FULL: &[&str] = &["课容量已满", "容量已满", "人数已满", "已满员"];
const RATE_LIMIT: &[&str] = &["请求过于频繁", "操作频繁", "稍后再试", "访问频繁"];
const TEMP_UNAVAILABLE: &[&str] = &[
    "该教学班不可选",
    "尚未开始",
    "暂未开始",
    "未到选课时间",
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
    "资格不符",
    "无选课资格",
    "没有选课资格",
    "不具备选课资格",
    "学分上限",
    "已超出",
    "重复选课",
    "不能重复",
    "已修读",
    "先修",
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
    pub retry_after_sec: Option<f64>,
}

fn contains_any(text: &str, patterns: &[&str]) -> bool {
    patterns.iter().any(|p| text.contains(p))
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

fn summarize(text: &str) -> String {
    if text.trim().is_empty() {
        return "空响应".to_string();
    }
    let no_tags = HTML_TAG_RE.replace_all(text, " ");
    let clean = WS_RE.replace_all(&no_tags, " ");
    let trimmed = clean.trim();
    if trimmed.is_empty() {
        return "无法识别的服务器响应".to_string();
    }
    let mut chars = trimmed.chars();
    let head: String = chars.by_ref().take(120).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

pub fn classify_attempt(attempt: &AttemptResult, mode: GrabMode) -> Classification {
    if let Some(ref err) = attempt.error {
        return Classification {
            decision: ResponseDecision::Retry,
            reason: err.clone(),
            is_unknown: false,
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
                format!("登录态失效 ({})", code.map(|c| c.to_string()).or_else(|| status.map(|s| s.to_string())).unwrap_or_default())
            } else {
                msg.to_string()
            },
            is_unknown: false,
            retry_after_sec: None,
        };
    }

    if parsed.is_none() && body.trim_start().starts_with('<') {
        let lower = body.to_lowercase();
        if lower.contains("login") || lower.contains("xsxkapp") || body.contains("登录") {
            return Classification {
                decision: ResponseDecision::SessionExpired,
                reason: "返回登录页，登录态已失效".to_string(),
                is_unknown: false,
                retry_after_sec: None,
            };
        }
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
                msg.to_string()
            },
            is_unknown: false,
            retry_after_sec: None,
        };
    }

    if parsed.is_some() {
        if code == Some(200) || msg.contains("已在选课结果中") || msg.contains("选课成功") {
            return Classification {
                decision: ResponseDecision::Success,
                reason: if msg.is_empty() {
                    "已进入选课队列/选课成功".to_string()
                } else {
                    msg.to_string()
                },
                is_unknown: false,
                retry_after_sec: None,
            };
        }
        if code == Some(301) {
            return Classification {
                decision: ResponseDecision::NeedConfirm,
                reason: if msg.is_empty() {
                    "需要二次确认 (301)".to_string()
                } else {
                    msg.to_string()
                },
                is_unknown: false,
                retry_after_sec: None,
            };
        }
        if contains_any(msg, SESSION_EXPIRED) || is_token_expired(msg) {
            return Classification {
                decision: ResponseDecision::SessionExpired,
                reason: msg.to_string(),
                is_unknown: false,
                retry_after_sec: None,
            };
        }
        if contains_any(msg, RATE_LIMIT) {
            return Classification {
                decision: ResponseDecision::RateLimited,
                reason: msg.to_string(),
                is_unknown: false,
                retry_after_sec: attempt.retry_after_sec,
            };
        }
        if contains_any(msg, TEMP_UNAVAILABLE) {
            return Classification {
                decision: ResponseDecision::Retry,
                reason: msg.to_string(),
                is_unknown: false,
                retry_after_sec: None,
            };
        }
        if contains_any(msg, PERMANENT_FAIL) || msg.contains("不可选") {
            return Classification {
                decision: ResponseDecision::TerminalFailure,
                reason: msg.to_string(),
                is_unknown: false,
                retry_after_sec: None,
            };
        }
    }

    if status == Some(429) {
        return Classification {
            decision: ResponseDecision::RateLimited,
            reason: "请求受限 (429)".to_string(),
            is_unknown: false,
            retry_after_sec: attempt.retry_after_sec,
        };
    }
    if status == Some(408) {
        return Classification {
            decision: ResponseDecision::Retry,
            reason: "请求超时 (408)".to_string(),
            is_unknown: false,
            retry_after_sec: None,
        };
    }
    if let Some(s) = status {
        if (500..=599).contains(&s) {
            return Classification {
                decision: ResponseDecision::Retry,
                reason: format!("服务器暂时不可用 ({s})"),
                is_unknown: false,
                retry_after_sec: None,
            };
        }
    }

    Classification {
        decision: ResponseDecision::Retry,
        reason: summarize(if parsed.is_some() { msg } else { body }),
        is_unknown: true,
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
        assert_eq!(classify_attempt(&mk(200, "已进入选课队列"), GrabMode::Rush).decision, ResponseDecision::Success);
        assert_eq!(classify_attempt(&mk(500, "已在选课结果中"), GrabMode::Rush).decision, ResponseDecision::Success);
        assert_eq!(classify_attempt(&mk(301, "跨院系"), GrabMode::Rush).decision, ResponseDecision::NeedConfirm);
        assert_eq!(classify_attempt(&mk(500, "课容量已满"), GrabMode::Rush).decision, ResponseDecision::TerminalFailure);
        assert_eq!(classify_attempt(&mk(500, "课容量已满"), GrabMode::Scavenge).decision, ResponseDecision::Retry);
        assert_eq!(classify_attempt(&mk(500, "时间冲突"), GrabMode::Scavenge).decision, ResponseDecision::TerminalFailure);
        let r429 = AttemptResult { status_code: Some(429), body: String::new(), error: None, retry_after_sec: Some(1.5) };
        assert_eq!(classify_attempt(&r429, GrabMode::Rush).decision, ResponseDecision::RateLimited);
        let r503 = AttemptResult { status_code: Some(503), body: "gw".into(), error: None, retry_after_sec: None };
        assert_eq!(classify_attempt(&r503, GrabMode::Rush).decision, ResponseDecision::Retry);
        let html = AttemptResult { status_code: Some(200), body: "<html>login xsxkapp</html>".into(), error: None, retry_after_sec: None };
        assert_eq!(classify_attempt(&html, GrabMode::Rush).decision, ResponseDecision::SessionExpired);
        assert_eq!(classify_attempt(&mk(500, "Token已失效"), GrabMode::Rush).decision, ResponseDecision::SessionExpired);
        assert_eq!(classify_attempt(&mk(500, "Invalid token"), GrabMode::Rush).decision, ResponseDecision::SessionExpired);
    }
}
