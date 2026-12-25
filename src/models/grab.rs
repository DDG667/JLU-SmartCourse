//! Grab engine, channel, conflict report, and solver plan models.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::models::course::Course;
use crate::models::schedule::OverlapInfo;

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
    Unverified,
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
            GrabState::Unverified => "待核验",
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

fn default_true() -> bool {
    true
}

fn default_max_concurrency() -> usize {
    2
}

fn default_lanes_per_course() -> usize {
    1
}

fn default_rush_interval_min_ms() -> u64 {
    250
}

fn default_rush_interval_max_ms() -> u64 {
    500
}

fn default_scavenge_interval_min_ms() -> u64 {
    800
}

fn default_scavenge_interval_max_ms() -> u64 {
    1500
}

fn default_unknown_response_limit() -> u32 {
    6
}

fn default_prelaunch_ms() -> u64 {
    120
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GrabConfig {
    #[serde(default)]
    pub mode: GrabMode,
    #[serde(default = "default_max_concurrency")]
    pub max_concurrency: usize,
    #[serde(default = "default_lanes_per_course")]
    pub lanes_per_course: usize,
    #[serde(default = "default_rush_interval_min_ms")]
    pub rush_interval_min_ms: u64,
    #[serde(default = "default_rush_interval_max_ms")]
    pub rush_interval_max_ms: u64,
    #[serde(default = "default_scavenge_interval_min_ms")]
    pub scavenge_interval_min_ms: u64,
    #[serde(default = "default_scavenge_interval_max_ms")]
    pub scavenge_interval_max_ms: u64,
    #[serde(default = "default_unknown_response_limit")]
    pub unknown_response_limit: u32,
    #[serde(default)]
    pub auto_confirm_301: bool,
    #[serde(default = "default_true")]
    pub conflict_aware_pruning: bool,
    #[serde(default = "default_true")]
    pub skip_selected_conflicts: bool,
    #[serde(default = "default_true")]
    pub verify_success_via_selected: bool,
    #[serde(default)]
    pub auto_promote_direct_to_favorite: bool,
    #[serde(default)]
    pub auto_unfavorite_enrolled_for_slot: bool,
    #[serde(default)]
    pub favorite_limit: Option<usize>,
    #[serde(default)]
    pub scheduled_start_ts: Option<f64>,
    #[serde(default)]
    pub server_offset_ms: f64,
    #[serde(default = "default_prelaunch_ms")]
    pub prelaunch_ms: u64,
}

impl Default for GrabConfig {
    fn default() -> Self {
        Self {
            mode: GrabMode::Rush,
            max_concurrency: default_max_concurrency(),
            lanes_per_course: default_lanes_per_course(),
            rush_interval_min_ms: default_rush_interval_min_ms(),
            rush_interval_max_ms: default_rush_interval_max_ms(),
            scavenge_interval_min_ms: default_scavenge_interval_min_ms(),
            scavenge_interval_max_ms: default_scavenge_interval_max_ms(),
            unknown_response_limit: default_unknown_response_limit(),
            auto_confirm_301: false,
            conflict_aware_pruning: true,
            skip_selected_conflicts: true,
            verify_success_via_selected: true,
            auto_promote_direct_to_favorite: false,
            auto_unfavorite_enrolled_for_slot: false,
            favorite_limit: None,
            scheduled_start_ts: None,
            server_offset_ms: 0.0,
            prelaunch_ms: default_prelaunch_ms(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct QueueConflictReport {
    pub edges: Vec<ConflictDetail>,
    pub groups: Vec<Vec<String>>,
    pub per_course: HashMap<String, CourseConflictSummary>,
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
