//! The last recording a window saved, and the clipboard content that copies
//! it.
//!
//! `Window` used to keep the saved file, the copy still waiting for the
//! window to be focused, and the clipboard formats inline. This type holds
//! that state apart from any widgets, so its rules are tested without
//! building GTK widgets.

use std::cell::RefCell;

use gtk::{gdk, gio, glib, prelude::*};

/// `text/uri-list` body for `uri`: one URI, CRLF-terminated.
pub fn uri_list(uri: &str) -> String {
    format!("{uri}\r\n")
}

/// `x-special/gnome-copied-files` body for `uri`, the format GNOME file
/// managers paste.
pub fn gnome_copied_files(uri: &str) -> String {
    format!("copy\n{uri}")
}

/// Clipboard content that offers `file` in every format a paste target may
/// ask for.
pub fn clipboard_content(file: &gio::File) -> gdk::ContentProvider {
    // FileList enables GTK's portal file transfer for Flatpak destinations.
    // URI and GNOME file-manager formats also serve non-GTK recipients.
    let files = gdk::FileList::from_array(std::slice::from_ref(file));
    let uri = file.uri();
    gdk::ContentProvider::new_union(&[
        gdk::ContentProvider::for_value(&files.to_value()),
        gdk::ContentProvider::for_bytes(
            "text/uri-list",
            &glib::Bytes::from_owned(uri_list(&uri).into_bytes()),
        ),
        gdk::ContentProvider::for_bytes(
            "x-special/gnome-copied-files",
            &glib::Bytes::from_owned(gnome_copied_files(&uri).into_bytes()),
        ),
    ])
}

#[derive(Debug, Default)]
pub struct SavedRecording {
    file: RefCell<Option<gio::File>>,
    pending_copy: RefCell<Option<gio::File>>,
}

impl SavedRecording {
    /// The last saved recording, if there is one.
    pub fn file(&self) -> Option<gio::File> {
        self.file.borrow().clone()
    }

    /// Stores `file` as the last saved recording and queues it to be copied.
    pub fn set_saved(&self, file: &gio::File) {
        self.file.replace(Some(file.clone()));
        self.pending_copy.replace(Some(file.clone()));
    }

    /// Queues the last saved recording to be copied again. Returns `false`
    /// if nothing was saved yet.
    pub fn queue_copy(&self) -> bool {
        let Some(file) = self.file() else {
            return false;
        };
        self.pending_copy.replace(Some(file));
        true
    }

    /// Takes the file waiting to be copied, so each queued copy happens once.
    pub fn take_pending_copy(&self) -> Option<gio::File> {
        self.pending_copy.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_formats_carry_the_uri() {
        let uri = "file:///videos/Quickcast%20clip.mp4";
        assert_eq!(uri_list(uri), "file:///videos/Quickcast%20clip.mp4\r\n");
        assert_eq!(
            gnome_copied_files(uri),
            "copy\nfile:///videos/Quickcast%20clip.mp4"
        );
    }

    #[test]
    fn nothing_saved_copies_nothing() {
        let saved = SavedRecording::default();
        assert!(saved.file().is_none());
        assert!(!saved.queue_copy());
        assert!(saved.take_pending_copy().is_none());
    }

    #[test]
    fn saved_file_is_copied_once_and_can_be_queued_again() {
        let saved = SavedRecording::default();
        let file = gio::File::for_path("/videos/clip.mp4");
        saved.set_saved(&file);
        assert!(saved.file().is_some_and(|f| f.equal(&file)));
        assert!(saved.take_pending_copy().is_some_and(|f| f.equal(&file)));
        assert!(saved.take_pending_copy().is_none());
        assert!(saved.queue_copy());
        assert!(saved.take_pending_copy().is_some_and(|f| f.equal(&file)));
        assert!(saved.file().is_some(), "copying keeps the saved file");
    }
}
