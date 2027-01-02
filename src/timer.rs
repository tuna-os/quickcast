use futures_util::future::FusedFuture;
use gtk::glib::{self, clone};

use std::{
    cell::{Cell, RefCell},
    fmt,
    future::Future,
    pin::Pin,
    rc::Rc,
    task::{Context, Poll, Waker},
    time::{Duration, Instant},
};

use crate::cancelled::Cancelled;

const SECS_LEFT_UPDATE_INTERVAL: Duration = Duration::from_millis(200);

/// A reference counted cancellable timed future
///
/// The timer will only start when it gets polled.
#[derive(Clone)]
pub struct Timer {
    inner: Rc<Inner>,
}

impl fmt::Debug for Timer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Timer")
            .field("duration", &self.inner.duration)
            .field("state", &self.inner.state.get())
            .field("elapsed", &self.inner.instant.get().map(|i| i.elapsed()))
            .finish()
    }
}

#[derive(Debug, Clone, Copy)]
enum State {
    Waiting,
    Cancelled,
    Done,
}

impl State {
    fn to_poll(self) -> Poll<<Timer as Future>::Output> {
        match self {
            State::Waiting => Poll::Pending,
            State::Cancelled => Poll::Ready(Err(Cancelled::new("timer"))),
            State::Done => Poll::Ready(Ok(())),
        }
    }
}

struct Inner {
    duration: Duration,

    secs_left_changed_cb: Box<dyn Fn(u64) + 'static>,
    secs_left_changed_source_id: RefCell<Option<glib::SourceId>>,

    state: Cell<State>,

    instant: Cell<Option<Instant>>,
    waker: RefCell<Option<Waker>>,
    source_id: RefCell<Option<glib::SourceId>>,
}

impl Inner {
    fn secs_left(&self) -> u64 {
        if self.is_terminated() {
            return 0;
        }

        let elapsed_secs = self
            .instant
            .get()
            .map_or(Duration::ZERO, |instant| instant.elapsed())
            .as_secs();

        self.duration.as_secs().saturating_sub(elapsed_secs)
    }

    fn is_terminated(&self) -> bool {
        matches!(self.state.get(), State::Done | State::Cancelled)
    }
}

impl Timer {
    /// The timer will start as soon as it gets polled
    pub fn new(duration: Duration, secs_left_changed_cb: impl Fn(u64) + 'static) -> Self {
        Self {
            inner: Rc::new(Inner {
                duration,
                secs_left_changed_cb: Box::new(secs_left_changed_cb),
                secs_left_changed_source_id: RefCell::new(None),
                state: Cell::new(State::Waiting),
                instant: Cell::new(None),
                waker: RefCell::new(None),
                source_id: RefCell::new(None),
            }),
        }
    }

    pub fn cancel(&self) {
        if self.inner.is_terminated() {
            return;
        }

        self.inner.state.set(State::Cancelled);

        if let Some(source_id) = self.inner.source_id.take() {
            source_id.remove();
        }

        if let Some(source_id) = self.inner.secs_left_changed_source_id.take() {
            source_id.remove();
        }

        if let Some(waker) = self.inner.waker.take() {
            waker.wake();
        }
    }
}

impl Future for Timer {
    type Output = Result<(), Cancelled>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        match self.inner.state.get().to_poll() {
            ready @ Poll::Ready(_) => return ready,
            Poll::Pending => {}
        }

        if self.inner.duration.is_zero() {
            self.inner.state.set(State::Done);
            return Poll::Ready(Ok(()));
        }

        let waker = cx.waker().clone();
        self.inner.waker.replace(Some(waker));

        if self.inner.source_id.borrow().is_none() {
            self.inner
                .secs_left_changed_source_id
                .replace(Some(glib::timeout_add_local(
                    SECS_LEFT_UPDATE_INTERVAL,
                    clone!(
                        #[weak(rename_to = inner)]
                        self.inner,
                        #[upgrade_or_panic]
                        move || {
                            (inner.secs_left_changed_cb)(inner.secs_left());
                            glib::ControlFlow::Continue
                        }
                    ),
                )));

            self.inner
                .source_id
                .replace(Some(glib::timeout_add_local_once(
                    self.inner.duration,
                    clone!(
                        #[weak(rename_to = inner)]
                        self.inner,
                        move || {
                            inner.state.set(State::Done);

                            if let Some(source_id) = inner.secs_left_changed_source_id.take() {
                                source_id.remove();
                            }

                            if let Some(waker) = inner.waker.take() {
                                waker.wake();
                            }
                        }
                    ),
                )));
            self.inner.instant.set(Some(Instant::now()));
        }

        (self.inner.secs_left_changed_cb)(self.inner.secs_left());

        self.inner.state.get().to_poll()
    }
}

impl FusedFuture for Timer {
    fn is_terminated(&self) -> bool {
        self.inner.is_terminated()
    }
}

impl Drop for Timer {
    fn drop(&mut self) {
        self.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use futures_util::FutureExt;

    #[gtk::test]
    async fn normal() {
        let timer = Timer::new(Duration::from_nanos(10), |_| {});
        assert_eq!(timer.inner.duration, Duration::from_nanos(10));
        assert!(matches!(timer.inner.state.get(), State::Waiting));

        assert!(timer.clone().await.is_ok());
        assert!(matches!(timer.inner.state.get(), State::Done));
        assert_eq!(timer.inner.secs_left(), 0);
    }

    #[gtk::test]
    async fn cancelled() {
        let timer = Timer::new(Duration::from_nanos(10), |_| {});
        assert!(matches!(timer.inner.state.get(), State::Waiting));

        timer.cancel();

        assert!(timer.clone().await.is_err());
        assert!(matches!(timer.inner.state.get(), State::Cancelled));
        assert_eq!(timer.inner.secs_left(), 0);
    }

    #[gtk::test]
    fn zero_duration() {
        let control = Timer::new(Duration::from_nanos(10), |_| {});
        assert!(control.now_or_never().is_none());

        let timer = Timer::new(Duration::ZERO, |_| {});

        assert!(timer.clone().now_or_never().unwrap().is_ok());
        assert!(matches!(timer.inner.state.get(), State::Done));
        assert_eq!(timer.inner.secs_left(), 0);
    }

    #[gtk::test]
    fn late_tick() {
        let timer = Timer::new(Duration::from_secs(1), |_| {});
        // Poll a clone by reference, as dropping any clone cancels the timer.
        let mut polled = timer.clone();
        assert!((&mut polled).now_or_never().is_none());

        // Stall the main loop until both sources are overdue by more than a second.
        std::thread::sleep(Duration::from_millis(2100));
        while glib::MainContext::default().iteration(false) {}

        assert!(matches!(timer.inner.state.get(), State::Done));
        assert_eq!(timer.inner.secs_left(), 0);
    }

    #[gtk::test]
    fn repoll_does_not_restart_countdown() {
        let secs_left = Rc::new(RefCell::new(Vec::new()));
        let callback_values = Rc::clone(&secs_left);
        let timer = Timer::new(Duration::from_secs(3), move |secs| {
            callback_values.borrow_mut().push(secs);
        });
        let mut polled = timer.clone();
        assert!((&mut polled).now_or_never().is_none());

        std::thread::sleep(Duration::from_millis(1100));
        while glib::MainContext::default().iteration(false) {}

        assert!((&mut polled).now_or_never().is_none());
        assert_eq!(secs_left.borrow().last(), Some(&2));

        std::thread::sleep(Duration::from_millis(2100));
        while glib::MainContext::default().iteration(false) {}

        assert!(matches!(timer.inner.state.get(), State::Done));
    }

    #[gtk::test]
    async fn repoll_then_cancel_stays_cancelled() {
        let timer = Timer::new(Duration::from_secs(2), |_| {});
        let mut polled = timer.clone();
        assert!((&mut polled).now_or_never().is_none());

        std::thread::sleep(Duration::from_millis(300));
        while glib::MainContext::default().iteration(false) {}

        assert!((&mut polled).now_or_never().is_none());
        timer.cancel();

        std::thread::sleep(Duration::from_millis(1900));
        while glib::MainContext::default().iteration(false) {}

        assert!(matches!(timer.inner.state.get(), State::Cancelled));
        assert!(timer.clone().await.is_err());
    }
}
