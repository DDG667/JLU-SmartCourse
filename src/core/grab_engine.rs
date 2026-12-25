//! Native Tokio high-concurrency multi-lane grab engine with dynamic conflict pruning.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rand::Rng;
use tokio::sync::{Mutex, Notify, Semaphore};

use crate::core::api_client::CourseApiClient;
use crate::core::conflict_engine::detect_pair_conflict;
use crate::core::response_classifier::{classify_attempt, ResponseDecision};
use crate::models::{Course, GrabConfig, GrabItem, GrabMode, GrabSnapshot, GrabState};

#[derive(Debug, Clone)]
pub enum GrabEvent {
    Snapshot(GrabSnapshot),
    Log(String),
    Countdown(f64),
    SessionExpired,
    Finished(Vec<GrabSnapshot>),
}

pub struct GrabHandle {
    stop_flag: Arc<AtomicBool>,
    stop_notify: Arc<Notify>,
    live_mode: Arc<AtomicU8>,
}

impl GrabHandle {
    pub fn stop(&self) {
        self.stop_flag.store(true, Ordering::SeqCst);
        self.stop_notify.notify_waiters();
    }

    pub fn is_stopped(&self) -> bool {
        self.stop_flag.load(Ordering::Relaxed)
    }

    pub fn set_mode(&self, mode: GrabMode) {
        self.live_mode.store(mode.as_u8(), Ordering::SeqCst);
    }
}

fn now_epoch_sec() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

async fn sleep_or_cancel(dur: Duration, flag: &AtomicBool, notify: &Notify) -> bool {
    if flag.load(Ordering::Relaxed) {
        return true;
    }
    tokio::select! {
        _ = tokio::time::sleep(dur) => flag.load(Ordering::Relaxed),
        _ = notify.notified() => true,
    }
}

pub struct ConcurrentGrabEngine;

impl ConcurrentGrabEngine {
    pub fn spawn(
        client: Arc<dyn CourseApiClient>,
        config: GrabConfig,
        items: Vec<GrabItem>,
        selected_courses: Vec<Course>,
        emit: impl Fn(GrabEvent) + Send + Sync + 'static,
    ) -> GrabHandle {
        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_notify = Arc::new(Notify::new());
        let live_mode = Arc::new(AtomicU8::new(config.mode.as_u8()));

        let handle = GrabHandle {
            stop_flag: stop_flag.clone(),
            stop_notify: stop_notify.clone(),
            live_mode: live_mode.clone(),
        };

        let emit = Arc::new(emit);
        tokio::spawn(async move {
            let results = run_inner(
                client,
                config,
                items,
                selected_courses,
                stop_flag,
                stop_notify,
                live_mode,
                emit.clone(),
            )
            .await;
            emit(GrabEvent::Finished(results));
        });

        handle
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_inner(
    client: Arc<dyn CourseApiClient>,
    config: GrabConfig,
    items: Vec<GrabItem>,
    selected_courses: Vec<Course>,
    stop_flag: Arc<AtomicBool>,
    stop_notify: Arc<Notify>,
    live_mode: Arc<AtomicU8>,
    emit: Arc<dyn Fn(GrabEvent) + Send + Sync>,
) -> Vec<GrabSnapshot> {
    let run_start = Instant::now();
    let version = Arc::new(AtomicU64::new(0));

    let emit_snap = {
        let emit = emit.clone();
        let version = version.clone();
        move |item: &GrabItem, state: GrabState, attempts: u32, start: Instant, msg: String| -> GrabSnapshot {
            let v = version.fetch_add(1, Ordering::Relaxed) + 1;
            let snap = GrabSnapshot {
                course_id: item.course.course_id.clone(),
                course_name: item.course.display_name(),
                priority: item.priority,
                channel: item.channel,
                state,
                attempts,
                elapsed_sec: start.elapsed().as_secs_f64(),
                message: msg,
                version: v,
            };
            emit(GrabEvent::Snapshot(snap.clone()));
            snap
        }
    };

    let mut active_items: Vec<GrabItem> = items.into_iter().filter(|it| it.enabled).collect();
    active_items.sort_by(|a, b| b.priority.cmp(&a.priority).then_with(|| a.course.course_id.cmp(&b.course.course_id)));

    if active_items.is_empty() {
        emit(GrabEvent::Log("没有已启用的抢课任务。".into()));
        return Vec::new();
    }

    let final_snaps: Arc<Mutex<HashMap<String, GrabSnapshot>>> = Arc::new(Mutex::new(HashMap::new()));
    for it in &active_items {
        let msg = if config.scheduled_start_ts.is_some() {
            "等待定时开抢…"
        } else {
            "准备就绪"
        };
        let s = emit_snap(it, GrabState::Waiting, 0, run_start, msg.into());
        final_snaps.lock().await.insert(it.course.course_id.clone(), s);
    }

    // Scheduled countdown phase
    if let Some(target_ts) = config.scheduled_start_ts {
        let offset_sec = config.server_offset_ms / 1000.0;
        let wake_target = target_ts - (config.prelaunch_ms as f64 / 1000.0);
        emit(GrabEvent::Log(format!(
            "已启用定时准点开抢（服务器时钟偏移 {:+.0}ms，提前 {}ms 发射）",
            config.server_offset_ms, config.prelaunch_ms
        )));
        loop {
            if stop_flag.load(Ordering::Relaxed) {
                let mut out = Vec::new();
                for it in &active_items {
                    let s = emit_snap(it, GrabState::Cancelled, 0, run_start, "倒计时期间已停止".into());
                    out.push(s);
                }
                return out;
            }
            let server_now = now_epoch_sec() + offset_sec;
            let remaining = wake_target - server_now;
            let display_rem = (target_ts - server_now).max(0.0);
            emit(GrabEvent::Countdown(display_rem));
            if remaining <= 0.0 {
                emit(GrabEvent::Log("倒计时结束，并发抢课引擎立即开火！".into()));
                break;
            }
            let wait_s = remaining.min(if remaining < 2.0 { 0.05 } else { 0.25 });
            if sleep_or_cancel(Duration::from_secs_f64(wait_s), &stop_flag, &stop_notify).await {
                let mut out = Vec::new();
                for it in &active_items {
                    let s = emit_snap(it, GrabState::Cancelled, 0, run_start, "倒计时期间已停止".into());
                    out.push(s);
                }
                return out;
            }
        }
    }

    // Pre-filter already-selected conflicts
    let mut to_launch = Vec::new();
    for it in active_items {
        if config.skip_selected_conflicts {
            let mut hit_reason = None;
            for sel in &selected_courses {
                if sel.course_id == it.course.course_id {
                    hit_reason = Some(("已在选课结果中".to_string(), true));
                    break;
                }
                if let Some(d) = detect_pair_conflict(&it.course, sel) {
                    hit_reason = Some((format!("与已选{}", d.summary()), false));
                    break;
                }
            }
            if let Some((reason, already_sel)) = hit_reason {
                let st = if already_sel { GrabState::Succeeded } else { GrabState::SkippedConflict };
                let s = emit_snap(&it, st, 0, run_start, reason.clone());
                final_snaps.lock().await.insert(it.course.course_id.clone(), s);
                if !already_sel {
                    emit(GrabEvent::Log(format!("自动跳过《{}》：{reason}", it.course.display_name())));
                }
                continue;
            }
        }
        to_launch.push(it);
    }

    if to_launch.is_empty() {
        emit(GrabEvent::Log("所有启用课程均已选上或与已选冲突，任务结束。".into()));
        return final_snaps.lock().await.values().cloned().collect();
    }

    let concurrency = config.max_concurrency.max(1);
    let lanes = config.lanes_per_course.clamp(1, 3);
    let semaphore = Arc::new(Semaphore::new(concurrency));
    let done_set: Arc<Mutex<HashSet<String>>> = Arc::new(Mutex::new(HashSet::new()));
    let session_expired = Arc::new(AtomicBool::new(false));
    let all_items = Arc::new(to_launch);

    let cancel_flags: Arc<HashMap<String, (Arc<AtomicBool>, Arc<Notify>)>> = Arc::new(
        all_items
            .iter()
            .map(|it| {
                (
                    it.course.course_id.clone(),
                    (Arc::new(AtomicBool::new(false)), Arc::new(Notify::new())),
                )
            })
            .collect(),
    );
    let attempts_map: Arc<HashMap<String, Arc<AtomicU32>>> = Arc::new(
        all_items
            .iter()
            .map(|it| (it.course.course_id.clone(), Arc::new(AtomicU32::new(0))))
            .collect(),
    );

    emit(GrabEvent::Log(format!(
        "启动并发抢课：{} 门课程，全局并发 {concurrency}，每课通道 {lanes}，模式 {}",
        all_items.len(),
        GrabMode::from_u8(live_mode.load(Ordering::Relaxed)).label()
    )));

    let mut course_handles = Vec::with_capacity(all_items.len());
    for item in all_items.iter().cloned() {
        let client = client.clone();
        let config = config.clone();
        let stop_flag = stop_flag.clone();
        let stop_notify = stop_notify.clone();
        let live_mode = live_mode.clone();
        let emit = emit.clone();
        let version = version.clone();
        let semaphore = semaphore.clone();
        let done_set = done_set.clone();
        let final_snaps = final_snaps.clone();
        let cancel_flags = cancel_flags.clone();
        let attempts_map = attempts_map.clone();
        let all_items = all_items.clone();
        let session_expired = session_expired.clone();

        course_handles.push(tokio::spawn(async move {
            let cid = item.course.course_id.clone();
            let (course_flag, course_notify) = cancel_flags.get(&cid).unwrap().clone();
            let attempt_counter = attempts_map.get(&cid).unwrap().clone();
            let course_start = Instant::now();

            let emit_local = {
                let emit = emit.clone();
                let version = version.clone();
                move |it: &GrabItem, state: GrabState, attempts: u32, start: Instant, msg: String| -> GrabSnapshot {
                    let v = version.fetch_add(1, Ordering::Relaxed) + 1;
                    let snap = GrabSnapshot {
                        course_id: it.course.course_id.clone(),
                        course_name: it.course.display_name(),
                        priority: it.priority,
                        channel: it.channel,
                        state,
                        attempts,
                        elapsed_sec: start.elapsed().as_secs_f64(),
                        message: msg,
                        version: v,
                    };
                    emit(GrabEvent::Snapshot(snap.clone()));
                    snap
                }
            };

            let finalize = |state: GrabState, msg: String| {
                let done_set = done_set.clone();
                let final_snaps = final_snaps.clone();
                let course_flag = course_flag.clone();
                let course_notify = course_notify.clone();
                let attempt_counter = attempt_counter.clone();
                let item = item.clone();
                let all_items = all_items.clone();
                let cancel_flags = cancel_flags.clone();
                let attempts_map = attempts_map.clone();
                let emit = emit.clone();
                let emit_local = emit_local.clone();
                let cid = cid.clone();
                let prune_enabled = config.conflict_aware_pruning;
                async move {
                    let mut done = done_set.lock().await;
                    if !done.insert(cid.clone()) {
                        return;
                    }
                    course_flag.store(true, Ordering::SeqCst);
                    course_notify.notify_waiters();
                    let s = emit_local(&item, state, attempt_counter.load(Ordering::Relaxed), course_start, msg.clone());
                    final_snaps.lock().await.insert(cid.clone(), s);

                    if state == GrabState::Succeeded {
                        emit(GrabEvent::Log(format!("✔ 抢课成功：《{}》（{msg}）", item.course.display_name())));
                        if prune_enabled {
                            for other in all_items.iter() {
                                let ocid = &other.course.course_id;
                                if ocid == &cid || done.contains(ocid) || !other.skip_on_conflict {
                                    continue;
                                }
                                if let Some(d) = detect_pair_conflict(&other.course, &item.course) {
                                    done.insert(ocid.clone());
                                    if let Some((of, on)) = cancel_flags.get(ocid) {
                                        of.store(true, Ordering::SeqCst);
                                        on.notify_waiters();
                                    }
                                    let oa = attempts_map.get(ocid).map(|a| a.load(Ordering::Relaxed)).unwrap_or(0);
                                    let reason = format!("动态剪枝：已抢到《{}》({})", item.course.display_name(), d.summary());
                                    let os = emit_local(other, GrabState::SkippedConflict, oa, course_start, reason.clone());
                                    final_snaps.lock().await.insert(ocid.clone(), os);
                                    emit(GrabEvent::Log(format!("⇄ 自动跳过冲突备选《{}》：{reason}", other.course.display_name())));
                                }
                            }
                        }
                    }
                }
            };

            let confirm_pending = Arc::new(AtomicBool::new(false));
            let unknown_state = Arc::new(Mutex::new((String::new(), 0u32)));
            let mut lane_tasks = Vec::with_capacity(lanes);

            for lane_idx in 0..lanes {
                let client = client.clone();
                let config = config.clone();
                let stop_flag = stop_flag.clone();
                let stop_notify = stop_notify.clone();
                let course_flag = course_flag.clone();
                let course_notify = course_notify.clone();
                let live_mode = live_mode.clone();
                let semaphore = semaphore.clone();
                let attempt_counter = attempt_counter.clone();
                let confirm_pending = confirm_pending.clone();
                let unknown_state = unknown_state.clone();
                let emit = emit.clone();
                let emit_local = emit_local.clone();
                let done_set = done_set.clone();
                let final_snaps = final_snaps.clone();
                let all_items = all_items.clone();
                let cancel_flags = cancel_flags.clone();
                let attempts_map = attempts_map.clone();
                let session_expired = session_expired.clone();
                let item = item.clone();
                let cid = cid.clone();

                lane_tasks.push(tokio::spawn(async move {
                    if lane_idx > 0 {
                        let stagger = Duration::from_millis((15 * lane_idx) as u64);
                        tokio::select! {
                            _ = tokio::time::sleep(stagger) => {}
                            _ = course_notify.notified() => return,
                            _ = stop_notify.notified() => return,
                        }
                    }

                    let mut retry_num: u32 = 0;
                    loop {
                        if stop_flag.load(Ordering::Relaxed) || course_flag.load(Ordering::Relaxed) {
                            return;
                        }

                        let permit = tokio::select! {
                            p = semaphore.clone().acquire_owned() => match p {
                                Ok(p) => p,
                                Err(_) => return,
                            },
                            _ = course_notify.notified() => return,
                            _ = stop_notify.notified() => return,
                        };

                        if stop_flag.load(Ordering::Relaxed) || course_flag.load(Ordering::Relaxed) {
                            drop(permit);
                            return;
                        }

                        let use_confirm = confirm_pending.swap(false, Ordering::SeqCst);
                        let cur_attempts = attempt_counter.fetch_add(1, Ordering::SeqCst) + 1;
                        emit_local(
                            &item,
                            GrabState::Racing,
                            cur_attempts,
                            course_start,
                            if use_confirm { "二次确认提交中…" } else { "正在尝试抢课…" }.into(),
                        );

                        let attempt = client
                            .select_course_once(&item.course, item.channel, use_confirm)
                            .await;
                        drop(permit);

                        if stop_flag.load(Ordering::Relaxed) || course_flag.load(Ordering::Relaxed) {
                            return;
                        }

                        let cur_mode = GrabMode::from_u8(live_mode.load(Ordering::Relaxed));
                        let cls = classify_attempt(&attempt, cur_mode);

                        let do_finalize = |st: GrabState, msg: String| {
                            let done_set = done_set.clone();
                            let final_snaps = final_snaps.clone();
                            let course_flag = course_flag.clone();
                            let course_notify = course_notify.clone();
                            let attempt_counter = attempt_counter.clone();
                            let item = item.clone();
                            let all_items = all_items.clone();
                            let cancel_flags = cancel_flags.clone();
                            let attempts_map = attempts_map.clone();
                            let emit = emit.clone();
                            let emit_local = emit_local.clone();
                            let cid = cid.clone();
                            let prune_enabled = config.conflict_aware_pruning;
                            async move {
                                let mut done = done_set.lock().await;
                                if !done.insert(cid.clone()) {
                                    return;
                                }
                                course_flag.store(true, Ordering::SeqCst);
                                course_notify.notify_waiters();
                                let s = emit_local(&item, st, attempt_counter.load(Ordering::Relaxed), course_start, msg.clone());
                                final_snaps.lock().await.insert(cid.clone(), s);

                                if st == GrabState::Succeeded {
                                    emit(GrabEvent::Log(format!("✔ 抢课成功：《{}》（{msg}）", item.course.display_name())));
                                    if prune_enabled {
                                        for other in all_items.iter() {
                                            let ocid = &other.course.course_id;
                                            if ocid == &cid || done.contains(ocid) || !other.skip_on_conflict {
                                                continue;
                                            }
                                            if let Some(d) = detect_pair_conflict(&other.course, &item.course) {
                                                done.insert(ocid.clone());
                                                if let Some((of, on)) = cancel_flags.get(ocid) {
                                                    of.store(true, Ordering::SeqCst);
                                                    on.notify_waiters();
                                                }
                                                let oa = attempts_map.get(ocid).map(|a| a.load(Ordering::Relaxed)).unwrap_or(0);
                                                let reason = format!("动态剪枝：已抢到《{}》({})", item.course.display_name(), d.summary());
                                                let os = emit_local(other, GrabState::SkippedConflict, oa, course_start, reason.clone());
                                                final_snaps.lock().await.insert(ocid.clone(), os);
                                                emit(GrabEvent::Log(format!("⇄ 自动跳过冲突备选《{}》：{reason}", other.course.display_name())));
                                            }
                                        }
                                    }
                                }
                            }
                        };

                        let wait_dur = match cls.decision {
                            ResponseDecision::Success => {
                                do_finalize(GrabState::Succeeded, cls.reason).await;
                                return;
                            }
                            ResponseDecision::NeedConfirm => {
                                if config.auto_confirm_301 && !use_confirm {
                                    confirm_pending.store(true, Ordering::SeqCst);
                                    emit(GrabEvent::Log(format!(
                                        "《{}》触发 301 确认提示（{}），自动带 isConfirm=1 重试",
                                        item.course.display_name(),
                                        cls.reason
                                    )));
                                    Duration::from_millis(20)
                                } else {
                                    do_finalize(GrabState::Failed, format!("需手动确认: {}", cls.reason)).await;
                                    return;
                                }
                            }
                            ResponseDecision::SessionExpired => {
                                do_finalize(GrabState::Failed, cls.reason).await;
                                if !session_expired.swap(true, Ordering::SeqCst) {
                                    emit(GrabEvent::Log("⚠ 检测到登录态失效，已停止所有抢课任务。".into()));
                                    stop_flag.store(true, Ordering::SeqCst);
                                    stop_notify.notify_waiters();
                                    emit(GrabEvent::SessionExpired);
                                }
                                return;
                            }
                            ResponseDecision::TerminalFailure => {
                                emit(GrabEvent::Log(format!("✖ 《{}》停止：{}", item.course.display_name(), cls.reason)));
                                do_finalize(GrabState::Failed, cls.reason).await;
                                return;
                            }
                            ResponseDecision::RateLimited | ResponseDecision::Retry => {
                                if cls.is_unknown {
                                    let mut unk = unknown_state.lock().await;
                                    if unk.0 == cls.reason {
                                        unk.1 += 1;
                                    } else {
                                        unk.0 = cls.reason.clone();
                                        unk.1 = 1;
                                    }
                                    let cnt = unk.1;
                                    drop(unk);
                                    if cnt >= config.unknown_response_limit {
                                        do_finalize(GrabState::Failed, format!("连续未知响应({cnt}次): {}", cls.reason)).await;
                                        return;
                                    }
                                } else {
                                    let mut unk = unknown_state.lock().await;
                                    unk.0.clear();
                                    unk.1 = 0;
                                }

                                retry_num += 1;
                                let (dur, next_st) = if cls.decision == ResponseDecision::RateLimited {
                                    let secs = cls.retry_after_sec.map(|s| s.min(5.0)).unwrap_or_else(|| {
                                        (0.25 * 2f64.powi((retry_num.saturating_sub(1)).min(3) as i32)).min(2.0)
                                    });
                                    (Duration::from_secs_f64(secs), GrabState::BackingOff)
                                } else {
                                    let (lo, hi) = if cur_mode == GrabMode::Scavenge {
                                        (config.scavenge_interval_min_ms, config.scavenge_interval_max_ms.max(config.scavenge_interval_min_ms))
                                    } else {
                                        (config.rush_interval_min_ms, config.rush_interval_max_ms.max(config.rush_interval_min_ms))
                                    };
                                    let ms = if lo == hi { lo } else { rand::thread_rng().gen_range(lo..=hi) };
                                    let st = if attempt.error.is_some() { GrabState::BackingOff } else { GrabState::Racing };
                                    (Duration::from_millis(ms), st)
                                };
                                emit_local(&item, next_st, cur_attempts, course_start, cls.reason);
                                dur
                            }
                        };

                        tokio::select! {
                            _ = tokio::time::sleep(wait_dur) => {}
                            _ = course_notify.notified() => return,
                            _ = stop_notify.notified() => return,
                        }
                    }
                }));
            }

            for t in lane_tasks {
                let _ = t.await;
            }

            if !done_set.lock().await.contains(&cid) {
                finalize(GrabState::Cancelled, "已停止".into()).await;
            }
        }));
    }

    for h in course_handles {
        let _ = h.await;
    }

    let results: Vec<GrabSnapshot> = final_snaps.lock().await.values().cloned().collect();
    let ok = results.iter().filter(|r| r.state == GrabState::Succeeded).count();
    let skip = results.iter().filter(|r| r.state == GrabState::SkippedConflict).count();
    let fail = results.iter().filter(|r| r.state == GrabState::Failed).count();
    let cancel = results.iter().filter(|r| r.state == GrabState::Cancelled).count();
    emit(GrabEvent::Log(format!(
        "本次抢课结束：成功 {ok} | 冲突跳过 {skip} | 失败 {fail} | 停止 {cancel}"
    )));
    results
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{AttemptResult, BatchInfo, GrabChannel, StudentInfo, TimeSlot};
    use async_trait::async_trait;
    use serde_json::json;

    struct ScriptedClient<F>(F);

    #[async_trait]
    impl<F> CourseApiClient for ScriptedClient<F>
    where
        F: Fn(&Course, bool) -> std::pin::Pin<Box<dyn std::future::Future<Output = AttemptResult> + Send>>
            + Send
            + Sync,
    {
        async fn fetch_captcha(&self) -> Result<(String, String), String> { Ok(("".into(), "".into())) }
        async fn login(&self, _: &str, _: &str, _: &str) -> Result<(StudentInfo, Vec<BatchInfo>), String> { unimplemented!() }
        async fn login_with_token(&self, _: &str, _: &str) -> Result<(StudentInfo, Vec<BatchInfo>), String> { unimplemented!() }
        async fn set_batch(&self, b: &BatchInfo) -> Result<BatchInfo, String> { Ok(b.clone()) }
        async fn sync_server_time(&self) -> Result<f64, String> { Ok(0.0) }
        async fn search_courses(&self, _: &str, _: usize, _: usize, _: &str, _: &str, _: bool, _: bool) -> Result<(Vec<Course>, usize), String> { Ok((vec![], 0)) }
        async fn get_selected_courses(&self) -> Result<Vec<Course>, String> { Ok(vec![]) }
        async fn get_server_favorites(&self) -> Result<Vec<Course>, String> { Ok(vec![]) }
        async fn add_server_favorite(&self, _: &Course) -> Result<(bool, String), String> { Ok((true, "".into())) }
        async fn remove_server_favorite(&self, _: &Course) -> Result<(bool, String), String> { Ok((true, "".into())) }
        async fn select_course_once(&self, c: &Course, _: GrabChannel, confirm: bool) -> AttemptResult { (self.0)(c, confirm).await }
        async fn drop_course(&self, _: &Course) -> Result<(bool, String), String> { Ok((true, "".into())) }
        async fn refresh_course_secrets(&self, _: &[Course]) -> Result<HashMap<String, Course>, String> { Ok(HashMap::new()) }
        async fn check_alive(&self) -> bool { true }
    }

    fn slot(day: u8, s: u8, e: u8) -> TimeSlot {
        TimeSlot { week_mask: (1u64 << 16) - 1, week_text: "1-16周".into(), day_of_week: day, start_section: s, end_section: e, location: "".into() }
    }

    #[tokio::test]
    async fn test_dynamic_pruning_and_301_scavenge() {
        let full_cnt = Arc::new(AtomicU32::new(0));
        let fc = full_cnt.clone();
        let client = Arc::new(ScriptedClient(move |c: &Course, confirm: bool| {
            let id = c.course_id.clone();
            let fc = fc.clone();
            Box::pin(async move {
                match id.as_str() {
                    "HIGH" => {
                        tokio::time::sleep(Duration::from_millis(15)).await;
                        AttemptResult { status_code: Some(200), body: json!({"code":200,"msg":"ok"}).to_string(), error: None, retry_after_sec: None }
                    }
                    "LOW" => {
                        tokio::time::sleep(Duration::from_millis(150)).await;
                        AttemptResult { status_code: Some(200), body: json!({"code":200,"msg":"late"}).to_string(), error: None, retry_after_sec: None }
                    }
                    "NEED301" => {
                        if !confirm {
                            AttemptResult { status_code: Some(200), body: json!({"code":301,"msg":"confirm"}).to_string(), error: None, retry_after_sec: None }
                        } else {
                            AttemptResult { status_code: Some(200), body: json!({"code":200,"msg":"ok301"}).to_string(), error: None, retry_after_sec: None }
                        }
                    }
                    _ => {
                        let n = fc.fetch_add(1, Ordering::SeqCst) + 1;
                        if n < 3 {
                            AttemptResult { status_code: Some(200), body: json!({"code":500,"msg":"课容量已满"}).to_string(), error: None, retry_after_sec: None }
                        } else {
                            AttemptResult { status_code: Some(200), body: json!({"code":200,"msg":"scavenged"}).to_string(), error: None, retry_after_sec: None }
                        }
                    }
                }
            }) as std::pin::Pin<Box<dyn std::future::Future<Output = AttemptResult> + Send>>
        }));

        let mut high = GrabItem::new(Course { course_id: "HIGH".into(), course_name: "High".into(), time_slots: vec![slot(2, 5, 6)], ..Default::default() }, GrabChannel::Direct);
        high.priority = 100;
        let mut low = GrabItem::new(Course { course_id: "LOW".into(), course_name: "Low".into(), time_slots: vec![slot(2, 5, 6)], ..Default::default() }, GrabChannel::Direct);
        low.priority = 50;
        let c301 = GrabItem::new(Course { course_id: "NEED301".into(), course_name: "C301".into(), time_slots: vec![slot(1, 5, 6)], ..Default::default() }, GrabChannel::Direct);
        let cfull = GrabItem::new(Course { course_id: "FULL".into(), course_name: "Full".into(), time_slots: vec![slot(4, 5, 6)], ..Default::default() }, GrabChannel::Direct);

        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let cfg = GrabConfig {
            mode: GrabMode::Scavenge,
            max_concurrency: 6,
            lanes_per_course: 1,
            scavenge_interval_min_ms: 15,
            scavenge_interval_max_ms: 25,
            auto_confirm_301: true,
            conflict_aware_pruning: true,
            ..Default::default()
        };
        let _h = ConcurrentGrabEngine::spawn(client, cfg, vec![high, low, c301, cfull], vec![], move |ev| {
            let _ = tx.send(ev);
        });

        let mut finished = None;
        while let Some(ev) = rx.recv().await {
            if let GrabEvent::Finished(res) = ev {
                finished = Some(res);
                break;
            }
        }
        let snaps = finished.unwrap();
        let map: HashMap<String, GrabState> = snaps.into_iter().map(|s| (s.course_id, s.state)).collect();
        assert_eq!(map.get("HIGH"), Some(&GrabState::Succeeded));
        assert_eq!(map.get("NEED301"), Some(&GrabState::Succeeded));
        assert_eq!(map.get("FULL"), Some(&GrabState::Succeeded));
        assert_eq!(map.get("LOW"), Some(&GrabState::SkippedConflict));
    }

    #[tokio::test]
    async fn test_scheduled_cancel() {
        let client = Arc::new(ScriptedClient(|_: &Course, _: bool| {
            Box::pin(async { AttemptResult { status_code: Some(200), body: json!({"code":200,"msg":"ok"}).to_string(), error: None, retry_after_sec: None } }) as std::pin::Pin<Box<dyn std::future::Future<Output = AttemptResult> + Send>>
        }));
        let it = GrabItem::new(Course { course_id: "T".into(), course_name: "T".into(), time_slots: vec![slot(5, 5, 6)], ..Default::default() }, GrabChannel::Direct);
        let cfg = GrabConfig {
            scheduled_start_ts: Some(now_epoch_sec() + 30.0),
            ..Default::default()
        };
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let handle = ConcurrentGrabEngine::spawn(client, cfg, vec![it], vec![], move |ev| {
            let _ = tx.send(ev);
        });
        tokio::time::sleep(Duration::from_millis(60)).await;
        handle.stop();
        let mut res = None;
        while let Some(ev) = rx.recv().await {
            if let GrabEvent::Finished(r) = ev {
                res = Some(r);
                break;
            }
        }
        assert_eq!(res.unwrap()[0].state, GrabState::Cancelled);
    }
}
