//! Motion shared by every screen. Timings live in `app.css`; this module holds
//! what CSS cannot do: numbers that roll, changes that wait to be seen, and
//! controls that repeat while held. All of it steps aside for reduced motion.
use super::*;
use gloo_timers::callback::{Interval, Timeout};

/// How long a screen or sheet takes to arrive or leave. Matches `--slow`.
pub(crate) const SETTLE: u32 = 400;

pub(crate) fn settle() -> u32 {
    if backend::calm() { 0 } else { SETTLE }
}

/// Follow a value only while its screen is in front, so that a change made on
/// another screen plays out when people come back to look at it.
pub(crate) fn held<T: Clone + PartialEq + Send + Sync + 'static>(
    value: Memo<T>,
    active: Signal<bool>,
) -> ReadSignal<T> {
    let (shown, set) = signal(value.get_untracked());
    Effect::new(move |_| {
        if active.get() {
            let next = value.get();
            if shown.with_untracked(|s| *s != next) {
                set.set(next)
            }
        }
    });
    shown
}

/// One step of a spring without overshoot, exact for any frame length.
fn approach(value: f64, speed: f64, target: f64, seconds: f64) -> (f64, f64) {
    const PACE: f64 = 13.;
    let (gap, fall) = (value - target, (-PACE * seconds).exp());
    let push = speed + PACE * gap;
    (
        target + (gap + push * seconds) * fall,
        (speed - PACE * push * seconds) * fall,
    )
}

/// A number that rolls to each new value. A change halfway carries on from the
/// number on screen, at the speed it was moving.
pub(crate) fn rolling(from: f64, target: impl Fn() -> f64 + 'static) -> ReadSignal<f64> {
    let (shown, set) = signal(from);
    let goal = StoredValue::new(from);
    let speed = StoredValue::new(0.);
    let running = StoredValue::new(false);
    fn frame(
        shown: ReadSignal<f64>,
        set: WriteSignal<f64>,
        goal: StoredValue<f64>,
        speed: StoredValue<f64>,
        running: StoredValue<bool>,
        last: f64,
    ) {
        request_animation_frame(move || {
            let Some(target) = goal.try_get_value() else {
                return;
            };
            let time = window().performance().map_or(last + 16., |p| p.now());
            let seconds = ((time - last) / 1000.).clamp(0.001, 0.05);
            let (value, pace) = approach(shown.get_untracked(), speed.get_value(), target, seconds);
            if (value - target).abs() < 0.4 && pace.abs() < 8. {
                speed.set_value(0.);
                running.set_value(false);
                set.set(target);
            } else {
                speed.set_value(pace);
                set.set(value);
                frame(shown, set, goal, speed, running, time);
            }
        });
    }
    Effect::new(move |_| {
        let next = target();
        goal.set_value(next);
        if backend::calm() {
            set.set(next);
        } else if !running.get_value() && shown.get_untracked() != next {
            running.set_value(true);
            let now = window().performance().map_or(0., |p| p.now());
            frame(shown, set, goal, speed, running, now);
        }
    });
    shown
}

/// Restarts a short CSS animation: the name flips on every call, and says
/// which way the value went.
#[derive(Clone, Copy)]
pub(crate) struct Bump(RwSignal<(bool, u8)>);
impl Bump {
    pub(crate) fn new() -> Self {
        Self(RwSignal::new((true, 0)))
    }
    pub(crate) fn go(self, up: bool) {
        self.0.update(|(way, n)| {
            *way = up;
            *n = if *n == 1 { 2 } else { 1 };
        });
    }
    pub(crate) fn name(self) -> Option<&'static str> {
        match self.0.get() {
            (_, 0) => None,
            (true, 1) => Some("up1"),
            (true, _) => Some("up2"),
            (false, 1) => Some("down1"),
            (false, _) => Some("down2"),
        }
    }
}

/// A short CSS animation that can be played again, even halfway. Its name goes
/// away afterwards, or coming back to the tab would replay it.
#[derive(Clone, Copy)]
pub(crate) struct Flourish {
    turn: RwSignal<u8>,
    rest: StoredValue<Option<Timeout>, LocalStorage>,
    ms: u32,
}
impl Flourish {
    pub(crate) fn new(ms: u32) -> Self {
        Self {
            turn: RwSignal::new(0),
            rest: StoredValue::new_local(None),
            ms,
        }
    }
    pub(crate) fn play(self) {
        if backend::calm() {
            return;
        }
        self.turn.update(|n| *n = if *n == 1 { 2 } else { 1 });
        // Replacing the timer drops it, so the latest one gets its full time.
        self.rest.set_value(Some(Timeout::new(self.ms, move || {
            self.turn.try_set(0);
        })));
    }
    /// Over at once, for when nobody is there to see the rest.
    pub(crate) fn stop(self) {
        self.rest.set_value(None);
        if self.turn.get_untracked() != 0 {
            self.turn.set(0)
        }
    }
    pub(crate) fn name(self) -> Option<&'static str> {
        [None, Some("a"), Some("b")][usize::from(self.turn.get())]
    }
}

/// Holding a stepper repeats it, faster after a while.
#[derive(Clone, Copy)]
pub(crate) struct Hold {
    wait: StoredValue<Option<Timeout>, LocalStorage>,
    beat: StoredValue<Option<Interval>, LocalStorage>,
    repeated: StoredValue<bool>,
}
impl Hold {
    pub(crate) fn new() -> Self {
        Self {
            wait: StoredValue::new_local(None),
            beat: StoredValue::new_local(None),
            repeated: StoredValue::new(false),
        }
    }
    pub(crate) fn press(self, act: impl Fn(i32) + Copy + 'static) {
        self.repeated.set_value(false);
        self.wait.set_value(Some(Timeout::new(420, move || {
            let mut count = 0;
            self.repeated.try_set_value(true);
            act(1);
            self.beat.try_set_value(Some(Interval::new(90, move || {
                count += 1;
                act(if count > 14 { 4 } else { 1 })
            })));
        })));
    }
    pub(crate) fn release(self) {
        self.wait.set_value(None);
        self.beat.set_value(None);
    }
    /// The press ended somewhere else, so no click will follow it.
    pub(crate) fn cancel(self) {
        self.release();
        self.repeated.try_set_value(false);
    }
    /// Whether the click that ends a hold has already been acted on.
    pub(crate) fn spent(self) -> bool {
        self.repeated
            .try_update_value(std::mem::take)
            .unwrap_or(false)
    }
}

/// True for one arrival. Showing a hidden tab again restarts CSS animations,
/// so a class that stays would replay the moment on every visit.
pub(crate) fn once(play: bool, ms: u64) -> ReadSignal<bool> {
    let (on, set) = signal(play && !backend::calm());
    if play {
        set_timeout(
            move || {
                set.try_set(false);
            },
            Duration::from_millis(ms),
        );
    }
    on
}

/// True for one arrival on a tab. It waits until the tab is in sight, plays
/// once, and is over for good if people leave halfway.
pub(crate) fn arrival(play: bool, ms: u32, here: Signal<bool>) -> ReadSignal<bool> {
    let play = play && !backend::calm();
    let (on, set) = signal(play);
    if play {
        let rest = StoredValue::new_local(None::<Timeout>);
        Effect::new(move |seen: Option<bool>| {
            let (here, seen) = (here.get(), seen.unwrap_or(false));
            if here && !seen {
                rest.set_value(Some(Timeout::new(ms, move || {
                    set.try_set(false);
                })));
            } else if !here && seen && on.get_untracked() {
                set.set(false)
            }
            here || seen
        });
    }
    on
}

/// Squares from the graph, thrown up and gone. Each seed scatters them its own
/// way, so the tenth set does not look like the first.
pub(crate) fn burst(seed: usize, count: u32) -> impl IntoView {
    (!backend::calm()).then(|| {
        view! {
            <span class="burst" aria-hidden="true">
                {(0..count).map(|i| {
                    let Fleck { x, y, turn, late, level } = Fleck::new(seed as u32, i, count);
                    view! { <i class=format!("l{level}")
                        style=format!("--x:{x}px;--y:{y}px;--turn:{turn}deg;--late:{late}ms")></i> }
                }).collect_view()}
            </span>
        }
    })
}

#[derive(Debug, PartialEq)]
struct Fleck {
    x: i32,
    y: i32,
    turn: i32,
    late: u32,
    level: u32,
}
impl Fleck {
    fn new(seed: u32, i: u32, count: u32) -> Self {
        // A small hash: cheap, and the same set always looks the same.
        let mut n = seed.wrapping_mul(0x9E37_79B1) ^ i.wrapping_mul(0x85EB_CA6B);
        n ^= n >> 15;
        n = n.wrapping_mul(0x2C1B_3C6D);
        n ^= n >> 12;
        let pick = |shift: u32, range: u32| ((n >> shift) & 0xFF) * range / 256;
        let slot = 220 * i as i32 / count.max(2).saturating_sub(1) as i32 - 110;
        Self {
            x: slot + pick(0, 30) as i32 - 15,
            y: -(46 + pick(8, 74) as i32),
            turn: pick(16, 260) as i32 - 130,
            late: pick(4, 70),
            level: 1 + pick(24, 4),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rolling_number_lands_without_overshooting() {
        for step in [0.004, 0.016, 0.05] {
            let (mut value, mut speed, mut time) = (0., 0., 0.);
            while time < 0.7 {
                (value, speed) = approach(value, speed, 2000., step);
                assert!((0. ..=2000.).contains(&value), "{value}");
                time += step;
            }
            assert!((value - 2000.).abs() < 6., "{value} after {time}");
        }
    }

    #[test]
    fn bursts_differ_but_stay_near_the_button() {
        let all = |seed| (0..9).map(|i| Fleck::new(seed, i, 9)).collect::<Vec<_>>();
        assert_ne!(all(1), all(2));
        assert_eq!(all(3), all(3));
        for f in (0..40).flat_map(all) {
            assert!(f.x.abs() <= 126 && (-121..=-46).contains(&f.y));
            assert!((1..=4).contains(&f.level));
        }
    }
}
