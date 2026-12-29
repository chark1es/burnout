use crate::{
    FigurePlayer,
    draw::{Camera, Scene, art},
};
use burnout_anim::*;
use leptos::prelude::*;

mod controls;
mod stage;

#[derive(Clone, PartialEq)]
struct Draft {
    animation: Animation,
    index: usize,
}

impl Draft {
    fn frame(&self) -> Keyframe {
        self.animation.keyframes[self.index]
    }
    fn frame_mut(&mut self) -> &mut Keyframe {
        &mut self.animation.keyframes[self.index]
    }
}

#[derive(Default)]
struct History {
    undo: Vec<Draft>,
    redo: Vec<Draft>,
    group: Option<&'static str>,
}

#[derive(Clone, Copy)]
struct Editor {
    draft: RwSignal<Draft>,
    history: RwSignal<History>,
    playing: RwSignal<bool>,
    selected: RwSignal<usize>,
    error: RwSignal<String>,
    confirm: RwSignal<bool>,
}

impl Editor {
    fn stop(self) {
        if self.playing.get_untracked() {
            self.playing.set(false);
        }
        if !self.error.with_untracked(String::is_empty) {
            self.error.set(String::new());
        }
        if self.confirm.get_untracked() {
            self.confirm.set(false);
        }
    }

    fn end_group(self) {
        self.history.update(|h| h.group = None);
    }

    /// One drag, text entry or slider scrub is a single undo step.
    fn change(self, group: Option<&'static str>, edit: impl FnOnce(&mut Draft)) {
        self.stop();
        let before = self.draft.get_untracked();
        let mut after = before.clone();
        edit(&mut after);
        if before == after {
            return;
        }
        self.history.update(|h| {
            if group.is_none() || h.group != group {
                if h.undo.len() == 64 {
                    h.undo.remove(0);
                }
                h.undo.push(before);
            }
            h.redo.clear();
            h.group = group;
        });
        self.draft.set(after);
    }

    fn restore(self, undo: bool) {
        self.stop();
        self.history.update(|h| {
            h.group = None;
            let (from, to) = if undo {
                (&mut h.undo, &mut h.redo)
            } else {
                (&mut h.redo, &mut h.undo)
            };
            if let Some(previous) = from.pop() {
                to.push(self.draft.get_untracked());
                self.draft.set(previous);
            }
        });
    }

    fn select(self, index: usize) {
        self.stop();
        self.end_group();
        self.draft.update(|d| d.index = index);
    }

    fn reorder(self, by: isize) {
        self.change(None, |d| {
            let to = d
                .index
                .saturating_add_signed(by)
                .min(d.animation.keyframes.len() - 1);
            d.animation.keyframes.swap(d.index, to);
            d.index = to;
        });
    }
}

fn strip(e: Editor) -> impl IntoView {
    let count = Memo::new(move |_| e.draft.with(|d| d.animation.keyframes.len()));
    let index = move || e.draft.with(|d| d.index);
    let duplicate = move |_| {
        e.change(None, |d| {
            if d.animation.keyframes.len() < MAX_POSES {
                let copy = d.frame();
                d.index += 1;
                d.animation.keyframes.insert(d.index, copy);
            }
        })
    };
    let remove = move |_| {
        e.change(None, |d| {
            if d.animation.keyframes.len() > 1 {
                d.animation.keyframes.remove(d.index);
                d.index = d.index.min(d.animation.keyframes.len() - 1);
            }
        })
    };
    view! {
        <div class="anim-row">
            <h3>{move || format!("Pose {} of {}", index()+1, count.get())}</h3>
            <button type="button" on:click=duplicate disabled=move || { count.get() >= MAX_POSES }>"+ Add pose"</button>
        </div>
        <div class="anim-strip" role="group" aria-label="Poses">
            <For each=move || 0..count.get() key=|i| *i children=move |i| {
                view! {
                    <button type="button" class="anim-thumb"
                        on:click=move |_| e.select(i)
                        aria-label=format!("Pose {}", i+1)
                        aria-pressed=move || (index() == i).to_string()>
                        <svg aria-hidden="true" viewBox=move || e.draft.with(|d|{
                            let pose=d.animation.keyframes.get(i).copied().unwrap_or_default().pose;
                            Camera::pose_box(pose,d.animation.figure)
                        })>
                            {art(move || e.draft.with(|d| {
                                let p = d.animation.keyframes.get(i).copied().unwrap_or_default().pose;
                                Scene::new(&d.animation, p)
                            }))}
                        </svg>
                        <span>{i+1}</span>
                    </button>
                }
            } />
        </div>
        <div class="anim-actions">
            <button type="button" disabled=move || index()==0 on:click=move |_| e.reorder(-1)>"Earlier"</button>
            <button type="button" disabled=move || index()+1==count.get() on:click=move |_| e.reorder(1)>"Later"</button>
            <button type="button" class="anim-danger" disabled=move || count.get()==1 on:click=remove>"Delete"</button>
        </div>
    }
}

pub fn editor(
    mut initial: Animation,
    on_save: Callback<Animation>,
    on_cancel: Callback<()>,
    back_guard: Option<crate::BackGuard>,
) -> impl IntoView {
    if initial.keyframes.is_empty() {
        initial.keyframes.push(Keyframe::default());
    }
    let original = StoredValue::new(initial.clone());
    let e = Editor {
        draft: RwSignal::new(Draft {
            animation: initial,
            index: 0,
        }),
        history: RwSignal::new(History::default()),
        playing: RwSignal::new(false),
        selected: RwSignal::new(0),
        error: RwSignal::new(String::new()),
        confirm: RwSignal::new(false),
    };
    let request_back = move |()| {
        e.playing.set(false);
        if e.confirm.get_untracked() {
            e.confirm.set(false);
            return true;
        }
        if original.with_value(|a| e.draft.with_untracked(|d| *a == d.animation)) {
            return false;
        }
        e.confirm.set(true);
        true
    };
    if let Some(guard) = back_guard {
        guard.set(Some(Callback::new(request_back)));
        on_cleanup(move || {
            guard.try_set(None);
        });
    }
    let cancel = move |_| {
        if !request_back(()) {
            on_cancel.run(());
        }
    };
    let save = move |_| {
        let mut a = e.draft.get_untracked().animation;
        a.name = a.name.trim().to_string();
        match validate(&a) {
            Ok(()) => on_save.run(a),
            Err(err) => e.error.set(err),
        }
    };
    let animation = Signal::derive(move || {
        // An edit always stops playback. While hidden, avoid refitting the
        // preview on every pointer move.
        e.playing.track();
        e.draft.with_untracked(|d| d.animation.clone())
    });
    view! {
        <section class="anim-editor" aria-label="Animation editor">
            <div class="anim-bar">
                <button type="button" on:click=cancel>"Cancel"</button>
                <strong>{move || e.draft.with(|d|d.animation.name.clone())}</strong>
                <button type="button" class="anim-primary" on:click=save>"Save"</button>
                <div role="alert" class="anim-danger">{move || e.error.get()}</div>
            </div>
            <div class="anim-row anim-toolbar">
                <button type="button" class="anim-play" on:click=move |_| e.playing.update(|v| *v = !*v)>
                    {move || if e.playing.get() { "Pause" } else { "Play" }}
                </button>
                <button type="button" disabled=move || e.history.with(|h| h.undo.is_empty()) on:click=move |_| e.restore(true)>"Undo"</button>
                <button type="button" disabled=move || e.history.with(|h| h.redo.is_empty()) on:click=move |_| e.restore(false)>"Redo"</button>
            </div>
            <div class="anim-stage">
                <div hidden=move || !e.playing.get()>
                    <FigurePlayer animation=animation playing=Signal::from(e.playing) />
                </div>
                <div hidden=move || e.playing.get()>{stage::stage(e)}</div>
            </div>
            <p class="anim-hint">{move || if e.playing.get() { "Pause to edit a pose." } else { "Drag a dot to move the body." }}</p>
            {strip(e)}
            <div class="anim-actions">
                <button type="button" on:click=move |_| e.change(None, |d| d.frame_mut().pose.mirror())>"Mirror"</button>
                <button type="button" on:click=move |_| e.change(None, |d| d.frame_mut().pose = Pose::default())>"Reset pose"</button>
            </div>
            {stage::keyboard(e)}
            {controls::timing(e)}
            <label class="anim-field">"Name"
                <input type="text" maxlength=MAX_NAME prop:value=move || e.draft.with(|d| d.animation.name.clone())
                    on:input=move |ev| e.change(Some("name"), |d| d.animation.name = event_target_value(&ev))
                    on:blur=move |_| e.end_group() />
            </label>
            {controls::figure(e)}
            <Show when=move || e.confirm.get()>
                <div class="anim-confirm" role="alert">
                    <h3>"Discard your changes?"</h3>
                    <button type="button" class="anim-primary" on:click=move |_| e.confirm.set(false)>"Keep editing"</button>
                    <button type="button" class="anim-danger" on:click=move |_| on_cancel.run(())>"Discard changes"</button>
                </div>
            </Show>
        </section>
    }
}
