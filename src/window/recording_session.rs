//! Tracks the one [`Recording`] a window owns, apart from any widgets.
//!
//! `Window` used to keep the recording, its signal handler ids and the busy
//! rules inline. This type holds that state so the lifecycle rules can be
//! tested without building GTK widgets.

use std::cell::RefCell;

use anyhow::Result;
use gtk::glib;
use gtk::glib::prelude::ObjectExt;

use crate::recording::{Recording, RecordingState};

/// Returns `true` if a recording in `state` must keep the app alive and
/// block suspend, logout and quit.
pub fn is_busy_state(state: Option<RecordingState>) -> bool {
    matches!(
        state,
        Some(RecordingState::Recording | RecordingState::Paused | RecordingState::Flushing { .. })
    )
}

#[derive(Debug, Default)]
pub struct RecordingSession {
    current: RefCell<Option<(Recording, Vec<glib::SignalHandlerId>)>>,
}

impl RecordingSession {
    /// State of the stored recording, or `None` when there is none.
    pub fn state(&self) -> Option<RecordingState> {
        self.current
            .borrow()
            .as_ref()
            .map(|(recording, _)| recording.state())
    }

    pub fn is_busy(&self) -> bool {
        is_busy_state(self.state())
    }

    /// Stops the stored recording. Returns `false` if there is none.
    pub fn stop(&self) -> bool {
        if let Some((recording, _)) = &*self.current.borrow() {
            recording.stop();
            true
        } else {
            false
        }
    }

    pub fn toggle_pause(&self) -> Result<()> {
        if let Some((recording, _)) = &*self.current.borrow() {
            if matches!(recording.state(), RecordingState::Paused) {
                recording.resume()?;
            } else {
                recording.pause()?;
            }
        }
        Ok(())
    }

    pub fn cancel(&self) {
        if let Some((recording, _)) = &*self.current.borrow() {
            recording.cancel();
        }
    }

    /// Stores `recording` along with the handlers connected to it.
    pub fn set(&self, recording: Recording, handler_ids: Vec<glib::SignalHandlerId>) {
        self.current.replace(Some((recording, handler_ids)));
    }

    /// Drops the stored recording and disconnects its handlers. Returns
    /// `false` if there was none.
    pub fn clear(&self) -> bool {
        if let Some((recording, handler_ids)) = self.current.take() {
            for handler_id in handler_ids {
                recording.disconnect(handler_id);
            }
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn busy_only_while_capturing_or_flushing() {
        assert!(!is_busy_state(None));
        for state in [
            RecordingState::Init,
            RecordingState::Delayed { secs_left: 3 },
            RecordingState::Finished,
        ] {
            assert!(!is_busy_state(Some(state)), "{state:?}");
        }
        for state in [
            RecordingState::Recording,
            RecordingState::Paused,
            RecordingState::Flushing { progress: 10 },
        ] {
            assert!(is_busy_state(Some(state)), "{state:?}");
        }
    }

    #[test]
    fn empty_session_is_idle() {
        let session = RecordingSession::default();
        assert_eq!(session.state(), None);
        assert!(!session.is_busy());
        assert!(!session.stop());
        assert!(!session.clear());
        session.cancel();
        session.toggle_pause().unwrap();
    }
}
