//! The only user of the `screencast_portal` bindings. It turns what recording
//! asks for into portal options and the portal's answer into capture types,
//! so the rest of the app does not depend on the portal's D-Bus types.

use std::os::fd::OwnedFd;

use anyhow::{Context, Result};
use gtk::prelude::*;

use crate::{
    capture::CaptureStream,
    screencast_portal::{
        CursorMode, PersistMode, Proxy, Session, SourceType, Stream, WindowIdentifier,
    },
};

/// What the user may pick in the portal's source chooser.
#[derive(Debug, Clone, Copy)]
pub(super) struct SourceRequest<'a> {
    /// Draw the pointer into the stream.
    pub show_pointer: bool,
    /// Offer single windows as well as monitors.
    pub include_windows: bool,
    /// Allow more than one source.
    pub multiple_sources: bool,
    /// Token from an earlier session, to skip the chooser where the portal allows.
    pub restore_token: Option<&'a str>,
}

/// An open screencast session. It stays open until [`CaptureSession::close`].
#[derive(Debug)]
pub(super) struct CaptureSession(Session);

impl CaptureSession {
    pub(super) async fn close(self) -> Result<()> {
        self.0.close().await
    }
}

fn cursor_mode(show_pointer: bool) -> CursorMode {
    if show_pointer {
        CursorMode::EMBEDDED
    } else {
        CursorMode::HIDDEN
    }
}

fn source_types(include_windows: bool) -> SourceType {
    if include_windows {
        SourceType::MONITOR | SourceType::WINDOW
    } else {
        SourceType::MONITOR
    }
}

fn capture_stream(stream: &Stream) -> CaptureStream {
    CaptureStream {
        node_id: stream.node_id(),
        size: stream.size(),
        is_window: stream.source_type() == Some(SourceType::WINDOW),
    }
}

pub(super) async fn start(
    request: SourceRequest<'_>,
    parent_window: Option<&impl IsA<gtk::Window>>,
) -> Result<(CaptureSession, Vec<CaptureStream>, Option<String>, OwnedFd)> {
    let cursor_mode = cursor_mode(request.show_pointer);
    let source_type = source_types(request.include_windows);
    let is_multiple_sources = request.multiple_sources;
    let restore_token = request.restore_token;
    let persist_mode = PersistMode::Persistent;

    let proxy = Proxy::new()
        .await
        .context("Failed to create screencast proxy")?;

    tracing::debug!(
        version = ?proxy.version(),
        available_cursor_modes = ?proxy.available_cursor_modes(),
        available_source_types = ?proxy.available_source_types(),
        "Created screencast proxy"
    );

    let session = proxy
        .create_session()
        .await
        .context("Failed to create session")?;

    tracing::debug!(
        ?cursor_mode,
        ?source_type,
        is_multiple_sources,
        has_restore_token = restore_token.is_some(),
        ?persist_mode,
        "Selecting sources"
    );

    session
        .select_sources(
            source_type,
            is_multiple_sources,
            cursor_mode,
            restore_token,
            persist_mode,
        )
        .await
        .context("Failed to select sources")?;

    let window_identifier = if let Some(window) = parent_window {
        WindowIdentifier::new(window.as_ref()).await
    } else {
        WindowIdentifier::None
    };

    tracing::debug!(%window_identifier, "Starting session");

    let (streams, restore_token) = session
        .start(window_identifier)
        .await
        .context("Failed to start session")?;

    let fd = session
        .open_pipe_wire_remote()
        .await
        .context("Failed to open pipewire remote")?;

    let streams = streams.iter().map(capture_stream).collect();

    Ok((CaptureSession(session), streams, restore_token, fd))
}

#[cfg(test)]
mod tests {
    use gtk::glib::{self, prelude::*};

    use super::*;

    fn stream(text: &str) -> Stream {
        glib::Variant::parse(Some(&Stream::static_variant_type()), text)
            .unwrap()
            .get::<Stream>()
            .unwrap()
    }

    #[test]
    fn request_maps_to_portal_options() {
        assert_eq!(cursor_mode(true), CursorMode::EMBEDDED);
        assert_eq!(cursor_mode(false), CursorMode::HIDDEN);
        assert_eq!(source_types(false), SourceType::MONITOR);
        assert_eq!(source_types(true), SourceType::MONITOR | SourceType::WINDOW);
    }

    #[test]
    fn portal_stream_maps_to_capture_stream() {
        assert_eq!(
            capture_stream(&stream(
                "(uint32 63, {'source_type': <uint32 2>, 'size': <(1680, 1050)>})"
            )),
            CaptureStream {
                node_id: 63,
                size: Some((1680, 1050)),
                is_window: true,
            }
        );
        assert_eq!(
            capture_stream(&stream("(uint32 7, {'source_type': <uint32 1>})")),
            CaptureStream {
                node_id: 7,
                size: None,
                is_window: false,
            }
        );
        assert!(!capture_stream(&stream("(uint32 7, {})")).is_window);
    }
}
