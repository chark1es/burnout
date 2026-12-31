//! Pictures for lists. A library shows dozens at once, but only a few
//! rows are in view. The rest are painted a few per frame, so
//! that opening a list never holds up the transition that shows it.
use crate::draw;
use burnout_anim::Animation;
use leptos::prelude::*;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;

/// View box and markup.
pub type Picture = (String, String);

/// A short list is complete at once. In a long one the rest arrive while the
/// rows are still fading in.
const AT_ONCE: usize = 4;
const PER_FRAME: usize = 3;
const REMEMBERED: usize = 48;

struct Job {
    animation: Animation,
    pose: usize,
    done: WriteSignal<Picture>,
}

thread_local! {
    static KNOWN: RefCell<VecDeque<(Animation, usize, Picture)>> = const { RefCell::new(VecDeque::new()) };
    static WAITING: RefCell<VecDeque<Job>> = const { RefCell::new(VecDeque::new()) };
    static PAINTED: Cell<usize> = const { Cell::new(0) };
    static AWAKE: Cell<bool> = const { Cell::new(false) };
}

fn recall(animation: &Animation, pose: usize) -> Option<Picture> {
    KNOWN.with_borrow(|known| {
        known
            .iter()
            .find(|(a, p, _)| *p == pose && a == animation)
            .map(|(.., picture)| picture.clone())
    })
}

fn paint(animation: Animation, pose: usize) -> Picture {
    let picture = draw::picture(&animation, pose);
    KNOWN.with_borrow_mut(|known| {
        if known.len() == REMEMBERED {
            known.pop_front();
        }
        known.push_back((animation, pose, picture.clone()));
    });
    picture
}

/// One callback per frame while there is anything left to do.
fn wake() {
    if AWAKE.replace(true) {
        return;
    }
    request_animation_frame(|| {
        AWAKE.set(false);
        PAINTED.set(0);
        for _ in 0..PER_FRAME {
            let Some(job) = WAITING.with_borrow_mut(VecDeque::pop_front) else {
                return;
            };
            // The row may have gone again, for example while searching.
            if !job.done.is_disposed() {
                let picture = recall(&job.animation, job.pose)
                    .unwrap_or_else(|| paint(job.animation, job.pose));
                let _ = job.done.try_set(picture);
            }
        }
        wake();
    });
}

pub fn request(animation: Animation, pose: usize) -> ReadSignal<Picture> {
    if let Some(picture) = recall(&animation, pose) {
        return signal(picture).0;
    }
    wake();
    if PAINTED.get() < AT_ONCE {
        PAINTED.set(PAINTED.get() + 1);
        return signal(paint(animation, pose)).0;
    }
    let (picture, done) = signal(Picture::default());
    WAITING.with_borrow_mut(|jobs| {
        jobs.push_back(Job {
            animation,
            pose,
            done,
        })
    });
    picture
}
