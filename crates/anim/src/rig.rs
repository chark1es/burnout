use crate::{FigureStyle, Limb, Point, Pose};
use std::ops::{Add, Mul, Sub};

impl Add for Point {
    type Output = Point;
    fn add(self, rhs: Point) -> Self::Output {
        Point::new(self.x + rhs.x, self.y + rhs.y)
    }
}
impl Sub for Point {
    type Output = Point;
    fn sub(self, rhs: Point) -> Self::Output {
        Point::new(self.x - rhs.x, self.y - rhs.y)
    }
}

impl Mul<f32> for Point {
    type Output = Point;
    fn mul(self, k: f32) -> Self::Output {
        Point::new(self.x * k, self.y * k)
    }
}

impl Point {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub fn distance(self, other: Self) -> f32 {
        (self.x - other.x).hypot(self.y - other.y)
    }

    pub fn offset(self, degrees: f32, length: f32) -> Self {
        let (sin, cos) = degrees.to_radians().sin_cos();
        Self::new(self.x + length * cos, self.y + length * sin)
    }

    fn angle(self) -> f32 {
        self.y.atan2(self.x).to_degrees()
    }

    fn mix(self, other: Self, t: f32) -> Self {
        Self::new(
            self.x + t * (other.x - self.x),
            self.y + t * (other.y - self.y),
        )
    }
}

impl FigureStyle {
    pub fn head_radius(self) -> f32 {
        15. * self.head * self.height
    }
    fn lengths(self, arm: bool) -> [f32; 2] {
        let unit = self.height * self.limbs;
        if arm {
            [41. * unit, 40. * unit]
        } else {
            [54. * unit; 2]
        }
    }
}

/// Indices are far (0) or near (1). Torso and hips translate the entire pose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Joint {
    Hips,
    Torso,
    Shoulders,
    Head,
    Elbow(usize),
    Hand(usize),
    Knee(usize),
    Foot(usize),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Skeleton {
    pub hips: Point,
    pub shoulders: Point,
    pub head: Point,
    /// Each chain is root, middle joint, end.
    pub arms: [[Point; 3]; 2],
    pub legs: [[Point; 3]; 2],
    pub toes: [Point; 2],
}

impl Skeleton {
    pub fn position(self, joint: Joint) -> Point {
        match joint {
            Joint::Hips => self.hips,
            Joint::Torso => self.hips.mix(self.shoulders, 0.5),
            Joint::Shoulders => self.shoulders,
            Joint::Head => self.head,
            Joint::Elbow(i) => self.arms[i][1],
            Joint::Hand(i) => self.arms[i][2],
            Joint::Knee(i) => self.legs[i][1],
            Joint::Foot(i) => self.legs[i][2],
        }
    }
}

fn wrap(degrees: f32) -> f32 {
    (degrees + 180.).rem_euclid(360.) - 180.
}

fn mix_angle(a: f32, b: f32, t: f32) -> f32 {
    wrap(a + wrap(b - a) * t)
}

impl Limb {
    fn points(self, root: Point, lengths: [f32; 2]) -> [Point; 3] {
        let middle = root.offset(self.upper, lengths[0]);
        [root, middle, middle.offset(self.lower, lengths[1])]
    }

    fn bend(self, fallback: f32) -> f32 {
        let angle = wrap(self.lower - self.upper);
        if angle.abs() < 0.1 {
            fallback
        } else {
            angle.signum()
        }
    }

    // Clamp to the reachable annulus. The law of cosines supplies the
    // relative angle, then rotate the whole chain toward the target.
    fn reach(&mut self, delta: Point, [a, b]: [f32; 2], bend: f32) {
        let d = delta.x.hypot(delta.y).clamp((a - b).abs(), a + b);
        let cos = ((d * d - a * a - b * b) / (2. * a * b)).clamp(-1., 1.);
        let angle = bend * cos.acos();
        let correction = (b * angle.sin()).atan2(a + b * cos);
        self.upper = wrap(delta.angle() - correction.to_degrees());
        self.lower = wrap(self.upper + angle.to_degrees());
    }

    fn turn(&mut self, angle: f32) {
        self.lower = wrap(self.lower + angle - self.upper);
        self.upper = angle;
    }

    fn mix(self, other: Self, t: f32) -> Self {
        Self {
            upper: mix_angle(self.upper, other.upper, t),
            lower: mix_angle(self.lower, other.lower, t),
        }
    }
}

impl Pose {
    pub fn skeleton(self, style: FigureStyle) -> Skeleton {
        let shoulders = self
            .hips
            .offset(self.torso, 74. * style.torso * style.height);
        let head = shoulders.offset(self.neck, 13. * style.height + style.head_radius());
        let roots = |center: Point, i| {
            center
                + Point::new(
                    if i == 0 { -5. } else { 5. } * self.facing * style.height,
                    0.,
                )
        };
        let arms =
            std::array::from_fn(|i| self.arms[i].points(roots(shoulders, i), style.lengths(true)));
        let legs =
            std::array::from_fn(|i| self.legs[i].points(roots(self.hips, i), style.lengths(false)));
        let toes = std::array::from_fn(|i| {
            let (sin, cos) = self.toes[i].to_radians().sin_cos();
            legs[i][2] + Point::new(self.facing * cos, sin) * (17. * style.height)
        });
        Skeleton {
            hips: self.hips,
            shoulders,
            head,
            arms,
            legs,
            toes,
        }
    }

    pub fn move_joint(&mut self, joint: Joint, target: Point, style: FigureStyle) {
        if !target.x.is_finite() || !target.y.is_finite() {
            return;
        }
        let rig = self.skeleton(style);
        let facing = if self.facing < 0. { -1. } else { 1. };
        match joint {
            Joint::Hips | Joint::Torso => {
                let p = self.hips + (target - rig.position(joint));
                self.hips = Point::new(p.x.clamp(0., 320.), p.y.clamp(0., 320.));
            }
            Joint::Head => self.neck = (target - rig.shoulders).angle(),
            Joint::Shoulders => {
                let angle = (target - self.hips).angle();
                self.neck = wrap(self.neck + angle - self.torso);
                self.torso = angle;
            }
            Joint::Elbow(i) => self.arms[i].turn((target - rig.arms[i][0]).angle()),
            Joint::Knee(i) => self.legs[i].turn((target - rig.legs[i][0]).angle()),
            Joint::Hand(i) => self.arms[i].reach(
                target - rig.arms[i][0],
                style.lengths(true),
                self.arms[i].bend(-facing),
            ),
            Joint::Foot(i) => self.legs[i].reach(
                target - rig.legs[i][0],
                style.lengths(false),
                self.legs[i].bend(facing),
            ),
        }
    }

    pub fn mirror(&mut self) {
        self.hips.x = 320. - self.hips.x;
        self.facing = -self.facing;
        self.torso = wrap(180. - self.torso);
        self.neck = wrap(180. - self.neck);
        for limb in self.arms.iter_mut().chain(&mut self.legs) {
            limb.upper = wrap(180. - limb.upper);
            limb.lower = wrap(180. - limb.lower);
        }
    }

    pub(crate) fn mix(self, next: Self, t: f32, arms: f32, style: FigureStyle) -> Self {
        if t <= 0. {
            return self;
        }
        if t >= 1. {
            return next;
        }
        let mut pose = Self {
            hips: self.hips.mix(next.hips, t),
            torso: mix_angle(self.torso, next.torso, t),
            neck: mix_angle(self.neck, next.neck, t),
            facing: self.facing + t * (next.facing - self.facing),
            arms: std::array::from_fn(|i| self.arms[i].mix(next.arms[i], arms)),
            legs: std::array::from_fn(|i| self.legs[i].mix(next.legs[i], t)),
            open: [(0, arms), (1, t)]
                .map(|(i, t)| self.open[i] + t * (next.open[i] - self.open[i])),
            toes: std::array::from_fn(|i| self.toes[i] + t * (next.toes[i] - self.toes[i])),
        };
        // A shared endpoint signals a planted limb. Re-solve the joint as
        // the root moves, unless the two poses deliberately reverse the bend.
        let (a, b) = (self.skeleton(style), next.skeleton(style));
        // With two straight, planted legs (a push-up), preserve the hip
        // arc as well. A linear hip path would buckle the knees halfway.
        if (0..2).all(|i| {
            self.legs[i].bend(0.) == 0.
                && next.legs[i].bend(0.) == 0.
                && a.legs[i][2].distance(b.legs[i][2]) < 0.01
        }) {
            pose.hips = pose.hips + (a.legs[0][2] - pose.skeleton(style).legs[0][2]);
        }
        for i in 0..2 {
            for (joint, from, to) in [
                (Joint::Foot(i), self.legs[i], next.legs[i]),
                (Joint::Hand(i), self.arms[i], next.arms[i]),
            ] {
                if a.position(joint).distance(b.position(joint)) < 0.01
                    && from.bend(0.) * to.bend(0.) >= 0.
                {
                    pose.move_joint(joint, a.position(joint), style);
                }
            }
        }
        pose
    }
}
