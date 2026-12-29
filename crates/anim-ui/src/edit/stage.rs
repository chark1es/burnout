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
    origin: Point,
    scale: f32,
    joint: Joint,
}

fn client(ev: &PointerEvent) -> Point {
    Point::new(ev.client_x() as f32, ev.client_y() as f32)
}

pub(super) fn stage(e: Editor) -> impl IntoView {
    let node = NodeRef::<html::Div>::new();
    let dragging = RwSignal::new(None::<Drag>);
    let rig = Memo::new(move |_| {
        e.draft
            .with(|d| d.frame().pose.skeleton(d.animation.figure))
    });
    // Keep the original composition as a reference for translations. Expand
    // it only as needed, and never change the coordinate system mid-drag.
    let original = e.draft.with_untracked(|d| Camera::fit(&d.animation));
    let camera = Memo::new(move |_| {
        if let Some(drag) = dragging.get() {
            return drag.camera;
        }
        let c = e.draft.with(|d| Camera::fit(&d.animation));
        let left = original.x.min(c.x);
        let top = original.y.min(c.y);
        let right = (original.x + original.side).max(c.x + c.side);
        let bottom = (original.y + original.side).max(c.y + c.side);
        let side = (right - left).max(bottom - top);
        Camera {
            x: (left + right - side) / 2.,
            y: (top + bottom - side) / 2.,
            side,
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
        let scale = camera.side / bounds.width() as f32;
        let start = client(&ev);
        let p = Point::new(
            camera.x + (start.x - bounds.left() as f32) * scale,
            camera.y + (start.y - bounds.top() as f32) * scale,
        );
        let body = e
            .draft
            .with_untracked(|d| d.frame().pose.skeleton(d.animation.figure));
        // Resolve overlapping 48 CSS pixel targets by nearest center, even
        // when the two hands are closer together than a fingertip.
        let nearest = DOTS
            .iter()
            .enumerate()
            .map(|(i, &(joint, _))| (i, joint, body.position(joint).distance(p)))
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
            origin: body.position(joint),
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
        let target = active.origin + Point::new(delta.x * active.scale, delta.y * active.scale);
        e.change(Some("drag"), |d| {
            let style = d.animation.figure;
            d.frame_mut().pose.move_joint(active.joint, target, style);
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
                        Scene::new(&d.animation, poses[prev].pose)
                    }))}
                </g>
                {art(move || e.draft.with(|d| Scene::new(&d.animation, d.frame().pose)))}
                {DOTS.iter().enumerate().map(|(i, &(joint, _))| view! {
                    <circle class="anim-dot" class:anim-selected=move || e.selected.get()==i
                        cx=move || rig.get().position(joint).x cy=move || rig.get().position(joint).y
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
