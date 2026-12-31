//! Hand-authored side views. Endpoints are authored in stage coordinates
//! so that adjacent poses share the same floor and hand contacts.
use crate::{Animation, FigureStyle, Joint, Keyframe, Limb, Point, Pose, Prop, Rig};
use std::sync::OnceLock;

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
        rig: None,
    }
}

/// A loop of several poses, each with its travel and rest.
fn sequence(id: &str, name: &str, prop: Prop, frames: Vec<(Pose, u32, u32)>) -> Animation {
    Animation {
        id: format!("starter-{id}"),
        name: name.into(),
        starter: true,
        prop,
        keyframes: frames
            .into_iter()
            .map(|(pose, move_ms, hold_ms)| Keyframe {
                pose,
                move_ms,
                hold_ms,
            })
            .collect(),
        ..Animation::default()
    }
}

fn on(rig: Rig, mut a: Animation) -> Animation {
    a.rig = Some(rig);
    a
}

/// Feet that are apart, one point for each side.
fn step(p: &mut Pose, feet: [Point; 2]) {
    for (i, foot) in feet.into_iter().enumerate() {
        let sign = if i == 0 { -1. } else { 1. };
        p.move_joint(
            Joint::Foot(i),
            foot + Point::new(11. * sign, 0.),
            FigureStyle::default(),
        );
    }
}

/// One stride in eight even steps. The legs are half a stride apart.
fn walk() -> Vec<(Pose, u32, u32)> {
    // Ahead of the hips, height and toes of one foot, from heel strike on.
    const STRIDE: [(f32, f32, f32); 8] = [
        (26., 0., -14.),
        (13., 0., 0.),
        (0., 0., 0.),
        (-14., 0., 4.),
        (-28., 5., 30.),
        (-26., 17., 48.),
        (2., 17., 18.),
        (23., 8., -8.),
    ];
    (0..8)
        .map(|i| {
            let bob = [2., 0.5, -0.5, 0.5][i % 4];
            let mut p = body(150., 179. + bob, -87., -90., [150., 284.], [160., 170.]);
            let at = [STRIDE[(i + 4) % 8], STRIDE[i]];
            step(&mut p, at.map(|(x, up, _)| Point::new(150. + x, 284. - up)));
            p.toes = at.map(|a| a.2);
            // Each arm swings with the opposite leg.
            let swing = 24. * (i as f32 * std::f32::consts::FRAC_PI_4).cos();
            p.arms = [-swing, swing].map(|by| Limb {
                upper: 92. + by,
                lower: 38. + 0.7 * by,
            });
            (p, 140, 0)
        })
        .collect()
}

/// One turn of the pedals.
fn pedal() -> Vec<(Pose, u32, u32)> {
    (0..8)
        .map(|i| {
            let mut p = body(116., 160., -58., -72., [146., 246.], [197., 142.]);
            let angle = i as f32 * 45.;
            step(
                &mut p,
                [angle + 180., angle].map(|a| Point::new(146., 246.).offset(a, 15.)),
            );
            p.toes = [angle + 180., angle].map(|a| 10. + 12. * a.to_radians().cos());
            (p, 115, 0)
        })
        .collect()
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

/// A built-in movement by its ID.
pub fn starter(id: &str) -> Option<&'static Animation> {
    static ALL: OnceLock<Vec<Animation>> = OnceLock::new();
    ALL.get_or_init(starters).iter().find(|a| a.id == id)
}

pub fn starters() -> Vec<Animation> {
    let standing = |hands| body(156., 176.5, -90., -90., [156., 284.], hands);
    let seated = |hands| body(126., 226., -97., -90., [178., 284.], hands);
    let hinged = |hands| body(121., 191., -38., -38., [150., 284.], hands);
    // Pivot a straight body around the feet. The shoulders travel in an
    // arc, while the palms stay flat on the same spot.
    let push = |angle: f32| {
        // The heels are up: toes on the floor, ankles above them.
        let heels = Point::new(40., 269.);
        let hips = heels.offset(angle, 108.);
        let mut p = body(
            hips.x,
            hips.y,
            angle,
            angle,
            [heels.x, heels.y],
            [211., 284.],
        );
        p.toes = [72.; 2];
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
            ..Pose::default()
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
            Joint::Foot(1),
            Point::new(227., 284.),
            FigureStyle::default(),
        );
        p.move_joint(
            Joint::Foot(0),
            Point::new(92., 271.),
            FigureStyle::default(),
        );
        p.toes[0] = 58.;
        p
    };

    let reclined = |foot: Point| {
        let mut p = body(112., 236., -128., -112., [foot.x, foot.y], [120., 246.]);
        p.toes = [-118.; 2];
        p
    };
    // On a machine, with both shins at one angle.
    let knees = |shin: f32| {
        let mut p = seated([124., 230.]);
        p.hips.y = 224.;
        p.legs = [Limb {
            upper: 1.,
            lower: shin,
        }; 2];
        p.toes = [shin - 90.; 2];
        p
    };
    let fly = |open| {
        let mut p = seated([190., 158.]);
        p.arms = [Limb {
            upper: 6.,
            lower: -10.,
        }; 2];
        p.open[0] = open;
        p
    };
    let apart = |open| {
        let mut p = seated([146., 224.]);
        p.open[1] = open;
        p
    };
    let raise = |open| {
        let mut p = standing([160., 180.]);
        p.arms = [Limb {
            upper: 90.,
            lower: 78.,
        }; 2];
        p.open[0] = open;
        p
    };
    let goblet = |mut p: Pose| {
        p.open[0] = -14.;
        p
    };
    let calves = |lift: f32| {
        let toe = Point::new(172., 284.);
        let (sin, cos) = lift.to_radians().sin_cos();
        let foot = toe - Point::new(16. * cos, 16. * sin);
        let mut p = body(
            foot.x,
            176.5 - 16. * sin,
            -89.,
            -90.,
            [foot.x, foot.y],
            [204., 170.],
        );
        p.toes = [lift; 2];
        p
    };
    let bridge = |x: f32, y: f32, torso: f32| body(x, y, torso, -174., [206., 284.], [157., 281.]);
    let crunch =
        |torso: f32, neck: f32, hands: [f32; 2]| body(150., 274., torso, neck, [204., 284.], hands);
    let cable = |torso: f32, hands: [f32; 2]| {
        let mut p = body(104., 246., torso, 0.5 * torso - 45., [204., 262.], hands);
        p.toes = [-52.; 2];
        p
    };
    let row = |x: f32, torso: f32, hands: [f32; 2]| {
        let mut p = body(x, 254., torso, torso + 8., [202., 264.], hands);
        p.toes = [-38.; 2];
        p
    };

    let mut plank = push(-9.5);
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
        movement("push-up", "Push-up", Prop::None, push(-20.5), push(-4.)),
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
        on(
            Rig::Pulldown,
            movement(
                "lat-pulldown",
                "Lat pulldown",
                Prop::Cable,
                seated([145., 80.]),
                seated([148., 162.]),
            ),
        ),
        movement(
            "bent-over-row",
            "Bent-over row",
            Prop::Barbell,
            hinged([183., 224.]),
            hinged([151., 173.]),
        ),
        on(
            Rig::ChestPress,
            movement(
                "chest-press",
                "Chest press",
                Prop::Seat,
                seated([145., 159.]),
                seated([190., 156.]),
            ),
        ),
        movement(
            "bench-press",
            "Dumbbell bench press",
            Prop::BenchDumbbells,
            press(151.),
            press(207.),
        ),
        on(
            Rig::Row,
            movement(
                "seated-row",
                "Seated row",
                Prop::Cable,
                seated([190., 165.]),
                seated([140., 180.]),
            ),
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
        on(
            Rig::LegPress,
            movement(
                "leg-press",
                "Leg press",
                Prop::None,
                reclined(Point::new(170., 202.)),
                reclined(Point::new(196., 187.)),
            ),
        ),
        on(
            Rig::LegExtension,
            movement(
                "leg-extension",
                "Leg extension",
                Prop::Seat,
                knees(100.),
                knees(8.),
            ),
        ),
        on(
            Rig::LegCurl,
            movement(
                "leg-curl",
                "Seated leg curl",
                Prop::Seat,
                knees(10.),
                knees(112.),
            ),
        ),
        on(
            Rig::ChestFly,
            movement("chest-fly", "Chest fly", Prop::Seat, fly(76.), fly(-8.)),
        ),
        on(
            Rig::CableRow,
            movement(
                "cable-row",
                "Cable row",
                Prop::Cable,
                cable(-82., [186., 190.]),
                cable(-97., [122., 210.]),
            ),
        ),
        on(
            Rig::Pushdown,
            movement(
                "triceps-pushdown",
                "Triceps pushdown",
                Prop::Cable,
                body(150., 176.5, -86., -88., [150., 284.], [186., 122.]),
                body(150., 176.5, -86., -88., [150., 284.], [178., 179.]),
            ),
        ),
        on(
            Rig::Abductor,
            movement(
                "hip-abduction",
                "Hip abduction",
                Prop::Seat,
                apart(-4.),
                apart(38.),
            ),
        ),
        on(
            Rig::Rail,
            movement(
                "calf-raise",
                "Calf raise",
                Prop::None,
                calves(0.),
                calves(46.),
            ),
        ),
        movement(
            "bridge",
            "Glute bridge",
            Prop::None,
            bridge(150., 274., 180.),
            bridge(143.6, 243., 156.5),
        ),
        movement(
            "crunch",
            "Crunch",
            Prop::None,
            crunch(180., -176., [114., 254.]),
            crunch(-154., -136., [120., 236.]),
        ),
        movement(
            "lateral-raise",
            "Lateral raise",
            Prop::Dumbbells,
            raise(7.),
            raise(86.),
        ),
        on(
            Rig::Goblet,
            movement(
                "goblet-squat",
                "Goblet squat",
                Prop::Dumbbells,
                goblet(standing([184., 122.])),
                goblet(body(118., 231., -62., -83., [156., 284.], [180., 184.])),
            ),
        ),
        on(
            Rig::Treadmill,
            sequence("treadmill", "Treadmill walk", Prop::None, walk()),
        ),
        on(
            Rig::Bike,
            sequence("bike", "Exercise bike", Prop::Seat, pedal()),
        ),
        on(
            Rig::Rower,
            sequence(
                "rower",
                "Rowing machine",
                Prop::Cable,
                vec![
                    (row(150., -66., [214., 214.]), 620, 60),
                    (row(110., -72., [182., 208.]), 420, 0),
                    (row(101., -112., [112., 214.]), 520, 120),
                    (row(108., -70., [182., 208.]), 760, 0),
                ],
            ),
        ),
    ]
}
