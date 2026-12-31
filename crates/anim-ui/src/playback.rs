use burnout_anim::{Animation, Pose, holding, sample};
use leptos::{html, prelude::*};
use std::time::Duration;
use wasm_bindgen::{JsCast, closure::Closure};
use web_sys::{IntersectionObserver, IntersectionObserverEntry, MediaQueryList, PointerEvent};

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

/// What to draw right now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moment {
    pub pose: Pose,
    /// Degrees added to the usual viewpoint.
    pub turn: f32,
    pub breath: f32,
}

#[derive(Clone, Copy)]
pub struct Playback {
    pub moment: Signal<Moment>,
    pub spin: Spin,
}

/// Turning the figure by hand. It resists near the limits and springs back
/// when let go, carrying the speed of the finger.
#[derive(Clone, Copy)]
pub struct Spin {
    angle: RwSignal<f32>,
    grip: StoredValue<Option<Grip>>,
    speed: StoredValue<f32>,
    calm: RwSignal<bool>,
}

#[derive(Clone, Copy)]
struct Grip {
    pointer: i32,
    x: f32,
    from: f32,
    last: (f32, f64),
}

pub(crate) const REACH: f32 = 46.;

/// Follows closely at first, then gives less and less.
fn resist(angle: f32) -> f32 {
    REACH * (angle / REACH).tanh()
}

/// A slightly loose spring back to rest. Steps are short enough to be stable.
fn settle(angle: f32, speed: f32, ms: f32) -> (f32, f32) {
    let (mut angle, mut speed) = (angle, speed);
    let mut left = ms.min(50.);
    while left > 0. {
        let dt = left.min(8.) / 1000.;
        speed += (-70. * angle - 11. * speed) * dt;
        angle += speed * dt;
        left -= 8.;
    }
    if angle.abs() < 0.05 && speed.abs() < 0.5 {
        (0., 0.)
    } else {
        (angle, speed)
    }
}

impl Spin {
    fn new(calm: RwSignal<bool>) -> Self {
        Self {
            angle: RwSignal::new(0.),
            grip: StoredValue::new(None),
            speed: StoredValue::new(0.),
            calm,
        }
    }
    pub fn grab(self, ev: &PointerEvent) {
        let x = ev.client_x() as f32;
        // The screen edge belongs to the back swipe.
        if !ev.is_primary() || ev.button() != 0 || x < 24. {
            return;
        }
        // Keep following a mouse that leaves the figure, and hear its release.
        if let Some(el) = ev
            .current_target()
            .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
        {
            let _ = el.set_pointer_capture(ev.pointer_id());
        }
        // A caught figure starts from where it is, not from where it was going.
        let from = REACH
            * (self.angle.get_untracked() / REACH)
                .clamp(-0.99, 0.99)
                .atanh();
        self.speed.set_value(0.);
        self.grip.set_value(Some(Grip {
            pointer: ev.pointer_id(),
            x,
            from,
            last: (x, ev.time_stamp()),
        }));
    }
    pub fn drag(self, ev: &PointerEvent) {
        let x = ev.client_x() as f32;
        let turned = self.grip.try_update_value(|grip| {
            let grip = grip.as_mut().filter(|g| g.pointer == ev.pointer_id())?;
            let time = ev.time_stamp();
            let gap = (time - grip.last.1).max(1.) as f32;
            let speed = -(x - grip.last.0) * 0.42 / gap * 1000.;
            grip.last = (x, time);
            // The near side of the body moves with the finger.
            Some((resist(grip.from - (x - grip.x) * 0.42), speed))
        });
        if let Some(Some((angle, speed))) = turned {
            self.angle.set(angle);
            self.speed
                .update_value(|v| *v = (*v * 0.6 + speed * 0.4).clamp(-420., 420.));
        }
    }
    pub fn release(self, ev: &PointerEvent) {
        let grip = self.grip.get_value();
        if let Some(grip) = grip.filter(|g| g.pointer == ev.pointer_id()) {
            self.grip.set_value(None);
            // A finger that stopped before letting go has no speed to pass on.
            if ev.time_stamp() - grip.last.1 > 80. {
                self.speed.set_value(0.);
            }
            if self.calm.get_untracked() {
                self.angle.set(0.);
            }
        }
    }
    fn resting(self) -> bool {
        self.angle.get_untracked() == 0. && self.grip.with_value(Option::is_none)
    }
    fn step(self, ms: f64) {
        let angle = self.angle.get_untracked();
        if self.grip.with_value(Option::is_some) || (angle == 0. && self.speed.get_value() == 0.) {
            return;
        }
        let (angle, speed) = settle(angle, self.speed.get_value(), ms as f32);
        self.speed.set_value(speed);
        self.angle.set(angle);
    }
}

fn schedule(
    handle: StoredValue<Option<AnimationFrameRequestHandle>>,
    elapsed: RwSignal<f64>,
    spin: Spin,
    animation: Signal<Animation>,
    previous: f64,
) {
    let next = request_animation_frame_with_handle(move || {
        if handle.is_disposed() {
            return;
        }
        if let Some(clock) = window().performance() {
            let now = clock.now();
            // After a stall, carry on from the last pose instead of leaping ahead.
            let ms = (now - previous).min(50.);
            // Breathing needs half the frames of a movement. Spare the battery.
            let calm =
                spin.resting() && animation.with_untracked(|a| holding(a, elapsed.get_untracked()));
            if calm && now - previous < 30. {
                return schedule(handle, elapsed, spin, animation, previous);
            }
            spin.step(ms);
            elapsed.update(|t| *t += ms);
            schedule(handle, elapsed, spin, animation, now);
        }
    });
    handle.set_value(next.ok());
}

fn wave(ms: f64, period: f64) -> f32 {
    (ms / period * std::f64::consts::TAU).sin() as f32
}

pub fn playback(
    node: NodeRef<html::Div>,
    animation: Signal<Animation>,
    playing: Option<Signal<bool>>,
) -> Playback {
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

    let spin = Spin::new(reduced);
    let handle = StoredValue::new(None::<AnimationFrameRequestHandle>);
    Effect::new(move |_| {
        if !visible.get()
            || !in_view.get()
            || !playing.is_none_or(|p| p.get())
            || animation.with(|a| a.keyframes.is_empty())
        {
            return;
        }
        if reduced.get() {
            if animation.with(|a| a.keyframes.len() < 2) {
                return;
            }
            if let Ok(timer) = set_interval_with_handle(
                move || still.update(|i| *i = i.wrapping_add(1)),
                Duration::from_secs(2),
            ) {
                on_cleanup(move || timer.clear());
            }
        } else if let Some(clock) = window().performance() {
            schedule(handle, elapsed, spin, animation, clock.now());
            on_cleanup(move || {
                if let Some(Some(frame)) = handle.try_get_value() {
                    frame.cancel();
                }
            });
        }
    });
    let moment = Signal::derive(move || {
        let calm = reduced.get();
        let time = elapsed.get();
        let pose = animation.with(|a| {
            if calm && !a.keyframes.is_empty() {
                a.keyframes[still.get() % a.keyframes.len()].pose
            } else {
                sample(a, time)
            }
        });
        // Nobody stands perfectly still, and a drifting viewpoint keeps the
        // depth readable. The periods never line up, so no loop looks the same.
        let (sway, breath) = if calm {
            (0., 0.)
        } else {
            (
                5. * wave(time, 9_700.) + 1.5 * wave(time, 4_100.),
                wave(time, 3_300.),
            )
        };
        Moment {
            pose,
            turn: sway + spin.angle.get(),
            breath,
        }
    });
    Playback { moment, spin }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_released_figure_comes_to_rest_facing_the_same_way() {
        let (mut angle, mut speed, mut far) = (40., 420., 0f32);
        for _ in 0..240 {
            (angle, speed) = settle(angle, speed, 16.);
            far = far.max(angle.abs());
        }
        assert_eq!((angle, speed), (0., 0.));
        assert!(far < 75., "{far}");
    }

    #[test]
    fn turning_never_hides_the_near_side() {
        for angle in [-900., -50., 0., 50., 900.] {
            assert!(resist(angle).abs() <= REACH);
        }
    }
}
