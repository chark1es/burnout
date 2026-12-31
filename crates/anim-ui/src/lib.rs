//! Include [`CSS`] once in the app stylesheet or a global style element.
use burnout_anim::Animation;
use leptos::prelude::*;
mod draw;
mod edit;
mod playback;
mod stills;
use draw::{Camera, Scene, art};

pub const CSS: &str = include_str!("style.css");

/// A looping figure. With `turnable`, a sideways drag spins it.
#[component]
pub fn FigurePlayer(
    #[prop(into)] animation: Signal<Animation>,
    #[prop(optional)] playing: Option<Signal<bool>>,
    #[prop(optional)] turnable: bool,
) -> impl IntoView {
    let node = NodeRef::new();
    let playback::Playback { moment, spin } = playback::playback(node, animation, playing);
    let camera = Memo::new(move |_| {
        animation.with(|a| Camera::fit(a, if turnable { playback::REACH } else { 7. }))
    });
    let scene = move || {
        let now = moment.get();
        animation.with(|a| {
            let mut scene = Scene::framed(a, now.pose, camera.get());
            scene.view.turn += now.turn;
            scene.breath = now.breath;
            scene
        })
    };
    view! {
        <div class="anim-player live" class:turnable=turnable node_ref=node
            on:pointerdown=move |ev| if turnable { spin.grab(&ev) }
            on:pointermove=move |ev| spin.drag(&ev)
            on:pointerup=move |ev| spin.release(&ev)
            on:pointercancel=move |ev| spin.release(&ev)>
            <svg role="img" aria-label=move || animation.with(|a| a.name.clone())
                viewBox=move || camera.get().view_box()>
                {art(scene)}
            </svg>
        </div>
    }
}

/// A single pose that never moves, for lists. Decorative: the row names it.
#[component]
pub fn FigureStill(animation: Animation, #[prop(optional)] pose: usize) -> impl IntoView {
    let picture = stills::request(animation, pose);
    view! {
        <div class="anim-player">
            <svg aria-hidden="true" viewBox=move || picture.with(|p| p.0.clone())
                inner_html=move || picture.with(|p| p.1.clone())></svg>
        </div>
    }
}

/// A layer reports unsaved changes. The navigation host asks before discarding.
pub type BackGuard = ArcRwSignal<Option<Callback<(), bool>>>;

#[component]
pub fn AnimationEditor(
    initial: Animation,
    #[prop(into)] on_save: Callback<Animation>,
    #[prop(into)] on_cancel: Callback<()>,
    back_guard: BackGuard,
) -> impl IntoView {
    edit::editor(initial, on_save, on_cancel, back_guard)
}
