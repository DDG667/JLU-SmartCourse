//! High-speed O(1)-bitmask pairwise conflict detection and Top-K conflict-free solver.

use std::collections::{HashMap, HashSet, VecDeque};

use crate::models::{
    ConflictDetail, Course, CourseConflictSummary, GrabItem, OverlapInfo, QueueConflictReport,
    SchedulePlan,
};

pub fn detect_pair_conflict(a: &Course, b: &Course) -> Option<ConflictDetail> {
    if !a.course_id.is_empty() && a.course_id == b.course_id {
        return None;
    }
    let same_course = !a.course_code.is_empty() && a.course_code == b.course_code;
    let mut overlaps: Vec<OverlapInfo> = Vec::new();
    let mut seen: HashSet<(u64, u8, u8, u8)> = HashSet::new();

    for sa in &a.time_slots {
        for sb in &b.time_slots {
            if let Some(ov) = sa.overlaps(sb) {
                let key = (ov.overlap_week_mask, ov.day_of_week, ov.start_section, ov.end_section);
                if seen.insert(key) {
                    overlaps.push(ov);
                }
            }
        }
    }

    if !same_course && overlaps.is_empty() {
        return None;
    }
    overlaps.sort_by_key(|o| (o.day_of_week, o.start_section, o.end_section));

    Some(ConflictDetail {
        course_a_id: a.course_id.clone(),
        course_a_name: a.display_name(),
        course_b_id: b.course_id.clone(),
        course_b_name: b.display_name(),
        same_course_duplicate: same_course,
        overlaps,
    })
}

pub fn analyze_course_conflicts(
    course: &Course,
    selected_courses: &[Course],
    queued_courses: &[Course],
) -> CourseConflictSummary {
    let mut selected_conflicts = Vec::new();
    let mut queue_conflicts = Vec::new();
    let mut same_course_conflicts = Vec::new();

    for sel in selected_courses {
        if sel.course_id == course.course_id {
            continue;
        }
        if let Some(d) = detect_pair_conflict(course, sel) {
            if d.same_course_duplicate {
                same_course_conflicts.push(d.clone());
            }
            selected_conflicts.push(d);
        }
    }

    for q in queued_courses {
        if q.course_id == course.course_id {
            continue;
        }
        if let Some(d) = detect_pair_conflict(course, q) {
            if d.same_course_duplicate {
                same_course_conflicts.push(d.clone());
            }
            queue_conflicts.push(d);
        }
    }

    CourseConflictSummary {
        course_id: course.course_id.clone(),
        selected_conflicts,
        queue_conflicts,
        same_course_conflicts,
    }
}

pub fn build_queue_conflict_report(
    selected_courses: &[Course],
    queued_items: &[GrabItem],
) -> QueueConflictReport {
    let mut edges = Vec::new();
    let mut per_course: HashMap<String, CourseConflictSummary> = queued_items
        .iter()
        .map(|it| {
            (
                it.course.course_id.clone(),
                CourseConflictSummary {
                    course_id: it.course.course_id.clone(),
                    ..Default::default()
                },
            )
        })
        .collect();
    let mut adj: HashMap<String, HashSet<String>> = queued_items
        .iter()
        .map(|it| (it.course.course_id.clone(), HashSet::new()))
        .collect();

    for item in queued_items {
        let cid = &item.course.course_id;
        for sel in selected_courses {
            if sel.course_id == *cid {
                continue;
            }
            if let Some(d) = detect_pair_conflict(&item.course, sel) {
                if let Some(sum) = per_course.get_mut(cid) {
                    if d.same_course_duplicate {
                        sum.same_course_conflicts.push(d.clone());
                    }
                    sum.selected_conflicts.push(d);
                }
            }
        }
    }

    for (i, item_i) in queued_items.iter().enumerate() {
        let ci = &item_i.course;
        for item_j in queued_items.iter().skip(i + 1) {
            let cj = &item_j.course;
            if ci.course_id == cj.course_id {
                continue;
            }
            if let Some(d_ab) = detect_pair_conflict(ci, cj) {
                let d_ba = d_ab.flipped();
                if let Some(sum) = per_course.get_mut(&ci.course_id) {
                    if d_ab.same_course_duplicate {
                        sum.same_course_conflicts.push(d_ab.clone());
                    }
                    sum.queue_conflicts.push(d_ab.clone());
                }
                if let Some(sum) = per_course.get_mut(&cj.course_id) {
                    if d_ba.same_course_duplicate {
                        sum.same_course_conflicts.push(d_ba.clone());
                    }
                    sum.queue_conflicts.push(d_ba);
                }
                if let Some(s) = adj.get_mut(&ci.course_id) {
                    s.insert(cj.course_id.clone());
                }
                if let Some(s) = adj.get_mut(&cj.course_id) {
                    s.insert(ci.course_id.clone());
                }
                edges.push(d_ab);
            }
        }
    }

    // BFS connected components of size >= 2
    let mut visited = HashSet::new();
    let mut groups = Vec::new();
    for cid in adj.keys() {
        if visited.contains(cid) {
            continue;
        }
        let has_edge = adj.get(cid).map(|s| !s.is_empty()).unwrap_or(false);
        if !has_edge {
            continue;
        }
        let mut comp = Vec::new();
        let mut q = VecDeque::new();
        visited.insert(cid.clone());
        q.push_back(cid.clone());
        while let Some(cur) = q.pop_front() {
            comp.push(cur.clone());
            if let Some(nbs) = adj.get(&cur) {
                for nxt in nbs {
                    if visited.insert(nxt.clone()) {
                        q.push_back(nxt.clone());
                    }
                }
            }
        }
        if comp.len() >= 2 {
            groups.push(comp);
        }
    }

    QueueConflictReport {
        edges,
        groups,
        per_course,
    }
}

/// Find Top-K maximal conflict-free subsets of candidates (respecting both time overlap & duplicate KCH).
pub fn solve_conflict_free_plans(
    selected_courses: &[Course],
    candidates: &[GrabItem],
    top_k: usize,
    prefer_credits: bool,
) -> Vec<SchedulePlan> {
    if candidates.is_empty() || top_k == 0 {
        return Vec::new();
    }

    let mut fixed_excluded: Vec<(GrabItem, String)> = Vec::new();
    let mut viable: Vec<GrabItem> = Vec::new();

    for item in candidates {
        let mut reason = None;
        for sel in selected_courses {
            if sel.course_id == item.course.course_id {
                reason = Some("已选课程".to_string());
                break;
            }
            if let Some(d) = detect_pair_conflict(&item.course, sel) {
                reason = Some(format!("与已选{}", d.summary()));
                break;
            }
        }
        if let Some(r) = reason {
            fixed_excluded.push((item.clone(), r));
        } else {
            viable.push(item.clone());
        }
    }

    if viable.is_empty() {
        return vec![SchedulePlan {
            items: Vec::new(),
            excluded: fixed_excluded,
            total_priority: 0,
            total_credits: 0.0,
        }];
    }

    let item_weight = |it: &GrabItem| -> f64 {
        if prefer_credits {
            (it.course.credits as f64) * 1000.0 + it.priority as f64
        } else {
            (it.priority as f64) * 100.0 + it.course.credits as f64
        }
    };

    viable.sort_by(|a, b| {
        item_weight(b)
            .partial_cmp(&item_weight(a))
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| b.priority.cmp(&a.priority))
            .then_with(|| a.course.course_id.cmp(&b.course.course_id))
    });

    let m = viable.len();
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); m];
    let mut conflict_mask: Vec<u64> = if m <= 28 { vec![0; m] } else { Vec::new() };
    let mut conflict_names: HashMap<(usize, usize), String> = HashMap::new();
    for i in 0..m {
        for j in (i + 1)..m {
            if detect_pair_conflict(&viable[i].course, &viable[j].course).is_some() {
                adj[i].push(j);
                adj[j].push(i);
                if m <= 28 {
                    conflict_mask[i] |= 1u64 << j;
                    conflict_mask[j] |= 1u64 << i;
                }
                conflict_names.insert((i, j), viable[j].course.display_name());
                conflict_names.insert((j, i), viable[i].course.display_name());
            }
        }
    }

    type PlanScore = (i64, i64, usize);
    type ChosenSet = (PlanScore, Vec<bool>);

    let make_score_bits = |chosen: &[bool]| -> PlanScore {
        let mut pri: i64 = 0;
        let mut cred100: i64 = 0;
        let mut cnt: usize = 0;
        for (idx, it) in viable.iter().enumerate() {
            if chosen[idx] {
                pri += it.priority as i64;
                cred100 += (it.course.credits * 100.0).round() as i64;
                cnt += 1;
            }
        }
        if prefer_credits {
            (cred100, pri, cnt)
        } else {
            (pri, cred100, cnt)
        }
    };

    let mut chosen_sets: Vec<ChosenSet> = Vec::new();

    if m <= 28 {
        let weights: Vec<f64> = viable.iter().map(item_weight).collect();
        let mut suffix = vec![0.0; m + 1];
        for i in (0..m).rev() {
            suffix[i] = suffix[i + 1] + weights[i].max(0.0);
        }

        struct Ctx<'a> {
            m: usize,
            top_k: usize,
            weights: &'a [f64],
            suffix: &'a [f64],
            conflict_mask: &'a [u64],
            nodes: usize,
            best_w: Vec<f64>,
            chosen_sets: &'a mut Vec<ChosenSet>,
            make_score_bits: &'a dyn Fn(&[bool]) -> PlanScore,
        }

        fn dfs(ctx: &mut Ctx<'_>, idx: usize, chosen: u64, blocked: u64, cur_w: f64) {
            ctx.nodes += 1;
            if ctx.nodes > 200_000 {
                return;
            }
            if ctx.best_w.len() == ctx.top_k
                && cur_w + ctx.suffix[idx] < ctx.best_w[ctx.top_k - 1] - 1e-9
            {
                return;
            }
            if idx == ctx.m {
                let maximal = (0..ctx.m).all(|k| {
                    ((chosen >> k) & 1) != 0 || (ctx.conflict_mask[k] & chosen) != 0
                });
                if !maximal {
                    return;
                }
                let bits: Vec<bool> = (0..ctx.m).map(|k| ((chosen >> k) & 1) != 0).collect();
                if ctx.chosen_sets.iter().any(|(_, ex)| ex == &bits) {
                    return;
                }
                let sc = (ctx.make_score_bits)(&bits);
                ctx.chosen_sets.push((sc, bits));
                ctx.chosen_sets.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
                if ctx.chosen_sets.len() > ctx.top_k {
                    ctx.chosen_sets.pop();
                }
                ctx.best_w.clear();
                for (_, bs) in ctx.chosen_sets.iter() {
                    let w: f64 = bs
                        .iter()
                        .zip(ctx.weights.iter())
                        .filter(|(&on, _)| on)
                        .map(|(_, &wt)| wt)
                        .sum();
                    ctx.best_w.push(w);
                }
                ctx.best_w.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));
                return;
            }
            if ((blocked >> idx) & 1) == 0 {
                dfs(
                    ctx,
                    idx + 1,
                    chosen | (1u64 << idx),
                    blocked | ctx.conflict_mask[idx],
                    cur_w + ctx.weights[idx],
                );
            }
            dfs(ctx, idx + 1, chosen, blocked, cur_w);
        }

        let mut ctx = Ctx {
            m,
            top_k,
            weights: &weights,
            suffix: &suffix,
            conflict_mask: &conflict_mask,
            nodes: 0,
            best_w: Vec::new(),
            chosen_sets: &mut chosen_sets,
            make_score_bits: &make_score_bits,
        };
        dfs(&mut ctx, 0, 0, 0, 0.0);
    } else {
        let starts: Vec<Option<usize>> = std::iter::once(None)
            .chain((0..m.min(20)).map(Some))
            .collect();
        for forced in starts {
            let mut chosen = vec![false; m];
            let mut blocked = vec![false; m];
            if let Some(f) = forced {
                chosen[f] = true;
                for &nb in &adj[f] {
                    blocked[nb] = true;
                }
            }
            for idx in 0..m {
                if !blocked[idx] && !chosen[idx] {
                    chosen[idx] = true;
                    for &nb in &adj[idx] {
                        blocked[nb] = true;
                    }
                }
            }
            if !chosen_sets.iter().any(|(_, ex)| ex == &chosen) {
                let sc = make_score_bits(&chosen);
                chosen_sets.push((sc, chosen));
                chosen_sets.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
                if chosen_sets.len() > top_k {
                    chosen_sets.pop();
                }
            }
        }
    }

    let mut plans = Vec::with_capacity(chosen_sets.len());
    for (_, bits) in chosen_sets {
        let chosen_idx: Vec<usize> = bits
            .iter()
            .enumerate()
            .filter_map(|(i, &on)| on.then_some(i))
            .collect();
        let included: Vec<GrabItem> = chosen_idx.iter().map(|&i| viable[i].clone()).collect();
        let mut excluded = fixed_excluded.clone();

        for (i, item) in viable.iter().enumerate() {
            if bits[i] {
                continue;
            }
            let reasons: Vec<String> = chosen_idx
                .iter()
                .filter_map(|&j| conflict_names.get(&(i, j)).map(|n| format!("与入选《{n}》冲突")))
                .collect();
            let reason = if reasons.is_empty() {
                "被更优组合替代".to_string()
            } else if reasons.len() > 2 {
                format!("{} 等{}项冲突", reasons[..2].join("；"), reasons.len())
            } else {
                reasons.join("；")
            };
            excluded.push((item.clone(), reason));
        }

        let total_priority: i32 = included.iter().map(|it| it.priority).sum();
        let total_credits: f32 = included.iter().map(|it| it.course.credits).sum();
        plans.push(SchedulePlan {
            items: included,
            excluded,
            total_priority,
            total_credits: (total_credits * 100.0).round() / 100.0,
        });
    }

    plans
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::TimeSlot;

    fn mk_slot(weeks: &[u8], day: u8, s: u8, e: u8) -> TimeSlot {
        let mut mask = 0u64;
        for &w in weeks {
            mask |= 1u64 << (w - 1);
        }
        TimeSlot {
            week_mask: mask,
            week_text: String::new(),
            day_of_week: day,
            start_section: s,
            end_section: e,
            location: String::new(),
        }
    }

    fn mk_course(id: &str, code: &str, name: &str, slots: Vec<TimeSlot>, credits: f32) -> Course {
        Course {
            course_id: id.into(),
            course_code: code.into(),
            course_name: name.into(),
            class_seq: "01".into(),
            credits,
            time_slots: slots,
            ..Default::default()
        }
    }

    #[test]
    fn test_odd_even_and_overlap() {
        let odd = mk_course("C1", "K1", "Odd", vec![mk_slot(&[1, 3, 5, 7], 3, 5, 6)], 2.0);
        let even = mk_course("C2", "K2", "Even", vec![mk_slot(&[2, 4, 6, 8], 3, 5, 6)], 2.0);
        let both = mk_course("C3", "K3", "Both", vec![mk_slot(&[1, 2, 3, 4, 5, 6, 7, 8], 3, 6, 7)], 2.0);
        assert!(detect_pair_conflict(&odd, &even).is_none());
        assert!(detect_pair_conflict(&odd, &odd).is_none());
        let d = detect_pair_conflict(&odd, &both).unwrap();
        assert_eq!(d.overlaps[0].overlap_week_text, "1-7周(单)");
        assert_eq!((d.overlaps[0].start_section, d.overlaps[0].end_section), (6, 6));
    }

    #[test]
    fn test_same_course_duplicate_and_groups() {
        let sel = mk_course("S1", "MATH", "高数", vec![mk_slot(&[1, 2], 1, 1, 2)], 5.0);
        let mut q1 = GrabItem::new(mk_course("Q1", "K1", "Q1", vec![mk_slot(&[1, 2], 1, 1, 2)], 2.0), Default::default());
        q1.priority = 100;
        let q2 = GrabItem::new(mk_course("Q2", "DUP", "摄影", vec![mk_slot(&[1, 2], 2, 5, 6)], 2.0), Default::default());
        let q3 = GrabItem::new(mk_course("Q3", "DUP", "摄影", vec![mk_slot(&[1, 2], 5, 9, 10)], 2.0), Default::default());

        let report = build_queue_conflict_report(&[sel], &[q1, q2, q3]);
        assert_eq!(report.selected_conflict_count(), 1);
        assert_eq!(report.total_pairs(), 1);
        assert_eq!(report.groups.len(), 1);
        assert!(report.edges[0].same_course_duplicate);
    }

    #[test]
    fn test_solver_priority_vs_credits() {
        let sel = mk_course("S1", "S1", "Sel", vec![mk_slot(&[1, 2], 1, 1, 2)], 2.0);
        let mut bad = GrabItem::new(mk_course("BAD", "BAD", "Bad", vec![mk_slot(&[1, 2], 1, 1, 2)], 5.0), Default::default());
        bad.priority = 500;
        let mut a = GrabItem::new(mk_course("A", "KA", "A", vec![mk_slot(&[1, 2], 2, 5, 6)], 1.0), Default::default());
        a.priority = 100;
        let mut b = GrabItem::new(mk_course("B", "KB", "B", vec![mk_slot(&[1, 2], 2, 5, 6)], 4.0), Default::default());
        b.priority = 60;
        let mut c = GrabItem::new(mk_course("C", "KC", "C", vec![mk_slot(&[1, 2], 3, 3, 4)], 2.0), Default::default());
        c.priority = 50;

        let p_pri = solve_conflict_free_plans(std::slice::from_ref(&sel), &[bad.clone(), a.clone(), b.clone(), c.clone()], 3, false);
        assert_eq!(p_pri[0].total_priority, 150);
        assert_eq!(p_pri[0].items.len(), 2);

        let p_cred = solve_conflict_free_plans(&[sel], &[bad, a, b, c], 3, true);
        assert!((p_cred[0].total_credits - 6.0).abs() < 0.01);
        assert_eq!(p_cred[0].items.len(), 2);
    }

    #[test]
    fn test_solver_handles_more_than_64_candidates() {
        let mut cands = Vec::new();
        for i in 0..70u8 {
            let day = (i / 10) + 1;
            let sec = (i % 10) + 1;
            cands.push(GrabItem::new(
                mk_course(
                    &format!("ID_{i}"),
                    &format!("K_{i}"),
                    &format!("C_{i}"),
                    vec![mk_slot(&[1], day, sec, sec)],
                    1.0,
                ),
                Default::default(),
            ));
        }
        let plans = solve_conflict_free_plans(&[], &cands, 2, false);
        assert_eq!(plans[0].items.len(), 70);
        assert!(plans[0].excluded.is_empty());
    }
}
