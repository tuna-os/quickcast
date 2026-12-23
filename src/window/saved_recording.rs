//! Tracks the last saved recording and puts it on the clipboard, apart from
//! any widgets.
//!
//! `Window` only shows the result. This type holds the file, whether it still
//! has to be copied, and the clipboard formats, so that these can be tested
//! without building a window.

use std::cell::RefCell;

use gtk::{
    gdk, gio,
    glib::{self, prelude::*},
    prelude::*,
};

#[derive(Debug, Default)]
pub struct SavedRecording {
    last_file: RefCell<Option<gio::File>>,
    pending_copy: RefCell<Option<gio::File>>,
}

impl SavedRecording {
    /// Stores a newly saved `file` and marks it to be copied.
    pub fn set(&self, file: &gio::File) {
        self.last_file.replace(Some(file.clone()));
        self.pending_copy.replace(Some(file.clone()));
    }

    /// The last saved file, or `None` when nothing was recorded yet.
    pub fn file(&self) -> Option<gio::File> {
        self.last_file.borrow().clone()
    }

    /// Marks the last saved file to be copied again.
    pub fn request_copy(&self) {
        self.pending_copy.replace(self.file());
    }

    /// Puts the file marked by [`Self::set`] or [`Self::request_copy`] on
    /// `clipboard`. The mark is removed even if this fails. Returns `None` if
    /// no file was marked.
    pub fn copy_pending(&self, clipboard: &gdk::Clipboard) -> Option<Result<(), glib::BoolError>> {
        let file = self.pending_copy.take()?;
        Some(clipboard.set_content(Some(&clipboard_content(&file))))
    }
}

fn clipboard_content(file: &gio::File) -> gdk::ContentProvider {
    // FileList enables GTK's portal file transfer for Flatpak destinations.
    // URI and GNOME file-manager formats also serve non-GTK recipients.
    let files = gdk::FileList::from_array(std::slice::from_ref(file));
    let uri = format!("{}\r\n", file.uri());
    let copied = format!("copy\n{}", file.uri());
    gdk::ContentProvider::new_union(&[
        gdk::ContentProvider::for_value(&files.to_value()),
        gdk::ContentProvider::for_bytes(
            "text/uri-list",
            &glib::Bytes::from_owned(uri.into_bytes()),
        ),
        gdk::ContentProvider::for_bytes(
            "x-special/gnome-copied-files",
            &glib::Bytes::from_owned(copied.into_bytes()),
        ),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    const URI: &str = "file:///videos/Quickcast%20clip.mp4";

    fn file() -> gio::File {
        gio::File::for_path("/videos/Quickcast clip.mp4")
    }

    fn read(content: &gdk::ContentProvider, mime_type: &str) -> String {
        let stream = gio::MemoryOutputStream::new_resizable();
        glib::MainContext::new()
            .block_on(content.write_mime_type_future(mime_type, &stream, glib::Priority::DEFAULT))
            .unwrap();
        stream.close(gio::Cancellable::NONE).unwrap();
        String::from_utf8(stream.steal_as_bytes().to_vec()).unwrap()
    }

    #[test]
    fn content_has_uri_list() {
        let content = clipboard_content(&file());
        assert_eq!(read(&content, "text/uri-list"), format!("{URI}\r\n"));
    }

    #[test]
    fn content_has_gnome_copied_files() {
        let content = clipboard_content(&file());
        assert_eq!(
            read(&content, "x-special/gnome-copied-files"),
            format!("copy\n{URI}")
        );
    }

    #[test]
    fn content_has_file_list() {
        let content = clipboard_content(&file());
        let files = content
            .value(gdk::FileList::static_type())
            .unwrap()
            .get::<gdk::FileList>()
            .unwrap()
            .files();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].uri(), URI);
    }

    #[test]
    fn nothing_to_copy_before_a_recording() {
        let saved = SavedRecording::default();
        saved.request_copy();
        assert!(saved.file().is_none());
        assert!(saved.pending_copy.borrow().is_none());
    }

    #[test]
    fn set_and_request_copy_mark_the_last_file() {
        let saved = SavedRecording::default();
        saved.set(&file());
        assert_eq!(saved.file().unwrap().uri(), URI);
        assert_eq!(saved.pending_copy.take().unwrap().uri(), URI);

        saved.request_copy();
        assert_eq!(saved.pending_copy.take().unwrap().uri(), URI);
        assert_eq!(saved.file().unwrap().uri(), URI);
    }
}
