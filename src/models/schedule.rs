//! Schedule, day-of-week, and week-bitmask data models.

use serde::{Deserialize, Serialize};

pub const DAY_NAMES: [&str; 8] = [
    "", "星期一", "星期二", "星期三", "星期四", "星期五", "星期六", "星期日",
];

pub const DAY_SHORT: [&str; 8] = ["", "周一", "周二", "周三", "周四", "周五", "周六", "周日"];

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
