use burnout_core::*;
fn ms(day: &str) -> i64 {
    day.parse::<NaiveDate>()
        .unwrap()
        .and_hms_opt(12, 0, 0)
        .unwrap()
        .and_utc()
        .timestamp_millis()
}
fn record(state: &mut AppState, day: &str, offset: i32, n: usize) {
    let now = ms(day) - offset as i64 * 60_000;
    let id = state.workouts.len();
    state.start(format!("w{id}"), now, offset).unwrap();
    state.select("squat").unwrap();
    for i in 0..n {
        state
            .log(format!("w{id}s{i}"), 8 + i as u32, 0, now + i as i64)
            .unwrap();
    }
    state.finish(now + 60000);
}
#[test]
fn frozen_day_midnight_and_stale_session() {
    let mut s = AppState::default();
    let t = ms("2026-12-31") + 12 * 3600000 - 5000;
    s.start("w".into(), t, 0).unwrap();
    assert_eq!(streak(&s, "2026-12-31").current, 0);
    s.select("plank").unwrap();
    s.log("a".into(), 60, 0, t + 10000).unwrap();
    assert_eq!(day_counts(&s)["2026-12-31"], 1);
    assert_eq!(streak(&s, "2027-01-01").state, StreakState::Pending);
    assert!(!s.recover(t + STALE_MS));
    assert!(s.recover(t + 10000 + STALE_MS));
    assert_eq!(s.workouts[0].ended_at_ms, Some(t + 10000));
    s.start("empty".into(), t, 0).unwrap();
    assert!(s.recover(t));
    assert_eq!(s.workouts.len(), 1);
}
#[test]
fn dst_leap_year_and_year_end() {
    for dates in [
        [("2024-02-28", 0), ("2024-02-29", 0), ("2024-03-01", 0)],
        [
            ("2026-03-07", -300),
            ("2026-03-08", -240),
            ("2026-03-09", -240),
        ],
        [
            ("2026-10-31", -240),
            ("2026-11-01", -300),
            ("2026-11-02", -300),
        ],
        [("2025-12-30", 60), ("2025-12-31", 60), ("2026-01-01", 60)],
    ] {
        let mut s = AppState::default();
        for (day, off) in dates {
            record(&mut s, day, off, 1);
        }
        let st = streak(&s, dates[2].0);
        assert_eq!(
            (st.current, st.longest, st.state),
            (3, 3, StreakState::DoneToday)
        );
        s.validate().unwrap();
    }
}
#[test]
fn travel_in_both_directions_never_reassigns_dates() {
    let mut s = AppState::default();
    record(&mut s, "2026-05-02", 840, 1);
    assert_eq!(
        local_day(s.workouts[0].started_at_ms, -600).unwrap(),
        "2026-05-01"
    );
    assert_eq!(streak(&s, "2026-05-01").current, 1);
    record(&mut s, "2026-05-01", -600, 1);
    record(&mut s, "2026-05-02", -600, 1);
    assert_eq!(streak(&s, "2026-05-02").current, 2);
    let east = local_day(s.workouts[2].started_at_ms, 840).unwrap();
    let st = streak(&s, &east);
    assert_eq!(
        (east.as_str(), st.current, st.state),
        ("2026-05-03", 2, StreakState::Pending)
    );
    assert_eq!(day_counts(&s)["2026-05-02"], 2);
}
#[test]
fn two_rest_days_keep_a_new_users_streak() {
    let mut s = AppState::default();
    assert_eq!(s.settings.streak_rest_days, 2);
    // Monday, then Thursday.
    record(&mut s, "2026-01-05", 0, 1);
    record(&mut s, "2026-01-08", 0, 1);
    let st = streak(&s, "2026-01-10");
    assert_eq!((st.current, st.state), (2, StreakState::Pending));
    assert_eq!(st.expires_on.as_deref(), Some("2026-01-12"));
    assert_eq!(streak(&s, "2026-01-11").current, 2);
    assert_eq!(streak(&s, "2026-01-12").current, 0);
    record(&mut s, "2026-01-12", 0, 1);
    assert_eq!(streak(&s, "2026-01-12").current, 1);
}
#[test]
fn rest_days_and_pending() {
    let mut s = AppState::default();
    s.settings.streak_rest_days = 0;
    for day in ["01", "02", "04", "07"] {
        record(&mut s, &format!("2026-01-{day}"), 0, 1);
    }
    let st = streak(&s, "2026-01-08");
    assert_eq!((st.current, st.longest), (1, 2));
    assert_eq!(st.expires_on.as_deref(), Some("2026-01-09"));
    assert_eq!(streak(&s, "2026-01-09").current, 0);
    s.settings.streak_rest_days = 1;
    assert_eq!(streak(&s, "2026-01-09").longest, 3);
    s.settings.streak_rest_days = 2;
    assert_eq!(streak(&s, "2026-01-10").current, 4);
    assert_eq!(streak(&s, "2026-01-11").current, 0);
}
fn timer(s: &AppState) -> &RestTimer {
    s.active.as_ref().unwrap().timer.as_ref().unwrap()
}
#[test]
fn timer_across_background_switch_and_undo() {
    let mut s = AppState::default();
    s.start("w".into(), 0, 0).unwrap();
    s.select("squat").unwrap();
    s.log("1".into(), 10, 0, 0).unwrap();
    assert_eq!(timer(&s).remaining(1), 90);
    assert_eq!(timer(&s).remaining(88000), 2);
    s.set_rest("squat", 120).unwrap();
    assert_eq!(timer(&s).remaining(88000), 32);
    let mut s: AppState = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
    assert_eq!(timer(&s).remaining(3600000), 0);
    s.log("2".into(), 11, 0, 3600000).unwrap();
    assert_eq!(timer(&s).remaining(3600000), 120);
    assert_eq!(s.undo().unwrap().reps, 11);
    assert_eq!(timer(&s).end_ms(), 120000);
    s.select("curl").unwrap();
    assert!(s.active.as_ref().unwrap().timer.is_none());
    assert_eq!(s.rest_secs("curl"), 90);
    s.set_rest("curl", 45).unwrap();
    s.select("squat").unwrap();
    assert_eq!(s.rest_secs("squat"), 120);
    s.validate().unwrap();
}
#[test]
fn weight_steps() {
    for unit in [Unit::Kg, Unit::Lb] {
        for step in 0..=unit.steps(MAX_WEIGHT_G) {
            assert_eq!(unit.steps(unit.grams(step)), step);
        }
    }
    assert_eq!(Unit::Kg.display(42500), "42.5");
    assert_eq!(Unit::Lb.grams(100), 45359);
}
#[test]
fn widget_prompts_only_on_the_last_day_of_a_live_streak() {
    let legacy: WidgetDay = serde_json::from_str(r#"{"n":1,"done":false}"#).unwrap();
    assert!(legacy.due);
    for rest in 0..=2 {
        let mut state = AppState::default();
        state.settings.streak_rest_days = rest;
        record(&mut state, "2026-01-01", 0, 1);
        let snapshot = widget_snapshot(&state, "2026-01-01");
        assert_eq!(snapshot.v, 1);
        let deadline = 2 + rest;
        for day in 1..=deadline + 1 {
            let forecast = &snapshot.streak_by_day[&format!("2026-01-{day:02}")];
            assert_eq!(forecast.n, u32::from(day <= deadline));
            assert_eq!(forecast.done, day == 1);
            assert_eq!(forecast.due, day == deadline);
        }
        let expired = widget_snapshot(&state, &format!("2026-01-{:02}", deadline + 1));
        assert!(expired.streak_by_day[&format!("2026-01-{deadline:02}")].due);
    }
}

#[test]
fn widget_deadline_looks_beyond_the_last_forecast_day() {
    // Simulate moving the device clock back after logging a workout.
    for rest in 0..=2 {
        for due in [false, true] {
            let mut state = AppState::default();
            state.settings.streak_rest_days = rest;
            let last = 15 - rest - u8::from(due);
            record(&mut state, &format!("2026-01-{last:02}"), 0, 1);
            let snapshot = widget_snapshot(&state, "2026-01-01");
            assert_eq!(snapshot.streak_by_day.len(), 16);
            let end = &snapshot.streak_by_day["2026-01-15"];
            assert_eq!(end.n, 1);
            assert_eq!(end.due, due);
            assert_eq!(end.due, streak(&state, "2026-01-16").current == 0);
        }
    }
}

#[test]
fn widget_and_edits() {
    assert_eq!(
        [0, 1, 4, 5, 9, 10, 15, 16].map(intensity),
        [0, 1, 1, 2, 2, 3, 3, 4]
    );
    let mut s = AppState::default();
    s.settings.streak_rest_days = 0;
    record(&mut s, "2025-01-01", 0, 1);
    record(&mut s, "2026-12-29", 0, 5);
    let w = widget_snapshot(&s, "2026-12-29");
    assert_eq!(w.days.len(), 1);
    assert_eq!(w.days["2026-12-29"], 2);
    assert_eq!(w.streak_by_day.len(), 16);
    assert!(w.streak_by_day["2026-12-29"].done);
    assert_eq!(w.streak_by_day["2026-12-30"].n, 1);
    assert_eq!(w.streak_by_day["2026-12-31"].n, 0);
    assert_eq!(best(&s, "squat").unwrap().reps, 12);
    s.edit_set("w1s0", 5, 5000).unwrap();
    assert_eq!(progress(&s, "squat")["2026-12-29"].weight_g, 5000);
    assert_eq!(new_bests(&s, &s.workouts[1]).len(), 1);
    s.delete_set("w0s0").unwrap();
    assert_eq!(s.workouts.len(), 1);
}
#[test]
fn every_starter_is_linked() {
    let state = AppState::default();
    assert_eq!(state.animations.len(), 12);
    for animation in &state.animations {
        assert!(
            state
                .exercises
                .iter()
                .any(|x| x.animation_id.as_ref() == Some(&animation.id)),
            "{}",
            animation.id
        );
    }
}

#[test]
fn every_built_in_move_is_shown() {
    let mut state = AppState::default();
    // An older diary keeps its own copies. The app shows the current ones.
    state
        .animations
        .iter_mut()
        .for_each(|a| a.keyframes.truncate(1));
    let mut seen = std::collections::HashSet::new();
    for x in &state.exercises {
        let motion = state.movement(x).unwrap_or_else(|| panic!("{}", x.id));
        assert!(motion.keyframes.len() > 1 || x.id == "plank", "{}", x.id);
        assert!(seen.insert(&motion.id), "{}", x.id);
    }
    assert_eq!(seen.len(), anim::starters().len());
    let mut own = state.exercises[0].clone();
    (own.id, own.custom, own.animation_id) = ("squat".into(), true, None);
    assert!(state.movement(&own).is_none());
    // Adjusted once, the adjusted one is shown.
    let mut mine = state
        .movement(state.exercise("leg-press").unwrap())
        .unwrap()
        .clone();
    (mine.id, mine.starter) = ("mine".into(), false);
    state.attach("leg-press", mine.clone()).unwrap();
    assert_eq!(
        state.movement(state.exercise("leg-press").unwrap()),
        Some(&mine)
    );
    state.validate().unwrap();
}

#[test]
fn skipping_a_break_keeps_the_set_and_next_rest_duration() {
    let mut s = AppState::default();
    assert_eq!(s.rest_status(100), RestStatus::Idle);
    s.start("w".into(), 100, 0).unwrap();
    s.select("squat").unwrap();
    s.log("first".into(), 8, 0, 500).unwrap();
    s.set_rest("squat", 105).unwrap();
    assert_eq!(
        s.rest_status(1500),
        RestStatus::Running {
            seconds: 104,
            duration: 105
        }
    );
    s.skip_rest();
    assert!(s.active.as_ref().unwrap().timer.is_none());
    assert_eq!(s.rest_status(1500), RestStatus::Ready);
    assert_eq!(s.rest_secs("squat"), 105);
    s.validate().unwrap();
    let mut s: AppState = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
    assert_eq!(s.rest_status(1600), RestStatus::Ready);
    assert_eq!(s.active.as_ref().unwrap().workout.sets.len(), 1);
    s.log("second".into(), 8, 0, 2000).unwrap();
    assert_eq!(
        s.rest_status(2000),
        RestStatus::Running {
            seconds: 105,
            duration: 105
        }
    );
    assert_eq!(s.rest_status(107000), RestStatus::Ready);
    s.select("plank").unwrap();
    assert_eq!(s.rest_status(107000), RestStatus::Idle);
}
