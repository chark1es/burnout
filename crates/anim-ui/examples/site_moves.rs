//! Writes the figures the website shows, from the app's own movements:
//! cargo run -p burnout-anim-ui --example site_moves > site/static/moves.json
// The site draws flat line figures and blends between frames by number, so it
// keeps this small side-view drawing instead of the app's shaded one.
use burnout_anim::{Animation, Point, Prop, Skeleton, sample};
use std::fmt::Write;

const STEPS: usize = 12;

fn line(path: &mut String, points: &[Point]) {
    for (i, p) in points.iter().enumerate() {
        let op = if i == 0 { 'M' } else { 'L' };
        let _ = write!(path, "{op}{:.2} {:.2}", p.x, p.y);
    }
}

fn limbs(s: Skeleton, i: usize) -> String {
    let mut path = String::new();
    line(
        &mut path,
        &[s.shoulders, s.arms[i][0], s.arms[i][1], s.arms[i][2]],
    );
    line(
        &mut path,
        &[s.hips, s.legs[i][0], s.legs[i][1], s.legs[i][2], s.toes[i]],
    );
    path
}

fn equipment(a: &Animation, s: Skeleton) -> (String, String) {
    let rest_pose = a.keyframes[0].pose;
    let mut frame = String::new();
    let mut grips = String::new();
    let hands = s.arms.map(|arm| arm[2]);
    let rest = rest_pose.skeleton(a.figure);
    let center = Point::new(
        (hands[0].x + hands[1].x) * 0.5,
        (hands[0].y + hands[1].y) * 0.5,
    );
    let side = rest_pose.facing;
    let unit = a.figure.height;
    let seat = |x, y| rest.hips + Point::new(x * side * unit, y * unit);
    let seat_base = |path: &mut String| {
        line(path, &[seat(-19., 10.), seat(32., 10.)]);
        line(path, &[seat(5., 10.), seat(5., 54.)]);
        line(path, &[seat(-15., 54.), seat(25., 54.)]);
    };
    match a.prop {
        Prop::None => {}
        Prop::Bench | Prop::BenchDumbbells => {
            line(&mut frame, &[seat(16., 10.), seat(-122., 10.)]);
            for x in [0., -98.] {
                line(&mut frame, &[seat(x, 10.), seat(x, 54.)]);
            }
        }
        Prop::Seat => {
            seat_base(&mut frame);
            line(&mut frame, &[seat(-19., 10.), seat(-24., -72.)]);
            for p in hands {
                line(&mut grips, &[p.offset(-90., 9.), p.offset(90., 9.)]);
            }
        }
        Prop::Cable => {
            // The first pose determines the fixed pulley position.
            let overhead = rest.arms[0][2].y < rest.shoulders.y - 20.;
            let pulley = if overhead {
                Point::new(
                    (rest.arms[0][2].x + rest.arms[1][2].x) * 0.5,
                    rest.arms[0][2].y - 30.,
                )
            } else {
                rest.arms[1][2] + Point::new(side * 26., 0.)
            };
            if rest.legs[0][1].y < rest.hips.y + 22. {
                seat_base(&mut frame);
            }
            line(&mut frame, &[pulley, center]);
            line(
                &mut grips,
                &[
                    hands[0].offset(180., 6. * side),
                    hands[0],
                    hands[1],
                    hands[1].offset(0., 6. * side),
                ],
            );
        }
        Prop::Barbell => {
            let angle = (hands[1].y - hands[0].y)
                .atan2(hands[1].x - hands[0].x)
                .to_degrees();
            let left = hands[0].offset(angle, -14.);
            let right = hands[1].offset(angle, 14.);
            line(&mut frame, &[left, right]);
            for p in [left, right] {
                line(
                    &mut grips,
                    &[p.offset(angle + 90., 19.), p.offset(angle - 90., 19.)],
                );
            }
        }
        Prop::Dumbbells => {}
    }
    if matches!(a.prop, Prop::Dumbbells | Prop::BenchDumbbells) {
        for p in hands {
            line(&mut frame, &[p.offset(0., -8.), p.offset(0., 8.)]);
            for x in [-8., 8.] {
                let q = p + Point::new(x, 0.);
                line(&mut grips, &[q.offset(-90., 7.), q.offset(90., 7.)]);
            }
        }
    }
    (frame, grips)
}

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
                    let s = sample(a, t).skeleton(a.figure);
                    let (gear, grips) = equipment(a, s);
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
