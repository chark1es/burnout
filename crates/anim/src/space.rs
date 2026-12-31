//! Depth for the figure. Poses are saved as side views; this lifts them into
//! space and looks at them through a camera, so every saved move gains a body
//! with width, foreshortening and perspective without changing its data.
use crate::{Animation, FigureStyle, Point, Pose, Skeleton};
use std::ops::{Add, Mul, Sub};

/// Stage coordinates plus `z`, which grows from the far side to the near side.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }
    pub fn length(self) -> f32 {
        (self.x * self.x + self.y * self.y + self.z * self.z).sqrt()
    }
    pub fn unit(self) -> Self {
        self * (1. / self.length().max(1e-4))
    }
    pub fn cross(self, o: Self) -> Self {
        Self::new(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }
    pub fn mix(self, o: Self, t: f32) -> Self {
        self + (o - self) * t
    }
}
impl Add for Vec3 {
    type Output = Self;
    fn add(self, o: Self) -> Self {
        Self::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}
impl Sub for Vec3 {
    type Output = Self;
    fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}
impl Mul<f32> for Vec3 {
    type Output = Self;
    fn mul(self, k: f32) -> Self {
        Self::new(self.x * k, self.y * k, self.z * k)
    }
}

/// The posed body in space. Limbs are far (0) and near (1), as in [`Pose`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Body {
    pub hips: Vec3,
    pub shoulders: Vec3,
    pub head: Vec3,
    pub arms: [[Vec3; 3]; 2],
    pub legs: [[Vec3; 3]; 2],
    pub toes: [Vec3; 2],
}

/// How far side views set each limb of a pair apart to hint at depth. Lifting
/// a pose turns that hint into real width, so it is taken back out here.
///
/// One value serves a whole animation. Judged pose by pose, moving one foot
/// would also move the other.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lineup {
    hands: f32,
    feet: f32,
}

impl Lineup {
    /// The offsets the starter moves are drawn with.
    const HANDS: f32 = 10.;
    const FEET: f32 = 11.;
    /// Limbs that share their angles are only apart by their roots.
    const ROOTS: f32 = 5.;

    pub fn of(animation: &Animation) -> Self {
        let h = animation.figure.height;
        let shares_roots = |ends: fn(&Skeleton) -> [Point; 2]| {
            animation.keyframes.iter().any(|k| {
                let [far, near] = ends(&k.pose.skeleton(animation.figure));
                let hint = 2. * Self::ROOTS * h * k.pose.facing;
                far.distance(near) > 1.
                    && (near.x - far.x - hint).abs() + (near.y - far.y).abs() < 0.5
            })
        };
        let pick = |roots, usual| if roots { Self::ROOTS } else { usual };
        Self {
            hands: pick(shares_roots(|s| s.arms.map(|a| a[2])), Self::HANDS),
            feet: pick(shares_roots(|s| s.legs.map(|l| l[2])), Self::FEET),
        }
    }
}

/// Turn a limb out of the side view, around its root. Whatever points along
/// the upper half swings out; whatever is square to it, such as the shin of
/// someone sitting, keeps its direction.
fn swing([a, b, c]: [Vec3; 3], along: Point, side: f32, degrees: f32) -> [Vec3; 3] {
    if degrees == 0. {
        return [a, b, c];
    }
    let u = Vec3::new(along.x, along.y, 0.).unit();
    let (sin, cos) = degrees.to_radians().sin_cos();
    let turn = |v: Vec3| {
        let part = v.x * u.x + v.y * u.y;
        let to = part * cos - side * v.z * sin;
        let flat = v + u * (to - part);
        Vec3::new(flat.x, flat.y, v.z * cos + side * part * sin)
    };
    let elbow = a + turn(b - a);
    [a, elbow, elbow + turn(c - b)]
}

impl Pose {
    /// The saved side view with shoulders, hips and bent joints given width.
    pub fn body(self, style: FigureStyle, lineup: Lineup) -> Body {
        let flat = self.skeleton(style);
        let h = style.height;
        let limb = |chains: [[Point; 3]; 2],
                    i: usize,
                    hint: f32,
                    out: f32,
                    [root, reach, flare]: [f32; 3]| {
            let side = if i == 0 { -1. } else { 1. };
            let [a, b, c] = chains[i];
            let start = side * Lineup::ROOTS * self.facing * h;
            let end = side * hint * self.facing * h;
            // Straight limbs stay in line; a bent joint opens outwards.
            let straight = a.distance(c) / (a.distance(b) + b.distance(c)).max(1.);
            let open = (1. - straight).clamp(0., 1.).sqrt();
            let chain = [
                Vec3::new(a.x - start, a.y, side * root * h),
                Vec3::new(
                    b.x - (start + end) * 0.5,
                    b.y,
                    side * ((root + reach) * 0.5 + flare * open) * h,
                ),
                Vec3::new(c.x - end, c.y, side * reach * h),
            ];
            swing(chain, b - a, side, out)
        };
        let arms = std::array::from_fn(|i| {
            limb(flat.arms, i, lineup.hands, self.open[0], [17., 19., 17.])
        });
        let legs: [[Vec3; 3]; 2] =
            std::array::from_fn(|i| limb(flat.legs, i, lineup.feet, self.open[1], [8.5, 12., 9.]));
        let toes = std::array::from_fn(|i| {
            let side = if i == 0 { -1. } else { 1. };
            let (sin, cos) = self.toes[i].to_radians().sin_cos();
            legs[i][2] + Vec3::new(self.facing * 16. * cos, 16. * sin, side * 5.) * h
        });
        let centre = |p: Point| Vec3::new(p.x, p.y, 0.);
        Body {
            hips: centre(flat.hips),
            shoulders: centre(flat.shoulders),
            head: centre(flat.head),
            arms,
            legs,
            toes,
        }
    }
}

/// A point on the picture, with its distance and the size things have there.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spot {
    pub at: Point,
    /// Larger is nearer.
    pub depth: f32,
    pub scale: f32,
}

/// Where the camera stands. It circles the figure at a fixed distance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// Degrees away from a pure side view, towards the front of the body.
    pub turn: f32,
    /// Degrees above the horizon.
    pub tilt: f32,
    pub pivot: Point,
}

impl View {
    /// Three-quarter view: enough front to see both sides, enough side to
    /// read the movement.
    pub const TURN: f32 = 34.;
    pub const TILT: f32 = 11.;
    /// Close enough for a hand reaching forward to look larger.
    const DISTANCE: f32 = 560.;

    pub fn new(facing: f32, pivot: Point) -> Self {
        Self {
            turn: Self::TURN * facing,
            tilt: Self::TILT,
            pivot,
        }
    }

    /// Right, down and towards the viewer for a direction in space.
    pub fn rotate(self, v: Vec3) -> Vec3 {
        let (st, ct) = self.turn.to_radians().sin_cos();
        let (sp, cp) = self.tilt.to_radians().sin_cos();
        let out = v.x * st + v.z * ct;
        Vec3::new(
            v.x * ct - v.z * st,
            v.y * cp + out * sp,
            out * cp - v.y * sp,
        )
    }

    pub fn project(self, p: Vec3) -> Spot {
        let v = self.rotate(p - Vec3::new(self.pivot.x, self.pivot.y, 0.));
        let scale = Self::DISTANCE / (Self::DISTANCE - v.z).max(80.);
        Spot {
            at: Point::new(self.pivot.x + v.x * scale, self.pivot.y + v.y * scale),
            depth: v.z,
            scale,
        }
    }

    /// The point in the side-view plane at depth `z` that is drawn at `at`.
    /// Dragging a joint uses this, so it stays under the finger.
    pub fn unproject(self, at: Point, z: f32) -> Point {
        let (st, ct) = self.turn.to_radians().sin_cos();
        let (sp, cp) = self.tilt.to_radians().sin_cos();
        let d = Self::DISTANCE;
        let (px, py) = (at.x - self.pivot.x, at.y - self.pivot.y);
        // Perspective divides by a linear function of x and y, which leaves
        // two linear equations.
        let (a, b, e) = (
            d * ct + px * st * cp,
            -px * sp,
            px * (d - z * ct * cp) + d * z * st,
        );
        let (k, l, f) = (
            d * st * sp + py * st * cp,
            d * cp - py * sp,
            py * (d - z * ct * cp) - d * z * ct * sp,
        );
        let det = a * l - b * k;
        if det.abs() < 1. {
            return at;
        }
        Point::new(
            self.pivot.x + (e * l - b * f) / det,
            self.pivot.y + (a * f - e * k) / det,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Joint, sample, starters};

    #[test]
    fn a_dragged_point_comes_back_from_the_picture() {
        for facing in [-1., 1.] {
            let view = View::new(facing, Point::new(160., 180.));
            for (x, y, z) in [(40., 280., 12.), (211., 25., -19.), (160., 180., 0.)] {
                let spot = view.project(Vec3::new(x, y, z));
                let back = view.unproject(spot.at, z);
                assert!(back.distance(Point::new(x, y)) < 0.05, "{back:?}");
            }
        }
    }

    #[test]
    fn nearer_things_are_larger() {
        let view = View::new(1., Point::new(160., 180.));
        let [far, near] = [-19., 19.].map(|z| view.project(Vec3::new(160., 180., z)));
        assert!(near.depth > far.depth && near.scale > 1. && far.scale < 1.);
        // Reaching towards the viewer foreshortens and enlarges.
        let hand = view.project(Vec3::new(230., 180., 0.));
        assert!(hand.at.x - 160. < 70. && hand.scale > near.scale);
    }

    #[test]
    fn working_pairs_line_up_and_split_stances_stay_split() {
        for motion in starters() {
            for step in 0..16 {
                let t = f64::from(step) * 200.;
                let body = sample(&motion, t).body(motion.figure, Lineup::of(&motion));
                let split = (body.legs[0][2].x - body.legs[1][2].x).abs();
                if motion.id == "starter-lunge" {
                    assert!(split > 100.);
                } else if !motion.flows() {
                    // Feet that push away travel on two slightly different arcs.
                    let slack = if motion.id == "starter-leg-press" {
                        2.
                    } else {
                        0.1
                    };
                    assert!(split < slack, "{} {split}", motion.id);
                }
                assert!(body.arms[1][0].z > 0. && body.arms[0][0].z < 0.);
            }
        }
    }

    #[test]
    fn opening_a_limb_keeps_its_length_and_moves_it_outwards() {
        for motion in starters() {
            let mut pose = motion.keyframes[0].pose;
            let lineup = Lineup::of(&motion);
            pose.open = [0.; 2];
            let flat = pose.body(motion.figure, lineup);
            pose.open = [70., 40.];
            let open = pose.body(motion.figure, lineup);
            for (a, b) in flat
                .arms
                .iter()
                .chain(&flat.legs)
                .zip(open.arms.iter().chain(&open.legs))
            {
                for i in 0..2 {
                    let length = |v: &[Vec3; 3]| (v[i + 1] - v[i]).length();
                    assert!((length(a) - length(b)).abs() < 0.01, "{}", motion.id);
                }
                assert!(b[1].z.abs() > a[1].z.abs());
            }
        }
    }

    #[test]
    fn moving_one_limb_leaves_the_other_where_it_was() {
        let mut motion = starters().remove(0);
        let still = motion.keyframes[0];
        motion.keyframes[1] = still;
        for step in -8..=8 {
            for joint in [Joint::Foot(1), Joint::Hand(1)] {
                let mut moved = motion.clone();
                let pose = &mut moved.keyframes[1].pose;
                let from = pose.skeleton(motion.figure).position(joint);
                let to = Point::new(from.x + step as f32 * 6., from.y - 9.);
                pose.move_joint(joint, to, motion.figure);
                let lineup = Lineup::of(&moved);
                let before = still.pose.body(motion.figure, lineup);
                let after = moved.keyframes[1].pose.body(motion.figure, lineup);
                assert_eq!(before.legs[0], after.legs[0]);
                assert_eq!(before.arms[0], after.arms[0]);
                assert_eq!(lineup, Lineup::of(&motion));
            }
        }
    }
}
