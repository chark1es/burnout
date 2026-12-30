//! Include [`CSS`] once in the app stylesheet or a global style element.
use burnout_anim::Animation;
use leptos::prelude::*;
mod draw;
mod edit;
mod playback;
use draw::{Camera, Scene, art};

pub const CSS: &str = include_str!("style.css");

#[component]
pub fn FigurePlayer(
    #[prop(into)] animation: Signal<Animation>,
    #[prop(optional)] playing: Option<Signal<bool>>,
) -> impl IntoView {
    let node = NodeRef::new();
    let pose = playback::playback(node, animation, playing);
    let camera = Memo::new(move |_| animation.with(Camera::fit));
    view! {
        <div class="anim-player live" node_ref=node>
            <svg role="img" aria-label=move || animation.with(|a| a.name.clone())
                viewBox=move || camera.get().view_box()>
                {art(move || animation.with(|a| Scene::new(a, pose.get())))}
            </svg>
        </div>
    }
}

/// A single pose that never moves, for lists. Decorative: the row names it.
#[component]
pub fn FigureStill(animation: Animation) -> impl IntoView {
    let pose = animation
        .keyframes
        .first()
        .copied()
        .unwrap_or_default()
        .pose;
    view! {
        <div class="anim-player">
            <svg aria-hidden="true" viewBox=Camera::fit(&animation).view_box()
                inner_html=draw::still(Scene::new(&animation, pose))></svg>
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
