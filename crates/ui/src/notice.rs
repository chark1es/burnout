use leptos::prelude::Callback;

/// Ordinary errors stay visible. A success message has four seconds of
/// unfocused time. Save failures live independently until a successful save.
#[derive(Clone)]
pub(crate) struct Notice {
    pub(crate) text: String,
    pub(crate) deadline: Option<i64>,
    /// A single way to act on the message, such as Undo.
    pub(crate) action: Option<(&'static str, Callback<()>)>,
    focused: bool,
    covered: bool,
    paused_at: Option<i64>,
}
impl Notice {
    pub(crate) fn error(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            deadline: None,
            action: None,
            focused: false,
            covered: false,
            paused_at: None,
        }
    }
    pub(crate) fn success(text: impl Into<String>, at: i64) -> Self {
        Self {
            deadline: Some(at + 4000),
            ..Self::error(text)
        }
    }
    pub(crate) fn with(mut self, label: &'static str, action: Callback<()>) -> Self {
        self.action = Some((label, action));
        self.deadline = self.deadline.map(|t| t + 2000);
        self
    }
    fn sync_pause(&mut self, at: i64) {
        if self.focused || self.covered {
            self.paused_at.get_or_insert(at);
        } else if let (Some(start), Some(end)) = (self.paused_at.take(), &mut self.deadline) {
            *end += (at - start).max(0);
        }
    }
    pub(crate) fn expired(&self, at: i64) -> bool {
        self.paused_at.is_none() && self.deadline.is_some_and(|t| at >= t)
    }
    pub(crate) fn focus(&mut self, focused: bool, at: i64) {
        self.focused = focused;
        self.sync_pause(at);
    }
    pub(crate) fn cover(&mut self, covered: bool, at: i64) {
        self.covered = covered;
        self.sync_pause(at);
    }
}

#[cfg(test)]
mod tests {
    use super::Notice;
    use leptos::prelude::{Callback, Owner};

    #[test]
    fn success_expires_after_four_unfocused_seconds() {
        let mut n = Notice::success("Done", 100);
        assert_eq!(n.text, "Done");
        assert!(!n.expired(4099));
        assert!(n.expired(4100));
        n.focus(true, 1100);
        assert!(!n.expired(10000));
        n.focus(false, 10000);
        assert!(!n.expired(12999));
        assert!(n.expired(13000));
    }

    #[test]
    fn delayed_undo_notice_preserves_full_lifetime_while_covered() {
        Owner::new().with(|| {
            let mut n = Notice::success("Removed", 1000).with("Undo", Callback::new(|()| {}));
            n.cover(true, 1000);
            assert!(!n.expired(25000));
            // Overlapping focus and cover does not double-count pause time.
            n.focus(true, 5000);
            n.focus(false, 8000);
            assert!(!n.expired(25000));
            n.cover(false, 25000);
            assert!(!n.expired(30999));
            assert!(n.expired(31000));
        });
    }

    #[test]
    fn ordinary_errors_do_not_expire() {
        let mut n = Notice::error("Invalid file");
        n.focus(true, 10);
        n.focus(false, 20);
        assert!(!n.expired(1_000_000));
    }
}
