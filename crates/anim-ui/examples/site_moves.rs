//! Writes the figures the website shows, from the app's own movements:
//! cargo run -p burnout-anim-ui --example site_moves > site/static/moves.json
include!("../src/draw.rs");

const STEPS: usize = 12;

fn tenths(path: &str) -> String {
    let mut out = String::new();
    for part in path.split_inclusive([' ', 'M', 'L']) {
        let (number, end) = part.split_at(part.trim_end_matches([' ', 'M', 'L']).len());
        if let Ok(n) = number.parse::<f32>() {
            let _ = write!(out, "{}", (n * 10.).round() / 10.);
        }
        out.push_str(end);
    }
    out
}

fn main() {
    let ids = [
        "squat",
        "push-up",
        "lat-pulldown",
        "seated-row",
        "biceps-curl",
        "deadlift",
    ];
    let library = burnout_anim::starters();
    let moves: Vec<_> = ids
        .iter()
        .map(|id| {
            let a = library
                .iter()
                .find(|a| a.id == format!("starter-{id}"))
                .expect("starter");
            let first = a.keyframes[0];
            let frames: Vec<_> = (0..=STEPS)
                .map(|i| {
                    // Even steps in time, so the easing of the app is kept.
                    let t = first.hold_ms as f64 + first.move_ms as f64 * i as f64 / STEPS as f64;
                    let scene = Scene::new(a, sample(a, t));
                    let s = scene.pose.skeleton(scene.style);
                    let (gear, grips) = equipment(scene, s);
                    let mut near = limbs(s, 1);
                    line(&mut near, &[s.hips, s.shoulders, s.head]);
                    let head = format!("{:.2} {:.2}", s.head.x, s.head.y);
                    let paths = [gear, limbs(s, 0), near, grips, head];
                    format!(
                        "[{}]",
                        paths.map(|p| format!("\"{}\"", tenths(&p))).join(",")
                    )
                })
                .collect();
            format!(
                "{{\"id\":\"{id}\",\"ms\":{},\"frames\":[{}]}}",
                first.move_ms,
                frames.join(",")
            )
        })
        .collect();
    println!("[{}]", moves.join(",\n"));
}
