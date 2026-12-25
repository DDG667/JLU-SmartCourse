//! Native Tokio high-concurrency multi-lane grab engine with dynamic conflict pruning.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rand::Rng;
use tokio::sync::{Mutex, Notify, RwLock, Semaphore};

use crate::core::api_client::CourseApiClient;
use crate::core::conflict_engine::detect_pair_conflict;
use crate::core::response_classifier::{classify_attempt, ResponseDecision};
use crate::models::{Course, GrabConfig, GrabItem, GrabMode, GrabSnapshot, GrabState};

type CancelMap = HashMap<String, (Arc<AtomicBool>, Arc<Notify>)>;
type CourseMap = Arc<RwLock<HashMap<String, Course>>>;

#[derive(Clone)]
struct FinalizeCtx {
    done_set: Arc<Mutex<HashSet<String>>>,
    final_snaps: Arc<Mutex<HashMap<String, GrabSnapshot>>>,
    all_items: Arc<Vec<GrabItem>>,
    cancel_flags: Arc<CancelMap>,
    attempts_map: Arc<HashMap<String, Arc<AtomicU32>>>,
    emit: Arc<dyn Fn(GrabEvent) + Send + Sync>,
    version: Arc<AtomicU64>,
    prune_enabled: bool,
}

impl FinalizeCtx {
    fn emit_snap(
        &self,
        item: &GrabItem,
        state: GrabState,
        attempts: u32,
        start: Instant,
        msg: String,
    ) -> GrabSnapshot {
        let v = self.version.fetch_add(1, Ordering::Relaxed) + 1;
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
        (self.emit)(GrabEvent::Snapshot(snap.clone()));
        snap
    }

    async fn finalize(
        &self,
        item: &GrabItem,
        state: GrabState,
        course_start: Instant,
        msg: String,
        allow_prune: bool,
    ) {
        let cid = &item.course.course_id;
        let mut done = self.done_set.lock().await;
        if !done.insert(cid.clone()) {
            return;
        }
        if let Some((cf, cn)) = self.cancel_flags.get(cid) {
            cf.store(true, Ordering::SeqCst);
            cn.notify_waiters();
        }
        let attempts = self
            .attempts_map
            .get(cid)
            .map(|a| a.load(Ordering::Relaxed))
            .unwrap_or(0);
        let s = self.emit_snap(item, state, attempts, course_start, msg.clone());
        self.final_snaps.lock().await.insert(cid.clone(), s);

        if state == GrabState::Succeeded {
            (self.emit)(GrabEvent::Log(format!(
                "✔ 抢课成功：《{}》（{msg}）",
                item.course.display_name()
            )));
            if allow_prune && self.prune_enabled {
                for other in self.all_items.iter() {
                    let ocid = &other.course.course_id;
                    if ocid == cid || done.contains(ocid) || !other.skip_on_conflict {
                        continue;
                    }
                    if let Some(d) = detect_pair_conflict(&other.course, &item.course) {
                        done.insert(ocid.clone());
                        if let Some((of, on)) = self.cancel_flags.get(ocid) {
                            of.store(true, Ordering::SeqCst);
                            on.notify_waiters();
                        }
                        let oa = self
                            .attempts_map
                            .get(ocid)
                            .map(|a| a.load(Ordering::Relaxed))
                            .unwrap_or(0);
                        let reason = format!(
                            "动态剪枝：已抢到《{}》({})",
                            item.course.display_name(),
                            d.summary()
                        );
                        let os = self.emit_snap(
                            other,
                            GrabState::SkippedConflict,
                            oa,
                            course_start,
                            reason.clone(),
                        );
                        self.final_snaps.lock().await.insert(ocid.clone(), os);
                        (self.emit)(GrabEvent::Log(format!(
                            "⇄ 自动跳过冲突备选《{}》：{reason}",
                            other.course.display_name()
                        )));
                    }
                }
            }
        }
    }
}

#[derive(Debug, Clone)]
pub enum GrabEvent {
    Snapshot(GrabSnapshot),
    Log(String),
    Countdown(f64),
    CoursesRefreshed(HashMap<String, Course>),
    ClockUpdated(f64),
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
    let notified = notify.notified();
    tokio::pin!(notified);
    notified.as_mut().enable();
    if flag.load(Ordering::Acquire) {
        return true;
    }
    tokio::select! {
        _ = tokio::time::sleep(dur) => flag.load(Ordering::Acquire),
        _ = &mut notified => true,
    }
}

async fn sleep_or_cancel_pair(
    dur: Duration,
    stop_flag: &AtomicBool,
    stop_notify: &Notify,
    course_flag: &AtomicBool,
    course_notify: &Notify,
) -> bool {
    let n_stop = stop_notify.notified();
    let n_course = course_notify.notified();
    tokio::pin!(n_stop, n_course);
    n_stop.as_mut().enable();
    n_course.as_mut().enable();
    if stop_flag.load(Ordering::Acquire) || course_flag.load(Ordering::Acquire) {
        return true;
    }
    tokio::select! {
        _ = tokio::time::sleep(dur) => {
            stop_flag.load(Ordering::Acquire) || course_flag.load(Ordering::Acquire)
        }
        _ = &mut n_stop => true,
        _ = &mut n_course => true,
    }
}

async fn refresh_courses_into_map(
    client: &Arc<dyn CourseApiClient>,
    course_map: &CourseMap,
    timeout_dur: Duration,
    emit: &Arc<dyn Fn(GrabEvent) + Send + Sync>,
    label: &str,
) {
    let snapshot: Vec<Course> = course_map.read().await.values().cloned().collect();
    if snapshot.is_empty() {
        return;
    }
    match tokio::time::timeout(timeout_dur, client.refresh_course_secrets(&snapshot)).await {
        Ok(Ok(fresh_map)) => {
            if fresh_map.is_empty() {
                return;
            }
            let mut merged_out = HashMap::new();
            let mut map = course_map.write().await;
            for (cid, fresh) in fresh_map {
                if let Some(entry) = map.get_mut(&cid) {
                    entry.merge_fresh_from(&fresh);
                    merged_out.insert(cid, entry.clone());
                }
            }
            drop(map);
            if !merged_out.is_empty() {
                let updated = merged_out.len();
                emit(GrabEvent::CoursesRefreshed(merged_out));
                emit(GrabEvent::Log(format!(
                    "{label}：已刷新 {updated}/{} 门课程的最新 secretVal 与收藏状态",
                    snapshot.len()
                )));
            }
        }
        Ok(Err(e)) => {
            emit(GrabEvent::Log(format!(
                "⚠ {label}刷新 secretVal 失败（将使用本地缓存继续）：{e}"
            )));
        }
        Err(_) => {
            emit(GrabEvent::Log(format!(
                "⚠ {label}刷新 secretVal 超时（{:.1}s），为避免耽误开抢直接继续",
                timeout_dur.as_secs_f64()
            )));
        }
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

    // Pre-filter already-selected conflicts before countdown / secret refresh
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

    let course_map: CourseMap = Arc::new(RwLock::new(
        to_launch
            .iter()
            .map(|it| (it.course.course_id.clone(), it.course.clone()))
            .collect(),
    ));

    // Scheduled countdown phase with pre-launch clock recalibration & secret refresh
    let has_scheduled_start = config.scheduled_start_ts.is_some();
    if let Some(target_ts) = config.scheduled_start_ts {
        let mut offset_sec = config.server_offset_ms / 1000.0;
        let mut wake_target = target_ts - (config.prelaunch_ms as f64 / 1000.0);
        emit(GrabEvent::Log(format!(
            "已启用定时准点开抢（服务器时钟偏移 {:+.0}ms，提前 {}ms 发射）",
            config.server_offset_ms, config.prelaunch_ms
        )));

        let mut clock_recalibrated = false;
        let mut secrets_refreshed = false;
        let initial_rem = wake_target - (now_epoch_sec() + offset_sec);
        if initial_rem.is_finite() && initial_rem > 0.0 && initial_rem < 20.0 {
            clock_recalibrated = true;
            secrets_refreshed = true;
            if initial_rem >= 2.0 {
                let budget = Duration::from_secs_f64((initial_rem - 1.0).clamp(1.0, 4.0));
                refresh_courses_into_map(&client, &course_map, budget, &emit, "倒计时预刷新").await;
            } else {
                emit(GrabEvent::Log("距开抢不足 2 秒，跳过预刷新以准点发射。".into()));
            }
        }

        loop {
            if stop_flag.load(Ordering::Relaxed) {
                let mut out = Vec::new();
                for it in &to_launch {
                    let s = emit_snap(it, GrabState::Cancelled, 0, run_start, "倒计时期间已停止".into());
                    out.push(s);
                }
                for s in final_snaps.lock().await.values() {
                    if !out.iter().any(|x| x.course_id == s.course_id) {
                        out.push(s.clone());
                    }
                }
                return out;
            }
            let server_now = now_epoch_sec() + offset_sec;
            let remaining = wake_target - server_now;
            if !remaining.is_finite() {
                emit(GrabEvent::Log("检测到无效倒计时时间戳，跳过等待立即开始。".into()));
                break;
            }

            if !clock_recalibrated && remaining <= 20.0 && remaining > 5.0 {
                clock_recalibrated = true;
                if let Ok(Ok(new_offset_ms)) =
                    tokio::time::timeout(Duration::from_secs(3), client.sync_server_time()).await
                {
                    offset_sec = new_offset_ms / 1000.0;
                    wake_target = target_ts - (config.prelaunch_ms as f64 / 1000.0);
                    emit(GrabEvent::ClockUpdated(new_offset_ms));
                    emit(GrabEvent::Log(format!(
                        "T-20s 重新校准服务器时钟完成，最新偏移 {new_offset_ms:+.0}ms"
                    )));
                }
            }

            if !secrets_refreshed && remaining <= 15.0 && remaining > 2.0 {
                secrets_refreshed = true;
                let budget = Duration::from_secs_f64((remaining - 1.0).clamp(1.0, 4.0));
                refresh_courses_into_map(&client, &course_map, budget, &emit, "T-15s 自动刷新").await;
            }

            let server_now = now_epoch_sec() + offset_sec;
            let remaining = wake_target - server_now;
            let display_rem = (target_ts - server_now).max(0.0);
            emit(GrabEvent::Countdown(display_rem));
            if remaining <= 0.0 {
                emit(GrabEvent::Log("倒计时结束，并发抢课引擎立即开火！".into()));
                break;
            }
            let wait_s = remaining.clamp(0.005, if remaining < 2.0 { 0.05 } else { 0.25 });
            if sleep_or_cancel(Duration::from_secs_f64(wait_s), &stop_flag, &stop_notify).await {
                let mut out = Vec::new();
                for it in &to_launch {
                    let s = emit_snap(it, GrabState::Cancelled, 0, run_start, "倒计时期间已停止".into());
                    out.push(s);
                }
                for s in final_snaps.lock().await.values() {
                    if !out.iter().any(|x| x.course_id == s.course_id) {
                        out.push(s.clone());
                    }
                }
                return out;
            }
        }
    } else {
        refresh_courses_into_map(&client, &course_map, Duration::from_secs(5), &emit, "开抢前自动刷新").await;
    }

    // Warn about courses requiring experimental sub-class selection
    {
        let latest = course_map.read().await;
        for c in latest.values() {
            if c.has_test && c.test_clazz_id.is_empty() {
                emit(GrabEvent::Log(format!(
                    "⚠ 《{}》含实验班但未绑定 testClazzId，建议先在官网收藏并选定实验班！",
                    c.display_name()
                )));
            }
        }
    }

    let launch_instant = Instant::now();
    let global_backoff_until_ms = Arc::new(AtomicU64::new(0));
    let concurrency = config.max_concurrency.max(1);
    let lanes = config.lanes_per_course.clamp(1, 3);
    let semaphore = Arc::new(Semaphore::new(concurrency));
    let done_set: Arc<Mutex<HashSet<String>>> = Arc::new(Mutex::new(HashSet::new()));
    let session_expired = Arc::new(AtomicBool::new(false));
    let all_items = Arc::new(to_launch);

    let cancel_flags: Arc<CancelMap> = Arc::new(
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

    let fin_ctx = FinalizeCtx {
        done_set: done_set.clone(),
        final_snaps: final_snaps.clone(),
        all_items: all_items.clone(),
        cancel_flags: cancel_flags.clone(),
        attempts_map: attempts_map.clone(),
        emit: emit.clone(),
        version: version.clone(),
        prune_enabled: config.conflict_aware_pruning,
    };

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
        let semaphore = semaphore.clone();
        let done_set = done_set.clone();
        let cancel_flags = cancel_flags.clone();
        let attempts_map = attempts_map.clone();
        let session_expired = session_expired.clone();
        let fin_ctx = fin_ctx.clone();
        let course_map = course_map.clone();
        let global_backoff_until_ms = global_backoff_until_ms.clone();

        course_handles.push(tokio::spawn(async move {
            let cid = item.course.course_id.clone();
            let (course_flag, course_notify) = cancel_flags.get(&cid).unwrap().clone();
            let attempt_counter = attempts_map.get(&cid).unwrap().clone();
            let course_start = Instant::now();

            let confirm_pending = Arc::new(AtomicBool::new(false));
            let verifying = Arc::new(AtomicBool::new(false));
            let secret_refresh_state: Arc<Mutex<(Option<Instant>, u32)>> =
                Arc::new(Mutex::new((None, 0)));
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
                let verifying = verifying.clone();
                let secret_refresh_state = secret_refresh_state.clone();
                let unknown_state = unknown_state.clone();
                let emit = emit.clone();
                let fin_ctx = fin_ctx.clone();
                let session_expired = session_expired.clone();
                let course_map = course_map.clone();
                let global_backoff_until_ms = global_backoff_until_ms.clone();
                let item = item.clone();

                lane_tasks.push(tokio::spawn(async move {
                    if lane_idx > 0 {
                        let stagger = Duration::from_millis((15 * lane_idx) as u64);
                        if sleep_or_cancel_pair(stagger, &stop_flag, &stop_notify, &course_flag, &course_notify).await {
                            return;
                        }
                    }

                    let mut net_err_streak: u32 = 0;
                    let mut rl_streak: u32 = 0;
                    loop {
                        let now_ms = run_start.elapsed().as_millis() as u64;
                        let until_ms = global_backoff_until_ms.load(Ordering::Acquire);
                        if until_ms > now_ms {
                            let wait = Duration::from_millis(until_ms - now_ms);
                            if sleep_or_cancel_pair(wait, &stop_flag, &stop_notify, &course_flag, &course_notify).await {
                                return;
                            }
                        }

                        let n_stop = stop_notify.notified();
                        let n_course = course_notify.notified();
                        tokio::pin!(n_stop, n_course);
                        n_stop.as_mut().enable();
                        n_course.as_mut().enable();

                        if stop_flag.load(Ordering::Acquire) || course_flag.load(Ordering::Acquire) {
                            return;
                        }

                        let permit = tokio::select! {
                            p = semaphore.clone().acquire_owned() => match p {
                                Ok(p) => p,
                                Err(_) => return,
                            },
                            _ = &mut n_course => return,
                            _ = &mut n_stop => return,
                        };

                        if stop_flag.load(Ordering::Acquire) || course_flag.load(Ordering::Acquire) {
                            drop(permit);
                            return;
                        }

                        let cur_course = course_map
                            .read()
                            .await
                            .get(&item.course.course_id)
                            .cloned()
                            .unwrap_or_else(|| item.course.clone());
                        let use_confirm = confirm_pending.swap(false, Ordering::SeqCst);
                        let cur_attempts = attempt_counter.fetch_add(1, Ordering::SeqCst) + 1;
                        fin_ctx.emit_snap(
                            &item,
                            GrabState::Racing,
                            cur_attempts,
                            course_start,
                            if use_confirm { "二次确认提交中…" } else { "正在尝试抢课…" }.into(),
                        );

                        let attempt = client
                            .select_course_once(&cur_course, item.channel, use_confirm)
                            .await;
                        drop(permit);

                        if stop_flag.load(Ordering::Acquire) || course_flag.load(Ordering::Acquire) {
                            return;
                        }

                        if attempt.error.is_some() {
                            net_err_streak = net_err_streak.saturating_add(1);
                        } else {
                            net_err_streak = 0;
                        }

                        let cur_mode = GrabMode::from_u8(live_mode.load(Ordering::Relaxed));
                        let cls = classify_attempt(&attempt, cur_mode);
                        if cls.decision != ResponseDecision::RateLimited {
                            rl_streak = 0;
                        }

                        let wait_dur = match cls.decision {
                            ResponseDecision::Success => {
                                if cls.is_queued_async && config.verify_success_via_selected {
                                    if verifying
                                        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                                        .is_err()
                                    {
                                        Duration::from_millis(200)
                                    } else {
                                        fin_ctx.emit_snap(
                                            &item,
                                            GrabState::Racing,
                                            cur_attempts,
                                            course_start,
                                            "已入队，核验选课结果中…".into(),
                                        );
                                        let mut any_ok = false;
                                        let mut last_err: Option<String> = None;
                                        for &wait_ms in &[400u64, 800, 1400] {
                                            if sleep_or_cancel_pair(
                                                Duration::from_millis(wait_ms),
                                                &stop_flag,
                                                &stop_notify,
                                                &course_flag,
                                                &course_notify,
                                            )
                                            .await
                                            {
                                                verifying.store(false, Ordering::SeqCst);
                                                return;
                                            }
                                            match client.get_selected_courses().await {
                                                Ok(sel_list) => {
                                                    any_ok = true;
                                                    if sel_list
                                                        .iter()
                                                        .any(|s| s.course_id == cur_course.course_id)
                                                    {
                                                        fin_ctx
                                                            .finalize(
                                                                &item,
                                                                GrabState::Succeeded,
                                                                course_start,
                                                                "已确认选课成功".into(),
                                                                true,
                                                            )
                                                            .await;
                                                        return;
                                                    }
                                                }
                                                Err(e) => {
                                                    last_err = Some(e);
                                                }
                                            }
                                        }
                                        if any_ok {
                                            emit(GrabEvent::Log(format!(
                                                "⚠ 《{}》入队后未在已选列表中确认，自动继续重试…",
                                                item.course.display_name()
                                            )));
                                            verifying.store(false, Ordering::SeqCst);
                                            Duration::from_millis(80)
                                        } else {
                                            emit(GrabEvent::Log(format!(
                                                "⚠ 《{}》核验已选列表失败（{}），保守标记已入队但不剪枝备选课。",
                                                item.course.display_name(),
                                                last_err.unwrap_or_default()
                                            )));
                                            fin_ctx
                                                .finalize(
                                                    &item,
                                                    GrabState::Succeeded,
                                                    course_start,
                                                    "已入队（核验超时，请查已选）".into(),
                                                    false,
                                                )
                                                .await;
                                            return;
                                        }
                                    }
                                } else {
                                    fin_ctx
                                        .finalize(&item, GrabState::Succeeded, course_start, cls.reason, true)
                                        .await;
                                    return;
                                }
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
                                    fin_ctx
                                        .finalize(
                                            &item,
                                            GrabState::Failed,
                                            course_start,
                                            format!("需手动确认: {}", cls.reason),
                                            false,
                                        )
                                        .await;
                                    return;
                                }
                            }
                            ResponseDecision::NeedSecretRefresh => {
                                let action = {
                                    let mut st = secret_refresh_state.lock().await;
                                    if st.0.map(|t| t.elapsed() < Duration::from_secs(3)).unwrap_or(false) {
                                        None
                                    } else if st.1 >= 2 {
                                        Some(Err(st.1))
                                    } else {
                                        st.0 = Some(Instant::now());
                                        st.1 += 1;
                                        Some(Ok(st.1))
                                    }
                                };
                                match action {
                                    None => {
                                        fin_ctx.emit_snap(
                                            &item,
                                            GrabState::BackingOff,
                                            cur_attempts,
                                            course_start,
                                            "等待新秘钥同步…".into(),
                                        );
                                        Duration::from_millis(250)
                                    }
                                    Some(Err(_)) => {
                                        let reason = format!("秘钥刷新后仍校验失败: {}", cls.reason);
                                        emit(GrabEvent::Log(format!(
                                            "✖ 《{}》停止：{reason}",
                                            item.course.display_name()
                                        )));
                                        fin_ctx
                                            .finalize(&item, GrabState::Failed, course_start, reason, false)
                                            .await;
                                        return;
                                    }
                                    Some(Ok(attempt_no)) => {
                                        emit(GrabEvent::Log(format!(
                                            "↻ 《{}》触发秘钥校验失败（{}），自动刷新 secretVal（第 {attempt_no}/2 次）",
                                            item.course.display_name(),
                                            cls.reason
                                        )));
                                        if let Ok(Ok(map)) = tokio::time::timeout(
                                            Duration::from_secs(5),
                                            client.refresh_course_secrets(std::slice::from_ref(&cur_course)),
                                        )
                                        .await
                                        {
                                            if let Some(fresh) = map.get(&cur_course.course_id) {
                                                let mut cm = course_map.write().await;
                                                if let Some(entry) = cm.get_mut(&cur_course.course_id) {
                                                    entry.merge_fresh_from(fresh);
                                                    let mut single = HashMap::new();
                                                    single.insert(cur_course.course_id.clone(), entry.clone());
                                                    drop(cm);
                                                    emit(GrabEvent::CoursesRefreshed(single));
                                                }
                                            }
                                        }
                                        fin_ctx.emit_snap(
                                            &item,
                                            GrabState::BackingOff,
                                            cur_attempts,
                                            course_start,
                                            "已尝试刷新 secretVal，重试中…".into(),
                                        );
                                        Duration::from_millis(100)
                                    }
                                }
                            }
                            ResponseDecision::SessionExpired => {
                                fin_ctx
                                    .finalize(&item, GrabState::Failed, course_start, cls.reason, false)
                                    .await;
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
                                fin_ctx
                                    .finalize(&item, GrabState::Failed, course_start, cls.reason, false)
                                    .await;
                                return;
                            }
                            ResponseDecision::RateLimited | ResponseDecision::Retry => {
                                let in_grace = has_scheduled_start
                                    && launch_instant.elapsed() < Duration::from_secs(3);
                                if cls.is_unknown {
                                    if !in_grace {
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
                                            fin_ctx
                                                .finalize(
                                                    &item,
                                                    GrabState::Failed,
                                                    course_start,
                                                    format!("连续未知响应({cnt}次): {}", cls.reason),
                                                    false,
                                                )
                                                .await;
                                            return;
                                        }
                                    }
                                } else {
                                    let mut unk = unknown_state.lock().await;
                                    unk.0.clear();
                                    unk.1 = 0;
                                }

                                let (dur, next_st) = if cls.decision == ResponseDecision::RateLimited {
                                    rl_streak = rl_streak.saturating_add(1);
                                    let secs = cls.retry_after_sec.map(|s| s.min(5.0)).unwrap_or_else(|| {
                                        (0.25 * 2f64.powi((rl_streak.saturating_sub(1)).min(3) as i32)).min(2.0)
                                    });
                                    let d = Duration::from_secs_f64(secs);
                                    let target_ms = (run_start.elapsed() + d).as_millis() as u64;
                                    global_backoff_until_ms.fetch_max(target_ms, Ordering::SeqCst);
                                    (d, GrabState::BackingOff)
                                } else if attempt.error.is_some() {
                                    let base_ms = (100u64
                                        .saturating_mul(1u64 << net_err_streak.saturating_sub(1).min(4)))
                                    .min(1000);
                                    let jitter = rand::thread_rng().gen_range(0..=50u64);
                                    (Duration::from_millis(base_ms + jitter), GrabState::BackingOff)
                                } else {
                                    let (lo, hi) = if cur_mode == GrabMode::Scavenge {
                                        (config.scavenge_interval_min_ms, config.scavenge_interval_max_ms.max(config.scavenge_interval_min_ms))
                                    } else {
                                        (config.rush_interval_min_ms, config.rush_interval_max_ms.max(config.rush_interval_min_ms))
                                    };
                                    let ms = if lo == hi { lo } else { rand::thread_rng().gen_range(lo..=hi) };
                                    (Duration::from_millis(ms), GrabState::Racing)
                                };
                                fin_ctx.emit_snap(&item, next_st, cur_attempts, course_start, cls.reason);
                                dur
                            }
                        };

                        if sleep_or_cancel_pair(wait_dur, &stop_flag, &stop_notify, &course_flag, &course_notify).await {
                            return;
                        }
                    }
                }));
            }

            for t in lane_tasks {
                let _ = t.await;
            }

            if !done_set.lock().await.contains(&cid) {
                fin_ctx
                    .finalize(&item, GrabState::Cancelled, course_start, "已停止".into(), false)
                    .await;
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
    use crate::core::api_client::CourseQuery;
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
        async fn search_courses(&self, _: &CourseQuery<'_>) -> Result<(Vec<Course>, usize), String> { Ok((vec![], 0)) }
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
            verify_success_via_selected: false,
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

    type SelectFn = Arc<dyn Fn(&Course, bool) -> AttemptResult + Send + Sync>;
    type RefreshFn = Arc<dyn Fn(&[Course]) -> Result<HashMap<String, Course>, String> + Send + Sync>;

    struct AdvancedMockClient {
        on_select: SelectFn,
        on_selected: Arc<dyn Fn() -> Result<Vec<Course>, String> + Send + Sync>,
        on_refresh: RefreshFn,
    }

    #[async_trait]
    impl CourseApiClient for AdvancedMockClient {
        async fn fetch_captcha(&self) -> Result<(String, String), String> { Ok(("".into(), "".into())) }
        async fn login(&self, _: &str, _: &str, _: &str) -> Result<(StudentInfo, Vec<BatchInfo>), String> { unimplemented!() }
        async fn login_with_token(&self, _: &str, _: &str) -> Result<(StudentInfo, Vec<BatchInfo>), String> { unimplemented!() }
        async fn set_batch(&self, b: &BatchInfo) -> Result<BatchInfo, String> { Ok(b.clone()) }
        async fn sync_server_time(&self) -> Result<f64, String> { Ok(0.0) }
        async fn search_courses(&self, _: &CourseQuery<'_>) -> Result<(Vec<Course>, usize), String> { Ok((vec![], 0)) }
        async fn get_selected_courses(&self) -> Result<Vec<Course>, String> { (self.on_selected)() }
        async fn get_server_favorites(&self) -> Result<Vec<Course>, String> { Ok(vec![]) }
        async fn add_server_favorite(&self, _: &Course) -> Result<(bool, String), String> { Ok((true, "".into())) }
        async fn remove_server_favorite(&self, _: &Course) -> Result<(bool, String), String> { Ok((true, "".into())) }
        async fn select_course_once(&self, c: &Course, _: GrabChannel, confirm: bool) -> AttemptResult {
            (self.on_select)(c, confirm)
        }
        async fn drop_course(&self, _: &Course) -> Result<(bool, String), String> { Ok((true, "".into())) }
        async fn refresh_course_secrets(&self, cs: &[Course]) -> Result<HashMap<String, Course>, String> {
            (self.on_refresh)(cs)
        }
        async fn check_alive(&self) -> bool { true }
    }

    #[tokio::test]
    async fn test_async_queue_verification_and_false_positive_retry() {
        let high_calls = Arc::new(AtomicU32::new(0));
        let confirmed_high = Arc::new(AtomicBool::new(false));

        let hc = high_calls.clone();
        let ch = confirmed_high.clone();
        let ch2 = confirmed_high.clone();

        let client = Arc::new(AdvancedMockClient {
            on_select: Arc::new(move |c, _| {
                if c.course_id == "HIGH" {
                    let n = hc.fetch_add(1, Ordering::SeqCst) + 1;
                    if n >= 2 {
                        ch.store(true, Ordering::SeqCst);
                    }
                    AttemptResult {
                        status_code: Some(200),
                        body: json!({"code": 200, "msg": "已进入选课队列，请稍后"}).to_string(),
                        error: None,
                        retry_after_sec: None,
                    }
                } else {
                    AttemptResult {
                        status_code: Some(500),
                        body: json!({"code": 500, "msg": "系统繁忙"}).to_string(),
                        error: None,
                        retry_after_sec: None,
                    }
                }
            }),
            on_selected: Arc::new(move || {
                if ch2.load(Ordering::SeqCst) {
                    Ok(vec![Course { course_id: "HIGH".into(), ..Default::default() }])
                } else {
                    Ok(vec![])
                }
            }),
            on_refresh: Arc::new(|_| Ok(HashMap::new())),
        });

        let mut high = GrabItem::new(
            Course { course_id: "HIGH".into(), course_name: "High".into(), time_slots: vec![slot(2, 5, 6)], ..Default::default() },
            GrabChannel::Direct,
        );
        high.priority = 100;
        let mut low = GrabItem::new(
            Course { course_id: "LOW".into(), course_name: "Low".into(), time_slots: vec![slot(2, 5, 6)], ..Default::default() },
            GrabChannel::Direct,
        );
        low.priority = 50;

        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let cfg = GrabConfig {
            mode: GrabMode::Rush,
            max_concurrency: 4,
            lanes_per_course: 1,
            rush_interval_min_ms: 20,
            rush_interval_max_ms: 30,
            conflict_aware_pruning: true,
            verify_success_via_selected: true,
            ..Default::default()
        };
        let _h = ConcurrentGrabEngine::spawn(client, cfg, vec![high, low], vec![], move |ev| {
            let _ = tx.send(ev);
        });

        let mut finished = None;
        while let Some(ev) = rx.recv().await {
            if let GrabEvent::Finished(r) = ev {
                finished = Some(r);
                break;
            }
        }
        assert!(high_calls.load(Ordering::SeqCst) >= 2);
        let map: HashMap<String, GrabState> = finished.unwrap().into_iter().map(|s| (s.course_id, s.state)).collect();
        assert_eq!(map.get("HIGH"), Some(&GrabState::Succeeded));
        assert_eq!(map.get("LOW"), Some(&GrabState::SkippedConflict));
    }

    #[tokio::test]
    async fn test_secret_refresh_on_param_error() {
        let refresh_calls = Arc::new(AtomicU32::new(0));
        let rc = refresh_calls.clone();
        let client = Arc::new(AdvancedMockClient {
            on_select: Arc::new(|c, _| {
                if c.secret_val == "new_secret" {
                    AttemptResult {
                        status_code: Some(200),
                        body: json!({"code": 200, "msg": "选课成功"}).to_string(),
                        error: None,
                        retry_after_sec: None,
                    }
                } else {
                    AttemptResult {
                        status_code: Some(200),
                        body: json!({"code": 500, "msg": "参数校验不通过"}).to_string(),
                        error: None,
                        retry_after_sec: None,
                    }
                }
            }),
            on_selected: Arc::new(|| Ok(vec![])),
            on_refresh: Arc::new(move |cs| {
                // First call is pre-launch refresh (returns stale value); second call is mid-race NeedSecretRefresh.
                let n = rc.fetch_add(1, Ordering::SeqCst) + 1;
                let mut m = HashMap::new();
                for c in cs {
                    let mut fresh = c.clone();
                    fresh.secret_val = if n >= 2 { "new_secret".into() } else { "old_secret".into() };
                    m.insert(c.course_id.clone(), fresh);
                }
                Ok(m)
            }),
        });

        let it = GrabItem::new(
            Course { course_id: "S1".into(), course_name: "SecTest".into(), secret_val: "old_secret".into(), time_slots: vec![slot(1, 1, 2)], ..Default::default() },
            GrabChannel::Direct,
        );
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let cfg = GrabConfig {
            lanes_per_course: 1,
            rush_interval_min_ms: 15,
            rush_interval_max_ms: 20,
            verify_success_via_selected: false,
            ..Default::default()
        };
        let _h = ConcurrentGrabEngine::spawn(client, cfg, vec![it], vec![], move |ev| {
            let _ = tx.send(ev);
        });

        let mut saw_refreshed = false;
        let mut finished = None;
        while let Some(ev) = rx.recv().await {
            match ev {
                GrabEvent::CoursesRefreshed(m) if m.get("S1").map(|c| c.secret_val.as_str()) == Some("new_secret") => {
                    saw_refreshed = true;
                }
                GrabEvent::Finished(r) => {
                    finished = Some(r);
                    break;
                }
                _ => {}
            }
        }
        assert!(refresh_calls.load(Ordering::SeqCst) >= 2);
        assert!(saw_refreshed);
        assert_eq!(finished.unwrap()[0].state, GrabState::Succeeded);
    }

    #[tokio::test]
    async fn test_scheduled_grace_window_ignores_early_unknown() {
        let calls = Arc::new(AtomicU32::new(0));
        let cc = calls.clone();
        let client = Arc::new(AdvancedMockClient {
            on_select: Arc::new(move |_, _| {
                let n = cc.fetch_add(1, Ordering::SeqCst) + 1;
                if n <= 8 {
                    AttemptResult {
                        status_code: Some(200),
                        body: json!({"code": 500, "msg": "未知的早到文案XYZ"}).to_string(),
                        error: None,
                        retry_after_sec: None,
                    }
                } else {
                    AttemptResult {
                        status_code: Some(200),
                        body: json!({"code": 200, "msg": "选课成功"}).to_string(),
                        error: None,
                        retry_after_sec: None,
                    }
                }
            }),
            on_selected: Arc::new(|| Ok(vec![])),
            on_refresh: Arc::new(|_| Ok(HashMap::new())),
        });

        let it = GrabItem::new(
            Course { course_id: "G1".into(), course_name: "Grace".into(), time_slots: vec![slot(3, 1, 2)], ..Default::default() },
            GrabChannel::Direct,
        );
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let cfg = GrabConfig {
            lanes_per_course: 1,
            rush_interval_min_ms: 10,
            rush_interval_max_ms: 15,
            unknown_response_limit: 3,
            scheduled_start_ts: Some(now_epoch_sec() - 0.1),
            prelaunch_ms: 0,
            verify_success_via_selected: false,
            ..Default::default()
        };
        let _h = ConcurrentGrabEngine::spawn(client, cfg, vec![it], vec![], move |ev| {
            let _ = tx.send(ev);
        });

        let mut finished = None;
        while let Some(ev) = rx.recv().await {
            if let GrabEvent::Finished(r) = ev {
                finished = Some(r);
                break;
            }
        }
        assert!(calls.load(Ordering::SeqCst) >= 9);
        assert_eq!(finished.unwrap()[0].state, GrabState::Succeeded);
    }
}
