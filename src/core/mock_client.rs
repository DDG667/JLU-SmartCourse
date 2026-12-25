//! Rich offline Demo/Sandbox API client simulating JLU course selection.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use chrono::Local;
use rand::Rng;
use serde_json::{json, Value};
use tokio::sync::Mutex;

use crate::core::api_client::{CourseApiClient, CourseQuery};
use crate::core::conflict_engine::detect_pair_conflict;
use crate::models::{AttemptResult, BatchInfo, Course, GrabChannel, StudentInfo};

fn bits(weeks: &[u8]) -> String {
    (1..=16)
        .map(|w| if weeks.contains(&w) { '1' } else { '0' })
        .collect()
}

fn sksj(weeks: &[u8], label: &str, (day, s, e): (u8, u8, u8), (loc, kcm, kxh, id): (&str, &str, &str, &str)) -> Value {
    json!({
        "SKZC": bits(weeks),
        "SKZCMC": label,
        "SKXQ": day.to_string(),
        "KSJC": s.to_string(),
        "JSJC": e.to_string(),
        "JXLDM_DISPLAY": loc,
        "KCM": kcm,
        "KXH": kxh,
        "teachingClassID": id,
    })
}

fn build_demo_catalog() -> Vec<Course> {
    let all: Vec<u8> = (1..=16).collect();
    let odd: Vec<u8> = all.iter().copied().filter(|w| w % 2 == 1).collect();
    let even: Vec<u8> = all.iter().copied().filter(|w| w % 2 == 0).collect();
    let w1_8: Vec<u8> = (1..=8).collect();
    let w9_16: Vec<u8> = (9..=16).collect();

    let rows = vec![
        // Already selected (4)
        json!({
            "JXBID":"DEMO_SEL_01","KCH":"0809001","KCM":"高等数学B(下)","KXH":"01","SKJS":"王明远",
            "XQ":"中心校区","XF":5.0,"KCXZ":"必修","KCLB":"数学基础","teachingClassType":"TJKC",
            "KRL":120,"YXRS":115,"SFYX":"1",
            "YPSJDD":"1-16周 星期一 第1-2节 逸夫楼A301, 1-16周 星期三 第3-4节 逸夫楼A301",
            "SKSJ":[
                sksj(&all,"1-16周",(1,1,2),("逸夫楼A301","高等数学B(下)","01","DEMO_SEL_01")),
                sksj(&all,"1-16周",(3,3,4),("逸夫楼A301","高等数学B(下)","01","DEMO_SEL_01")),
            ]
        }),
        json!({
            "JXBID":"DEMO_SEL_02","KCH":"0809002","KCM":"数据结构与算法","KXH":"02","SKJS":"李建国",
            "XQ":"中心校区","XF":4.0,"KCXZ":"必修","KCLB":"专业核心","teachingClassType":"TJKC",
            "KRL":90,"YXRS":88,"SFYX":"1",
            "YPSJDD":"1-16周 星期二 第3-4节 计算机楼B204, 1-16周 星期四 第1-2节 计算机楼B204",
            "SKSJ":[
                sksj(&all,"1-16周",(2,3,4),("计算机楼B204","数据结构与算法","02","DEMO_SEL_02")),
                sksj(&all,"1-16周",(4,1,2),("计算机楼B204","数据结构与算法","02","DEMO_SEL_02")),
            ]
        }),
        json!({
            "JXBID":"DEMO_SEL_03","KCH":"0502011","KCM":"大学英语IV","KXH":"08","SKJS":"张婉晴",
            "XQ":"中心校区","XF":2.0,"KCXZ":"必修","KCLB":"外语","teachingClassType":"TJKC",
            "KRL":60,"YXRS":55,"SFYX":"1",
            "YPSJDD":"1-16周 星期五 第1-2节 经信楼C201",
            "SKSJ":[sksj(&all,"1-16周",(5,1,2),("经信楼C201","大学英语IV","08","DEMO_SEL_03"))]
        }),
        json!({
            "JXBID":"DEMO_SEL_04","KCH":"0809015","KCM":"计算机组成原理实验","KXH":"01","SKJS":"赵宏达",
            "XQ":"中心校区","XF":1.5,"KCXZ":"限选","KCLB":"实验","teachingClassType":"TJKC",
            "KRL":40,"YXRS":39,"SFYX":"1",
            "YPSJDD":"1-16周(单) 星期三 第5-6节 计算机楼A405",
            "SKSJ":[sksj(&odd,"1-16周(单)",(3,5,6),("计算机楼A405","计算机组成原理实验","01","DEMO_SEL_04"))]
        }),
        // Server favorites (3) — assigned across JLU real categories
        json!({
            "JXBID":"DEMO_XG_01","KCH":"9001001","KCM":"人工智能导论与前沿","KXH":"01","SKJS":"陈志强",
            "XQ":"中心校区","XF":2.0,"KCXZ":"选修","KCLB":"通选课","teachingClassType":"TSJYHXKC",
            "KRL":100,"YXRS":94,"SFSC":"1",
            "YPSJDD":"1-16周 星期二 第5-6节 逸夫楼B102",
            "SKSJ":[sksj(&all,"1-16周",(2,5,6),("逸夫楼B102","人工智能导论与前沿","01","DEMO_XG_01"))]
        }),
        json!({
            "JXBID":"DEMO_XG_02","KCH":"9001002","KCM":"博弈论与策略思维","KXH":"01","SKJS":"孙博闻",
            "XQ":"中心校区","XF":2.0,"KCXZ":"选修","KCLB":"通选课","teachingClassType":"TSJYHXKC",
            "KRL":80,"YXRS":76,"SFSC":"1",
            "YPSJDD":"1-16周 星期二 第5-6节 经信楼D305",
            "SKSJ":[sksj(&all,"1-16周",(2,5,6),("经信楼D305","博弈论与策略思维","01","DEMO_XG_02"))]
        }),
        json!({
            "JXBID":"DEMO_XG_03","KCH":"9001003","KCM":"电影音乐鉴赏","KXH":"01","SKJS":"周韵",
            "XQ":"中心校区","XF":1.5,"KCXZ":"选修","KCLB":"艺术","teachingClassType":"MYLKC",
            "KRL":120,"YXRS":110,"SFSC":"1",
            "YPSJDD":"1-16周 星期一 第1-2节 第三教学楼201",
            "SKSJ":[sksj(&all,"1-16周",(1,1,2),("第三教学楼201","电影音乐鉴赏","01","DEMO_XG_03"))]
        }),
        // Extra catalog courses
        json!({
            "JXBID":"DEMO_XG_04","KCH":"9001004","KCM":"量子计算入门","KXH":"01","SKJS":"林致远",
            "XQ":"中心校区","XF":2.0,"KCXZ":"选修","KCLB":"自然科学","teachingClassType":"TSJYHXKC",
            "KRL":60,"YXRS":55,
            "YPSJDD":"2-16周(双) 星期三 第5-6节 理化楼A101",
            "SKSJ":[sksj(&even,"2-16周(双)",(3,5,6),("理化楼A101","量子计算入门","01","DEMO_XG_04"))]
        }),
        json!({
            "JXBID":"DEMO_XG_05","KCH":"9001005","KCM":"中国古典诗词赏析","KXH":"01","SKJS":"吴清雅",
            "XQ":"中心校区","XF":2.0,"KCXZ":"选修","KCLB":"人文社科","teachingClassType":"TSJYFHXKC",
            "KRL":100,"YXRS":100,
            "YPSJDD":"1-16周 星期四 第5-6节 东荣会议中心102",
            "SKSJ":[sksj(&all,"1-16周",(4,5,6),("东荣会议中心102","中国古典诗词赏析","01","DEMO_XG_05"))]
        }),
        json!({
            "JXBID":"DEMO_XG_06","KCH":"9001006","KCM":"心理健康与压力管理","KXH":"01","SKJS":"郭晓萌",
            "XQ":"中心校区","XF":1.0,"KCXZ":"选修","KCLB":"通选课","teachingClassType":"TSJYFHXKC",
            "KRL":90,"YXRS":72,
            "YPSJDD":"1-8周 星期四 第5-6节 经信楼A204",
            "SKSJ":[sksj(&w1_8,"1-8周",(4,5,6),("经信楼A204","心理健康与压力管理","01","DEMO_XG_06"))]
        }),
        json!({
            "JXBID":"DEMO_XG_07","KCH":"9001007","KCM":"摄影构图与后期艺术","KXH":"01","SKJS":"黄俊杰",
            "XQ":"南岭校区","XF":2.0,"KCXZ":"选修","KCLB":"艺术","teachingClassType":"MYLKC",
            "KRL":50,"YXRS":47,
            "YPSJDD":"1-16周 星期一 第9-10节 逸夫楼C108",
            "SKSJ":[sksj(&all,"1-16周",(1,9,10),("逸夫楼C108","摄影构图与后期艺术","01","DEMO_XG_07"))]
        }),
        json!({
            "JXBID":"DEMO_XG_08","KCH":"9001007","KCM":"摄影构图与后期艺术","KXH":"02","SKJS":"黄俊杰",
            "XQ":"中心校区","XF":2.0,"KCXZ":"选修","KCLB":"艺术","teachingClassType":"MYLKC",
            "KRL":50,"YXRS":42,
            "YPSJDD":"1-16周 星期五 第9-10节 经信楼B301",
            "SKSJ":[sksj(&all,"1-16周",(5,9,10),("经信楼B301","摄影构图与后期艺术","02","DEMO_XG_08"))]
        }),
        json!({
            "JXBID":"DEMO_XG_09","KCH":"9001009","KCM":"新时代中国特色社会主义专题","KXH":"01","SKJS":"郑泽宇",
            "XQ":"中心校区","XF":2.0,"KCXZ":"限选","KCLB":"思政","teachingClassType":"SZXZBXK",
            "KRL":80,"YXRS":68,
            "YPSJDD":"9-16周 星期四 第5-6节 经信楼C105",
            "SKSJ":[sksj(&w9_16,"9-16周",(4,5,6),("经信楼C105","新时代中国特色社会主义专题","01","DEMO_XG_09"))]
        }),
        json!({
            "JXBID":"DEMO_XG_10","KCH":"9001010","KCM":"创新创业实战工作坊","KXH":"01","SKJS":"刘天宇",
            "XQ":"中心校区","XF":2.0,"KCXZ":"选修","KCLB":"双创","teachingClassType":"XGKC",
            "KRL":60,"YXRS":50,
            "YPSJDD":"9-16周 星期二 第5-6节 创新创业中心203",
            "SKSJ":[sksj(&w9_16,"9-16周",(2,5,6),("创新创业中心203","创新创业实战工作坊","01","DEMO_XG_10"))]
        }),
        json!({
            "JXBID":"DEMO_TY_01","KCH":"0000101","KCM":"羽毛球(初级)","KXH":"03","SKJS":"韩冰",
            "XQ":"中心校区","XF":1.0,"KCXZ":"必修","KCLB":"体育","teachingClassType":"TYKC",
            "KRL":35,"YXRS":33,
            "YPSJDD":"1-16周 星期五 第5-6节 体育馆二楼",
            "SKSJ":[sksj(&all,"1-16周",(5,5,6),("体育馆二楼","羽毛球(初级)","03","DEMO_TY_01"))]
        }),
        json!({
            "JXBID":"DEMO_TY_02","KCH":"0000102","KCM":"网球(初级)","KXH":"01","SKJS":"马超",
            "XQ":"中心校区","XF":1.0,"KCXZ":"必修","KCLB":"体育","teachingClassType":"TYKC",
            "KRL":30,"YXRS":28,
            "YPSJDD":"1-16周 星期五 第5-6节 中心网球场",
            "SKSJ":[sksj(&all,"1-16周",(5,5,6),("中心网球场","网球(初级)","01","DEMO_TY_02"))]
        }),
        json!({
            "JXBID":"DEMO_TJ_01","KCH":"0809020","KCM":"数据库系统概论","KXH":"01","SKJS":"高文华",
            "XQ":"中心校区","XF":3.0,"KCXZ":"限选","KCLB":"专业选修","teachingClassType":"TJKC",
            "KRL":80,"YXRS":71,
            "YPSJDD":"1-16周 星期一 第5-6节 计算机楼B301",
            "SKSJ":[sksj(&all,"1-16周",(1,5,6),("计算机楼B301","数据库系统概论","01","DEMO_TJ_01"))]
        }),
        json!({
            "JXBID":"DEMO_ALL_01","KCH":"0809099","KCM":"机器学习工程实践","KXH":"01","SKJS":"沈逸凡",
            "XQ":"中心校区","XF":3.0,"KCXZ":"选修","KCLB":"前沿课程","teachingClassType":"ALLKC",
            "KRL":70,"YXRS":65,
            "YPSJDD":"1-16周 星期三 第9-10节 计算机楼A101",
            "SKSJ":[sksj(&all,"1-16周",(3,9,10),("计算机楼A101","机器学习工程实践","01","DEMO_ALL_01"))]
        }),
    ];

    rows.into_iter()
        .enumerate()
        .map(|(i, mut r)| {
            if let Some(obj) = r.as_object_mut() {
                let id = obj.get("JXBID").and_then(|v| v.as_str()).unwrap_or("");
                obj.insert("secretVal".into(), Value::String(format!("demo_sec_{id}_{i}")));
            }
            Course::from_jlu_json(&r, None, "")
        })
        .collect()
}

struct MockState {
    catalog: Vec<Course>,
    attempts: HashMap<String, u32>,
}

#[derive(Clone)]
pub struct MockCourseApiClient {
    pub student: StudentInfo,
    pub batches: Vec<BatchInfo>,
    latency_scale: f64,
    state: Arc<Mutex<MockState>>,
}

impl MockCourseApiClient {
    pub fn new(latency_scale: f64) -> Self {
        let now = Local::now();
        let batches = vec![
            BatchInfo {
                batch_id: "DEMO_BATCH_2026_2".into(),
                batch_name: "【模拟演练】2026-2027-2学期 老生正选选课".into(),
                begin_time: (now + chrono::Duration::seconds(10)).format("%Y-%m-%d %H:%M:%S").to_string(),
                end_time: (now + chrono::Duration::days(2)).format("%Y-%m-%d %H:%M:%S").to_string(),
                tactic_name: "可选可退".into(),
                type_code: "02".into(),
                type_name: "正选".into(),
                batch_type: "01".into(),
                need_confirm: false,
                is_confirmed: true,
                can_select: true,
                clazz_type_list: vec![
                    "TJKC".into(),
                    "ALLKC".into(),
                    "TSJYHXKC".into(),
                    "TSJYFHXKC".into(),
                    "MYLKC".into(),
                    "SZXZBXK".into(),
                    "TYKC".into(),
                    "XGKC".into(),
                ],
                custom_type_names: HashMap::new(),
                school_term: "2026-2027-2".into(),
                no_select_reason: String::new(),
            },
            BatchInfo {
                batch_id: "DEMO_BATCH_SCAVENGE".into(),
                batch_name: "【模拟演练】2026-2027-2学期 退补选捡漏".into(),
                begin_time: (now - chrono::Duration::hours(1)).format("%Y-%m-%d %H:%M:%S").to_string(),
                end_time: (now + chrono::Duration::days(5)).format("%Y-%m-%d %H:%M:%S").to_string(),
                tactic_name: "可选可退".into(),
                type_code: "03".into(),
                type_name: "退补选".into(),
                batch_type: "01".into(),
                need_confirm: false,
                is_confirmed: true,
                can_select: true,
                clazz_type_list: vec![
                    "TJKC".into(),
                    "ALLKC".into(),
                    "TSJYHXKC".into(),
                    "TSJYFHXKC".into(),
                    "MYLKC".into(),
                    "SZXZBXK".into(),
                    "TYKC".into(),
                    "XGKC".into(),
                ],
                custom_type_names: HashMap::new(),
                school_term: "2026-2027-2".into(),
                no_select_reason: String::new(),
            },
        ];
        Self {
            student: StudentInfo {
                student_id: "2024000101".into(),
                name: "演示同学".into(),
                college: "计算机科学与技术学院".into(),
                major: "计算机科学与技术".into(),
                grade: "2026".into(),
                campus_code: "01".into(),
                campus_name: "中心校区".into(),
                total_credits: 58.0,
                selected_credits: 12.5,
                required_selected_credits: 11.0,
                required_credits_raw: "2026-2027-2:52.5".into(),
            },
            batches,
            latency_scale: latency_scale.max(0.05),
            state: Arc::new(Mutex::new(MockState {
                catalog: build_demo_catalog(),
                attempts: HashMap::new(),
            })),
        }
    }
}

#[async_trait]
impl CourseApiClient for MockCourseApiClient {
    fn is_demo(&self) -> bool {
        true
    }

    async fn fetch_captcha(&self) -> Result<(String, String), String> {
        Ok(("demo".into(), String::new()))
    }

    async fn login(&self, _u: &str, _p: &str, _c: &str) -> Result<(StudentInfo, Vec<BatchInfo>), String> {
        tokio::time::sleep(Duration::from_millis((40.0 * self.latency_scale) as u64)).await;
        Ok((self.student.clone(), self.batches.clone()))
    }

    async fn login_with_token(&self, _t: &str, _c: &str) -> Result<(StudentInfo, Vec<BatchInfo>), String> {
        tokio::time::sleep(Duration::from_millis((40.0 * self.latency_scale) as u64)).await;
        Ok((self.student.clone(), self.batches.clone()))
    }

    async fn set_batch(&self, batch: &BatchInfo) -> Result<BatchInfo, String> {
        Ok(batch.clone())
    }

    async fn sync_server_time(&self) -> Result<f64, String> {
        Ok(18.0) // Simulate server 18ms ahead
    }

    async fn search_courses(&self, query: &CourseQuery<'_>) -> Result<(Vec<Course>, usize), String> {
        let teaching_class_type = query.teaching_class_type;
        let page = query.page;
        let page_size = query.page_size;
        let keyword = query.keyword;
        let campus = query.campus;
        let only_available = query.only_available;
        let only_no_conflict = query.only_no_conflict;
        tokio::time::sleep(Duration::from_millis((30.0 * self.latency_scale) as u64)).await;
        let st = self.state.lock().await;
        let selected: Vec<Course> = st.catalog.iter().filter(|c| c.is_selected).cloned().collect();
        let kw = keyword.trim().to_lowercase();

        let filtered: Vec<Course> = st
            .catalog
            .iter()
            .filter(|c| {
                if !matches!(teaching_class_type, "ALLKC" | "" | "SCKC")
                    && c.teaching_class_type != teaching_class_type
                {
                    return false;
                }
                if !campus.trim().is_empty() && c.campus != campus.trim() {
                    return false;
                }
                if !kw.is_empty() {
                    let hay = format!(
                        "{} {} {} {} {}",
                        c.course_name, c.course_code, c.teacher, c.schedule_text, c.course_category
                    )
                    .to_lowercase();
                    if !hay.contains(&kw) {
                        return false;
                    }
                }
                if only_available && c.is_full() {
                    return false;
                }
                if only_no_conflict
                    && !c.is_selected
                    && selected.iter().any(|s| detect_pair_conflict(c, s).is_some())
                {
                    return false;
                }
                true
            })
            .cloned()
            .collect();

        let total = filtered.len();
        let start = page.saturating_sub(1) * page_size;
        let end = (start + page_size).min(total);
        let slice = if start < total {
            filtered[start..end].to_vec()
        } else {
            Vec::new()
        };
        Ok((slice, total))
    }

    async fn get_selected_courses(&self) -> Result<Vec<Course>, String> {
        let st = self.state.lock().await;
        Ok(st.catalog.iter().filter(|c| c.is_selected).cloned().collect())
    }

    async fn get_server_favorites(&self) -> Result<Vec<Course>, String> {
        let st = self.state.lock().await;
        Ok(st.catalog.iter().filter(|c| c.is_favorited).cloned().collect())
    }

    async fn add_server_favorite(&self, course: &Course) -> Result<(bool, String), String> {
        let mut st = self.state.lock().await;
        let fav_count = st.catalog.iter().filter(|c| c.is_favorited).count();
        let Some(target) = st.catalog.iter_mut().find(|c| c.course_id == course.course_id) else {
            return Ok((false, "课程不存在".into()));
        };
        if !target.is_favorited && fav_count >= 5 {
            return Ok((false, "模拟提示：官网收藏已达上限（5门），请直接使用本地无限清单直选！".into()));
        }
        target.is_favorited = true;
        Ok((true, "已收藏到官网（模拟）".into()))
    }

    async fn remove_server_favorite(&self, course: &Course) -> Result<(bool, String), String> {
        let mut st = self.state.lock().await;
        if let Some(target) = st.catalog.iter_mut().find(|c| c.course_id == course.course_id) {
            target.is_favorited = false;
        }
        Ok((true, "已取消官网收藏（模拟）".into()))
    }

    async fn select_course_once(&self, course: &Course, _channel: GrabChannel, confirm: bool) -> AttemptResult {
        let ms = rand::thread_rng().gen_range(35.0..105.0) * self.latency_scale;
        tokio::time::sleep(Duration::from_millis(ms as u64)).await;

        let mut st = self.state.lock().await;
        let selected_snapshot: Vec<Course> = st.catalog.iter().filter(|c| c.is_selected).cloned().collect();
        let count = {
            let e = st.attempts.entry(course.course_id.clone()).or_insert(0);
            *e += 1;
            *e
        };
        let Some(target) = st.catalog.iter_mut().find(|c| c.course_id == course.course_id) else {
            return AttemptResult {
                status_code: Some(200),
                body: json!({"code": 500, "msg": "教学班无效"}).to_string(),
                error: None,
                retry_after_sec: None,
            };
        };

        if target.is_selected {
            return AttemptResult {
                status_code: Some(200),
                body: json!({"code": 200, "msg": "已在选课结果中"}).to_string(),
                error: None,
                retry_after_sec: None,
            };
        }

        for sel in &selected_snapshot {
            if sel.course_id != target.course_id {
                if let Some(d) = detect_pair_conflict(target, sel) {
                    return AttemptResult {
                        status_code: Some(200),
                        body: json!({"code": 500, "msg": format!("时间冲突：{}", d.summary())}).to_string(),
                        error: None,
                        retry_after_sec: None,
                    };
                }
            }
        }

        if target.is_full() {
            if count >= 4 {
                target.selected_count = (target.capacity - 1).max(0);
            } else {
                return AttemptResult {
                    status_code: Some(200),
                    body: json!({"code": 500, "msg": "课容量已满"}).to_string(),
                    error: None,
                    retry_after_sec: None,
                };
            }
        }

        if count == 1 && target.course_id == "DEMO_XG_04" && !confirm {
            return AttemptResult {
                status_code: Some(200),
                body: json!({"code": 301, "msg": "该课程含跨院系提示"}).to_string(),
                error: None,
                retry_after_sec: None,
            };
        }
        if count == 1 {
            return AttemptResult {
                status_code: Some(200),
                body: json!({"code": 500, "msg": "系统繁忙，请稍候"}).to_string(),
                error: None,
                retry_after_sec: None,
            };
        }

        target.is_selected = true;
        target.selected_count = if target.capacity > 0 {
            (target.selected_count + 1).min(target.capacity)
        } else {
            target.selected_count + 1
        };
        AttemptResult {
            status_code: Some(200),
            body: json!({"code": 200, "msg": "已进入选课队列并选课成功（模拟）"}).to_string(),
            error: None,
            retry_after_sec: None,
        }
    }

    async fn drop_course(&self, course: &Course) -> Result<(bool, String), String> {
        let mut st = self.state.lock().await;
        let Some(target) = st.catalog.iter_mut().find(|c| c.course_id == course.course_id) else {
            return Ok((false, "未找到课程".into()));
        };
        if !target.is_selected {
            return Ok((false, "未选该课程".into()));
        }
        target.is_selected = false;
        target.selected_count = (target.selected_count - 1).max(0);
        Ok((true, "退课成功（模拟）".into()))
    }

    async fn refresh_course_secrets(&self, courses: &[Course]) -> Result<HashMap<String, Course>, String> {
        let st = self.state.lock().await;
        let mut out = HashMap::new();
        for c in courses {
            if let Some(hit) = st.catalog.iter().find(|x| x.course_id == c.course_id) {
                out.insert(c.course_id.clone(), hit.clone());
            }
        }
        Ok(out)
    }

    async fn fetch_student_info(&self, _batch_id: &str) -> Result<Option<StudentInfo>, String> {
        let st = self.state.lock().await;
        let mut info = self.student.clone();
        info.selected_credits = st.catalog.iter().filter(|c| c.is_selected).map(|c| c.credits).sum();
        info.required_selected_credits = st
            .catalog
            .iter()
            .filter(|c| c.is_selected && c.course_group() == crate::models::CourseGroup::Required)
            .map(|c| c.credits)
            .sum();
        Ok(Some(info))
    }

    async fn check_alive(&self) -> bool {
        true
    }
}
