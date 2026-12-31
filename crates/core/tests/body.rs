use burnout_core::*;

const TODAY: &str = "2026-12-31";

fn body(kg: u32, cm: u32, born: i32, sex: Option<Sex>, goal: Goal) -> Body {
    let mut body = Body {
        height_mm: Some(cm * 10),
        birth_year: Some(born),
        sex,
        goal,
        activity: Activity::Medium,
        ..Default::default()
    };
    body.weigh(TODAY, kg * 1000).unwrap();
    body
}

#[test]
fn targets_follow_the_published_formula() {
    // Resting: 10*80 + 6.25*180 - 5*30 + 5 = 1780. Times 1.55 = 2759.
    let plan = |goal| {
        body(80, 180, 1996, Some(Sex::Male), goal)
            .plan(TODAY)
            .unwrap()
    };
    let keep = plan(Goal::Keep);
    assert_eq!((keep.kcal, keep.burn), (2750, 2750));
    assert_eq!(keep.protein_mg, 130_000);
    assert_eq!(plan(Goal::Lose).kcal, 2250);
    assert_eq!(plan(Goal::Lose).protein_mg, 160_000);
    assert_eq!(plan(Goal::Gain).kcal, 3050);
    // The unspecified constant lies between the two.
    let of = |sex| body(80, 180, 1996, sex, Goal::Keep).plan(TODAY).unwrap();
    assert!(of(Some(Sex::Female)).kcal < of(None).kcal);
    assert!(of(None).kcal < of(Some(Sex::Male)).kcal);
    let mut unknown = body(80, 180, 1996, None, Goal::Keep);
    unknown.height_mm = None;
    assert_eq!(unknown.plan(TODAY), None);
    assert_eq!(Body::default().plan(TODAY), None);
}

#[test]
fn a_deficit_stays_moderate_and_is_not_offered_to_everyone() {
    for kg in (40..200).step_by(5) {
        for born in [1940, 1970, 2000] {
            for sex in [None, Some(Sex::Female), Some(Sex::Male)] {
                let p = body(kg, 170, born, sex, Goal::Lose).plan(TODAY).unwrap();
                assert!(p.kcal <= p.burn && p.kcal + 550 >= p.burn, "{kg} {p:?}");
                assert!(p.kcal >= 1200.min(p.burn));
            }
        }
    }
    let small = body(50, 175, 1996, None, Goal::Lose).plan(TODAY).unwrap();
    assert_eq!(small.caution, Some(Caution::Underweight));
    assert_eq!(small.kcal, small.burn);
    let young = body(80, 175, 2010, None, Goal::Lose).plan(TODAY).unwrap();
    assert_eq!(young.caution, Some(Caution::Underage));
    assert_eq!(young.kcal, young.burn);
    // Protein does not grow in step with body fat.
    let heavy = body(160, 175, 1996, None, Goal::Lose).plan(TODAY).unwrap();
    assert!(heavy.protein_mg < 220_000, "{heavy:?}");
}

#[test]
fn weigh_ins_are_checked_and_bounded() {
    let mut b = Body::default();
    assert!(b.weigh(TODAY, 1_000).is_err());
    assert!(b.weigh("yesterday", 80_000).is_err());
    let first = "2000-01-01".parse::<NaiveDate>().unwrap();
    for i in 0..MAX_WEIGH_INS as u64 + 2 {
        b.weigh(&(first + Days::new(i)).to_string(), 80_000)
            .unwrap();
    }
    assert_eq!(b.weights.len(), MAX_WEIGH_INS);
    assert!(!b.weights.contains_key("2000-01-02"));
    let mut state = AppState::default();
    state.settings.body = Some(b);
    state.validate().unwrap();
    let body = state.settings.body.as_mut().unwrap();
    body.weights.insert("2026-1-1".into(), 80_000);
    assert!(state.validate().is_err());
}

#[test]
fn a_target_someone_changed_is_theirs() {
    let mut state = AppState::default();
    assert!(!state.follows_plan(TODAY));
    let b = body(80, 180, 1996, None, Goal::Keep);
    let plan = b.plan(TODAY).unwrap();
    state.settings.body = Some(b);
    state.use_plan(plan);
    assert!(state.follows_plan(TODAY));
    let born = state.settings.body.as_ref().unwrap().birth_year.unwrap();
    for year in 0..10 {
        // A birthday alone never turns a suggestion into someone's own target.
        let b = body(80, 180, born - year, None, Goal::Keep);
        state.use_plan(b.plan("2026-12-31").unwrap());
        state.settings.body = Some(b);
        assert!(state.follows_plan("2027-01-01"));
    }
    state.settings.kcal_target = Some(plan.kcal + 100);
    assert!(!state.follows_plan(TODAY));
}

#[test]
fn a_merged_backup_adds_weigh_ins_and_keeps_local_details() {
    let mut old = AppState::default();
    let mut b = body(82, 180, 1990, None, Goal::Lose);
    b.weights.insert("2026-01-01".into(), 90_000);
    old.settings.body = Some(b);
    let file = export(&old, 100, "1.0.0").unwrap();
    let mut empty = AppState::default();
    import(&mut empty, &file, ImportMode::Merge).unwrap();
    assert_eq!(empty.settings.body, old.settings.body);
    let mut local = AppState::default();
    local.settings.body = Some(body(80, 180, 1990, None, Goal::Gain));
    import(&mut local, &file, ImportMode::Merge).unwrap();
    let merged = local.settings.body.unwrap();
    assert_eq!(merged.goal, Goal::Gain);
    assert_eq!(merged.weights[TODAY], 80_000);
    assert_eq!(merged.weights["2026-01-01"], 90_000);
}

#[test]
fn height_follows_the_weight_unit_until_it_is_chosen() {
    let mut state = AppState::default();
    // Saved by a version that knew one unit only.
    assert!(serde_json::to_value(&state).unwrap()["settings"]["height_unit"].is_null());
    assert_eq!(state.settings.height_unit(), HeightUnit::Cm);
    state.settings.unit = Unit::Lb;
    assert_eq!(state.settings.height_unit(), HeightUnit::Ft);
    state.settings.height_unit = Some(HeightUnit::Cm);
    let file = export(&state, 100, "1.0.0").unwrap();
    let mut other = AppState::default();
    import(&mut other, &file, ImportMode::Replace).unwrap();
    assert_eq!(other.settings.height_unit(), HeightUnit::Cm);
}
