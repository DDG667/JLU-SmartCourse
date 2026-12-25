//! Core data models for JLU SmartCourse.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::core::schedule_parser::parse_course_schedule;

pub const DAY_NAMES: [&str; 8] = [
    "", "星期一", "星期二", "星期三", "星期四", "星期五", "星期六", "星期日",
];

pub const DAY_SHORT: [&str; 8] = ["", "周一", "周二", "周三", "周四", "周五", "周六", "周日"];

pub fn course_type_label(code: &str) -> &str {
    match code {
        "TJKC" => "推荐课程",
        "ALLKC" => "全校课程",
        "TSJYHXKC" => "通识教育核心课",
        "TSJYFHXKC" => "通识教育非核心课",
        "MYLKC" => "美育类课程",
        "SZXZBXK" => "思政选择性必修课",
        "DYKZKC" => "德育扩展课",
        "XGKC" => "通选/校选",
        "FANKC" => "方案内课程",
        "FAWKC" => "方案外课程",
        "TYKC" => "体育课程",
        "CXKC" => "重修课程",
        "FXKC" => "辅修课程",
        "YJSKC" => "研究生课程",
        "SCKC" => "官网收藏",
        "" => "课程",
        other => other,
    }
}

/// Format a week bitmask (bit w-1 = week w, 1..=64) into concise Chinese text.
pub fn format_week_mask(mask: u64) -> String {
    let weeks: Vec<u8> = (1..=64).filter(|w| ((mask >> (w - 1)) & 1) != 0).collect();
    if weeks.is_empty() {
        return String::new();
    }
    if weeks.len() == 1 {
        return format!("{}周", weeks[0]);
    }
    // Detect pure continuous odd/even sequence (len >= 3)
    if weeks.len() >= 3 && weeks.windows(2).all(|w| w[1] - w[0] == 2) {
        let parity = if weeks[0] % 2 == 1 { "单" } else { "双" };
        return format!("{}-{}周({})", weeks[0], weeks[weeks.len() - 1], parity);
    }
    let mut ranges = Vec::new();
    let mut start = weeks[0];
    let mut prev = weeks[0];
    for &w in &weeks[1..] {
        if w == prev + 1 {
            prev = w;
        } else {
            if start == prev {
                ranges.push(format!("{start}周"));
            } else {
                ranges.push(format!("{start}-{prev}周"));
            }
            start = w;
            prev = w;
        }
    }
    if start == prev {
        ranges.push(format!("{start}周"));
    } else {
        ranges.push(format!("{start}-{prev}周"));
    }
    ranges.join(",")
}

fn val_to_str(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Bool(b)) => b.to_string(),
        _ => String::new(),
    }
}

fn val_to_i32(v: Option<&Value>, default: i32) -> i32 {
    match v {
        Some(Value::Number(n)) => n
            .as_i64()
            .map(|x| x as i32)
            .or_else(|| n.as_f64().map(|x| x as i32))
            .unwrap_or(default),
        Some(Value::String(s)) => s
            .trim()
            .parse::<f64>()
            .map(|x| x as i32)
            .unwrap_or(default),
        _ => default,
    }
}

fn val_to_f32(v: Option<&Value>, default: f32) -> f32 {
    match v {
        Some(Value::Number(n)) => n.as_f64().map(|x| x as f32).unwrap_or(default),
        Some(Value::String(s)) => s.trim().parse::<f32>().unwrap_or(default),
        _ => default,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct OverlapInfo {
    pub overlap_week_mask: u64,
    pub overlap_week_text: String,
    pub day_of_week: u8,
    pub start_section: u8,
    pub end_section: u8,
}

impl OverlapInfo {
    pub fn describe(&self) -> String {
        let day = DAY_NAMES
            .get(self.day_of_week as usize)
            .copied()
            .unwrap_or("未知");
        let sec = if self.start_section == self.end_section {
            format!("第{}节", self.start_section)
        } else {
            format!("第{}-{}节", self.start_section, self.end_section)
        };
        format!("{} {} {}", self.overlap_week_text, day, sec)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimeSlot {
    pub week_mask: u64,
    pub week_text: String,
    pub day_of_week: u8,
    pub start_section: u8,
    pub end_section: u8,
    pub location: String,
}

impl TimeSlot {
    pub fn weeks_list(&self) -> Vec<u8> {
        (1..=64)
            .filter(|w| ((self.week_mask >> (w - 1)) & 1) != 0)
            .collect()
    }

    pub fn matches_week(&self, week: u8) -> bool {
        if week == 0 {
            return true;
        }
        week <= 64 && ((self.week_mask >> (week - 1)) & 1) != 0
    }

    pub fn overlaps(&self, other: &TimeSlot) -> Option<OverlapInfo> {
        if self.day_of_week != other.day_of_week
            || self.day_of_week == 0
            || self.day_of_week > 7
        {
            return None;
        }
        let week_overlap = self.week_mask & other.week_mask;
        if week_overlap == 0 {
            return None;
        }
        let sec_start = self.start_section.max(other.start_section);
        let sec_end = self.end_section.min(other.end_section);
        if sec_start > sec_end {
            return None;
        }
        Some(OverlapInfo {
            overlap_week_mask: week_overlap,
            overlap_week_text: format_week_mask(week_overlap),
            day_of_week: self.day_of_week,
            start_section: sec_start,
            end_section: sec_end,
        })
    }

    pub fn short_desc(&self) -> String {
        let day = DAY_SHORT
            .get(self.day_of_week as usize)
            .copied()
            .unwrap_or("?");
        let sec = if self.start_section == self.end_section {
            format!("{}节", self.start_section)
        } else {
            format!("{}-{}节", self.start_section, self.end_section)
        };
        let wk = if self.week_text.is_empty() {
            format_week_mask(self.week_mask)
        } else {
            self.week_text.clone()
        };
        let mut parts = Vec::with_capacity(4);
        if !wk.is_empty() {
            parts.push(wk);
        }
        parts.push(day.to_string());
        parts.push(sec);
        if !self.location.is_empty() {
            parts.push(self.location.clone());
        }
        parts.join(" ")
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Course {
    pub course_id: String,
    pub course_code: String,
    pub course_name: String,
    pub class_seq: String,
    pub teacher: String,
    pub campus: String,
    pub credits: f32,
    pub course_nature: String,
    pub course_category: String,
    pub teaching_class_type: String,
    pub capacity: i32,
    pub selected_count: i32,
    pub schedule_text: String,
    pub secret_val: String,
    pub time_slots: Vec<TimeSlot>,
    pub has_test: bool,
    pub test_clazz_id: String,
    pub is_selected: bool,
    pub is_favorited: bool,
    pub department: String,
}

impl Course {
    pub fn display_name(&self) -> String {
        if self.class_seq.is_empty() {
            if self.course_name.is_empty() {
                self.course_id.clone()
            } else {
                self.course_name.clone()
            }
        } else {
            format!("{} [{}]", self.course_name, self.class_seq)
        }
    }

    pub fn is_full(&self) -> bool {
        self.capacity > 0 && self.selected_count >= self.capacity
    }

    pub fn remaining(&self) -> i32 {
        if self.capacity <= 0 {
            -1
        } else {
            (self.capacity - self.selected_count).max(0)
        }
    }

    pub fn capacity_text(&self) -> String {
        if self.capacity <= 0 {
            if self.selected_count > 0 {
                format!("{}/不限", self.selected_count)
            } else {
                "未知".to_string()
            }
        } else {
            format!("{}/{}", self.selected_count, self.capacity)
        }
    }

    pub fn schedule_summary(&self) -> String {
        if !self.schedule_text.is_empty() {
            self.schedule_text.clone()
        } else if !self.time_slots.is_empty() {
            self.time_slots
                .iter()
                .map(|s| s.short_desc())
                .collect::<Vec<_>>()
                .join("; ")
        } else {
            "时间未定".to_string()
        }
    }

    pub fn type_label(&self) -> &str {
        course_type_label(&self.teaching_class_type)
    }

    pub fn course_group(&self) -> CourseGroup {
        match self.teaching_class_type.as_str() {
            "MYLKC" => return CourseGroup::Meiyu,
            "SZXZBXK" => return CourseGroup::Sizheng,
            "TSJYFHXKC" => return CourseGroup::NonTongshi,
            "TSJYHXKC" => return CourseGroup::Tongshi,
            _ => {}
        }

        let meta = format!("{} {}", self.course_nature, self.course_category);
        let code_lc = self.course_code.trim().to_ascii_lowercase();

        if meta.contains("美育")
            || meta.contains("艺术")
            || meta.contains("审美")
            || code_lc.starts_with("my")
        {
            CourseGroup::Meiyu
        } else if meta.contains("思政") || meta.contains("思想政治") || code_lc.starts_with("sz")
        {
            CourseGroup::Sizheng
        } else if meta.contains("非核心") || meta.contains("非通识") {
            CourseGroup::NonTongshi
        } else if meta.contains("通识核心")
            || meta.contains("通识教育核心")
            || meta.contains("通识")
            || code_lc.starts_with("ts")
        {
            CourseGroup::Tongshi
        } else if meta.contains("必修") {
            CourseGroup::Required
        } else if matches!(
            self.teaching_class_type.as_str(),
            "XGKC" | "DYKZKC" | "FAWKC"
        ) || meta.contains("公选")
            || meta.contains("校选")
            || meta.contains("通选")
            || meta.contains("选修")
            || meta.contains("任选")
        {
            CourseGroup::NonTongshi
        } else if matches!(
            self.teaching_class_type.as_str(),
            "TJKC" | "FANKC" | "TYKC" | "CXKC"
        ) {
            CourseGroup::Required
        } else if !self.course_category.trim().is_empty() {
            CourseGroup::NonTongshi
        } else {
            CourseGroup::Other
        }
    }

    /// Construct a Course from either a flat JLU row or a nested `tcList` item + parent row.
    pub fn from_jlu_json(row: &Value, parent: Option<&Value>, default_type: &str) -> Self {
        let pick_str = |keys: &[&str]| -> String {
            for k in keys {
                let s = val_to_str(row.get(*k));
                if !s.is_empty() {
                    return s;
                }
            }
            if let Some(p) = parent {
                for k in keys {
                    let s = val_to_str(p.get(*k));
                    if !s.is_empty() {
                        return s;
                    }
                }
            }
            String::new()
        };

        let pick_val = |keys: &[&str]| -> Option<&Value> {
            for k in keys {
                if let Some(v) = row.get(*k) {
                    if !v.is_null() && val_to_str(Some(v)) != "" {
                        return Some(v);
                    }
                }
            }
            if let Some(p) = parent {
                for k in keys {
                    if let Some(v) = p.get(*k) {
                        if !v.is_null() && val_to_str(Some(v)) != "" {
                            return Some(v);
                        }
                    }
                }
            }
            None
        };

        let mut merged = serde_json::Map::new();
        if let Some(Value::Object(pm)) = parent {
            for (k, v) in pm {
                if k != "tcList" {
                    merged.insert(k.clone(), v.clone());
                }
            }
        }
        if let Value::Object(rm) = row {
            for (k, v) in rm {
                merged.insert(k.clone(), v.clone());
            }
        }
        let merged_val = Value::Object(merged);
        let time_slots = parse_course_schedule(&merged_val);

        let mut schedule_text = pick_str(&["YPSJDD", "teachingPlace", "SKSJDD"]);
        if schedule_text.is_empty() && !time_slots.is_empty() {
            schedule_text = time_slots
                .iter()
                .map(|s| s.short_desc())
                .collect::<Vec<_>>()
                .join(", ");
        }

        let mut teaching_class_type = pick_str(&["teachingClassType", "clazzType"]);
        if teaching_class_type.is_empty() {
            teaching_class_type = default_type.to_string();
        }

        Self {
            course_id: pick_str(&["JXBID", "teachingClassID", "clazzId"]),
            course_code: pick_str(&["KCH", "courseNumber"]),
            course_name: pick_str(&["KCM", "courseName"]),
            class_seq: pick_str(&["KXH", "classSeq"]),
            teacher: pick_str(&["SKJS", "teacherName"]),
            campus: pick_str(&["XQ", "XQMC", "campusName"]),
            credits: val_to_f32(pick_val(&["XF", "credit"]), 0.0),
            course_nature: pick_str(&["KCXZ", "KCXZMC", "KCXZ_DISPLAY", "courseNature"]),
            course_category: pick_str(&[
                "KCLB",
                "KCLBMC",
                "KCLB_DISPLAY",
                "XGXKLB",
                "XGXKLB_DISPLAY",
                "courseCategory",
                "clazzTypeName",
                "teachingClassTypeName",
            ]),
            teaching_class_type,
            capacity: val_to_i32(pick_val(&["KRL", "classCapacity"]), 0),
            selected_count: val_to_i32(pick_val(&["YXRS", "numberOfSelected"]), 0),
            schedule_text,
            secret_val: pick_str(&["secretVal"]),
            time_slots,
            has_test: pick_str(&["hasTest"]) == "1",
            test_clazz_id: pick_str(&["testTeachingClassID", "testClazzId"]),
            is_selected: pick_str(&["SFYX"]) == "1",
            is_favorited: pick_str(&["SFSC"]) == "1",
            department: pick_str(&["KKDW", "KKDWMC"]),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BatchInfo {
    pub batch_id: String,
    pub batch_name: String,
    pub begin_time: String,
    pub end_time: String,
    pub tactic_name: String,
    pub type_code: String,
    pub type_name: String,
    pub no_select_reason: String,
    pub can_select: bool,
    pub clazz_type_list: Vec<String>,
    #[serde(default)]
    pub custom_type_names: std::collections::HashMap<String, String>,
    pub school_term: String,
}

impl BatchInfo {
    pub fn from_jlu_json(data: &Value) -> Self {
        let mut clazz_types: Vec<String> = data
            .get("clazzTypeList")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|x| x.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default();

        // Always merge ALL display* flags (never ignore them when clazzTypeList is non-empty)
        for (flag, code) in [
            ("displayTJKC", "TJKC"),
            ("displayALLKC", "ALLKC"),
            ("displayTSJYHXKC", "TSJYHXKC"),
            ("displayTSJYFHXKC", "TSJYFHXKC"),
            ("displayMYLKC", "MYLKC"),
            ("displaySZXZBXK", "SZXZBXK"),
            ("displayDYKZKC", "DYKZKC"),
            ("displayXGKC", "XGKC"),
            ("displayFANKC", "FANKC"),
            ("displayFAWKC", "FAWKC"),
            ("displayTYKC", "TYKC"),
            ("displayCXKC", "CXKC"),
            ("displayFXKC", "FXKC"),
            ("displayYJSKC", "YJSKC"),
        ] {
            if val_to_str(data.get(flag)) == "1" && !clazz_types.iter().any(|c| c == code) {
                clazz_types.push(code.to_string());
            }
        }
        if clazz_types.is_empty() {
            clazz_types = vec![
                "TJKC".into(),
                "ALLKC".into(),
                "TSJYHXKC".into(),
                "TSJYFHXKC".into(),
                "MYLKC".into(),
                "SZXZBXK".into(),
                "XGKC".into(),
            ];
        }

        let batch_id = {
            let s = val_to_str(data.get("code"));
            if s.is_empty() {
                val_to_str(data.get("batchId"))
            } else {
                s
            }
        };
        let batch_name = {
            let s = val_to_str(data.get("name"));
            if s.is_empty() {
                val_to_str(data.get("batchName"))
            } else {
                s
            }
        };
        let school_term = {
            let s = val_to_str(data.get("schoolTerm"));
            if s.is_empty() {
                val_to_str(data.get("schoolTermName"))
            } else {
                s
            }
        };

        Self {
            batch_id,
            batch_name,
            begin_time: val_to_str(data.get("beginTime")),
            end_time: val_to_str(data.get("endTime")),
            tactic_name: val_to_str(data.get("tacticName")),
            type_code: val_to_str(data.get("typeCode")),
            type_name: val_to_str(data.get("typeName")),
            no_select_reason: val_to_str(data.get("noSelectReason")),
            can_select: val_to_str(data.get("canSelect")) != "0",
            clazz_type_list: clazz_types,
            custom_type_names: std::collections::HashMap::new(),
            school_term,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct StudentInfo {
    pub student_id: String,
    pub name: String,
    pub college: String,
    pub major: String,
    #[serde(default)]
    pub grade: String,
    pub campus_code: String,
    pub campus_name: String,
    pub total_credits: f32,
    #[serde(default)]
    pub selected_credits: f32,
    #[serde(default)]
    pub required_selected_credits: f32,
    #[serde(default)]
    pub required_credits_raw: String,
}

impl StudentInfo {
    pub fn from_jlu_json(data: &Value) -> Self {
        let campus_code = {
            let s = val_to_str(data.get("campus"));
            if s.is_empty() {
                val_to_str(data.get("XQDM"))
            } else {
                s
            }
        };
        let campus_name = {
            let s = val_to_str(data.get("XQMC"));
            if s.is_empty() {
                val_to_str(data.get("campusName"))
            } else {
                s
            }
        };
        let grade = {
            let s = val_to_str(data.get("NJ"));
            if s.is_empty() {
                val_to_str(data.get("grade"))
            } else {
                s
            }
        };
        let selected_credits = if let Some(v) = data.get("YXXF") {
            val_to_f32(Some(v), 0.0)
        } else {
            val_to_f32(data.get("selectedCredits"), 0.0)
        };
        let required_selected_credits = if let Some(v) = data.get("ZXYXXF") {
            val_to_f32(Some(v), 0.0)
        } else {
            val_to_f32(data.get("requiredSelectedCredits"), 0.0)
        };
        let required_credits_raw = {
            let s = val_to_str(data.get("ZXZXF"));
            if s.is_empty() {
                val_to_str(data.get("requiredCredits"))
            } else {
                s
            }
        };
        Self {
            student_id: val_to_str(data.get("XH")),
            name: val_to_str(data.get("XM")),
            college: val_to_str(data.get("YXMC")),
            major: val_to_str(data.get("ZYMC")),
            grade,
            campus_code,
            campus_name,
            total_credits: val_to_f32(data.get("ZXF"), 0.0),
            selected_credits,
            required_selected_credits,
            required_credits_raw,
        }
    }

    /// Resolve target required credits for `school_term` from JLU's `ZXZXF` field
    /// (format: `"2026-2027-2:52.5"` or comma-separated multi-term pairs, or a plain number).
    pub fn required_target_credits(&self, school_term: &str) -> f32 {
        let raw = self.required_credits_raw.trim();
        if raw.is_empty() {
            return 0.0;
        }
        if !raw.contains(':') {
            return raw.parse::<f32>().unwrap_or(0.0);
        }
        let target_term = school_term.trim();
        let mut fallback = 0.0_f32;
        for part in raw.split(',') {
            let Some((term, val_str)) = part.split_once(':') else {
                continue;
            };
            if let Ok(val) = val_str.trim().parse::<f32>() {
                fallback = val;
                if !target_term.is_empty() && term.trim() == target_term {
                    return val;
                }
            }
        }
        fallback
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum GrabChannel {
    Direct,
    Favorite,
    #[default]
    Auto,
}

impl GrabChannel {
    pub fn label(self) -> &'static str {
        match self {
            GrabChannel::Direct => "直选",
            GrabChannel::Favorite => "收藏通道",
            GrabChannel::Auto => "自动",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            GrabChannel::Auto => "自动（推荐）：若课程已在官网收藏则走收藏通道，否则自动走直选接口，不受官网收藏数量限制。",
            GrabChannel::Direct => "直选：直接调用 /elective/clazz/add 提交选课，无需官网收藏，支持 301 二次确认与预选志愿。",
            GrabChannel::Favorite => "收藏通道：调用官网收藏夹专属接口 /sc/clazz/addxk，需先将该课加入官网收藏夹（受官网数量上限约束）。",
        }
    }

    pub const ALL: [GrabChannel; 3] = [GrabChannel::Auto, GrabChannel::Direct, GrabChannel::Favorite];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum GrabMode {
    #[default]
    Rush,
    Scavenge,
}

impl GrabMode {
    pub fn label(self) -> &'static str {
        match self {
            GrabMode::Rush => "开抢突击",
            GrabMode::Scavenge => "捡漏挂机",
        }
    }

    pub fn from_u8(v: u8) -> Self {
        if v == 1 {
            GrabMode::Scavenge
        } else {
            GrabMode::Rush
        }
    }

    pub fn as_u8(self) -> u8 {
        match self {
            GrabMode::Rush => 0,
            GrabMode::Scavenge => 1,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictSeverity {
    None,
    QueueOnly,
    Selected,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConflictDetail {
    pub course_a_id: String,
    pub course_a_name: String,
    pub course_b_id: String,
    pub course_b_name: String,
    pub same_course_duplicate: bool,
    pub overlaps: Vec<OverlapInfo>,
}

impl ConflictDetail {
    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        if self.same_course_duplicate {
            parts.push("同一课程不同教学班".to_string());
        }
        if !self.overlaps.is_empty() {
            parts.push(
                self.overlaps
                    .iter()
                    .map(|o| o.describe())
                    .collect::<Vec<_>>()
                    .join("；"),
            );
        }
        let detail = if parts.is_empty() {
            "冲突".to_string()
        } else {
            parts.join(" | ")
        };
        format!("与《{}》{}", self.course_b_name, detail)
    }

    pub fn flipped(&self) -> Self {
        Self {
            course_a_id: self.course_b_id.clone(),
            course_a_name: self.course_b_name.clone(),
            course_b_id: self.course_a_id.clone(),
            course_b_name: self.course_a_name.clone(),
            same_course_duplicate: self.same_course_duplicate,
            overlaps: self.overlaps.clone(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct CourseConflictSummary {
    pub course_id: String,
    pub selected_conflicts: Vec<ConflictDetail>,
    pub queue_conflicts: Vec<ConflictDetail>,
    pub same_course_conflicts: Vec<ConflictDetail>,
}

impl CourseConflictSummary {
    pub fn severity(&self) -> ConflictSeverity {
        if !self.selected_conflicts.is_empty() {
            ConflictSeverity::Selected
        } else if !self.queue_conflicts.is_empty() || !self.same_course_conflicts.is_empty() {
            ConflictSeverity::QueueOnly
        } else {
            ConflictSeverity::None
        }
    }

    pub fn badge_text(&self) -> String {
        if !self.selected_conflicts.is_empty() {
            format!("与已选冲突({})", self.selected_conflicts.len())
        } else if !self.queue_conflicts.is_empty() || !self.same_course_conflicts.is_empty() {
            let extra = self
                .same_course_conflicts
                .iter()
                .filter(|c| !self.queue_conflicts.contains(*c))
                .count();
            format!("清单互冲({})", self.queue_conflicts.len() + extra)
        } else {
            "无冲突".to_string()
        }
    }

    pub fn tooltip_text(&self) -> String {
        let mut lines = Vec::new();
        if !self.selected_conflicts.is_empty() {
            lines.push("【与已选课程冲突】".to_string());
            for c in &self.selected_conflicts {
                lines.push(format!("• {}", c.summary()));
            }
        }
        if !self.queue_conflicts.is_empty() {
            lines.push("【与本地抢课清单冲突】".to_string());
            for c in &self.queue_conflicts {
                lines.push(format!("• {}", c.summary()));
            }
        }
        let extra_dup: Vec<&ConflictDetail> = self
            .same_course_conflicts
            .iter()
            .filter(|c| {
                !self.selected_conflicts.contains(*c) && !self.queue_conflicts.contains(*c)
            })
            .collect();
        if !extra_dup.is_empty() {
            lines.push("【重复课程提醒】".to_string());
            for c in extra_dup {
                lines.push(format!("• {}", c.summary()));
            }
        }
        if lines.is_empty() {
            "与已选课程和本地抢课清单均无时间冲突。".to_string()
        } else {
            lines.join("\n")
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GrabItem {
    pub course: Course,
    pub priority: i32,
    pub enabled: bool,
    pub channel: GrabChannel,
    pub group_tag: String,
    pub skip_on_conflict: bool,
    pub note: String,
}

impl GrabItem {
    pub fn new(course: Course, channel: GrabChannel) -> Self {
        Self {
            course,
            priority: 100,
            enabled: true,
            channel,
            group_tag: String::new(),
            skip_on_conflict: true,
            note: String::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GrabState {
    Waiting,
    Racing,
    BackingOff,
    Succeeded,
    Failed,
    SkippedConflict,
    Cancelled,
}

impl GrabState {
    pub fn label(self) -> &'static str {
        match self {
            GrabState::Waiting => "等待中",
            GrabState::Racing => "抢课中",
            GrabState::BackingOff => "退避重试",
            GrabState::Succeeded => "抢课成功",
            GrabState::Failed => "已失败",
            GrabState::SkippedConflict => "冲突跳过",
            GrabState::Cancelled => "已停止",
        }
    }
}

#[derive(Debug, Clone)]
pub struct AttemptResult {
    pub status_code: Option<u16>,
    pub body: String,
    pub error: Option<String>,
    pub retry_after_sec: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct GrabSnapshot {
    pub course_id: String,
    pub course_name: String,
    pub priority: i32,
    pub channel: GrabChannel,
    pub state: GrabState,
    pub attempts: u32,
    pub elapsed_sec: f64,
    pub message: String,
    pub version: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GrabConfig {
    pub mode: GrabMode,
    pub max_concurrency: usize,
    pub lanes_per_course: usize,
    pub rush_interval_min_ms: u64,
    pub rush_interval_max_ms: u64,
    pub scavenge_interval_min_ms: u64,
    pub scavenge_interval_max_ms: u64,
    pub unknown_response_limit: u32,
    pub auto_confirm_301: bool,
    pub conflict_aware_pruning: bool,
    pub skip_selected_conflicts: bool,
    pub scheduled_start_ts: Option<f64>,
    pub server_offset_ms: f64,
    pub prelaunch_ms: u64,
}

impl Default for GrabConfig {
    fn default() -> Self {
        Self {
            mode: GrabMode::Rush,
            max_concurrency: 12,
            lanes_per_course: 2,
            rush_interval_min_ms: 40,
            rush_interval_max_ms: 100,
            scavenge_interval_min_ms: 200,
            scavenge_interval_max_ms: 500,
            unknown_response_limit: 6,
            auto_confirm_301: true,
            conflict_aware_pruning: true,
            skip_selected_conflicts: true,
            scheduled_start_ts: None,
            server_offset_ms: 0.0,
            prelaunch_ms: 120,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct QueueConflictReport {
    pub edges: Vec<ConflictDetail>,
    pub groups: Vec<Vec<String>>,
    pub per_course: std::collections::HashMap<String, CourseConflictSummary>,
}

impl QueueConflictReport {
    pub fn total_pairs(&self) -> usize {
        self.edges.len()
    }

    pub fn selected_conflict_count(&self) -> usize {
        self.per_course
            .values()
            .filter(|s| !s.selected_conflicts.is_empty())
            .count()
    }
}

#[derive(Debug, Clone)]
pub struct SchedulePlan {
    pub items: Vec<GrabItem>,
    pub excluded: Vec<(GrabItem, String)>,
    pub total_priority: i32,
    pub total_credits: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CourseGroup {
    Required,   // 必修
    Tongshi,    // 通识（通识教育核心课）
    NonTongshi, // 非通识（通识非核心/公选/校选/任选）
    Meiyu,      // 美育
    Sizheng,    // 思政
    Other,      // 其他
}

impl CourseGroup {
    pub const ALL: [CourseGroup; 6] = [
        CourseGroup::Required,
        CourseGroup::Tongshi,
        CourseGroup::NonTongshi,
        CourseGroup::Meiyu,
        CourseGroup::Sizheng,
        CourseGroup::Other,
    ];

    pub fn label(self) -> &'static str {
        match self {
            CourseGroup::Required => "必修",
            CourseGroup::Tongshi => "通识",
            CourseGroup::NonTongshi => "非通识",
            CourseGroup::Meiyu => "美育",
            CourseGroup::Sizheng => "思政",
            CourseGroup::Other => "其他",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CourseGroupCounts {
    pub selected: usize,
    pub queue_enabled: usize,
    pub queue_paused: usize,
}

impl CourseGroupCounts {
    pub fn total_active(self) -> usize {
        self.selected + self.queue_enabled
    }

    pub fn compact_text(self) -> String {
        format!("已选{}/清单{}", self.selected, self.queue_enabled)
    }

    pub fn detail_text(self) -> String {
        let base = format!(
            "已选 {} 门 · 清单启用 {} 门（共 {} 门）",
            self.selected,
            self.queue_enabled,
            self.total_active()
        );
        if self.queue_paused > 0 {
            format!("{base} · 暂停 {} 门", self.queue_paused)
        } else {
            base
        }
    }
}

pub fn count_course_groups(
    selected: &[Course],
    queue: &[GrabItem],
) -> std::collections::HashMap<CourseGroup, CourseGroupCounts> {
    let mut counts: std::collections::HashMap<CourseGroup, CourseGroupCounts> =
        std::collections::HashMap::new();
    let mut selected_ids: std::collections::HashSet<&str> = std::collections::HashSet::new();
    for c in selected {
        if selected_ids.insert(c.course_id.as_str()) {
            counts.entry(c.course_group()).or_default().selected += 1;
        }
    }
    let mut seen_queue: std::collections::HashSet<&str> = std::collections::HashSet::new();
    for it in queue {
        let cid = it.course.course_id.as_str();
        if selected_ids.contains(cid) || !seen_queue.insert(cid) {
            continue;
        }
        let entry = counts.entry(it.course.course_group()).or_default();
        if it.enabled {
            entry.queue_enabled += 1;
        } else {
            entry.queue_paused += 1;
        }
    }
    counts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_course_group_classification_and_counts() {
        let mk = |id: &str, code: &str, nature: &str, cat: &str, ttype: &str| Course {
            course_id: id.into(),
            course_code: code.into(),
            course_nature: nature.into(),
            course_category: cat.into(),
            teaching_class_type: ttype.into(),
            ..Default::default()
        };

        let c_req = mk("S1", "0809001", "必修", "专业基础", "TJKC");
        let c_ts = mk("S2", "ts01011002", "", "", "ALLKC");
        let c_nts = mk("Q1", "ts02011003", "通识教育非核心课", "", "ALLKC");
        let c_my = mk("Q2", "my01001", "选修", "艺术", "MYLKC");
        let c_sz = mk("Q3", "sz01001", "思政选择性必修课", "", "ALLKC");
        let c_nts_xg = mk("Q4", "9001001", "选修", "", "XGKC");
        let c_dup_sel = mk("S1", "0809001", "必修", "专业基础", "TJKC");

        assert_eq!(c_req.course_group(), CourseGroup::Required);
        assert_eq!(c_ts.course_group(), CourseGroup::Tongshi);
        assert_eq!(c_nts.course_group(), CourseGroup::NonTongshi);
        assert_eq!(c_my.course_group(), CourseGroup::Meiyu);
        assert_eq!(c_sz.course_group(), CourseGroup::Sizheng);
        assert_eq!(c_nts_xg.course_group(), CourseGroup::NonTongshi);

        let selected = vec![c_req, c_ts, c_dup_sel];
        let mut q_paused = GrabItem::new(c_nts_xg, GrabChannel::Auto);
        q_paused.enabled = false;
        let queue = vec![
            GrabItem::new(mk("S1", "0809001", "必修", "", "TJKC"), GrabChannel::Auto), // dup of selected
            GrabItem::new(c_nts, GrabChannel::Auto),
            GrabItem::new(c_my, GrabChannel::Auto),
            GrabItem::new(c_sz, GrabChannel::Auto),
            q_paused,
        ];

        let counts = count_course_groups(&selected, &queue);
        assert_eq!(counts[&CourseGroup::Required].selected, 1);
        assert_eq!(counts[&CourseGroup::Required].queue_enabled, 0);
        assert_eq!(counts[&CourseGroup::Tongshi].selected, 1);
        assert_eq!(counts[&CourseGroup::NonTongshi].queue_enabled, 1);
        assert_eq!(counts[&CourseGroup::NonTongshi].queue_paused, 1);
        assert_eq!(counts[&CourseGroup::Meiyu].queue_enabled, 1);
        assert_eq!(counts[&CourseGroup::Sizheng].queue_enabled, 1);
    }

    #[test]
    fn test_student_info_jlu_credit_parsing() {
        let v = serde_json::json!({
            "XH": "19260416",
            "XM": "陈佳豪",
            "YXMC": "电子科学与工程学院",
            "ZYMC": "电子信息类",
            "NJ": "2026",
            "ZXF": "58",
            "YXXF": "10.0",
            "ZXZXF": "2026-2027-1:48.0,2026-2027-2:52.5",
            "ZXYXXF": 10.0
        });
        let info = StudentInfo::from_jlu_json(&v);
        assert_eq!(info.grade, "2026");
        assert!((info.total_credits - 58.0).abs() < 1e-5);
        assert!((info.selected_credits - 10.0).abs() < 1e-5);
        assert!((info.required_selected_credits - 10.0).abs() < 1e-5);
        assert!((info.required_target_credits("2026-2027-2") - 52.5).abs() < 1e-5);
        assert!((info.required_target_credits("2026-2027-1") - 48.0).abs() < 1e-5);
        assert!((info.required_target_credits("unknown") - 52.5).abs() < 1e-5);

        let plain = StudentInfo {
            required_credits_raw: "45.5".into(),
            ..Default::default()
        };
        assert!((plain.required_target_credits("2026-2027-2") - 45.5).abs() < 1e-5);
    }
}
