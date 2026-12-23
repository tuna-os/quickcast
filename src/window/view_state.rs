//! Decides what `Window` shows and allows for each recording state.
//!
//! `Window` used to keep these rules inline. This type holds them apart from
//! any widgets, so they can be tested without a `Window` or a display.

use crate::recording::RecordingState;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Page {
    Main,
    Delay {
        secs_left: u64,
    },
    Recording {
        paused: bool,
    },
    Flushing {
        /// Progress with range 0.0..=1.0
        fraction: f64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewState {
    pub page: Page,
    pub can_toggle_record: bool,
    pub can_toggle_pause: bool,
    pub can_cancel: bool,
}

impl ViewState {
    /// View for a recording in `state`, or for no recording when it is `None`.
    pub fn new(state: Option<RecordingState>) -> Self {
        let state = state.unwrap_or(RecordingState::Init);

        let page = match state {
            RecordingState::Init | RecordingState::Finished => Page::Main,
            RecordingState::Delayed { secs_left } => Page::Delay { secs_left },
            RecordingState::Recording => Page::Recording { paused: false },
            RecordingState::Paused => Page::Recording { paused: true },
            RecordingState::Flushing { progress } => Page::Flushing {
                fraction: progress as f64 / 100.0,
            },
        };
        let is_delayed_or_flushing = matches!(
            state,
            RecordingState::Delayed { .. } | RecordingState::Flushing { .. }
        );

        Self {
            page,
            can_toggle_record: !is_delayed_or_flushing,
            can_toggle_pause: matches!(state, RecordingState::Recording | RecordingState::Paused),
            can_cancel: is_delayed_or_flushing,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn main_view() -> ViewState {
        ViewState {
            page: Page::Main,
            can_toggle_record: true,
            can_toggle_pause: false,
            can_cancel: false,
        }
    }

    #[test]
    fn no_recording_shows_the_main_page() {
        assert_eq!(ViewState::new(None), main_view());
    }

    #[test]
    fn init_and_finished_show_the_main_page() {
        for state in [RecordingState::Init, RecordingState::Finished] {
            assert_eq!(ViewState::new(Some(state)), main_view(), "{state:?}");
        }
    }

    #[test]
    fn delayed_shows_the_countdown_and_can_only_be_cancelled() {
        assert_eq!(
            ViewState::new(Some(RecordingState::Delayed { secs_left: 3 })),
            ViewState {
                page: Page::Delay { secs_left: 3 },
                can_toggle_record: false,
                can_toggle_pause: false,
                can_cancel: true,
            }
        );
    }

    #[test]
    fn recording_and_paused_can_be_stopped_and_toggled() {
        for (state, paused) in [
            (RecordingState::Recording, false),
            (RecordingState::Paused, true),
        ] {
            assert_eq!(
                ViewState::new(Some(state)),
                ViewState {
                    page: Page::Recording { paused },
                    can_toggle_record: true,
                    can_toggle_pause: true,
                    can_cancel: false,
                },
                "{state:?}"
            );
        }
    }

    #[test]
    fn flushing_shows_the_progress_and_can_only_be_cancelled() {
        for (progress, fraction) in [(0, 0.0), (50, 0.5), (100, 1.0)] {
            assert_eq!(
                ViewState::new(Some(RecordingState::Flushing { progress })),
                ViewState {
                    page: Page::Flushing { fraction },
                    can_toggle_record: false,
                    can_toggle_pause: false,
                    can_cancel: true,
                },
                "{progress}%"
            );
        }
    }
}
