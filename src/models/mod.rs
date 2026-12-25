//! Core data models for JLU SmartCourse (re-exported from focused submodules).

mod course;
mod grab;
mod schedule;

pub use course::*;
pub use grab::*;
pub use schedule::*;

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
            GrabItem::new(mk("S1", "0809001", "必修", "", "TJKC"), GrabChannel::Auto),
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
