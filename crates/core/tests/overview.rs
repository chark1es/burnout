use burnout_core::*;

const DAY: i64 = 86_400_000;

fn eat(s: &mut AppState, day: i64, kcal: u32, protein_g: u32) {
    let at_ms = day * DAY + s.foods.len() as i64;
    s.add_food(FoodEntry {
        id: format!("food{}", s.foods.len()),
        day: local_day(at_ms, 0).unwrap(),
        tz_offset_min: 0,
        at_ms,
        name: "Meal".into(),
        detail: String::new(),
        nutrition: Nutrition {
            kcal,
            protein_mg: protein_g * 1000,
            ..Default::default()
        },
        source: FoodSource::Manual,
        edited: false,
        items: vec![],
    })
    .unwrap();
}

fn train(s: &mut AppState, day: i64, exercise: &str, sets: &[(u32, u32)]) {
    let start = day * DAY;
    s.start(format!("workout{day}{exercise}"), start, 0)
        .unwrap();
    s.select(exercise).unwrap();
    for (i, (reps, kg)) in sets.iter().enumerate() {
        let at = start + 60_000 * (i as i64 + 1);
        s.log(format!("{day}-{exercise}-{i}"), *reps, kg * 1000, at)
            .unwrap();
    }
    s.finish(start + 600_000);
}

#[test]
fn an_overview_counts_only_its_own_days() {
    let mut s = AppState::default();
    train(&mut s, 1, "chest-press", &[(10, 20)]);
    train(&mut s, 5, "chest-press", &[(10, 25), (8, 25)]);
    // A first time is not a best, and a hold lifts nothing.
    train(&mut s, 6, "plank", &[(60, 5)]);
    train(&mut s, 9, "chest-press", &[(10, 90)]);
    let o = overview(&s, "1970-01-05", "1970-01-08", "1970-01-10");
    assert_eq!((o.days_trained, o.sets, o.minutes), (2, 3, 20));
    assert_eq!(o.lifted_g, 18 * 25_000);
    assert_eq!(o.bests, 1);
    assert_eq!(o.top, [("chest-press".into(), 2), ("plank".into(), 1)]);
    assert_eq!(
        overview(&s, "1980-01-01", "1980-01-07", "1980-01-07"),
        Overview::default()
    );
}

#[test]
fn averages_leave_out_today_and_days_without_food() {
    let mut s = AppState::default();
    s.settings.kcal_target = Some(2000);
    s.settings.protein_target_mg = Some(100_000);
    eat(&mut s, 0, 1000, 60);
    eat(&mut s, 0, 1200, 60);
    eat(&mut s, 2, 1500, 40);
    eat(&mut s, 4, 100, 2);
    let o = overview(&s, "1970-01-01", "1970-01-05", "1970-01-05");
    assert_eq!(o.food_days, 2);
    assert_eq!(o.average.kcal, 1850);
    assert_eq!(o.average.protein_mg, 80_000);
    assert_eq!((o.kcal_days, o.protein_days), (1, 1));
    let days = food_days(&s, "1970-01-01", "1970-01-05");
    assert_eq!(
        days.values().map(|n| n.kcal).collect::<Vec<_>>(),
        [2200, 1500, 100]
    );
}
