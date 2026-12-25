//! Course, batch, student profile, and JLU course-category models.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::core::schedule_parser::parse_course_schedule;
use crate::models::grab::GrabItem;
use crate::models::schedule::TimeSlot;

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

    /// Merge volatile server-side fields from a freshly fetched course record
    /// without discarding richer local metadata (code, credits, category, schedule).
    pub fn merge_fresh_from(&mut self, fresh: &Course) {
        if !fresh.secret_val.is_empty() {
            self.secret_val = fresh.secret_val.clone();
        }
        self.is_favorited = fresh.is_favorited;
        self.is_selected = fresh.is_selected;
        if fresh.capacity > 0 {
            self.capacity = fresh.capacity;
        }
        if fresh.capacity > 0 || fresh.selected_count > 0 {
            self.selected_count = fresh.selected_count;
        }
        self.has_test |= fresh.has_test;
        if !fresh.test_clazz_id.is_empty() {
            self.test_clazz_id = fresh.test_clazz_id.clone();
        }
        if !fresh.teaching_class_type.is_empty()
            && (fresh.teaching_class_type != "ALLKC" || self.teaching_class_type.is_empty())
        {
            self.teaching_class_type = fresh.teaching_class_type.clone();
        }
        if self.time_slots.is_empty() && !fresh.time_slots.is_empty() {
            self.time_slots = fresh.time_slots.clone();
        }
        if self.schedule_text.is_empty() && !fresh.schedule_text.is_empty() {
            self.schedule_text = fresh.schedule_text.clone();
        }
        if self.course_code.is_empty() && !fresh.course_code.is_empty() {
            self.course_code = fresh.course_code.clone();
        }
        if self.credits <= 0.0 && fresh.credits > 0.0 {
            self.credits = fresh.credits;
        }
        if self.course_category.is_empty() && !fresh.course_category.is_empty() {
            self.course_category = fresh.course_category.clone();
        }
        if self.course_nature.is_empty() && !fresh.course_nature.is_empty() {
            self.course_nature = fresh.course_nature.clone();
        }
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
                    if !v.is_null() && !val_to_str(Some(v)).is_empty() {
                        return Some(v);
                    }
                }
            }
            if let Some(p) = parent {
                for k in keys {
                    if let Some(v) = p.get(*k) {
                        if !v.is_null() && !val_to_str(Some(v)).is_empty() {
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
    #[serde(default)]
    pub batch_type: String,
    #[serde(default)]
    pub need_confirm: bool,
    #[serde(default)]
    pub is_confirmed: bool,
    pub no_select_reason: String,
    pub can_select: bool,
    pub clazz_type_list: Vec<String>,
    #[serde(default)]
    pub custom_type_names: HashMap<String, String>,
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
            batch_type: val_to_str(data.get("batchType")),
            need_confirm: val_to_str(data.get("needConfirm")) == "1",
            is_confirmed: val_to_str(data.get("isConfirmed")) == "1",
            no_select_reason: val_to_str(data.get("noSelectReason")),
            can_select: val_to_str(data.get("canSelect")) != "0",
            clazz_type_list: clazz_types,
            custom_type_names: HashMap::new(),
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
) -> HashMap<CourseGroup, CourseGroupCounts> {
    let mut counts: HashMap<CourseGroup, CourseGroupCounts> = HashMap::new();
    let mut selected_ids: HashSet<&str> = HashSet::new();
    for c in selected {
        if selected_ids.insert(c.course_id.as_str()) {
            counts.entry(c.course_group()).or_default().selected += 1;
        }
    }
    let mut seen_queue: HashSet<&str> = HashSet::new();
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
