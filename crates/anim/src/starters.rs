//! Hand-authored side views. Endpoints are authored in stage coordinates
//! so that adjacent poses share the same floor and hand contacts.
use crate::{Animation, FigureStyle, Joint, Keyframe, Limb, Point, Pose, Prop};

fn body(x: f32, y: f32, torso: f32, neck: f32, feet: [f32; 2], hands: [f32; 2]) -> Pose {
    let mut pose = Pose {
        hips: Point::new(x, y),
        torso,
        neck,
        ..Pose::default()
    };
    for i in 0..2 {
        let sign = if i == 0 { -1. } else { 1. };
        pose.move_joint(
            Joint::Foot(i),
            Point::new(feet[0] + 11. * sign, feet[1]),
            FigureStyle::default(),
        );
        pose.move_joint(
            Joint::Hand(i),
            Point::new(hands[0] + 10. * sign, hands[1]),
            FigureStyle::default(),
        );
    }
    pose
}

fn movement(id: &str, name: &str, prop: Prop, start: Pose, finish: Pose) -> Animation {
    Animation {
        id: format!("starter-{id}"),
        name: name.into(),
        figure: FigureStyle::default(),
        starter: true,
        prop,
        keyframes: vec![
            Keyframe {
                pose: start,
                move_ms: 1300,
                hold_ms: 350,
            },
            Keyframe {
                pose: finish,
                move_ms: 1050,
                hold_ms: 300,
            },
        ],
    }
}

/// The figure on the first screen: down, up and overhead. Not in the library.
pub fn warm_up() -> Animation {
    let standing = |hands| body(156., 176.5, -90., -90., [156., 284.], hands);
    let racked = standing([188., 100.]);
    let low = body(120., 229., -66., -84., [156., 284.], [186., 150.]);
    let frame = |pose, move_ms, hold_ms| Keyframe {
        pose,
        move_ms,
        hold_ms,
    };
    Animation {
        id: "warm-up".into(),
        name: "A figure squatting and lifting two dumbbells".into(),
        prop: Prop::Dumbbells,
        keyframes: vec![
            frame(racked, 1150, 260),
            frame(low, 820, 160),
            frame(racked, 700, 0),
            frame(standing([164., 26.]), 1000, 340),
        ],
        ..Animation::default()
    }
}

pub fn starters() -> Vec<Animation> {
    let standing = |hands| body(156., 176.5, -90., -90., [156., 284.], hands);
    let seated = |hands| body(126., 226., -97., -90., [178., 284.], hands);
    let hinged = |hands| body(121., 191., -38., -38., [150., 284.], hands);
    // Pivot a straight body around the feet. The shoulders travel in an
    // arc, while the palms stay flat on the same spot.
    let push = |angle: f32| {
        let hips = Point::new(40., 284.).offset(angle, 108.);
        let mut p = body(hips.x, hips.y, angle, angle, [40., 284.], [211., 284.]);
        p.legs = [Limb {
            upper: 180. + angle,
            lower: 180. + angle,
        }; 2];
        p
    };
    let press = |y| {
        let mut p = Pose {
            hips: Point::new(124., 230.),
            torso: 0.,
            neck: 0.,
            facing: -1.,
            legs: [Limb {
                upper: 180.,
                lower: 90.,
            }; 2],
            arms: [Limb {
                upper: 180.,
                lower: -90.,
            }; 2],
        };
        for i in 0..2 {
            let sign = if i == 0 { 1. } else { -1. };
            p.move_joint(
                Joint::Foot(i),
                Point::new(69. + sign * 11., 284.),
                FigureStyle::default(),
            );
            p.move_joint(
                Joint::Hand(i),
                Point::new(191. + sign * 11., y),
                FigureStyle::default(),
            );
        }
        p
    };
    let curl = |forearm| {
        let mut pose = standing([171., 182.]);
        pose.arms = [
            Limb {
                upper: 95.,
                lower: forearm,
            },
            Limb {
                upper: 84.,
                lower: forearm - 5.,
            },
        ];
        pose
    };
    let lunge = |x, y| {
        let mut p = body(x, y, -83., -89., [160., 284.], [x + 35., y - 44.]);
        p.move_joint(
            Joint::Foot(0),
            Point::new(92., 284.),
            FigureStyle::default(),
        );
        p.move_joint(
            Joint::Foot(1),
            Point::new(227., 284.),
            FigureStyle::default(),
        );
        p
    };

    let mut plank = push(-13.);
    plank.arms = [Limb {
        upper: 90.,
        lower: 0.,
    }; 2];
    vec![
        movement(
            "squat",
            "Squat",
            Prop::None,
            standing([192., 124.]),
            body(118., 231., -58., -83., [156., 284.], [211., 160.]),
        ),
        movement("push-up", "Push-up", Prop::None, push(-25.), push(-8.)),
        movement(
            "shoulder-press",
            "Dumbbell shoulder press",
            Prop::Dumbbells,
            standing([189., 99.]),
            standing([165., 25.]),
        ),
        movement(
            "biceps-curl",
            "Biceps curl",
            Prop::Dumbbells,
            curl(72.),
            curl(-56.),
        ),
        movement(
            "lat-pulldown",
            "Lat pulldown",
            Prop::Cable,
            seated([145., 80.]),
            seated([148., 162.]),
        ),
        movement(
            "bent-over-row",
            "Bent-over row",
            Prop::Barbell,
            hinged([183., 224.]),
            hinged([151., 173.]),
        ),
        movement(
            "chest-press",
            "Chest press",
            Prop::Seat,
            seated([145., 159.]),
            seated([190., 156.]),
        ),
        movement(
            "bench-press",
            "Dumbbell bench press",
            Prop::BenchDumbbells,
            press(151.),
            press(207.),
        ),
        movement(
            "seated-row",
            "Seated row",
            Prop::Cable,
            seated([190., 165.]),
            seated([140., 190.]),
        ),
        Animation {
            id: "starter-plank".into(),
            name: "Plank".into(),
            starter: true,
            keyframes: vec![Keyframe {
                pose: plank,
                ..Keyframe::default()
            }],
            ..Animation::default()
        },
        movement(
            "lunge",
            "Lunge",
            Prop::None,
            lunge(160., 201.),
            lunge(175., 233.),
        ),
        movement(
            "deadlift",
            "Dumbbell deadlift",
            Prop::Dumbbells,
            body(120., 222., -36., -36., [156., 284.], [180., 258.]),
            standing([177., 181.]),
        ),
    ]
}
