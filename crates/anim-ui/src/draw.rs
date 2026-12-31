//! Draws the figure: rounded, shaded limbs in perspective, painted from back
//! to front as plain SVG paths. Colours come from `style.css`, so one drawing
//! works on the page, on the ember panel and in both themes.
use burnout_anim::{
    Animation, Body, FigureStyle, Ink, Lineup, Point, Pose, Prop, Vec3, View, sample,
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
}

/// The editor keeps one centre, so that joints hold still between edits.
const STUDIO: Point = Point::new(160., 180.);

/// The editor's view of a pose.
pub fn studio(pose: Pose) -> View {
    View::new(pose.facing, STUDIO)
}

impl Camera {
    /// Frame every pose of the loop, with its equipment and as far as the view
    /// drifts, or can be turned.
    pub fn fit(animation: &Animation, turn: f32) -> Self {
        let poses = Self::moments(animation);
        let (pivot, floor) = Self::ground(&poses, animation.figure);
        Self::around(
            animation,
            &poses,
            &[-turn, 0., turn],
            (pivot, floor),
            10.,
            150.,
        )
    }
    pub fn studio(animation: &Animation) -> Self {
        let poses = Self::moments(animation);
        let (_, floor) = Self::ground(&poses, animation.figure);
        Self::around(animation, &poses, &[0.], (STUDIO, floor), 26., 200.).square()
    }

    fn moments(animation: &Animation) -> Vec<Pose> {
        let mut time = 0.;
        let mut poses = vec![];
        for frame in &animation.keyframes {
            time += f64::from(frame.hold_ms);
            let steps = if animation.keyframes.len() > 1 { 5 } else { 1 };
            for step in 0..steps {
                let t = f64::from(frame.move_ms) * f64::from(step) / f64::from(steps);
                poses.push(sample(animation, time + t));
            }
            time += f64::from(frame.move_ms);
        }
        if poses.is_empty() {
            poses.push(Pose::default())
        }
        poses
    }

    fn ground(poses: &[Pose], style: FigureStyle) -> (Point, f32) {
        let mut lo = Point::new(f32::INFINITY, f32::INFINITY);
        let mut hi = Point::new(f32::NEG_INFINITY, f32::NEG_INFINITY);
        for pose in poses {
            let rig = pose.skeleton(style);
            for p in rig
                .arms
                .into_iter()
                .chain(rig.legs)
                .flatten()
                .chain([rig.head])
            {
                lo = Point::new(lo.x.min(p.x), lo.y.min(p.y));
                hi = Point::new(hi.x.max(p.x), hi.y.max(p.y));
            }
        }
        (Point::new((lo.x + hi.x) * 0.5, (lo.y + hi.y) * 0.5), hi.y)
    }

    fn around(
        animation: &Animation,
        poses: &[Pose],
        turns: &[f32],
        (pivot, floor): (Point, f32),
        pad: f32,
        least: f32,
    ) -> Self {
        let mut lo = Point::new(f32::INFINITY, f32::INFINITY);
        let mut hi = Point::new(f32::NEG_INFINITY, f32::NEG_INFINITY);
        for pose in poses {
            let mut scene = Scene::new(animation, *pose, pivot, floor);
            let turn = scene.view.turn;
            for by in turns {
                scene.view.turn = turn + by;
                let (a, b) = Painter::paint(scene).bounds;
                lo = Point::new(lo.x.min(a.x), lo.y.min(a.y));
                hi = Point::new(hi.x.max(b.x), hi.y.max(b.y));
            }
        }
        let ahead: f32 = poses
            .iter()
            .map(|pose| Scene::new(animation, *pose, pivot, floor).ahead())
            .sum();
        Self {
            reaches: ahead > 0.,
            ..Self::frame((lo, hi), (pivot, floor), pad, least)
        }
    }

    fn frame((lo, hi): (Point, Point), (pivot, floor): (Point, f32), pad: f32, least: f32) -> Self {
        let width = (hi.x - lo.x + 2. * pad).max(least * 0.6);
        let height = (hi.y - lo.y + 2. * pad).max(least);
        Self {
            x: (lo.x + hi.x - width) * 0.5,
            // Extra room goes above, so that feet share one ground line.
            y: hi.y + pad - height,
            width,
            height,
            pivot,
            floor,
            reaches: false,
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

#[derive(Clone, Copy, PartialEq)]
pub struct Scene {
    pose: Pose,
    style: FigureStyle,
    prop: Prop,
    rest: Pose,
    pub view: View,
    floor: f32,
    lineup: Lineup,
    reaches: Option<bool>,
    /// -1 to 1, the chest falling and rising.
    pub breath: f32,
}

impl Scene {
    pub fn new(a: &Animation, pose: Pose, pivot: Point, floor: f32) -> Self {
        Self {
            pose,
            style: a.figure,
            prop: a.prop,
            rest: a.keyframes.first().copied().unwrap_or_default().pose,
            view: View::new(pose.facing, pivot),
            floor,
            lineup: Lineup::of(a),
            reaches: None,
            breath: 0.,
        }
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
            ..Self::new(a, pose, camera.pivot, camera.floor)
        }
    }
    /// The editor keeps the line-up it opened with, so an edit never shifts
    /// anything but the joint in hand.
    pub fn studio(a: &Animation, pose: Pose, camera: Camera, lineup: Lineup) -> Self {
        Self {
            lineup,
            reaches: Some(camera.reaches),
            ..Self::new(a, pose, STUDIO, camera.floor)
        }
    }
}

/// Named in `style.css`. Every solid has a base and a lit side.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tone {
    Shadow,
    Frame,
    FrameLit,
    Iron,
    IronLit,
    Far,
    FarLit,
    Core,
    CoreLit,
    Near,
    NearLit,
    Band,
}
impl Tone {
    fn class(self) -> &'static str {
        match self {
            Self::Shadow => "f-shadow",
            Self::Frame => "f-solid f-frame",
            Self::FrameLit => "f-frame-lit",
            Self::Iron => "f-solid f-iron",
            Self::IronLit => "f-iron-lit",
            Self::Far => "f-solid f-far",
            Self::FarLit => "f-far-lit",
            Self::Core => "f-solid f-core",
            Self::CoreLit => "f-core-lit",
            Self::Near => "f-solid f-near",
            Self::NearLit => "f-near-lit",
            Self::Band => "f-band",
        }
    }
    fn lit(self) -> Self {
        match self {
            Self::Frame => Self::FrameLit,
            Self::Iron => Self::IronLit,
            Self::Far => Self::FarLit,
            Self::Core => Self::CoreLit,
            Self::Near => Self::NearLit,
            other => other,
        }
    }
}

/// A sphere as drawn: its centre and radius on the picture.
#[derive(Clone, Copy)]
struct Ball {
    at: Point,
    r: f32,
}
impl Ball {
    /// The part that catches the light, which falls from the upper left.
    fn lit(self) -> Self {
        Self {
            at: Point::new(self.at.x - 0.24 * self.r, self.at.y - 0.28 * self.r),
            r: self.r * 0.6,
        }
    }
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
}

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
        let (mut base, mut lit) = (String::new(), String::new());
        for [(a, ra), (b, rb)] in segments {
            let (a, b) = (self.ball(*a, *ra), self.ball(*b, *rb));
            capsule(&mut base, a, b);
            capsule(&mut lit, a.lit(), b.lit());
        }
        self.add(depth, tone, base);
        self.add(depth, tone.lit(), lit);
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

    /// A weight plate or the end of a dumbbell: a short cylinder with the
    /// face that looks at the viewer picked out.
    fn plate(&mut self, depth: f32, centre: Vec3, axis: Vec3, r: f32, thick: f32) {
        let axis = axis.unit();
        let toward = if self.view.rotate(axis).z < 0. {
            -1.
        } else {
            1.
        };
        let face = centre + axis * (toward * thick * 0.5);
        let back = centre - axis * (toward * thick * 0.5);
        let front = self.disc(face, axis, r);
        let mut all = self.disc(back, axis, r);
        all.extend(&front);
        for &at in &all {
            self.reach(Ball { at, r: 0. });
        }
        let (mut base, mut lit) = (String::new(), String::new());
        hull(&mut base, all);
        hull(&mut lit, self.disc(face, axis, r * 0.8));
        self.add(depth, Tone::Iron, base);
        self.add(depth, Tone::IronLit, lit);
    }

    /// A padded board between two edges, `half` wide to each side.
    fn board(&mut self, depth: f32, a: Vec3, b: Vec3, half: f32, r: f32) {
        let z = Vec3::new(0., 0., half);
        let balls = [a - z, a + z, b - z, b + z].map(|p| self.ball(p, r));
        let (mut base, mut lit) = (String::new(), String::new());
        hull(&mut base, wrap(&balls));
        hull(
            &mut lit,
            wrap(&balls.map(|b| Ball {
                at: Point::new(b.at.x, b.at.y - b.r * 0.55),
                r: b.r * 0.5,
            })),
        );
        self.add(depth, Tone::Frame, base);
        self.add(depth, Tone::FrameLit, lit);
    }

    fn rod(&mut self, depth: f32, tone: Tone, a: Vec3, b: Vec3, r: f32) {
        self.chain(depth, tone, &[[(a, r), (b, r)]]);
    }

    fn shadow(&mut self, body: &Body, floor: f32, h: f32) {
        let feet = [body.legs[0][2], body.legs[1][2], body.toes[0], body.toes[1]];
        let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
        for p in feet
            .into_iter()
            .chain([body.hips, body.shoulders, body.arms[1][2]])
        {
            lo = lo.min(p.x);
            hi = hi.max(p.x);
        }
        let ground = |x: f32, z: f32| Vec3::new(x, floor + 4. * h, z);
        for (grow, wide) in [(12., 34.), (2., 22.)] {
            let ring: Vec<_> = (0..28)
                .map(|i| {
                    let (s, c) = (i as f32 * TAU / 28.).sin_cos();
                    let x = (lo + hi) * 0.5 + c * ((hi - lo) * 0.5 + grow);
                    self.view.project(ground(x, s * wide * h)).at
                })
                .collect();
            for &at in &ring {
                self.reach(Ball { at, r: 0. });
            }
            let mut d = String::new();
            hull(&mut d, ring);
            self.add(-1000., Tone::Shadow, d);
        }
    }

    /// A band around the head turns with it and shows where it faces.
    fn head(&mut self, body: &Body, style: FigureStyle, thick: f32) {
        let r = style.head_radius();
        let up = (body.head - body.shoulders).unit();
        let depth = self.depth(body.head) + 0.2;
        let h = style.height;
        self.chain(
            depth - 0.1,
            Tone::Core,
            &[[
                (body.shoulders, 6. * thick * h),
                (body.shoulders.mix(body.head, 0.6), 5.2 * thick * h),
            ]],
        );
        self.rod(depth, Tone::Near, body.head, body.head + up * 0.01, r);
        let side = Vec3::new(0., 0., 1.);
        let front = up.cross(side);
        let start = self.view.rotate(front).z.atan2(self.view.rotate(side).z);
        let mut band = Vec::with_capacity(18);
        for (lift, reverse) in [(0.52, false), (0.2, true)] {
            let around = r * f32::sqrt(1. - lift * lift) * 1.015;
            let edge: Vec<_> = (0..9)
                .map(|i| {
                    let at = if reverse { 8 - i } else { i } as f32 / 8.;
                    let (s, c) = (start + (at - 0.5) * PI * 0.985).sin_cos();
                    let p = body.head + up * (r * lift) + (side * c + front * s) * around;
                    self.view.project(p).at
                })
                .collect();
            band.extend(edge);
        }
        let mut d = String::new();
        outline(&mut d, &band);
        self.add(depth + 0.1, Tone::Band, d);
    }

    fn torso(&mut self, body: &Body, style: FigureStyle, breath: f32, thick: f32) {
        let h = style.height;
        let across = |p: Vec3, z: f32| [Vec3::new(p.x, p.y, -z), Vec3::new(p.x, p.y, z)];
        let at = |t: f32| body.hips.mix(body.shoulders, t);
        let ribs = 1. + 0.045 * breath;
        let rows: [([Vec3; 2], f32); 4] = [
            (across(at(0.97), 13.5 * h), 6.6 * thick * h),
            (across(at(0.68), 9. * h * ribs), 9.4 * thick * h * ribs),
            (across(at(0.32), 5. * h), 8.4 * thick * h),
            (across(at(0.02), 7. * h), 8.2 * thick * h),
        ];
        let balls = rows.map(|(pair, r)| pair.map(|p| self.ball(p, r)));
        let (mut base, mut lit) = (String::new(), String::new());
        for pair in balls.windows(2) {
            let near = [pair[0][0], pair[0][1], pair[1][0], pair[1][1]];
            hull(&mut base, wrap(&near));
            hull(&mut lit, wrap(&near.map(Ball::lit)));
        }
        let depth = self.depth(at(0.5));
        self.add(depth, Tone::Core, base);
        self.add(depth, Tone::CoreLit, lit);
    }

    fn paint(scene: Scene) -> Self {
        let mut p = Self {
            view: scene.view,
            shapes: Vec::with_capacity(32),
            bounds: (
                Point::new(f32::INFINITY, f32::INFINITY),
                Point::new(f32::NEG_INFINITY, f32::NEG_INFINITY),
            ),
        };
        let style = scene.style;
        let h = style.height;
        let thick = style.thickness / 9.;
        let body = scene.pose.body(style, scene.lineup);
        p.shadow(&body, scene.floor, h);
        p.torso(&body, style, scene.breath, thick);
        p.head(&body, style, thick);
        let r = |n: f32| n * thick * h;
        // Within the range a figure turns, its near side stays near. A fixed
        // order from there cannot flicker the way sorting by depth does when
        // two limbs pass.
        let chest = p.depth(body.hips.mix(body.shoulders, 0.5));
        let reaches = scene.reaches.unwrap_or_else(|| scene.ahead() > 0.);
        let mut grip = [0.; 2];
        for i in 0..2 {
            let tone = if i == 0 { Tone::Far } else { Tone::Near };
            let [hip, knee, ankle] = body.legs[i];
            p.chain(
                chest + if i == 0 { -1. } else { 2. },
                tone,
                &[
                    [(hip, r(7.6)), (knee, r(5.6))],
                    [(knee, r(5.6)), (ankle, r(3.9))],
                    [(ankle, r(4.)), (body.toes[i], r(3.3))],
                ],
            );
            let [shoulder, elbow, hand] = body.arms[i];
            let upper = [(shoulder, r(6.2)), (elbow, r(4.6))];
            let lower = [[(elbow, r(4.6)), (hand, r(3.5))], [(hand, r(4.3)); 2]];
            if i == 0 && reaches {
                p.chain(chest - 2., tone, &[upper]);
                p.chain(chest + 1., tone, &lower);
                grip[i] = chest + 1.;
            } else {
                grip[i] = chest + if i == 0 { -2. } else { 3. };
                p.chain(grip[i], tone, &[upper, lower[0], lower[1]]);
            }
        }
        p.equipment(scene, &body, grip);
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
        const BEHIND: f32 = -500.;
        let base = |p: &mut Self| {
            p.rod(BEHIND, Tone::Frame, seat(5., 16.), seat(5., 54.), 3.4 * h);
            p.board(BEHIND, seat(-14., 55.), seat(24., 55.), 12. * h, 2. * h);
            p.board(BEHIND, seat(-17., 14.), seat(30., 14.), 13. * h, 4.4 * h);
        };
        let bar = |p: &mut Self, reach: f32, r: f32, tone: Tone| {
            let axis = (hands[1] - hands[0]).unit();
            for i in 0..2 {
                let out = if i == 0 { -1. } else { 1. };
                let tip = hands[i] + axis * (out * reach * h);
                if i == 0 && scene.prop == Prop::Barbell {
                    // The far plate hides the end of the bar.
                    p.rod(grip[0] - 60.5, tone, hands[0], tip, r * h);
                    p.rod(grip[0] - 0.1, tone, centre, hands[0], r * h);
                } else {
                    p.rod(grip[i] - 0.1, tone, centre, tip, r * h);
                }
            }
            axis
        };
        match scene.prop {
            Prop::None => {}
            Prop::Bench | Prop::BenchDumbbells => {
                for x in [-98., 0.] {
                    for z in [-9., 9.] {
                        let foot = Vec3::new(0., 0., z * h);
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
                base(self);
                self.board(BEHIND, seat(-20., 6.), seat(-25., -74.), 12. * h, 4.2 * h);
                for i in 0..2 {
                    let up = Vec3::new(0., 9. * h, 0.);
                    let (a, b) = (hands[i] - up, hands[i] + up);
                    self.rod(grip[i] - 0.1, Tone::Iron, a, b, 2.6 * h);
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
                    base(self);
                }
                let behind = grip[0].min(grip[1]) - 0.2;
                self.rod(behind, Tone::Frame, pulley, centre, 1.1 * h);
                self.plate(behind, pulley, Vec3::new(0., 0., 1.), 6.5 * h, 4. * h);
                bar(self, if overhead { 15. } else { 5. }, 2.4, Tone::Iron);
            }
            Prop::Barbell => {
                let axis = bar(self, 30., 2., Tone::Frame);
                for i in 0..2 {
                    let out = if i == 0 { -1. } else { 1. };
                    // The far plate stands behind everything, the near one in front.
                    let at = hands[i] + axis * (out * 22. * h);
                    self.plate(grip[i] + out * 60., at, axis, 19. * h, 5.5 * h);
                }
            }
            Prop::Dumbbells => {}
        }
        if matches!(scene.prop, Prop::Dumbbells | Prop::BenchDumbbells) {
            for i in 0..2 {
                // Palms face in with the arm down and turn forward on the way up.
                let [_, elbow, hand] = body.arms[i];
                let fore = (hand - elbow).unit();
                let up = ((1. - fore.y) * 0.5).clamp(0., 1.);
                let turn = (0.18 + 0.72 * up) * PI * 0.5;
                let out = if i == 0 { -1. } else { 1. };
                let axis = Vec3::new(
                    turn.cos() * scene.pose.facing.signum(),
                    0.,
                    turn.sin() * out,
                );
                let nearer = if self.view.rotate(axis).z < 0. {
                    -1.
                } else {
                    1.
                };
                let end = |k: f32| hand + axis * (k * nearer * h);
                let depth = grip[i];
                self.plate(depth - 0.2, end(-9.5), axis, 7.2 * h, 5.5 * h);
                self.rod(depth - 0.1, Tone::Frame, end(-8.), end(8.), 2. * h);
                self.plate(depth + 0.1, end(9.5), axis, 7.2 * h, 5.5 * h);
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
    let ground = Camera::ground(&[pose], a.figure);
    // Fixed equipment belongs to the first pose, whichever one is shown.
    let painted = Painter::paint(Scene::new(a, pose, ground.0, ground.1));
    let camera = Camera::frame(painted.bounds, ground, 4., 60.).square();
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
const SLOTS: usize = 44;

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
            let camera = Camera::fit(&a, 46.);
            for pose in Camera::moments(&a) {
                let mut scene = Scene::framed(&a, pose, camera);
                scene.view.turn += 46.;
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
        assert!(first(Tone::Far) < first(Tone::Core) && first(Tone::Core) < last(Tone::Near));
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
            let ground = Camera::ground(&[pose], a.figure);
            Painter::paint(Scene::new(&a, pose, ground.0, ground.1))
                .bounds
                .0
                .y
        };
        assert!((top(0) - top(1)).abs() < 12., "{} {}", top(0), top(1));
    }
}
