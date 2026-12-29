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
        <div class="anim-player" node_ref=node>
            <svg role="img" aria-label=move || animation.with(|a| a.name.clone())
                viewBox=move || camera.get().view_box()>
                {art(move || animation.with(|a| Scene::new(a, pose.get())))}
            </svg>
        </div>
    }
}

/// A navigation host can ask whether Back was handled by the editor.
/// Clear the guard before leaving via the explicit save or discard callbacks.
pub type BackGuard = RwSignal<Option<Callback<(), bool>>>;

#[component]
pub fn AnimationEditor(
    initial: Animation,
    #[prop(into)] on_save: Callback<Animation>,
    #[prop(into)] on_cancel: Callback<()>,
    #[prop(optional)] back_guard: Option<BackGuard>,
) -> impl IntoView {
    edit::editor(initial, on_save, on_cancel, back_guard)
}
