//! Draws the figure: one flat body in perspective, painted from back to front
//! as plain SVG paths. Everything near shares a tone and grows out of its
//! neighbour without a seam; a slim gap opens only where a limb crosses the
//! body. Colours come from `style.css`, so one drawing works on the page, on
//! the ember panel and in both themes.
use burnout_anim::{
    Animation, Body, FigureStyle, Ink, Lineup, Point, Pose, Prop, Rig, Vec3, View, sample,
};
use leptos::{prelude::*, svg};
use std::f32::consts::{PI, TAU};
use std::fmt::Write;

/// The part of the stage in frame. It stays put for the whole loop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    /// What the view turns around, and where the ground is.
    pub pivot: Point,
    pub floor: f32,
    /// Whether the far forearm works in front of the chest. Settled once for
    /// the loop, because changing sides halfway shows as a flicker.
    pub reaches: bool,
    /// From where to where the loop stands on the ground.
    pub footing: (f32, f32),
}

/// The editor keeps one centre, so that joints hold still between edits.
const STUDIO: Point = Point::new(160., 180.);

/// The editor's view of a pose.
pub fn studio(pose: Pose) -> View {
    View::new(pose.facing, STUDIO)
}

impl Camera {
    /// Frame every pose of the loop with its equipment, as far as the view
    /// drifts by itself. Turned further by hand, it may use the space around.
    pub fn fit(animation: &Animation, turn: f32) -> Self {
        let poses = Self::moments(animation);
        let ground = Self::ground(animation, &poses);
        Self::around(
            &poses,
            &[-turn, 0., turn],
            |pose| Scene::new(animation, pose, ground),
            8.,
            150.,
        )
    }
    pub fn studio(animation: &Animation) -> Self {
        let poses = Self::moments(animation);
        let ground = Self::ground(animation, &poses);
        let ground = Self {
            pivot: STUDIO,
            ..ground
        };
        let scene = |pose: Pose| Scene {
            view: studio(pose),
            ..Scene::new(animation, pose, ground)
        };
        Self::around(&poses, &[0.], scene, 26., 200.).square()
    }

    fn moments(animation: &Animation) -> Vec<Pose> {
        if animation.keyframes.len() < 2 || animation.flows() {
            let mut poses: Vec<_> = animation.keyframes.iter().map(|k| k.pose).collect();
            if poses.is_empty() {
                poses.push(Pose::default())
            }
            return poses;
        }
        let mut time = 0.;
        let mut poses = vec![];
        for frame in &animation.keyframes {
            time += f64::from(frame.hold_ms);
            for step in 0..5 {
                let t = f64::from(frame.move_ms) * f64::from(step) / 5.;
                poses.push(sample(animation, time + t));
            }
            time += f64::from(frame.move_ms);
        }
        poses
    }

    /// What the poses turn around and stand on. The frame itself comes later.
    fn ground(animation: &Animation, poses: &[Pose]) -> Self {
        let style = animation.figure;
        let mut lo = Point::new(f32::INFINITY, f32::INFINITY);
        let mut hi = Point::new(f32::NEG_INFINITY, f32::NEG_INFINITY);
        let mut footing = (f32::INFINITY, f32::NEG_INFINITY);
        for pose in poses {
            let rig = pose.skeleton(style);
            let limbs = rig.arms.into_iter().chain(rig.legs).flatten();
            for p in limbs.chain(rig.toes).chain([rig.head]) {
                lo = Point::new(lo.x.min(p.x), lo.y.min(p.y));
                hi = Point::new(hi.x.max(p.x), hi.y.max(p.y));
            }
            let feet = rig.legs.map(|l| l[2]).into_iter().chain(rig.toes);
            for p in feet.chain([rig.hips, rig.shoulders]) {
                footing = (footing.0.min(p.x), footing.1.max(p.x));
            }
        }
        let rest = animation
            .keyframes
            .first()
            .copied()
            .unwrap_or_default()
            .pose;
        let h = style.height;
        let mut floor = hi.y;
        if let Some(rig) = animation.rig {
            let [drop, back, front] = stand(rig);
            let at = |x: f32| rest.hips.x + x * rest.facing * h;
            floor = floor.max(rest.hips.y + drop * h);
            footing.0 = footing.0.min(at(back)).min(at(front));
            footing.1 = footing.1.max(at(back)).max(at(front));
        }
        Self {
            x: 0.,
            y: 0.,
            width: 0.,
            height: 0.,
            pivot: Point::new((lo.x + hi.x) * 0.5, (lo.y + hi.y) * 0.5),
            floor,
            reaches: false,
            footing,
        }
    }

    fn around(
        poses: &[Pose],
        turns: &[f32],
        scene: impl Fn(Pose) -> Scene,
        pad: f32,
        least: f32,
    ) -> Self {
        let mut lo = Point::new(f32::INFINITY, f32::INFINITY);
        let mut hi = Point::new(f32::NEG_INFINITY, f32::NEG_INFINITY);
        let mut ahead = 0.;
        let mut ground = None;
        for pose in poses {
            let still = scene(*pose);
            ground.get_or_insert(still.ground);
            ahead += still.ahead();
            for by in turns {
                let mut scene = still;
                scene.turn(*by);
                let (a, b) = Painter::paint(scene).bounds;
                lo = Point::new(lo.x.min(a.x), lo.y.min(a.y));
                hi = Point::new(hi.x.max(b.x), hi.y.max(b.y));
            }
        }
        let ground = ground.expect("at least one pose");
        Self {
            reaches: ahead > 0.,
            ..Self::frame((lo, hi), ground, pad, least)
        }
    }

    fn frame((lo, hi): (Point, Point), ground: Self, pad: f32, least: f32) -> Self {
        let width = (hi.x - lo.x + 2. * pad).max(least * 0.6);
        let height = (hi.y - lo.y + 2. * pad).max(least);
        Self {
            x: (lo.x + hi.x - width) * 0.5,
            // Extra room goes above, so that feet share one ground line.
            y: hi.y + pad - height,
            width,
            height,
            ..ground
        }
    }

    pub fn square(self) -> Self {
        let side = self.width.max(self.height);
        Self {
            x: self.x - (side - self.width) * 0.5,
            y: self.y - (side - self.height) * 0.5,
            width: side,
            height: side,
            ..self
        }
    }

    pub fn view_box(self) -> String {
        format!(
            "{:.1} {:.1} {:.1} {:.1}",
            self.x, self.y, self.width, self.height
        )
    }
}

/// What a machine needs below the hips, behind them and in front of them.
fn stand(rig: Rig) -> [f32; 3] {
    match rig {
        Rig::ChestPress | Rig::ChestFly => [58., -52., 40.],
        Rig::LegExtension | Rig::LegCurl => [58., -52., 40.],
        Rig::Abductor => [58., -52., 40.],
        Rig::Pulldown => [58., -14., 92.],
        Rig::Row => [58., -14., 108.],
        Rig::CableRow => [38., -20., 146.],
        Rig::Pushdown => [107.5, -10., 84.],
        Rig::LegPress => [48., -60., 112.],
        Rig::Goblet => [0., 0., 0.],
        Rig::Rail => [107.5, 0., 48.],
        Rig::Treadmill => [105., -54., 78.],
        Rig::Bike => [124., -30., 92.],
        Rig::Rower => [30., -66., 100.],
    }
}

#[derive(Clone, Copy, PartialEq)]
pub struct Scene {
    pose: Pose,
    style: FigureStyle,
    prop: Prop,
    rig: Option<Rig>,
    rest: Pose,
    view: View,
    ground: Camera,
    lineup: Lineup,
    reaches: Option<bool>,
    /// -1 to 1, the chest falling and rising.
    pub breath: f32,
}

impl Scene {
    /// Movements to the side are seen from closer to the front.
    const FRONT: f32 = 24.;
    /// From further round than this, the far side would be the near one.
    const ROUND: f32 = 82.;

    fn new(a: &Animation, pose: Pose, ground: Camera) -> Self {
        let mut view = View::new(pose.facing, ground.pivot);
        let wide = |k: &burnout_anim::Keyframe| k.pose.open.iter().any(|o| *o > 20.);
        if a.keyframes.iter().any(wide) {
            view.turn += Self::FRONT * pose.facing;
        }
        Self {
            pose,
            style: a.figure,
            prop: a.prop,
            rig: a.rig,
            rest: a.keyframes.first().copied().unwrap_or_default().pose,
            view,
            ground,
            lineup: Lineup::of(a),
            reaches: None,
            breath: 0.,
        }
    }
    /// Look from a little further round.
    pub fn turn(&mut self, by: f32) {
        self.view.turn = (self.view.turn + by).clamp(-Self::ROUND, Self::ROUND);
    }
    /// How far the far forearm is in front of the chest.
    fn ahead(&self) -> f32 {
        let body = self.pose.body(self.style, self.lineup);
        let depth = |p: Vec3| self.view.project(p).depth;
        let [_, elbow, hand] = body.arms[0];
        (depth(elbow) + depth(hand)) * 0.5 - depth(body.hips.mix(body.shoulders, 0.5))
    }
    pub fn framed(a: &Animation, pose: Pose, camera: Camera) -> Self {
        Self {
            reaches: Some(camera.reaches),
            ..Self::new(a, pose, camera)
        }
    }
    /// The editor keeps the line-up it opened with, so an edit never shifts
    /// anything but the joint in hand.
    pub fn studio(a: &Animation, pose: Pose, camera: Camera, lineup: Lineup) -> Self {
        Self {
            lineup,
            view: studio(pose),
            ..Self::framed(a, pose, camera)
        }
    }
}

/// Named in `style.css`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tone {
    Shadow,
    Frame,
    FrameLit,
    Iron,
    IronLit,
    Far,
    Near,
    /// The background, showing between a limb and what it crosses.
    Gap,
    Band,
}
impl Tone {
    fn class(self) -> &'static str {
        match self {
            Self::Shadow => "f-shadow",
            Self::Frame => "f-frame",
            Self::FrameLit => "f-frame-lit",
            Self::Iron => "f-iron",
            Self::IronLit => "f-iron-lit",
            Self::Far => "f-far",
            Self::Near => "f-near",
            Self::Gap => "f-gap",
            Self::Band => "f-band",
        }
    }
}

/// A sphere as drawn: its centre and radius on the picture.
#[derive(Clone, Copy)]
struct Ball {
    at: Point,
    r: f32,
}

/// Two decimals. The formatter for floats took most of the painter's time.
fn num(path: &mut String, value: f32) {
    let n = (value * 100.).round() as i32;
    if n < 0 {
        path.push('-')
    }
    let n = n.unsigned_abs();
    let mut digits = [b'0'; 10];
    let (mut at, mut whole) = (digits.len(), n / 100);
    loop {
        at -= 1;
        digits[at] = b'0' + (whole % 10) as u8;
        whole /= 10;
        if whole == 0 {
            break;
        }
    }
    path.push_str(std::str::from_utf8(&digits[at..]).unwrap_or("0"));
    if !n.is_multiple_of(100) {
        path.push('.');
        path.push((b'0' + (n / 10 % 10) as u8) as char);
        if !n.is_multiple_of(10) {
            path.push((b'0' + (n % 10) as u8) as char);
        }
    }
}
fn spot(path: &mut String, op: char, p: Point) {
    path.push(op);
    num(path, p.x);
    path.push(' ');
    num(path, p.y);
}
fn arc(path: &mut String, r: f32, large: bool, to: Point) {
    path.push('A');
    num(path, r);
    path.push(' ');
    num(path, r);
    path.push_str(if large { " 0 1 1" } else { " 0 0 1" });
    spot(path, ' ', to);
}

fn polar(c: Point, angle: f32, r: f32) -> Point {
    Point::new(c.x + r * angle.cos(), c.y + r * angle.sin())
}

/// Two balls joined by their outer tangents. This is what makes a limb taper
/// as it reaches away. All outlines run clockwise, so overlaps stay filled.
fn capsule(path: &mut String, a: Ball, b: Ball) {
    let d = a.at.distance(b.at);
    if d <= (a.r - b.r).abs() + 0.05 {
        let Ball { at, r } = if a.r > b.r { a } else { b };
        let [left, right] = [-r, r].map(|x| Point::new(at.x + x, at.y));
        spot(path, 'M', left);
        arc(path, r, true, right);
        arc(path, r, true, left);
        path.push('Z');
        return;
    }
    let along = (b.at.y - a.at.y).atan2(b.at.x - a.at.x);
    let spread = ((a.r - b.r) / d).clamp(-1., 1.).acos();
    let [p, q, s, t] = [
        polar(a.at, along + spread, a.r),
        polar(a.at, along - spread, a.r),
        polar(b.at, along - spread, b.r),
        polar(b.at, along + spread, b.r),
    ];
    spot(path, 'M', p);
    arc(path, a.r, spread < PI * 0.5, q);
    spot(path, 'L', s);
    arc(path, b.r, spread > PI * 0.5, t);
    path.push('Z');
}

/// The smallest shape around some points, clockwise.
fn hull(path: &mut String, mut points: Vec<Point>) {
    points.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    let turn = |a: Point, b: Point, c: Point| (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
    let mut ring: Vec<Point> = Vec::with_capacity(points.len());
    for pass in 0..2 {
        let start = ring.len();
        for &p in &points {
            while ring.len() >= start + 2
                && turn(ring[ring.len() - 2], ring[ring.len() - 1], p) <= 0.
            {
                ring.pop();
            }
            ring.push(p);
        }
        ring.pop();
        if pass == 0 {
            points.reverse()
        }
    }
    outline(path, &ring);
}

fn outline(path: &mut String, ring: &[Point]) {
    for (i, p) in ring.iter().enumerate() {
        let op = if i == 0 { 'M' } else { 'L' };
        spot(path, op, *p);
    }
    path.push('Z');
}

fn wrap(balls: &[Ball]) -> Vec<Point> {
    balls
        .iter()
        .flat_map(|b| (0..14).map(move |i| polar(b.at, i as f32 * TAU / 14., b.r)))
        .collect()
}

struct Shape {
    depth: f32,
    tone: Tone,
    d: String,
}

struct Painter {
    view: View,
    shapes: Vec<Shape>,
    bounds: (Point, Point),
    /// Pictures crop to the body. Equipment may run out of the frame.
    person: (Point, Point),
}

const NOWHERE: (Point, Point) = (
    Point::new(f32::INFINITY, f32::INFINITY),
    Point::new(f32::NEG_INFINITY, f32::NEG_INFINITY),
);

/// Stands behind the body, whichever way it is turned.
const BEHIND: f32 = -500.;
const ACROSS: Vec3 = Vec3::new(0., 0., 1.);

impl Painter {
    fn ball(&mut self, p: Vec3, r: f32) -> Ball {
        let spot = self.view.project(p);
        let ball = Ball {
            at: spot.at,
            r: r * spot.scale,
        };
        self.reach(ball);
        ball
    }
    fn reach(&mut self, Ball { at, r }: Ball) {
        let (lo, hi) = &mut self.bounds;
        *lo = Point::new(lo.x.min(at.x - r), lo.y.min(at.y - r));
        *hi = Point::new(hi.x.max(at.x + r), hi.y.max(at.y + r));
    }
    fn depth(&self, p: Vec3) -> f32 {
        self.view.project(p).depth
    }
    fn add(&mut self, depth: f32, tone: Tone, d: String) {
        self.shapes.push(Shape { depth, tone, d })
    }

    /// Rounded segments painted as one piece, so joints have no seams.
    fn chain(&mut self, depth: f32, tone: Tone, segments: &[[(Vec3, f32); 2]]) {
        let mut d = String::new();
        for [(a, ra), (b, rb)] in segments {
            let (a, b) = (self.ball(*a, *ra), self.ball(*b, *rb));
            capsule(&mut d, a, b);
        }
        self.add(depth, tone, d);
    }

    /// A segment that grows out of its root and stands clear at its end.
    fn clear(&mut self, depth: f32, [(a, ra), (b, rb)]: [(Vec3, f32); 2], gap: f32) {
        // Starts inside the limb, or its rounded end would nick the root.
        let from = (a.mix(b, 0.34), ra + (rb - ra) * 0.34 - 0.3);
        self.chain(depth, Tone::Gap, &[[from, (b, rb + gap)]]);
    }

    fn disc(&self, centre: Vec3, axis: Vec3, r: f32) -> Vec<Point> {
        let axis = axis.unit();
        let other = if axis.y.abs() < 0.8 {
            Vec3::new(0., 1., 0.)
        } else {
            Vec3::new(1., 0., 0.)
        };
        let u = axis.cross(other).unit();
        let v = axis.cross(u);
        (0..30)
            .map(|i| {
                let (s, c) = (i as f32 * TAU / 30.).sin_cos();
                self.view.project(centre + u * (c * r) + v * (s * r)).at
            })
            .collect()
    }

    fn solid(&mut self, depth: f32, tone: Tone, points: Vec<Point>) {
        for &at in &points {
            self.reach(Ball { at, r: 0. });
        }
        let mut d = String::new();
        hull(&mut d, points);
        self.add(depth, tone, d);
    }

    /// A short cylinder with the face that looks at the viewer picked out: a
    /// weight plate, the end of a dumbbell, a flywheel or a padded roller.
    fn drum(&mut self, depth: f32, tones: [Tone; 2], centre: Vec3, axis: Vec3, r: f32, thick: f32) {
        let axis = axis.unit();
        let toward = if self.view.rotate(axis).z < 0. {
            -1.
        } else {
            1.
        };
        let face = centre + axis * (toward * thick * 0.5);
        let back = centre - axis * (toward * thick * 0.5);
        let mut all = self.disc(back, axis, r);
        all.extend(self.disc(face, axis, r));
        self.solid(depth, tones[0], all);
        let face = self.disc(face, axis, r * 0.78);
        self.solid(depth, tones[1], face);
    }
    fn plate(&mut self, depth: f32, centre: Vec3, axis: Vec3, r: f32, thick: f32) {
        self.drum(depth, [Tone::Iron, Tone::IronLit], centre, axis, r, thick);
    }
    fn wheel(&mut self, depth: f32, centre: Vec3, r: f32, thick: f32) {
        self.drum(
            depth,
            [Tone::Frame, Tone::FrameLit],
            centre,
            ACROSS,
            r,
            thick,
        );
    }

    /// A padded board between two edges, `half` wide to each side.
    fn board(&mut self, depth: f32, a: Vec3, b: Vec3, half: f32, r: f32) {
        let z = ACROSS * half;
        let balls = [a - z, a + z, b - z, b + z].map(|p| self.ball(p, r));
        let mut d = String::new();
        hull(&mut d, wrap(&balls));
        self.add(depth, Tone::Frame, d);
    }

    /// An upright block: middle of the foot, and its size.
    fn block(&mut self, depth: f32, tone: Tone, foot: Vec3, [x, y, z]: [f32; 3]) {
        let corners = (0..8)
            .map(|i| {
                let side = |bit: i32, size: f32| if i & bit == 0 { -size } else { size } * 0.5;
                let up = if i & 4 == 0 { 0. } else { -y };
                self.view
                    .project(foot + Vec3::new(side(1, x), up, side(2, z)))
                    .at
            })
            .collect();
        self.solid(depth, tone, corners);
    }

    fn rod(&mut self, depth: f32, tone: Tone, a: Vec3, b: Vec3, r: f32) {
        self.chain(depth, tone, &[[(a, r), (b, r)]]);
    }

    /// Both hands on one bar, which sticks out by `reach`.
    fn bar(&mut self, hands: [Vec3; 2], grip: [f32; 2], reach: f32, r: f32) {
        let centre = hands[0].mix(hands[1], 0.5);
        let axis = (hands[1] - hands[0]).unit();
        for i in 0..2 {
            let out = if i == 0 { -1. } else { 1. };
            self.rod(
                grip[i] - 0.1,
                Tone::Iron,
                centre,
                hands[i] + axis * (out * reach),
                r,
            );
        }
    }

    fn shadow(&mut self, ground: Camera, h: f32) {
        let (lo, hi) = ground.footing;
        let (middle, half) = ((lo + hi) * 0.5, (hi - lo) * 0.5 + 16. * h);
        let deep = half.min(40. * h);
        let ring = (0..36)
            .map(|i| {
                let (s, c) = (i as f32 * TAU / 36.).sin_cos();
                // Between an ellipse and a rounded mat.
                let round = |v: f32| v.signum() * v.abs().powf(0.8);
                let p = Vec3::new(
                    middle + round(c) * half,
                    ground.floor + 4. * h,
                    round(s) * deep,
                );
                self.view.project(p).at
            })
            .collect();
        self.solid(-1000., Tone::Shadow, ring);
    }

    /// A band around the head turns with it and shows where it faces.
    fn head(&mut self, depth: f32, body: &Body, style: FigureStyle, thick: f32) {
        let r = style.head_radius();
        let up = (body.head - body.shoulders).unit();
        let h = style.height;
        self.chain(
            depth,
            Tone::Near,
            &[
                [
                    (body.shoulders, 7. * thick * h),
                    (body.head, 5.4 * thick * h),
                ],
                [(body.head, r), (body.head + up * 0.01, r)],
            ],
        );
        let front = up.cross(ACROSS);
        let start = self.view.rotate(front).z.atan2(self.view.rotate(ACROSS).z);
        let mut band = Vec::with_capacity(18);
        for (lift, reverse) in [(0.5, false), (0.16, true)] {
            let around = r * f32::sqrt(1. - lift * lift) * 1.01;
            let edge: Vec<_> = (0..9)
                .map(|i| {
                    let at = if reverse { 8 - i } else { i } as f32 / 8.;
                    let (s, c) = (start + (at - 0.5) * PI * 0.985).sin_cos();
                    let p = body.head + up * (r * lift) + (ACROSS * c + front * s) * around;
                    self.view.project(p).at
                })
                .collect();
            band.extend(edge);
        }
        let mut d = String::new();
        outline(&mut d, &band);
        self.add(depth + 0.1, Tone::Band, d);
    }

    fn torso(&mut self, depth: f32, body: &Body, style: FigureStyle, breath: f32, thick: f32) {
        let h = style.height;
        let across = |p: Vec3, z: f32| [Vec3::new(p.x, p.y, -z), Vec3::new(p.x, p.y, z)];
        let at = |t: f32| body.hips.mix(body.shoulders, t);
        let ribs = 1. + 0.045 * breath;
        let rows: [([Vec3; 2], f32); 4] = [
            (across(at(0.96), 13. * h), 7.6 * thick * h),
            (across(at(0.68), 8.6 * h * ribs), 10. * thick * h * ribs),
            (across(at(0.33), 4.6 * h), 8.4 * thick * h),
            (across(at(0.02), 6.8 * h), 8.6 * thick * h),
        ];
        let balls = rows.map(|(pair, r)| pair.map(|p| self.ball(p, r)));
        let mut d = String::new();
        for pair in balls.windows(2) {
            let near = [pair[0][0], pair[0][1], pair[1][0], pair[1][1]];
            hull(&mut d, wrap(&near));
        }
        self.add(depth, Tone::Near, d);
    }

    fn paint(scene: Scene) -> Self {
        let mut p = Self {
            view: scene.view,
            shapes: Vec::with_capacity(SLOTS),
            bounds: NOWHERE,
            person: NOWHERE,
        };
        let style = scene.style;
        let h = style.height;
        let thick = style.thickness / 9.;
        let body = scene.pose.body(style, scene.lineup);
        let r = |n: f32| n * thick * h;
        let gap = 2.3 * h;
        // Within the range a figure turns, its near side stays near. A fixed
        // order from there cannot flicker the way sorting by depth does when
        // two limbs pass.
        let chest = p.depth(body.hips.mix(body.shoulders, 0.5));
        p.torso(chest, &body, style, scene.breath, thick);
        p.head(chest + 0.3, &body, style, thick);
        let reaches = scene.reaches.unwrap_or_else(|| scene.ahead() > 0.);
        let mut grip = [0.; 2];
        for i in 0..2 {
            let tone = if i == 0 { Tone::Far } else { Tone::Near };
            let [hip, knee, ankle] = body.legs[i];
            let depth = chest + if i == 0 { -1. } else { 2. };
            let thigh = [(hip, r(8.8)), (knee, r(6.4))];
            let shin = [(knee, r(6.4)), (ankle, r(4.4))];
            let foot = [(ankle, r(4.4)), (body.toes[i], r(3.6))];
            p.chain(depth, tone, &[thigh]);
            if i == 1 {
                p.clear(depth + 0.05, shin, gap);
            }
            p.chain(depth + 0.1, tone, &[shin, foot]);

            let [shoulder, elbow, hand] = body.arms[i];
            let upper = [(shoulder, r(7.)), (elbow, r(5.3))];
            let lower = [(elbow, r(5.3)), (hand, r(4.2))];
            let palm = [(hand, r(5.)); 2];
            // The far arm shows its depth by its tone.
            let (root, end) = match i {
                0 => (chest - 2., chest + if reaches { 1. } else { -2. }),
                _ => (chest + 3., chest + 3.),
            };
            if i == 1 {
                p.clear(root - 0.05, upper, gap);
            }
            p.chain(root, tone, &[upper]);
            if i == 1 || reaches {
                p.clear(end + 0.05, lower, gap);
            }
            p.chain(end + 0.1, tone, &[lower, palm]);
            grip[i] = end + 0.1;
        }
        p.person = p.bounds;
        p.shadow(scene.ground, h);
        match scene.rig {
            Some(rig) => p.machine(rig, scene, &body, grip, chest),
            None => p.equipment(scene, &body, grip),
        }
        // Stable: pieces at one depth keep the order they were added in.
        p.shapes.sort_by(|a, b| a.depth.total_cmp(&b.depth));
        p
    }

    fn equipment(&mut self, scene: Scene, body: &Body, grip: [f32; 2]) {
        let rest = scene.rest.body(scene.style, scene.lineup);
        let side = scene.rest.facing;
        let h = scene.style.height;
        let hands = [body.arms[0][2], body.arms[1][2]];
        let centre = hands[0].mix(hands[1], 0.5);
        let seat = |x: f32, y: f32| rest.hips + Vec3::new(x * side * h, y * h, 0.);
        match scene.prop {
            Prop::None | Prop::Dumbbells => {}
            Prop::Bench | Prop::BenchDumbbells => {
                for x in [-98., 0.] {
                    for z in [-9., 9.] {
                        let foot = ACROSS * (z * h);
                        self.rod(
                            BEHIND,
                            Tone::Frame,
                            seat(x, 14.) + foot,
                            seat(x, 54.) + foot,
                            2.6 * h,
                        );
                    }
                }
                self.board(BEHIND, seat(16., 15.), seat(-122., 15.), 12. * h, 4.6 * h);
            }
            Prop::Seat => {
                self.chair(&seat, h, true);
                for i in 0..2 {
                    let up = Vec3::new(0., 9. * h, 0.);
                    self.rod(
                        grip[i] - 0.1,
                        Tone::Iron,
                        hands[i] - up,
                        hands[i] + up,
                        2.6 * h,
                    );
                }
            }
            Prop::Cable => {
                // The first pose determines the fixed pulley position.
                let held = rest.arms[0][2].mix(rest.arms[1][2], 0.5);
                let overhead = held.y < rest.shoulders.y - 20.;
                let pulley = if overhead {
                    held + Vec3::new(0., -30. * h, 0.)
                } else {
                    held + Vec3::new(side * 30. * h, 0., 0.)
                };
                if rest.legs[0][1].y < rest.hips.y + 22. {
                    self.chair(&seat, h, false);
                }
                let behind = grip[0].min(grip[1]) - 0.2;
                self.rod(behind, Tone::Frame, pulley, centre, 1.1 * h);
                self.wheel(behind, pulley, 6.5 * h, 4. * h);
                self.bar(hands, grip, if overhead { 15. } else { 5. } * h, 2.4 * h);
            }
            Prop::Barbell => {
                let axis = (hands[1] - hands[0]).unit();
                for i in 0..2 {
                    let out = if i == 0 { -1. } else { 1. };
                    // The far plate stands behind everything, the near one in
                    // front, and each hides its end of the bar.
                    let tip = hands[i] + axis * (out * 26. * h);
                    self.rod(grip[i] + out * 59.9, Tone::Frame, hands[i], tip, 2. * h);
                    self.rod(grip[i] - 0.1, Tone::Frame, centre, hands[i], 2. * h);
                    let at = hands[i] + axis * (out * 22. * h);
                    self.plate(grip[i] + out * 60., at, axis, 19. * h, 5.5 * h);
                }
            }
        }
        if matches!(scene.prop, Prop::Dumbbells | Prop::BenchDumbbells) {
            for i in 0..2 {
                let out = if i == 0 { -1. } else { 1. };
                // Palms face in with the arm down and turn forward on the way
                // up. An arm lifted to the side keeps the palm down.
                let [_, elbow, hand] = body.arms[i];
                let fore = (hand - elbow).unit();
                let up = ((1. - fore.y) * 0.5).clamp(0., 1.);
                let turn = if scene.pose.open[0] > 0. {
                    0.
                } else {
                    (0.18 + 0.72 * up) * PI * 0.5
                };
                let axis = Vec3::new(
                    turn.cos() * scene.pose.facing.signum(),
                    0.,
                    turn.sin() * out,
                );
                self.dumbbell(grip[i], hand, axis, 7.6, h);
            }
        }
    }

    fn dumbbell(&mut self, depth: f32, hand: Vec3, axis: Vec3, r: f32, h: f32) {
        let nearer = if self.view.rotate(axis).z < 0. {
            -1.
        } else {
            1.
        };
        let end = |k: f32| hand + axis * (k * nearer * h);
        self.plate(depth - 0.05, end(-10.), axis, r * h, 6. * h);
        self.rod(depth - 0.04, Tone::Frame, end(-8.), end(8.), 2. * h);
        self.plate(depth + 0.05, end(10.), axis, r * h, 6. * h);
    }

    /// A padded seat on one post, with or without a back.
    fn chair(&mut self, seat: &impl Fn(f32, f32) -> Vec3, h: f32, back: bool) {
        self.board(BEHIND, seat(-14., 55.), seat(24., 55.), 12. * h, 2. * h);
        self.rod(BEHIND, Tone::Frame, seat(5., 16.), seat(5., 54.), 3.4 * h);
        self.board(BEHIND, seat(-16., 14.), seat(30., 14.), 13. * h, 4.4 * h);
        if back {
            self.board(BEHIND, seat(-19., 4.), seat(-24., -74.), 12. * h, 4.2 * h);
        }
    }

    /// Two uprights with a stack of weights between them. `lift` goes from 0
    /// to 1 with the movement and raises the part that is being moved.
    fn stack(&mut self, foot: Vec3, height: f32, lift: f32, h: f32) {
        let up = |y: f32| foot + Vec3::new(0., -y * h, 0.);
        for z in [-10., 10.] {
            let z = ACROSS * (z * h);
            self.rod(BEHIND, Tone::Frame, up(2.) + z, up(height) + z, 2. * h);
        }
        self.block(BEHIND, Tone::Frame, up(-3.), [24. * h, 5. * h, 30. * h]);
        self.block(
            BEHIND,
            Tone::Frame,
            up(height - 2.),
            [8. * h, 5. * h, 26. * h],
        );
        const PLATES: usize = 6;
        const RISE: f32 = 20.;
        for i in 0..PLATES {
            let moving = i >= PLATES / 2;
            let y = 4.
                + i as f32 * 6.4
                + if moving {
                    lift.clamp(0., 1.) * RISE
                } else {
                    0.
                };
            let tone = if moving { Tone::Iron } else { Tone::FrameLit };
            self.block(BEHIND, tone, up(y), [13. * h, 5. * h, 18. * h]);
        }
    }

    fn machine(&mut self, rig: Rig, scene: Scene, body: &Body, grip: [f32; 2], chest: f32) {
        let rest = scene.rest.body(scene.style, scene.lineup);
        let side = scene.rest.facing;
        let h = scene.style.height;
        let hands = [body.arms[0][2], body.arms[1][2]];
        let centre = hands[0].mix(hands[1], 0.5);
        let held = rest.arms[0][2].mix(rest.arms[1][2], 0.5);
        let floor = scene.ground.floor + 4. * h;
        let seat = |x: f32, y: f32| rest.hips + Vec3::new(x * side * h, y * h, 0.);
        let ground = |x: f32| Vec3::new(rest.hips.x + x * side * h, floor, 0.);
        let above = |p: Vec3, y: f32| p + Vec3::new(0., -y * h, 0.);
        let out = |i: usize| ACROSS * if i == 0 { -h } else { h };
        // How far along the movement is, by the hands or by the feet.
        let pulled = (centre - held).length() / (62. * h);
        let foot = |b: &Body| b.legs[0][2].mix(b.legs[1][2], 0.5);
        let pushed = (foot(body) - foot(&rest)).length();
        let cable = |p: &mut Self, points: &[Vec3], depth: f32| {
            for pair in points.windows(2) {
                p.rod(depth, Tone::Frame, pair[0], pair[1], 1.1 * h);
            }
        };
        match rig {
            Rig::ChestPress | Rig::ChestFly => {
                self.stack(ground(-46.), 186., pulled, h);
                self.chair(&seat, h, true);
                // The arms of the machine pass over the head and hang down to
                // the hands, so nothing crosses the face.
                let pivot = |i: usize| seat(-44., -130.) + out(i) * 20.;
                for i in 0..2 {
                    let hand = hands[i];
                    let over = Vec3::new(hand.x, pivot(i).y, hand.z);
                    self.rod(BEHIND, Tone::Frame, pivot(i), over, 2.8 * h);
                    // In front of the chest, but behind the head.
                    let depth = if i == 0 { BEHIND } else { chest + 0.2 };
                    self.rod(depth, Tone::Frame, over, above(hand, 10.), 2.4 * h);
                    self.rod(
                        grip[i] - 0.05,
                        Tone::Iron,
                        above(hand, 10.),
                        above(hand, -10.),
                        2.8 * h,
                    );
                }
                self.rod(BEHIND, Tone::Frame, pivot(0), pivot(1), 2.8 * h);
            }
            Rig::Pulldown => {
                let top = above(held, 32.);
                let post = Vec3::new(ground(76.).x, top.y, 0.);
                self.stack(ground(76.), (floor - top.y) / h, pulled, h);
                self.rod(BEHIND, Tone::Frame, post, top, 3. * h);
                self.chair(&seat, h, false);
                self.wheel(BEHIND, top, 6.5 * h, 4. * h);
                cable(self, &[top, centre], grip[0].min(grip[1]) - 0.2);
                self.bar(hands, grip, 15. * h, 2.4 * h);
            }
            Rig::Row => {
                self.stack(ground(94.), 126., pulled, h);
                self.chair(&seat, h, false);
                // A pad to lean on, held by the column.
                let pad = seat(26., -44.);
                self.rod(
                    BEHIND,
                    Tone::Frame,
                    pad,
                    Vec3::new(ground(94.).x, pad.y, 0.),
                    3. * h,
                );
                self.board(
                    chest - 0.5,
                    above(pad, 15.),
                    above(pad, -15.),
                    9. * h,
                    4. * h,
                );
                let end = Vec3::new(ground(94.).x, held.y, 0.);
                cable(self, &[end, centre], grip[0].min(grip[1]) - 0.2);
                self.bar(hands, grip, 5. * h, 2.6 * h);
            }
            Rig::CableRow => {
                self.stack(ground(130.), 104., pulled, h);
                for x in [-8., 66.] {
                    self.rod(
                        BEHIND,
                        Tone::Frame,
                        seat(x, 16.),
                        Vec3::new(seat(x, 0.).x, floor, 0.),
                        3. * h,
                    );
                }
                self.board(BEHIND, seat(-20., 15.), seat(76., 15.), 11. * h, 4.4 * h);
                let step = foot(&rest) + Vec3::new(10. * side * h, 0., 0.);
                self.board(BEHIND, above(step, 20.), above(step, -8.), 17. * h, 2.4 * h);
                let end = Vec3::new(ground(130.).x, floor - 72. * h, 0.);
                self.wheel(BEHIND, end, 6. * h, 4. * h);
                cable(self, &[end, centre], grip[0].min(grip[1]) - 0.2);
                self.bar(hands, grip, 4. * h, 2.6 * h);
            }
            Rig::Pushdown => {
                let top = Vec3::new(held.x + 6. * side * h, floor - 212. * h, 0.);
                self.stack(ground(70.), 212., pulled, h);
                self.rod(
                    BEHIND,
                    Tone::Frame,
                    Vec3::new(ground(70.).x, top.y, 0.),
                    top,
                    3. * h,
                );
                self.wheel(BEHIND, top, 6.5 * h, 4. * h);
                cable(self, &[top, centre], grip[0].min(grip[1]) - 0.2);
                self.bar(hands, grip, 6. * h, 2.6 * h);
            }
            Rig::LegPress => {
                // A sledge on rails that rise away from the seat.
                let slope = Vec3::new(0.866 * side, -0.5, 0.);
                let face = Vec3::new(-0.5 * side, -0.866, 0.);
                let at = foot(body) + slope * (7. * h) + face * (8. * h);
                let from = foot(&rest) + slope * (7. * h) + face * (8. * h);
                for z in [-16., 16.] {
                    let z = ACROSS * (z * h);
                    let high = from + slope * (62. * h) - face * (30. * h) + z;
                    self.rod(BEHIND, Tone::Frame, seat(-2., 26.) + z, high, 2.6 * h);
                    self.rod(
                        BEHIND,
                        Tone::Frame,
                        high,
                        Vec3::new(high.x, floor, high.z),
                        2.6 * h,
                    );
                }
                self.board(
                    BEHIND,
                    at - face * (26. * h),
                    at + face * (22. * h),
                    24. * h,
                    3.4 * h,
                );
                for i in 0..2 {
                    let hub = at + slope * (12. * h) + out(i) * 32.;
                    self.plate(BEHIND + 0.1, hub, ACROSS, 15. * h, 7. * h);
                }
                self.rod(
                    BEHIND,
                    Tone::Frame,
                    seat(-8., 16.),
                    Vec3::new(seat(-8., 0.).x, floor, 0.),
                    4. * h,
                );
                self.board(BEHIND, seat(-16., 13.), seat(22., 13.), 13. * h, 4.4 * h);
                let back = (body.shoulders - body.hips).unit();
                let behind = Vec3::new(-15. * side * h, 10. * h, 0.);
                self.board(
                    BEHIND,
                    rest.hips + behind,
                    rest.hips + behind + back * (92. * h),
                    12. * h,
                    4.4 * h,
                );
            }
            Rig::LegExtension | Rig::LegCurl => {
                self.stack(ground(-46.), 104., pushed / (80. * h), h);
                self.chair(&seat, h, true);
                let knee = body.legs[0][1].mix(body.legs[1][1], 0.5);
                let ankle = foot(body);
                let shin = (ankle - knee).unit();
                // In front of the shins to lift them, behind to press down.
                let ahead = Vec3::new(-shin.y, shin.x, 0.) * -side;
                let front = if rig == Rig::LegExtension { 1. } else { -1. };
                let pad = ankle + shin * (-7. * h) + ahead * (front * 10. * h);
                let hinge = knee + Vec3::new(0., 4. * h, 0.);
                self.rod(BEHIND, Tone::Frame, seat(24., 16.), hinge, 3. * h);
                self.rod(BEHIND, Tone::Frame, hinge, pad, 2.8 * h);
                let depth = chest + if front > 0. { 2.3 } else { -1.2 };
                self.drum(
                    depth,
                    [Tone::Iron, Tone::IronLit],
                    pad,
                    ACROSS,
                    5.6 * h,
                    40. * h,
                );
                if rig == Rig::LegCurl {
                    let hold = knee + Vec3::new(-14. * side * h, -12. * h, 0.);
                    self.drum(
                        chest + 2.3,
                        [Tone::Frame, Tone::FrameLit],
                        hold,
                        ACROSS,
                        5. * h,
                        40. * h,
                    );
                }
            }
            Rig::Abductor => {
                self.stack(ground(-46.), 104., scene.pose.open[1] / 40., h);
                self.chair(&seat, h, true);
                for (i, [hip, knee, _]) in body.legs.into_iter().enumerate() {
                    let pad = knee.mix(hip, 0.16) + out(i) * 10.;
                    let depth = if i == 0 { chest - 1.2 } else { chest + 2.3 };
                    let hinge = seat(16., 20.);
                    self.rod(
                        BEHIND,
                        Tone::Frame,
                        hinge,
                        pad + Vec3::new(0., 12. * h, 0.),
                        2.6 * h,
                    );
                    self.rod(depth, Tone::Iron, above(pad, 7.), above(pad, -9.), 4.6 * h);
                }
            }
            Rig::Goblet => {
                let at = Vec3::new(centre.x, centre.y - 2. * h, 0.);
                let up = Vec3::new(0., 1., 0.);
                self.plate(grip[1] - 0.14, above(at, -9.), up, 9.5 * h, 7. * h);
                self.rod(
                    grip[1] - 0.13,
                    Tone::Frame,
                    above(at, -8.),
                    above(at, 8.),
                    2.6 * h,
                );
                self.plate(grip[1] - 0.12, above(at, 9.), up, 9.5 * h, 7. * h);
            }
            Rig::Rail => {
                let hold = rest.arms.map(|a| a[2] + Vec3::new(0., 5. * h, 0.));
                for (i, hand) in hold.into_iter().enumerate() {
                    let post = hand + out(i) * 10.;
                    self.rod(
                        BEHIND,
                        Tone::Frame,
                        post,
                        Vec3::new(post.x, floor, post.z),
                        2.8 * h,
                    );
                }
                self.rod(
                    BEHIND,
                    Tone::Frame,
                    hold[0] - ACROSS * (10. * h),
                    hold[1] + ACROSS * (10. * h),
                    3. * h,
                );
            }
            Rig::Treadmill => {
                let front = 74.;
                for z in [-24., 24.] {
                    let z = ACROSS * (z * h);
                    let depth = if z.z < 0. { BEHIND } else { chest + 5. };
                    self.rod(
                        depth,
                        Tone::Frame,
                        ground(front) + z,
                        above(ground(front - 14.), 122.) + z,
                        2.8 * h,
                    );
                    self.rod(
                        depth,
                        Tone::Frame,
                        above(ground(front - 14.), 108.) + z,
                        above(ground(24.), 106.) + z,
                        2.4 * h,
                    );
                }
                let desk = above(ground(front - 14.), 122.);
                self.board(
                    BEHIND,
                    desk,
                    desk + Vec3::new(-9. * side * h, 5. * h, 0.),
                    24. * h,
                    3. * h,
                );
                self.board(
                    BEHIND,
                    above(ground(-58.), -5.),
                    above(ground(front + 6.), -5.),
                    24. * h,
                    5. * h,
                );
            }
            Rig::Bike => {
                let hub = rest.hips + Vec3::new(30. * side * h, 86. * h, 0.);
                let front = ground(84.);
                let wheel = Vec3::new(front.x, floor - 34. * h, 0.);
                self.wheel(BEHIND, wheel, 29. * h, 7. * h);
                self.rod(BEHIND, Tone::Frame, seat(-4., 16.), hub, 3.4 * h);
                self.rod(BEHIND, Tone::Frame, hub, wheel, 3. * h);
                let neck = above(ground(72.), 118.);
                self.rod(BEHIND, Tone::Frame, wheel, neck, 3. * h);
                self.rod(
                    BEHIND,
                    Tone::Frame,
                    hub,
                    Vec3::new(ground(-14.).x, floor, 0.),
                    3. * h,
                );
                for x in [-14., 92.] {
                    self.rod(
                        BEHIND,
                        Tone::Frame,
                        ground(x) - ACROSS * (20. * h),
                        ground(x) + ACROSS * (20. * h),
                        3. * h,
                    );
                }
                self.board(
                    chest - 1.5,
                    seat(-13., 13.),
                    seat(12., 12.),
                    6. * h,
                    3.8 * h,
                );
                self.rod(BEHIND, Tone::Frame, neck, held, 2.6 * h);
                self.bar(hands, grip, 5. * h, 2.6 * h);
                for i in 0..2 {
                    let under = body.legs[i][2].mix(body.toes[i], 0.5) + Vec3::new(0., 7. * h, 0.);
                    let arm = Vec3::new(hub.x, hub.y, under.z * 0.5);
                    let depth = if i == 0 { chest - 1.3 } else { chest + 1.9 };
                    let end = Vec3::new(under.x, under.y, arm.z);
                    self.rod(depth, Tone::Iron, arm, end, 2.6 * h);
                    self.rod(depth, Tone::Iron, end, under + out(i) * 7., 2.8 * h);
                }
                self.drum(
                    chest - 1.25,
                    [Tone::Iron, Tone::IronLit],
                    hub,
                    ACROSS,
                    8. * h,
                    5. * h,
                );
            }
            Rig::Rower => {
                let rail = floor - 12. * h;
                let on = |x: f32| Vec3::new(rest.hips.x + x * side * h, rail, 0.);
                self.rod(BEHIND, Tone::Frame, on(-62.), on(84.), 3.6 * h);
                for x in [-54., 78.] {
                    self.rod(
                        BEHIND,
                        Tone::Frame,
                        on(x) - ACROSS * (13. * h),
                        Vec3::new(on(x).x, floor, -16. * h),
                        2.6 * h,
                    );
                    self.rod(
                        BEHIND,
                        Tone::Frame,
                        on(x) + ACROSS * (13. * h),
                        Vec3::new(on(x).x, floor, 16. * h),
                        2.6 * h,
                    );
                }
                // The seat rolls along with the hips.
                let under = Vec3::new(body.hips.x, body.hips.y + 12. * h, 0.);
                self.board(
                    BEHIND,
                    under - Vec3::new(13. * h, 0., 0.),
                    under + Vec3::new(13. * h, 0., 0.),
                    11. * h,
                    3.4 * h,
                );
                let fan = Vec3::new(on(88.).x, floor - 38. * h, 0.);
                self.wheel(BEHIND, fan, 25. * h, 12. * h);
                let step = foot(&rest) + Vec3::new(9. * side * h, 0., 0.);
                self.board(
                    BEHIND,
                    step + Vec3::new(-9. * side * h, 12. * h, 0.),
                    step + Vec3::new(8. * side * h, -14. * h, 0.),
                    17. * h,
                    2.4 * h,
                );
                cable(self, &[above(fan, 12.), centre], grip[0].min(grip[1]) - 0.2);
                self.bar(hands, grip, 8. * h, 2.6 * h);
            }
        }
    }
}

fn ink(style: FigureStyle) -> &'static str {
    match style.colour {
        Ink::Inherit => "fig",
        Ink::Straw => "fig ink a1",
        Ink::Bronze => "fig ink a2",
        Ink::Violet => "fig ink a3",
        Ink::Blue => "fig ink a4",
    }
}

/// A cropped picture of one pose: its view box and finished markup. Lists show
/// dozens of these, so they carry no signals, observers or listeners. Painting
/// also measures, which makes one pass enough.
pub fn picture(a: &Animation, index: usize) -> (String, String) {
    let pose = a.keyframes.get(index).copied().unwrap_or_default().pose;
    let ground = Camera::ground(a, &[pose]);
    // Fixed equipment belongs to the first pose, whichever one is shown.
    let painted = Painter::paint(Scene::new(a, pose, ground));
    // A tall machine would leave a tiny person, so it may run off the edge.
    let ((lo, hi), (from, to)) = (painted.person, painted.bounds);
    let room = 16.;
    let shown = (
        Point::new(from.x.max(lo.x - room), from.y.max(lo.y - room)),
        Point::new(to.x.min(hi.x + room), to.y.min(hi.y + room)),
    );
    let camera = Camera::frame(shown, ground, 6., 60.).square();
    let mut out = String::with_capacity(6_000);
    let _ = write!(out, r#"<g class="{}">"#, ink(a.figure));
    // Neighbours in one tone share a path. It looks the same and spares a
    // long list some elements.
    let mut open = None;
    for Shape { tone, d, .. } in painted.shapes {
        if open == Some(tone) && tone != Tone::Shadow {
            out.push_str(&d);
        } else {
            if open.is_some() {
                out.push_str(r#""/>"#);
            }
            let _ = write!(out, r#"<path class="{}" d="{d}"#, tone.class());
            open = Some(tone);
        }
    }
    if open.is_some() {
        out.push_str(r#""/>"#);
    }
    out.push_str("</g>");
    (camera.view_box(), out)
}

/// More than any prop needs. Unused paths stay empty.
const SLOTS: usize = 64;

pub fn art(scene: impl Fn() -> Scene + Send + Sync + 'static) -> impl IntoView {
    let scene = Memo::new(move |_| scene());
    let slots: [NodeRef<svg::Path>; SLOTS] = std::array::from_fn(|_| NodeRef::new());
    // One pass per frame. A signal per attribute costs more than the drawing.
    // Paths trade places as limbs pass each other, so each slot remembers what
    // it shows and only changes are written.
    Effect::new(move |last: Option<Vec<Option<Tone>>>| {
        let shapes = Painter::paint(scene.get()).shapes;
        debug_assert!(shapes.len() <= SLOTS);
        let mut shown = last.unwrap_or_else(|| vec![None; SLOTS]);
        for (i, slot) in slots.iter().enumerate() {
            let Some(el) = slot.get() else { continue };
            let next = shapes.get(i);
            let tone = next.map(|s| s.tone);
            if let Some(shape) = next {
                let _ = el.set_attribute("d", &shape.d);
            }
            if shown[i] != tone {
                match tone {
                    Some(tone) => {
                        let _ = el.set_attribute("class", tone.class());
                    }
                    None => {
                        let _ = el.set_attribute("d", "");
                    }
                }
                shown[i] = tone;
            }
        }
        shown
    });
    let class = Memo::new(move |_| scene.with(|s| ink(s.style)));
    view! {
        <g class=class>{slots.map(|slot| view! { <path node_ref=slot/> }).collect_view()}</g>
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use burnout_anim::{Keyframe, starters};

    #[test]
    fn every_move_fits_its_frame_and_the_path_budget() {
        for a in starters() {
            let camera = Camera::fit(&a, 7.);
            for pose in Camera::moments(&a) {
                let mut scene = Scene::framed(&a, pose, camera);
                scene.turn(7.);
                let painted = Painter::paint(scene);
                assert!(painted.shapes.len() <= SLOTS, "{}", a.id);
                let (lo, hi) = painted.bounds;
                assert!(
                    lo.x >= camera.x && hi.x <= camera.x + camera.width,
                    "{}",
                    a.id
                );
                assert!(
                    lo.y >= camera.y && hi.y <= camera.y + camera.height,
                    "{}",
                    a.id
                );
                assert!(
                    painted.shapes.iter().all(|s| !s.d.contains("NaN")),
                    "{}",
                    a.id
                );
            }
        }
    }

    #[test]
    fn extreme_custom_figures_still_draw() {
        for (height, thickness) in [(0.75, 5.), (1.25, 14.)] {
            let mut a = Animation {
                keyframes: vec![Keyframe::default()],
                prop: Prop::BenchDumbbells,
                ..Default::default()
            };
            a.figure.height = height;
            a.figure.thickness = thickness;
            // Every joint folded onto its parent leaves zero-length limbs.
            for limb in a.keyframes[0].pose.arms.iter_mut() {
                limb.lower = limb.upper - 180.;
            }
            let (_, markup) = picture(&a, 0);
            assert!(!markup.contains("NaN") && !markup.contains("inf"));
        }
    }

    #[test]
    fn the_near_arm_is_painted_after_the_body() {
        let a = &starters()[0];
        let shapes =
            Painter::paint(Scene::framed(a, a.keyframes[0].pose, Camera::fit(a, 0.))).shapes;
        let first = |tone| shapes.iter().position(|s| s.tone == tone).unwrap();
        let last = |tone| shapes.iter().rposition(|s| s.tone == tone).unwrap();
        assert_eq!(first(Tone::Shadow), 0);
        assert!(first(Tone::Far) < first(Tone::Near) && first(Tone::Gap) < last(Tone::Near));
        // Parts of one tone touch, so the only seams are the gaps.
        assert!(last(Tone::Gap) < last(Tone::Near));
    }

    #[test]
    fn numbers_match_the_formatter() {
        for value in [
            0., -0.001, 0.05, -0.05, 1., -12.3, 99.999, 320.25, -1000.5, 45_678.91,
        ] {
            let mut path = String::new();
            num(&mut path, value);
            assert!(
                (path.parse::<f32>().unwrap() - value).abs() < 0.0051,
                "{path} {value}"
            );
        }
    }

    #[test]
    fn equipment_stays_put_whichever_pose_is_shown() {
        let pulldown = starters()
            .into_iter()
            .find(|a| a.id == "starter-lat-pulldown");
        let a = pulldown.unwrap();
        // The pulley hangs above the head in both, so both pictures are tall.
        let top = |i: usize| {
            let pose = a.keyframes[i].pose;
            Painter::paint(Scene::new(&a, pose, Camera::ground(&a, &[pose])))
                .bounds
                .0
                .y
        };
        assert!((top(0) - top(1)).abs() < 12., "{} {}", top(0), top(1));
    }
}
