use super::*;
use leptos::html;
use web_sys::PointerEvent;

const DOTS: [(Joint, &str); 12] = [
    (Joint::Hips, "Hips"),
    (Joint::Torso, "Torso"),
    (Joint::Shoulders, "Shoulders"),
    (Joint::Head, "Head"),
    (Joint::Hand(1), "Near hand"),
    (Joint::Hand(0), "Far hand"),
    (Joint::Elbow(1), "Near elbow"),
    (Joint::Elbow(0), "Far elbow"),
    (Joint::Knee(1), "Near knee"),
    (Joint::Knee(0), "Far knee"),
    (Joint::Foot(1), "Near foot"),
    (Joint::Foot(0), "Far foot"),
];

#[derive(Clone, Copy)]
struct Drag {
    id: i32,
    camera: Camera,
    start: Point,
    /// Where the dot was drawn when the finger came down.
    dot: Point,
    scale: f32,
    joint: Joint,
}

fn client(ev: &PointerEvent) -> Point {
    Point::new(ev.client_x() as f32, ev.client_y() as f32)
}

fn lifted(body: &Body, joint: Joint) -> Vec3 {
    match joint {
        Joint::Hips => body.hips,
        Joint::Torso => body.hips.mix(body.shoulders, 0.5),
        Joint::Shoulders => body.shoulders,
        Joint::Head => body.head,
        Joint::Elbow(i) => body.arms[i][1],
        Joint::Hand(i) => body.arms[i][2],
        Joint::Knee(i) => body.legs[i][1],
        Joint::Foot(i) => body.legs[i][2],
    }
}

/// Every dot as it appears on the picture.
fn dots(d: &Draft, lineup: Lineup) -> [Point; 12] {
    let pose = d.frame().pose;
    let (view, body) = (studio(pose), pose.body(d.animation.figure, lineup));
    DOTS.map(|(joint, _)| view.project(lifted(&body, joint)).at)
}

/// Move a joint so that its dot lands on `target`. Bending changes how far a
/// knee or elbow stands out, so a few passes settle the difference.
fn place(pose: &mut Pose, joint: Joint, target: Point, style: FigureStyle, lineup: Lineup) {
    if pose.open != [0.; 2]
        && matches!(
            joint,
            Joint::Hand(_) | Joint::Elbow(_) | Joint::Knee(_) | Joint::Foot(_)
        )
    {
        return steer(pose, joint, target, style, lineup);
    }
    let view = studio(*pose);
    for _ in 0..6 {
        let at = lifted(&pose.body(style, lineup), joint);
        if view.project(at).at.distance(target) < 0.2 {
            break;
        }
        let raw = pose.skeleton(style).position(joint);
        let next = raw + (view.unproject(target, at.z) - Point::new(at.x, at.y));
        pose.move_joint(joint, next, style);
    }
}

/// The same for a limb held out to the side, which the saved side view shows
/// foreshortened: try a small step each way and see where the dot goes.
fn steer(pose: &mut Pose, joint: Joint, target: Point, style: FigureStyle, lineup: Lineup) {
    let view = studio(*pose);
    let dot = |p: &Pose| view.project(lifted(&p.body(style, lineup), joint)).at;
    let moved = |by: Point| {
        move |mut p: Pose| {
            let raw = p.skeleton(style).position(joint);
            p.move_joint(joint, raw + by, style);
            p
        }
    };
    let mut stride = 12.;
    for _ in 0..40 {
        let at = dot(pose);
        let miss = target - at;
        if at.distance(target) < 0.2 {
            break;
        }
        let x = dot(&moved(Point::new(0.5, 0.))(*pose)) - at;
        let y = dot(&moved(Point::new(0., 0.5))(*pose)) - at;
        let det = x.x * y.y - x.y * y.x;
        if det.abs() < 1e-4 {
            break;
        }
        let by = Point::new(miss.x * y.y - miss.y * y.x, x.x * miss.y - x.y * miss.x) * (0.5 / det);
        let long = by.distance(Point::default());
        let next = moved(by * (stride / long.max(stride)))(*pose);
        // Too far, or out of reach: a shorter step ends at the closest point.
        if dot(&next).distance(target) < at.distance(target) {
            *pose = next;
        } else {
            stride *= 0.5;
        }
    }
}

pub(super) fn stage(e: Editor) -> impl IntoView {
    let node = NodeRef::<html::Div>::new();
    let dragging = RwSignal::new(None::<Drag>);
    let rig = Memo::new(move |_| e.draft.with(|d| dots(d, e.lineup.get_value())));
    // Keep the original composition as a reference for translations. Expand
    // it only as needed, and never change the coordinate system mid-drag.
    let original = e.draft.with_untracked(|d| Camera::studio(&d.animation));
    let camera = Memo::new(move |_| {
        if let Some(drag) = dragging.get() {
            return drag.camera;
        }
        let c = e.draft.with(|d| Camera::studio(&d.animation));
        let left = original.x.min(c.x);
        let top = original.y.min(c.y);
        let right = (original.x + original.width).max(c.x + c.width);
        let bottom = (original.y + original.width).max(c.y + c.width);
        let side = (right - left).max(bottom - top);
        Camera {
            x: (left + right - side) / 2.,
            y: (top + bottom - side) / 2.,
            width: side,
            height: side,
            ..c
        }
    });

    let down = move |ev: PointerEvent| {
        if !ev.is_primary() || ev.button() != 0 || dragging.get_untracked().is_some() {
            return;
        }
        let Some(el) = node.get_untracked() else {
            return;
        };
        let bounds = el.get_bounding_client_rect();
        let camera = camera.get_untracked();
        let scale = camera.width / bounds.width() as f32;
        let start = client(&ev);
        let p = Point::new(
            camera.x + (start.x - bounds.left() as f32) * scale,
            camera.y + (start.y - bounds.top() as f32) * scale,
        );
        let drawn = rig.get_untracked();
        // Resolve overlapping 48 CSS pixel targets by nearest center, even
        // when the two hands are closer together than a fingertip.
        let nearest = DOTS
            .iter()
            .enumerate()
            .map(|(i, &(joint, _))| (i, joint, drawn[i].distance(p)))
            .min_by(|a, b| a.2.total_cmp(&b.2));
        let Some((i, joint, distance)) = nearest else {
            return;
        };
        if distance > 24. * scale {
            return;
        }
        ev.prevent_default();
        if el.set_pointer_capture(ev.pointer_id()).is_err() {
            return;
        }
        e.selected.set(i);
        e.end_group();
        dragging.set(Some(Drag {
            id: ev.pointer_id(),
            camera,
            start,
            dot: drawn[i],
            scale,
            joint,
        }));
    };
    let drag = move |ev: PointerEvent| {
        let Some(active) = dragging.get_untracked() else {
            return;
        };
        if active.id != ev.pointer_id() {
            return;
        }
        let delta = client(&ev) - active.start;
        let target = active.dot + Point::new(delta.x * active.scale, delta.y * active.scale);
        e.change(Some("drag"), |d| {
            let style = d.animation.figure;
            place(
                &mut d.frame_mut().pose,
                active.joint,
                target,
                style,
                e.lineup.get_value(),
            );
        });
    };
    let end = move |ev: PointerEvent| {
        if dragging
            .get_untracked()
            .is_some_and(|d| d.id == ev.pointer_id())
        {
            dragging.set(None);
            e.end_group();
        }
    };
    view! {
        <div class="anim-canvas" node_ref=node
            on:pointerdown=down on:pointermove=drag on:pointerup=end on:pointercancel=end on:lostpointercapture=end>
            <svg aria-hidden="true" viewBox=move || camera.get().view_box()>
                <g opacity=move || e.draft.with(|d| if d.animation.keyframes.len()>1 { "0.16" } else { "0" })>
                    {art(move || e.draft.with(|d| {
                        let poses = &d.animation.keyframes;
                        let prev = (d.index + poses.len()-1) % poses.len();
                        Scene::studio(&d.animation, poses[prev].pose, camera.get(), e.lineup.get_value())
                    }))}
                </g>
                {art(move || e.draft.with(|d| Scene::studio(&d.animation, d.frame().pose, camera.get(), e.lineup.get_value())))}
                {(0..DOTS.len()).map(|i| view! {
                    <circle class="anim-dot" class:anim-selected=move || e.selected.get()==i
                        cx=move || rig.get()[i].x cy=move || rig.get()[i].y
                        r=move || if e.selected.get()==i { 7.5 } else { 5.5 } />
                }).collect_view()}
            </svg>
        </div>
    }
}

pub(super) fn keyboard(e: Editor) -> impl IntoView {
    let nudge = move |dx: f32, dy: f32| {
        let joint = DOTS[e.selected.get_untracked()].0;
        e.change(None, |d| {
            let style = d.animation.figure;
            let pose = &mut d.frame_mut().pose;
            let target = pose.skeleton(style).position(joint) + Point::new(dx, dy);
            pose.move_joint(joint, target, style);
        });
    };
    view! {
        <details>
            <summary>"Move with buttons"</summary>
            <label class="anim-field">"Body part"
                <select prop:value=move || e.selected.get().to_string()
                    on:change=move |ev| {
                        if let Ok(i) = event_target_value(&ev).parse::<usize>()
                            && i < DOTS.len() { e.selected.set(i); }
                    }>
                    {DOTS.iter().enumerate().map(|(i, &(_, name))| view! {
                        <option value=i.to_string()>{name}</option>
                    }).collect_view()}
                </select>
            </label>
            <div class="anim-actions" role="group" aria-label="Move the selected body part"
                on:keydown=move |ev| {
                    let (x,y) = match ev.key().as_str() {
                        "ArrowLeft" => (-1., 0.), "ArrowRight" => (1., 0.),
                        "ArrowUp" => (0., -1.), "ArrowDown" => (0., 1.), _ => return,
                    };
                    ev.prevent_default();
                    let step = if ev.shift_key() { 10. } else { 3. };
                    nudge(x * step, y * step);
                }>
                <button type="button" on:click=move |_| nudge(-4.,0.)>"Left"</button>
                <button type="button" on:click=move |_| nudge(0.,-4.)>"Up"</button>
                <button type="button" on:click=move |_| nudge(0.,4.)>"Down"</button>
                <button type="button" on:click=move |_| nudge(4.,0.)>"Right"</button>
            </div>
            <span class="anim-readout" role="status">{move || {
                let (joint, label) = DOTS[e.selected.get()];
                let p = e.draft.with(|d| d.frame().pose.skeleton(d.animation.figure).position(joint));
                format!("{label}, {:.0} across, {:.0} down", p.x, p.y)
            }}</span>
        </details>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dot_follows_the_finger() {
        let style = FigureStyle::default();
        for motion in starters() {
            let mut pose = motion.keyframes[0].pose;
            let lineup = Lineup::of(&motion);
            for joint in [Joint::Hand(1), Joint::Hand(0), Joint::Foot(1)] {
                let view = studio(pose);
                let from = view.project(lifted(&pose.body(style, lineup), joint)).at;
                let root = match joint {
                    Joint::Hand(i) => pose.body(style, lineup).arms[i][0],
                    _ => pose.body(style, lineup).legs[1][0],
                };
                // Towards the root, so that the limb can always reach.
                let root = view.project(root).at;
                let target = Point::new(
                    from.x + (root.x - from.x) * 0.2,
                    from.y + (root.y - from.y) * 0.2,
                );
                place(&mut pose, joint, target, style, lineup);
                let to = view.project(lifted(&pose.body(style, lineup), joint)).at;
                if pose.open[0] > 45. {
                    // Held far out, a bend mostly happens towards the viewer.
                    assert!(to.distance(target) < from.distance(target));
                    continue;
                }
                assert!(
                    to.distance(target) < 0.5,
                    "{} {joint:?} {to:?} {target:?}",
                    motion.id
                );
            }
        }
    }
}
