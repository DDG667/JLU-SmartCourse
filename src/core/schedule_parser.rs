//! Fast compiled-regex parser for JLU SKSJ bitmask and Chinese YPSJDD schedule strings.

use std::collections::HashSet;

use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::Value;

use crate::models::{format_week_mask, TimeSlot};

static DAY_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?:星期|周)([一二三四五六日天七1-7])").unwrap());
static SECTION_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"第?\s*(\d{1,2})\s*节\s*[-到至]\s*第?\s*(\d{1,2})\s*节|第?\s*(\d{1,2})(?:\s*[-到至]\s*(\d{1,2}))?\s*节")
        .unwrap()
});
static WEEK_CHUNK_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"第?\s*(\d{1,2}(?:\s*[-到至]\s*\d{1,2})?(?:\s*,\s*\d{1,2}(?:\s*[-到至]\s*\d{1,2})?)*)\s*(单|双)?\s*周(?:\s*[\(\[]\s*(单|双)周?\s*[\)\]])?",
    )
    .unwrap()
});
static RANGE_PART_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"^(\d{1,2})(?:\s*[-到至]\s*(\d{1,2}))?$").unwrap());
static CONT_WEEK_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"^\d{1,2}(?:\s*-\s*\d{1,2})?\s*(?:单|双)?周").unwrap());
static BARE_WEEK_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"^\d{1,2}(?:\s*-\s*\d{1,2})?$").unwrap());
static LEAD_TRIM_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"^(?:第|单|双|周|节|\s)+").unwrap());

fn day_char_to_num(ch: &str) -> u8 {
    match ch {
        "一" | "1" => 1,
        "二" | "2" => 2,
        "三" | "3" => 3,
        "四" | "4" => 4,
        "五" | "5" => 5,
        "六" | "6" => 6,
        "日" | "天" | "七" | "7" => 7,
        _ => 0,
    }
}

fn normalize_punct(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '，' => ',',
            '；' => ';',
            '（' => '(',
            '）' => ')',
            '【' => '[',
            '】' => ']',
            '：' => ':',
            '－' | '–' | '—' | '～' | '~' => '-',
            '\u{3000}' => ' ',
            other => other,
        })
        .collect()
}

fn bitstring_to_mask(bits: &str) -> u64 {
    let mut mask: u64 = 0;
    for (idx, ch) in bits.trim().chars().enumerate() {
        if idx >= 64 {
            break;
        }
        if ch == '1' {
            mask |= 1u64 << idx;
        }
    }
    mask
}

fn parse_week_range_expr(expr: &str, parity: &str) -> u64 {
    let mut mask: u64 = 0;
    for part in expr.split(',') {
        let p = part.trim();
        if p.is_empty() {
            continue;
        }
        if let Some(caps) = RANGE_PART_RE.captures(p) {
            let mut start: u8 = caps.get(1).and_then(|m| m.as_str().parse().ok()).unwrap_or(0);
            let mut end: u8 = caps
                .get(2)
                .and_then(|m| m.as_str().parse().ok())
                .unwrap_or(start);
            if start > end {
                std::mem::swap(&mut start, &mut end);
            }
            for w in start.max(1)..=end.min(64) {
                if parity == "单" && w % 2 == 0 {
                    continue;
                }
                if parity == "双" && w % 2 == 1 {
                    continue;
                }
                mask |= 1u64 << (w - 1);
            }
        }
    }
    mask
}

fn str_field(entry: &Value, keys: &[&str]) -> String {
    for k in keys {
        if let Some(v) = entry.get(*k) {
            match v {
                Value::String(s) if !s.trim().is_empty() => return s.trim().to_string(),
                Value::Number(n) => return n.to_string(),
                _ => {}
            }
        }
    }
    String::new()
}

pub fn parse_sksj(sksj: &Value) -> Vec<TimeSlot> {
    let Some(arr) = sksj.as_array() else {
        return Vec::new();
    };
    let mut slots = Vec::new();
    for entry in arr {
        if !entry.is_object() {
            continue;
        }
        let skzc = str_field(entry, &["SKZC"]);
        let day: u8 = str_field(entry, &["SKXQ"])
            .parse::<f64>()
            .map(|x| x as u8)
            .unwrap_or(0);
        let mut s_sec: u8 = str_field(entry, &["KSJC"])
            .parse::<f64>()
            .map(|x| x as u8)
            .unwrap_or(0);
        let mut e_sec: u8 = str_field(entry, &["JSJC"])
            .parse::<f64>()
            .map(|x| x as u8)
            .unwrap_or(0);

        if skzc.is_empty() || day == 0 || day > 7 || s_sec == 0 || e_sec == 0 {
            continue;
        }
        if s_sec > e_sec {
            std::mem::swap(&mut s_sec, &mut e_sec);
        }
        let mask = bitstring_to_mask(&skzc);
        if mask == 0 {
            continue;
        }
        let week_text = {
            let t = str_field(entry, &["SKZCMC"]);
            if t.is_empty() {
                format_week_mask(mask)
            } else {
                t
            }
        };
        let location = str_field(entry, &["JXLDM_DISPLAY", "JASMC", "SKDD", "location"]);
        slots.push(TimeSlot {
            week_mask: mask,
            week_text,
            day_of_week: day,
            start_section: s_sec,
            end_section: e_sec,
            location,
        });
    }
    dedupe_slots(slots)
}

fn split_segments(text: &str) -> Vec<String> {
    let normalized = normalize_punct(text);
    let trimmed = normalized.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let mut segments = Vec::new();
    for part in trimmed.split([';', '\n']) {
        let p = part.trim();
        if p.is_empty() {
            continue;
        }
        let mut tokens = p.split(',');
        let mut buf = tokens.next().unwrap_or("").trim().to_string();
        for tok in tokens {
            let t = tok.trim();
            if t.is_empty() {
                continue;
            }
            let buf_has_day = DAY_RE.is_match(&buf);
            let buf_has_sec = SECTION_RE.is_match(&buf);
            let cont = CONT_WEEK_RE.is_match(t) && !buf_has_day && !buf_has_sec;
            let bare = BARE_WEEK_RE.is_match(t) && !buf_has_day;
            if cont || bare {
                buf.push(',');
                buf.push_str(t);
            } else if DAY_RE.is_match(t) || WEEK_CHUNK_RE.is_match(t) || SECTION_RE.is_match(t) {
                if !buf.is_empty() {
                    segments.push(buf);
                }
                buf = t.to_string();
            } else {
                buf.push(',');
                buf.push_str(t);
            }
        }
        if !buf.is_empty() {
            segments.push(buf);
        }
    }
    segments
}

fn extract_location(seg: &str, last_end: usize) -> String {
    if last_end >= seg.len() {
        return String::new();
    }
    let tail = seg[last_end..].trim_matches(|c: char| matches!(c, ' ' | ',' | ';' | '(' | ')' | '[' | ']'));
    LEAD_TRIM_RE.replace(tail, "").trim().to_string()
}

pub fn parse_ypsjdd(text: &str) -> Vec<TimeSlot> {
    if text.trim().is_empty() {
        return Vec::new();
    }
    let segments = split_segments(text);
    let mut slots = Vec::new();
    let mut last_week_mask: u64 = 0;
    let mut last_week_text = String::new();

    for seg in segments {
        if (seg.contains("无排课") || seg.contains("不排课") || seg.contains("待定") || seg.contains("未排"))
            && !DAY_RE.is_match(&seg)
            && !SECTION_RE.is_match(&seg)
        {
            continue;
        }

        let mut week_mask: u64 = 0;
        let mut week_spans: Vec<(usize, usize)> = Vec::new();
        for caps in WEEK_CHUNK_RE.captures_iter(&seg) {
            let full = caps.get(0).unwrap();
            let expr = caps.get(1).map(|m| m.as_str()).unwrap_or("");
            let parity = caps
                .get(2)
                .or_else(|| caps.get(3))
                .map(|m| m.as_str())
                .unwrap_or("");
            week_mask |= parse_week_range_expr(expr, parity);
            week_spans.push((full.start(), full.end()));
        }

        if week_mask == 0 {
            if seg.contains("单周") {
                week_mask = parse_week_range_expr("1-16", "单");
            } else if seg.contains("双周") {
                week_mask = parse_week_range_expr("1-16", "双");
            } else if last_week_mask != 0 {
                week_mask = last_week_mask;
            } else if DAY_RE.is_match(&seg) && SECTION_RE.is_match(&seg) {
                week_mask = (1u64 << 16) - 1;
            } else {
                continue;
            }
        } else {
            last_week_mask = week_mask;
            last_week_text = format_week_mask(week_mask);
        }

        let mut day_match = None;
        for caps in DAY_RE.captures_iter(&seg) {
            let full = caps.get(0).unwrap();
            if week_spans.iter().any(|&(ws, we)| ws <= full.start() && full.start() < we) {
                continue;
            }
            day_match = Some((full.start(), full.end(), caps.get(1).unwrap().as_str()));
            break;
        }
        let Some((_, day_end, day_ch)) = day_match else {
            continue;
        };
        let day = day_char_to_num(day_ch);
        if day == 0 || day > 7 {
            continue;
        }

        let sec_matches: Vec<(usize, u8, u8)> = SECTION_RE
            .captures_iter(&seg)
            .filter_map(|caps| {
                let full = caps.get(0)?;
                let (mut s, mut e) = if let (Some(g1), Some(g2)) = (caps.get(1), caps.get(2)) {
                    (g1.as_str().parse::<u8>().ok()?, g2.as_str().parse::<u8>().ok()?)
                } else {
                    let s_val = caps.get(3)?.as_str().parse::<u8>().ok()?;
                    let e_val = caps
                        .get(4)
                        .and_then(|m| m.as_str().parse::<u8>().ok())
                        .unwrap_or(s_val);
                    (s_val, e_val)
                };
                if s == 0 || e == 0 {
                    return None;
                }
                if s > e {
                    std::mem::swap(&mut s, &mut e);
                }
                Some((full.end(), s, e))
            })
            .collect();

        if sec_matches.is_empty() {
            continue;
        }

        let mut last_end = day_end;
        for &(_, we) in &week_spans {
            last_end = last_end.max(we);
        }
        for &(se, _, _) in &sec_matches {
            last_end = last_end.max(se);
        }

        let location = extract_location(&seg, last_end);
        let week_text = if week_mask == last_week_mask && !last_week_text.is_empty() {
            last_week_text.clone()
        } else {
            format_week_mask(week_mask)
        };

        for (_, start_section, end_section) in sec_matches {
            slots.push(TimeSlot {
                week_mask,
                week_text: week_text.clone(),
                day_of_week: day,
                start_section,
                end_section,
                location: location.clone(),
            });
        }
    }

    dedupe_slots(slots)
}

fn dedupe_slots(slots: Vec<TimeSlot>) -> Vec<TimeSlot> {
    let mut seen = HashSet::new();
    let mut out = Vec::with_capacity(slots.len());
    for s in slots {
        let key = (s.week_mask, s.day_of_week, s.start_section, s.end_section, s.location.clone());
        if seen.insert(key) {
            out.push(s);
        }
    }
    out
}

/// Prefer structured SKSJ; fallback to Chinese YPSJDD text fields.
pub fn parse_course_schedule(raw: &Value) -> Vec<TimeSlot> {
    if let Some(sksj) = raw.get("SKSJ") {
        let parsed = parse_sksj(sksj);
        if !parsed.is_empty() {
            return parsed;
        }
    }
    for key in ["YPSJDD", "teachingPlace", "SKSJDD", "schedule_text"] {
        if let Some(Value::String(s)) = raw.get(key) {
            let parsed = parse_ypsjdd(s);
            if !parsed.is_empty() {
                return parsed;
            }
        }
    }
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_parse_sksj_odd_even_disjoint() {
        let sksj = json!([
            {
                "SKZC": "1010101010101010",
                "SKZCMC": "1-15周(单)",
                "SKXQ": "3",
                "KSJC": "5",
                "JSJC": "6",
                "JXLDM_DISPLAY": "计算机楼A405"
            },
            {
                "SKZC": "0101010101010101",
                "SKZCMC": "2-16周(双)",
                "SKXQ": "3",
                "KSJC": "5",
                "JSJC": "6",
                "JXLDM_DISPLAY": "理化楼A101"
            }
        ]);
        let slots = parse_sksj(&sksj);
        assert_eq!(slots.len(), 2);
        assert_eq!(slots[0].day_of_week, 3);
        assert_eq!((slots[0].start_section, slots[0].end_section), (5, 6));
        assert!(slots[0].overlaps(&slots[1]).is_none());
    }

    #[test]
    fn test_parse_ypsjdd_variants() {
        let slots = parse_ypsjdd("1-16周 星期一 第1-2节 逸夫楼A301, 1-8周(单) 星期三 5-6节 经信C201");
        assert_eq!(slots.len(), 2);
        assert_eq!(slots[0].weeks_list(), (1..=16).collect::<Vec<_>>());
        assert_eq!(slots[1].weeks_list(), vec![1, 3, 5, 7]);
        assert_eq!(slots[1].location, "经信C201");

        let s2 = parse_ypsjdd("1-8,10-16周 周二 3-4节 逸夫楼B101; 2-16周[双] 星期天 第3节 体育馆");
        assert_eq!(s2.len(), 2);
        let mut expected = (1..=8).collect::<Vec<_>>();
        expected.extend(10..=16);
        assert_eq!(s2[0].weeks_list(), expected);
        assert_eq!(s2[1].day_of_week, 7);
        assert_eq!((s2[1].start_section, s2[1].end_section), (3, 3));
        assert_eq!(s2[1].weeks_list(), vec![2, 4, 6, 8, 10, 12, 14, 16]);
    }

    #[test]
    fn test_real_jlu_section_format() {
        let s1 = parse_ypsjdd(
            "1-2周,13-16周 星期四 第3节-第4节 前卫-第三教学楼-205,3-8周 星期四 第3节-第4节 前卫-第三教学楼-205,9-12周 星期四 第3节-第4节 前卫-第三教学楼-205",
        );
        assert_eq!(s1.len(), 3);
        assert_eq!(s1[0].day_of_week, 4);
        assert_eq!((s1[0].start_section, s1[0].end_section), (3, 4));
        assert_eq!(s1[0].weeks_list(), vec![1, 2, 13, 14, 15, 16]);
        assert_eq!(s1[1].weeks_list(), (3..=8).collect::<Vec<_>>());
        assert_eq!(s1[2].weeks_list(), (9..=12).collect::<Vec<_>>());

        let s2 = parse_ypsjdd(
            "4周 星期一 第9节-第11节 南岭-逸夫楼-B416,5-10周 星期一 第9节-第11节 南岭-逸夫楼-B416",
        );
        assert_eq!(s2.len(), 2);
        assert_eq!(s2[0].day_of_week, 1);
        assert_eq!((s2[0].start_section, s2[0].end_section), (9, 11));
        assert_eq!(s2[0].weeks_list(), vec![4]);
        assert_eq!(s2[1].weeks_list(), (5..=10).collect::<Vec<_>>());
    }

    #[test]
    fn test_unscheduled() {
        assert!(parse_ypsjdd("待定").is_empty());
        assert!(parse_ypsjdd("无排课").is_empty());
        assert!(parse_ypsjdd("").is_empty());
    }
}
