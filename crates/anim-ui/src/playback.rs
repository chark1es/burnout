use burnout_anim::{Animation, Pose, sample};
use leptos::{html, prelude::*};
use std::time::Duration;
use wasm_bindgen::{JsCast, closure::Closure};
use web_sys::{IntersectionObserver, IntersectionObserverEntry, MediaQueryList};

struct Observers {
    intersection: Option<IntersectionObserver>,
    _callback: Closure<dyn FnMut(js_sys::Array)>,
    media: Option<MediaQueryList>,
    changed: Closure<dyn FnMut()>,
}

impl Drop for Observers {
    fn drop(&mut self) {
        if let Some(observer) = &self.intersection {
            observer.disconnect();
        }
        let cb = self.changed.as_ref().unchecked_ref();
        let _ = document().remove_event_listener_with_callback("visibilitychange", cb);
        if let Some(query) = &self.media {
            let _ = query.remove_event_listener_with_callback("change", cb);
        }
    }
}

fn schedule(
    handle: StoredValue<Option<AnimationFrameRequestHandle>>,
    elapsed: RwSignal<f64>,
    previous: f64,
) {
    let next = request_animation_frame_with_handle(move || {
        if handle.is_disposed() {
            return;
        }
        if let Some(clock) = window().performance() {
            let now = clock.now();
            // After a stall, carry on from the last pose instead of leaping ahead.
            elapsed.update(|t| *t += (now - previous).min(50.));
            schedule(handle, elapsed, now);
        }
    });
    handle.set_value(next.ok());
}

pub fn playback(
    node: NodeRef<html::Div>,
    animation: Signal<Animation>,
    playing: Option<Signal<bool>>,
) -> Signal<Pose> {
    let in_view = RwSignal::new(true);
    let visible = RwSignal::new(!document().hidden());
    let reduced = RwSignal::new(false);
    let elapsed = RwSignal::new(0.);
    let still = RwSignal::new(0usize);
    Effect::new(move |_| {
        let Some(element) = node.get() else { return };
        let callback = Closure::new(move |entries: js_sys::Array| {
            if let Ok(entry) = entries.get(0).dyn_into::<IntersectionObserverEntry>() {
                in_view.try_set(entry.is_intersecting());
            }
        });
        let intersection = IntersectionObserver::new(callback.as_ref().unchecked_ref()).ok();
        if let Some(observer) = &intersection {
            observer.observe(&element);
        }
        let media = window()
            .match_media("(prefers-reduced-motion: reduce)")
            .ok()
            .flatten();
        reduced.set(media.as_ref().is_some_and(MediaQueryList::matches));
        let query = media.clone();
        let changed = Closure::new(move || {
            visible.try_set(!document().hidden());
            reduced.try_set(query.as_ref().is_some_and(MediaQueryList::matches));
        });
        let cb = changed.as_ref().unchecked_ref();
        let _ = document().add_event_listener_with_callback("visibilitychange", cb);
        if let Some(query) = &media {
            let _ = query.add_event_listener_with_callback("change", cb);
        }
        // The effect owner drops the observers on node replacement or unmount.
        StoredValue::new_local(Observers {
            intersection,
            _callback: callback,
            media,
            changed,
        });
    });

    let handle = StoredValue::new(None::<AnimationFrameRequestHandle>);
    Effect::new(move |_| {
        if !visible.get()
            || !in_view.get()
            || !playing.is_none_or(|p| p.get())
            || animation.with(|a| a.keyframes.len() < 2)
        {
            return;
        }
        if reduced.get() {
            if let Ok(timer) = set_interval_with_handle(
                move || still.update(|i| *i = i.wrapping_add(1)),
                Duration::from_secs(2),
            ) {
                on_cleanup(move || timer.clear());
            }
        } else if let Some(clock) = window().performance() {
            schedule(handle, elapsed, clock.now());
            on_cleanup(move || {
                if let Some(Some(frame)) = handle.try_get_value() {
                    frame.cancel();
                }
            });
        }
    });
    Signal::derive(move || {
        animation.with(|a| {
            if reduced.get() && !a.keyframes.is_empty() {
                a.keyframes[still.get() % a.keyframes.len()].pose
            } else {
                sample(a, elapsed.get())
            }
        })
    })
}
