//! Burnout figure and motion data. Coordinates use a 320 × 320 stage, with
//! positive y down. Angles are absolute degrees clockwise from the right.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Animation {
    pub id: String,
    pub name: String,
    pub figure: FigureStyle,
    pub keyframes: Vec<Keyframe>,
    pub starter: bool,
    pub prop: Prop,
    /// The machine around the figure. It takes the place of `prop`, which
    /// stays as what older apps draw. They skip a field they do not know, but
    /// would refuse the whole record over an unknown `prop`.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "known"
    )]
    pub rig: Option<Rig>,
}

impl Animation {
    /// Walking and pedalling never pause, so they keep an even pace.
    pub fn flows(&self) -> bool {
        matches!(self.rig, Some(Rig::Treadmill | Rig::Bike))
    }
}

/// A machine from a newer app reads as none.
fn known<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Option<Rig>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Any {
        Known(Rig),
        Other(serde::de::IgnoredAny),
    }
    Ok(match Option::<Any>::deserialize(from)? {
        Some(Any::Known(rig)) => Some(rig),
        _ => None,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Keyframe {
    pub pose: Pose,
    /// Travel to the next pose, including from the last to the first.
    pub move_ms: u32,
    /// Time at rest before travelling.
    pub hold_ms: u32,
}

impl Default for Keyframe {
    fn default() -> Self {
        Self {
            pose: Pose::default(),
            move_ms: 1200,
            hold_ms: 200,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Prop {
    #[default]
    None,
    Barbell,
    Dumbbells,
    Cable,
    Bench,
    BenchDumbbells,
    Seat,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rig {
    ChestPress,
    ChestFly,
    Pulldown,
    Row,
    CableRow,
    Pushdown,
    LegPress,
    LegExtension,
    LegCurl,
    Abductor,
    Goblet,
    Rail,
    Treadmill,
    Bike,
    Rower,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ink {
    #[default]
    Inherit,
    Straw,
    Bronze,
    Violet,
    Blue,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct FigureStyle {
    pub height: f32,
    pub limbs: f32,
    pub torso: f32,
    pub thickness: f32,
    pub head: f32,
    pub colour: Ink,
}

impl Default for FigureStyle {
    fn default() -> Self {
        Self {
            height: 1.,
            limbs: 1.,
            torso: 1.,
            thickness: 9.,
            head: 1.,
            colour: Ink::Inherit,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Limb {
    pub upper: f32,
    pub lower: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pose {
    pub hips: Point,
    pub torso: f32,
    pub neck: f32,
    pub facing: f32,
    /// Far side, then near side.
    pub arms: [Limb; 2],
    pub legs: [Limb; 2],
    /// Degrees that arms and legs open to the side, out of the saved plane.
    #[serde(default, skip_serializing_if = "level")]
    pub open: [f32; 2],
    /// Degrees that the toes point below level, far then near.
    #[serde(default, skip_serializing_if = "level")]
    pub toes: [f32; 2],
}

fn level(pair: &[f32; 2]) -> bool {
    *pair == [0.; 2]
}

impl Default for Pose {
    fn default() -> Self {
        Self {
            hips: Point { x: 156., y: 178. },
            torso: -90.,
            neck: -90.,
            facing: 1.,
            arms: [
                Limb {
                    upper: 103.,
                    lower: 87.,
                },
                Limb {
                    upper: 82.,
                    lower: 67.,
                },
            ],
            legs: [
                Limb {
                    upper: 94.,
                    lower: 101.,
                },
                Limb {
                    upper: 79.,
                    lower: 86.,
                },
            ],
            open: [0.; 2],
            toes: [0.; 2],
        }
    }
}

pub fn duration_ms(animation: &Animation) -> u32 {
    animation.keyframes.iter().fold(0u32, |total, k| {
        total.saturating_add(k.move_ms).saturating_add(k.hold_ms)
    })
}

mod rig;
mod space;
mod starters;
pub use rig::{Joint, Skeleton};
pub use space::{Body, Lineup, Spot, Vec3, View};
pub use starters::{starter, starters, warm_up};

/// Starts and lands without a jolt: speed and acceleration are zero at both ends.
fn ease(t: f32) -> f32 {
    t * t * t * (t * (t * 6. - 15.) + 10.)
}

/// Arms follow the body by a beat, the way weight travels through a person.
const LAG: f32 = 0.07;

/// Time wraps in either direction. A hold precedes each move, so velocity
/// goes to zero on both sides of a rest and across the loop seam.
pub fn sample(animation: &Animation, t_ms: f64) -> Pose {
    let frames = &animation.keyframes;
    if frames.len() < 2 || !t_ms.is_finite() {
        return frames.first().copied().unwrap_or_default().pose;
    }
    let mut time = t_ms.rem_euclid(duration_ms(animation) as f64);
    for (i, k) in frames.iter().enumerate() {
        time -= k.hold_ms as f64;
        if time <= 0. {
            return k.pose;
        }
        if time < k.move_ms as f64 {
            let t = (time / k.move_ms as f64) as f32;
            let next = frames[(i + 1) % frames.len()].pose;
            if animation.flows() {
                return k.pose.mix(next, t, t, animation.figure);
            }
            let arms = ((t - LAG) / (1. - LAG)).max(0.);
            return k.pose.mix(next, ease(t), ease(arms), animation.figure);
        }
        time -= k.move_ms as f64;
    }
    frames[0].pose
}

/// Whether the pose is resting at this time, so that little changes.
pub fn holding(animation: &Animation, t_ms: f64) -> bool {
    if animation.keyframes.len() < 2 || !t_ms.is_finite() {
        return true;
    }
    let mut time = t_ms.rem_euclid(f64::from(duration_ms(animation).max(1)));
    for k in &animation.keyframes {
        if time <= f64::from(k.hold_ms) {
            return true;
        }
        time -= f64::from(k.hold_ms) + f64::from(k.move_ms);
        if time < 0. {
            return false;
        }
    }
    false
}

pub const MAX_POSES: usize = 12;
pub const MAX_NAME: usize = 80;
pub const MAX_HOLD_MS: u32 = 10_000;
pub const MOVE_RANGE: std::ops::RangeInclusive<u32> = 100..=10_000;
pub const SCALE_RANGE: std::ops::RangeInclusive<f32> = 0.75..=1.25;
pub const OPEN_RANGE: std::ops::RangeInclusive<f32> = -30.0..=100.0;
pub const TOES_RANGE: std::ops::RangeInclusive<f32> = -120.0..=120.0;
pub const STROKE_RANGE: std::ops::RangeInclusive<f32> = 5.0..=14.0;

pub fn validate(animation: &Animation) -> Result<(), String> {
    if !(1..=MAX_POSES).contains(&animation.keyframes.len()) {
        return Err("Use between 1 and 12 poses.".into());
    }
    if animation.id.trim().is_empty()
        || animation.id.len() > 128
        || animation.id.contains(char::is_control)
    {
        return Err("Invalid animation ID.".into());
    }
    let name = &animation.name;
    if name.trim().is_empty() || name.chars().count() > MAX_NAME || name.contains(char::is_control)
    {
        return Err(format!(
            "Give your move a name up to {MAX_NAME} characters long."
        ));
    }
    let style = animation.figure;
    if ![style.height, style.limbs, style.torso, style.head]
        .iter()
        .all(|n| SCALE_RANGE.contains(n))
        || !STROKE_RANGE.contains(&style.thickness)
    {
        return Err("Figure size is out of range.".into());
    }
    for frame in &animation.keyframes {
        if !MOVE_RANGE.contains(&frame.move_ms) || frame.hold_ms > MAX_HOLD_MS {
            return Err(
                "Choose a travel time from 0.1 to 10 seconds and a hold up to 10 seconds.".into(),
            );
        }
        let p = frame.pose;
        if !(0.0..=320.).contains(&p.hips.x)
            || !(0.0..=320.).contains(&p.hips.y)
            || !(-1.0..=1.).contains(&p.facing)
            || ![p.neck, p.torso]
                .into_iter()
                .chain(
                    p.arms
                        .into_iter()
                        .chain(p.legs)
                        .flat_map(|l| [l.upper, l.lower]),
                )
                .all(|angle| (-180.0..=180.).contains(&angle))
            || !p.open.iter().all(|angle| OPEN_RANGE.contains(angle))
            || !p.toes.iter().all(|angle| TOES_RANGE.contains(angle))
        {
            return Err("A joint is out of range.".into());
        }
    }
    Ok(())
}
