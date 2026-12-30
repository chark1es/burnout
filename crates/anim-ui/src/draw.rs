use burnout_anim::{Animation, FigureStyle, Ink, Point, Pose, Prop, Skeleton, sample};
use leptos::{prelude::*, svg};
use std::fmt::Write;

/// Keep one camera for the whole loop. The margin covers the equipment and
/// leaves room to grab a dot even at the edge of the editor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub x: f32,
    pub y: f32,
    pub side: f32,
}

impl Camera {
    pub fn fit(animation: &Animation) -> Self {
        let mut lo = Point::new(f32::INFINITY, f32::INFINITY);
        let mut hi = Point::new(f32::NEG_INFINITY, f32::NEG_INFINITY);
        let mut time = 0.;
        for frame in &animation.keyframes {
            time += frame.hold_ms as f64;
            for step in 0..8 {
                let t = time + frame.move_ms as f64 * step as f64 / 8.;
                let rig = sample(animation, t).skeleton(animation.figure);
                for p in rig
                    .arms
                    .into_iter()
                    .chain(rig.legs)
                    .flatten()
                    .chain(rig.toes)
                    .chain([rig.head])
                {
                    lo.x = lo.x.min(p.x);
                    lo.y = lo.y.min(p.y);
                    hi.x = hi.x.max(p.x);
                    hi.y = hi.y.max(p.y);
                }
            }
            time += frame.move_ms as f64;
        }
        if animation.keyframes.is_empty() {
            return Self {
                x: 0.,
                y: 0.,
                side: 320.,
            };
        }
        let side = (hi.x - lo.x).max(hi.y - lo.y).max(144.) + 76.;
        Self {
            x: (lo.x + hi.x - side) * 0.5,
            y: (lo.y + hi.y - side) * 0.5,
            side,
        }
    }

    /// Thumbnails frame just this pose. The stage and player keep the
    /// loop-wide camera so their framing stays still during playback.
    pub fn pose_box(pose: Pose, style: FigureStyle) -> String {
        let s = pose.skeleton(style);
        let radius = style.head_radius();
        let mut lo = Point::new(s.head.x - radius, s.head.y - radius);
        let mut hi = Point::new(s.head.x + radius, s.head.y + radius);
        for p in s
            .arms
            .into_iter()
            .chain(s.legs)
            .flatten()
            .chain(s.toes)
            .chain([s.hips, s.shoulders])
        {
            lo.x = lo.x.min(p.x);
            lo.y = lo.y.min(p.y);
            hi.x = hi.x.max(p.x);
            hi.y = hi.y.max(p.y);
        }
        let pad = style.thickness + 4.;
        format!(
            "{} {} {} {}",
            lo.x - pad,
            lo.y - pad,
            hi.x - lo.x + 2. * pad,
            hi.y - lo.y + 2. * pad
        )
    }

    pub fn view_box(self) -> String {
        format!("{} {} {} {}", self.x, self.y, self.side, self.side)
    }
}

#[derive(Clone, Copy, PartialEq)]
pub struct Scene {
    pose: Pose,
    style: FigureStyle,
    prop: Prop,
    rest: Pose,
}

impl Scene {
    pub fn new(a: &Animation, pose: Pose) -> Self {
        Self {
            pose,
            style: a.figure,
            prop: a.prop,
            rest: a.keyframes.first().copied().unwrap_or_default().pose,
        }
    }
}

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

fn equipment(scene: Scene, s: Skeleton) -> (String, String) {
    let mut frame = String::new();
    let mut grips = String::new();
    let hands = s.arms.map(|arm| arm[2]);
    let rest = scene.rest.skeleton(scene.style);
    let center = Point::new(
        (hands[0].x + hands[1].x) * 0.5,
        (hands[0].y + hands[1].y) * 0.5,
    );
    let side = scene.rest.facing;
    let unit = scene.style.height;
    let seat = |x, y| rest.hips + Point::new(x * side * unit, y * unit);
    let seat_base = |path: &mut String| {
        line(path, &[seat(-19., 10.), seat(32., 10.)]);
        line(path, &[seat(5., 10.), seat(5., 54.)]);
        line(path, &[seat(-15., 54.), seat(25., 54.)]);
    };
    match scene.prop {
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
    if matches!(scene.prop, Prop::Dumbbells | Prop::BenchDumbbells) {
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

/// Everything that moves between two frames.
struct Drawing {
    frame: String,
    far: String,
    near: String,
    grips: String,
    head: Point,
}

impl Drawing {
    fn new(scene: Scene) -> Self {
        let s = scene.pose.skeleton(scene.style);
        let (frame, grips) = equipment(scene, s);
        let mut near = limbs(s, 1);
        line(&mut near, &[s.hips, s.shoulders, s.head]);
        Self {
            frame,
            far: limbs(s, 0),
            near,
            grips,
            head: s.head,
        }
    }
}

fn outlined(style: FigureStyle) -> bool {
    style.colour != Ink::Inherit
}

fn ink(style: FigureStyle) -> &'static str {
    match style.colour {
        Ink::Inherit => "currentColor",
        Ink::Straw => "var(--a1)",
        Ink::Bronze => "var(--a2)",
        Ink::Violet => "var(--a3)",
        Ink::Blue => "var(--a4)",
    }
}

/// One pose as finished markup. Lists show dozens of these, so they carry no
/// signals, observers or listeners.
pub fn still(scene: Scene) -> String {
    let Drawing {
        frame,
        far,
        near,
        grips,
        head,
    } = Drawing::new(scene);
    let style = scene.style;
    let (ink, width, r) = (ink(style), style.thickness, style.head_radius());
    let (edge, dim, rim) = if outlined(style) {
        let edge = format!(
            r#"<g stroke-width="{}"><path d="{far}" opacity="0.44"/><path d="{near}"/></g>"#,
            width + 3.
        );
        (edge, "0.7", "1.5")
    } else {
        (String::new(), "0.44", "0")
    };
    format!(
        r#"<g stroke-linecap="round" stroke-linejoin="round" fill="none" stroke="currentColor"><path d="{frame}" stroke-width="4.5"/>{edge}<g stroke="{ink}" stroke-width="{width}"><path d="{far}" opacity="{dim}"/><path d="{near}"/><circle cx="{}" cy="{}" r="{r}" fill="{ink}" stroke="currentColor" stroke-width="{rim}"/></g><path d="{grips}" stroke-width="7"/></g>"#,
        head.x, head.y
    )
}

pub fn art(scene: impl Fn() -> Scene + Send + Sync + 'static) -> impl IntoView {
    let scene = Memo::new(move |_| scene());
    let style = Memo::new(move |_| scene.with(|s| s.style));
    let outline = move || outlined(style.get());
    let [frame, edge_far, edge_near, far, near, grips] =
        std::array::from_fn(|_| NodeRef::<svg::Path>::new());
    let head = NodeRef::<svg::Circle>::new();
    // One pass per frame. A signal per attribute costs more than the drawing.
    Effect::new(move |_| {
        let scene = scene.get();
        let next = Drawing::new(scene);
        let set = |node: NodeRef<svg::Path>, d: &str| {
            if let Some(el) = node.get() {
                let _ = el.set_attribute("d", d);
            }
        };
        set(frame, &next.frame);
        set(far, &next.far);
        set(near, &next.near);
        set(grips, &next.grips);
        if outlined(scene.style) {
            set(edge_far, &next.far);
            set(edge_near, &next.near);
        }
        if let Some(el) = head.get() {
            let _ = el.set_attribute("cx", &next.head.x.to_string());
            let _ = el.set_attribute("cy", &next.head.y.to_string());
        }
    });
    view! {
        <g stroke-linecap="round" stroke-linejoin="round" fill="none" stroke="currentColor">
            <path node_ref=frame stroke-width="4.5" />
            // An inherited edge keeps pale inks legible on light and dark grounds.
            <g stroke-width=move || style.get().thickness+3.
                display=move || if outline() { "inline" } else { "none" }>
                <path node_ref=edge_far opacity="0.44" />
                <path node_ref=edge_near />
            </g>
            <g stroke=move || ink(style.get()) stroke-width=move || style.get().thickness>
                <path node_ref=far opacity=move || if outline() { "0.7" } else { "0.44" } />
                <path node_ref=near />
                <circle node_ref=head r=move || style.get().head_radius()
                    fill=move || ink(style.get()) stroke="currentColor"
                    stroke-width=move || if outline() { "1.5" } else { "0" } />
            </g>
            <path node_ref=grips stroke-width="7" />
        </g>
    }
}
