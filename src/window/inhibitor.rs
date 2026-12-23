//! Tracks the cookie that blocks logout and idle during a recording.
//!
//! `Window` used to keep the cookie and the rules for it inline. This type
//! holds them apart from any widgets, so they can be tested without a
//! `Window` or a running application.

use std::cell::RefCell;

#[derive(Debug, Default)]
pub struct Inhibitor {
    cookie: RefCell<Option<u32>>,
}

impl Inhibitor {
    /// Calls `inhibit` when busy starts and `uninhibit`, with the cookie that
    /// `inhibit` returned, when it ends. Does nothing if `is_busy` is unchanged.
    pub fn update(
        &self,
        is_busy: bool,
        inhibit: impl FnOnce() -> u32,
        uninhibit: impl FnOnce(u32),
    ) {
        if is_busy && self.cookie.borrow().is_none() {
            let cookie = inhibit();
            self.cookie.replace(Some(cookie));

            tracing::debug!("Inhibited logout and idle");
        } else if !is_busy && let Some(cookie) = self.cookie.take() {
            uninhibit(cookie);

            tracing::debug!("Uninhibited logout and idle");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, PartialEq)]
    enum Call {
        Inhibit(u32),
        Uninhibit(u32),
    }

    /// Feeds `updates` to one `Inhibitor` and returns the calls it made. Each
    /// inhibit gets a new cookie, starting at 1.
    fn calls_for(updates: &[bool]) -> Vec<Call> {
        let inhibitor = Inhibitor::default();
        let calls = RefCell::new(Vec::new());
        let mut next_cookie = 1;

        for &is_busy in updates {
            inhibitor.update(
                is_busy,
                || {
                    let cookie = next_cookie;
                    next_cookie += 1;
                    calls.borrow_mut().push(Call::Inhibit(cookie));
                    cookie
                },
                |cookie| calls.borrow_mut().push(Call::Uninhibit(cookie)),
            );
        }

        calls.into_inner()
    }

    #[test]
    fn becoming_busy_inhibits_once() {
        assert_eq!(calls_for(&[true]), [Call::Inhibit(1)]);
    }

    #[test]
    fn repeated_busy_updates_do_not_inhibit_again() {
        assert_eq!(calls_for(&[true, true, true]), [Call::Inhibit(1)]);
    }

    #[test]
    fn becoming_idle_uninhibits_with_the_stored_cookie_once() {
        assert_eq!(
            calls_for(&[true, false, false]),
            [Call::Inhibit(1), Call::Uninhibit(1)]
        );
    }

    #[test]
    fn idle_without_a_cookie_does_nothing() {
        assert_eq!(calls_for(&[false, false]), []);
    }

    #[test]
    fn a_second_busy_period_inhibits_again() {
        assert_eq!(
            calls_for(&[true, false, true, false]),
            [
                Call::Inhibit(1),
                Call::Uninhibit(1),
                Call::Inhibit(2),
                Call::Uninhibit(2),
            ]
        );
    }

    #[test]
    fn callbacks_may_update_the_inhibitor_again() {
        let inhibitor = Inhibitor::default();
        let nested_idle = || inhibitor.update(false, || unreachable!(), |_| unreachable!());

        inhibitor.update(
            true,
            || {
                nested_idle();
                7
            },
            |_| unreachable!(),
        );

        let released = RefCell::new(None);
        inhibitor.update(
            false,
            || unreachable!(),
            |cookie| {
                nested_idle();
                released.replace(Some(cookie));
            },
        );
        assert_eq!(released.into_inner(), Some(7));
    }
}
