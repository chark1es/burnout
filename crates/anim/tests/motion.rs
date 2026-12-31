use burnout_anim::*;
use std::collections::HashSet;

fn close(a: f32, b: f32) {
    assert!((a - b).abs() < 0.001, "{a} vs {b}");
}

fn lengths(p: Pose, style: FigureStyle) {
    let rig = p.skeleton(style);
    let scale = style.limbs * style.height;
    close(
        rig.hips.distance(rig.shoulders),
        74. * style.height * style.torso,
    );
    for arm in rig.arms {
        close(arm[0].distance(arm[1]), 41. * scale);
        close(arm[1].distance(arm[2]), 40. * scale);
    }
    for leg in rig.legs {
        close(leg[0].distance(leg[1]), 54. * scale);
        close(leg[1].distance(leg[2]), 54. * scale);
    }
}

#[test]
fn starters_round_trip_and_keep_feet_planted() {
    let motions = starters();
    let mut ids = HashSet::new();
    assert!(motions.len() >= 9);
    for motion in &motions {
        assert!(motion.starter && ids.insert(&motion.id));
        validate(motion).unwrap();
        let json = serde_json::to_string(motion).unwrap();
        assert_eq!(serde_json::from_str::<Animation>(&json).unwrap(), *motion);
        let rest = motion.keyframes[0].pose.skeleton(motion.figure);
        let steps = [
            "leg-press",
            "leg-extension",
            "leg-curl",
            "calf-raise",
            "treadmill",
            "bike",
        ];
        let planted = !steps.contains(&motion.id.trim_start_matches("starter-"));
        for step in 0..64 {
            let pose = sample(motion, f64::from(duration_ms(motion) * step) / 64.);
            let rig = pose.skeleton(motion.figure);
            lengths(pose, motion.figure);
            for i in 0..2 {
                if planted {
                    let moved = rest.legs[i][2].distance(rig.legs[i][2]);
                    assert!(moved < 0.01, "{} {moved}", motion.id);
                }
                if motion.id == "starter-push-up" {
                    close(rest.arms[i][2].distance(rig.arms[i][2]), 0.);
                }
            }
        }
    }
}

/// Phones update at different times. What one saves, the other must read.
#[test]
fn machines_never_stop_another_version_from_reading() {
    let press = starter("starter-leg-press").unwrap();
    let mut json = serde_json::to_value(press).unwrap();
    assert_eq!(
        (&json["prop"], &json["rig"]),
        (&"none".into(), &"leg_press".into())
    );
    json["rig"] = "from_a_newer_app".into();
    let read: Animation = serde_json::from_value(json).unwrap();
    assert_eq!((read.rig, &read.keyframes), (None, &press.keyframes));
    // Without the new fields a record is what it always was.
    let plain = serde_json::to_value(starter("starter-squat").unwrap()).unwrap();
    assert!(plain.get("rig").is_none());
    let pose = &plain["keyframes"][0]["pose"];
    assert!(pose.get("open").is_none() && pose.get("toes").is_none());
}

#[test]
fn an_even_pace_never_stalls() {
    let walk = starter("starter-treadmill").unwrap();
    let foot = |t: f64| sample(walk, t).skeleton(walk.figure).legs[1][2];
    for step in 0..100 {
        let t = f64::from(duration_ms(walk)) * f64::from(step) / 100.;
        assert!(foot(t).distance(foot(t + 40.)) > 0.8, "{t}");
    }
}

#[test]
fn endpoints_holds_and_loop_seam() {
    let mut a = starters().remove(0);
    let start = a.keyframes[0];
    let end = a.keyframes[1];
    let second = f64::from(start.hold_ms + start.move_ms);
    let duration = duration_ms(&a) as f64;
    assert_eq!(sample(&a, 0.), start.pose);
    assert_eq!(sample(&a, start.hold_ms as f64), start.pose);
    assert_ne!(sample(&a, second - 500.), start.pose);
    assert_eq!(sample(&a, second), end.pose);
    assert_eq!(sample(&a, second + end.hold_ms as f64), end.pose);
    assert_eq!(sample(&a, duration), start.pose);
    assert_eq!(sample(&a, -25.), sample(&a, duration - 25.));
    a.keyframes[0].hold_ms = 0;
    let duration = duration_ms(&a) as f64;
    let left = sample(&a, duration - 0.1).skeleton(a.figure);
    let right = sample(&a, 0.1).skeleton(a.figure);
    close(left.head.distance(right.head), 0.);
    close(left.arms[0][2].distance(right.arms[0][2]), 0.);
}

#[test]
fn shortest_path_crosses_the_wrap() {
    let mut a = starters().remove(0);
    a.keyframes[0].pose.neck = 175.;
    a.keyframes[1].pose.neck = -175.;
    let k = a.keyframes[0];
    close(
        sample(&a, f64::from(k.hold_ms + k.move_ms / 2)).neck.abs(),
        180.,
    );
}

#[test]
fn dragging_reachable_and_unreachable_targets() {
    let style = FigureStyle {
        height: 1.2,
        limbs: 0.85,
        torso: 0.8,
        ..Default::default()
    };
    let mut p = Pose::default();
    for i in 0..2 {
        for joint in [Joint::Hand(i), Joint::Foot(i)] {
            let arm = joint == Joint::Hand(i);
            let rig = p.skeleton(style);
            let root = if arm { rig.arms[i][0] } else { rig.legs[i][0] };
            let target = root + Point::new(32., 49.);
            p.move_joint(joint, target, style);
            close(p.skeleton(style).position(joint).distance(target), 0.);
            lengths(p, style);
            p.move_joint(joint, Point::new(-999., 1500.), style);
            close(
                p.skeleton(style).position(joint).distance(root),
                if arm { 81. } else { 108. } * style.height * style.limbs,
            );
            lengths(p, style);
            p.move_joint(joint, root, style);
            close(
                p.skeleton(style).position(joint).distance(root),
                if arm { style.height * style.limbs } else { 0. },
            );
            lengths(p, style);
        }
    }
}

#[test]
fn rejects_invalid_imports() {
    let valid = starters().remove(0);
    let reject = |edit: fn(&mut Animation)| {
        let mut a = valid.clone();
        edit(&mut a);
        assert!(validate(&a).is_err(), "{a:?}");
    };
    reject(|a| a.keyframes.clear());
    reject(|a| a.keyframes.resize(MAX_POSES + 1, Keyframe::default()));
    reject(|a| a.keyframes[0].move_ms = 0);
    reject(|a| a.keyframes[0].move_ms = u32::MAX);
    reject(|a| a.keyframes[0].hold_ms = MAX_HOLD_MS + 1);
    reject(|a| a.keyframes[0].pose.hips.x = f32::NAN);
    reject(|a| a.keyframes[0].pose.arms[0].lower = f32::INFINITY);
    reject(|a| a.keyframes[0].pose.torso = 181.);
    reject(|a| a.figure.head = f32::NEG_INFINITY);
    reject(|a| a.figure.limbs = 0.);
    reject(|a| a.figure.thickness = 50.);
    reject(|a| a.keyframes[0].pose.open[0] = 120.);
    reject(|a| a.keyframes[0].pose.toes[1] = f32::NAN);
    reject(|a| a.id = "a".repeat(129));
    reject(|a| a.name = "x".repeat(MAX_NAME + 1));
    reject(|a| a.name = "  ".into());
}

#[test]
fn torso_drag_translates_every_joint_and_mirror_reflects_them() {
    let style = FigureStyle::default();
    let mut p = starters()[0].keyframes[1].pose;
    let before = p.skeleton(style);
    let delta = Point::new(17., -6.);
    p.move_joint(Joint::Torso, before.position(Joint::Torso) + delta, style);
    let moved = p.skeleton(style);
    p.mirror();
    let mirrored = p.skeleton(style);
    for joint in [
        Joint::Head,
        Joint::Shoulders,
        Joint::Hips,
        Joint::Elbow(0),
        Joint::Hand(1),
        Joint::Knee(1),
        Joint::Foot(0),
    ] {
        let target = before.position(joint) + delta;
        close(moved.position(joint).distance(target), 0.);
        close(
            mirrored
                .position(joint)
                .distance(Point::new(320. - target.x, target.y)),
            0.,
        );
    }
}

#[test]
fn one_pose_is_stationary_and_limits_are_inclusive() {
    let mut a = starters().remove(0);
    a.keyframes.truncate(1);
    let first = a.keyframes[0].pose;
    for t in [-100., 0., 1e9] {
        assert_eq!(sample(&a, t), first);
    }
    a.keyframes = vec![
        Keyframe {
            pose: first,
            move_ms: *MOVE_RANGE.end(),
            hold_ms: MAX_HOLD_MS,
        };
        MAX_POSES
    ];
    a.name = "é".repeat(MAX_NAME);
    a.figure.head = *SCALE_RANGE.start();
    a.figure.height = *SCALE_RANGE.end();
    a.figure.thickness = *STROKE_RANGE.end();
    validate(&a).unwrap();
    assert_eq!(
        duration_ms(&a),
        MAX_POSES as u32 * (*MOVE_RANGE.end() + MAX_HOLD_MS)
    );
}
