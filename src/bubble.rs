//! The floating webcam window. Its camera capture feeds the preview and a
//! [`CameraFeed`] that window-only recordings read.
use anyhow::{Context, Result};
use gettextrs::gettext;
use gst::prelude::*;
use gtk::{glib, prelude::*};

use crate::camera::CameraFeed;

/// The Shell extension finds the bubble by this exact title, so it is an IPC
/// value, not UI text: do not pass it through gettext.
pub const WINDOW_TITLE: &str = "Quickcast Webcam";

#[cfg(test)]
/// Default square dimension of the floating webcam bubble in pixels.
pub const DEFAULT_SIZE: i32 = 240;

#[derive(Debug)]
pub struct Bubble {
    pub window: gtk::Window,
    pub feed: CameraFeed,
    pipeline: gst::Pipeline,
    mirror: Option<gst::Element>,
    _watch: gst::bus::BusWatchGuard,
}

impl Bubble {
    pub fn new(device: &str, corner: u32, size: i32) -> Result<Self> {
        let source = crate::camera::source(device, wanted_pixels(size))?;
        Self::from_source_with_size(&source, corner, size)
    }

    #[cfg(test)]
    pub(crate) fn from_source(camera: &gst::Bin, corner: u32) -> Result<Self> {
        Self::from_source_with_size(camera, corner, DEFAULT_SIZE)
    }

    pub(crate) fn from_source_with_size(camera: &gst::Bin, corner: u32, size: i32) -> Result<Self> {
        let pipeline = gst::Pipeline::new();
        let tee = gst::ElementFactory::make("tee").build()?;
        let preview_queue = gst::ElementFactory::make("queue").build()?;
        let preview = gst::ElementFactory::make("gtk4paintablesink").build()?;
        let record_queue = gst::ElementFactory::make("queue")
            .property("max-size-buffers", 2u32)
            .property_from_str("leaky", "downstream")
            .build()?;
        let samples = gst::ElementFactory::make("appsink")
            .property("sync", false)
            .property("max-buffers", 2u32)
            .property("drop", true)
            .build()?
            .downcast::<gst_app::AppSink>()
            .unwrap();
        let feed = CameraFeed::new(corner);
        feed.bind_picture(camera);
        samples.set_callbacks(
            gst_app::AppSinkCallbacks::builder()
                .new_sample({
                    let feed = feed.clone();
                    move |sink| {
                        let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                        feed.push(&sample);
                        Ok(gst::FlowSuccess::Ok)
                    }
                })
                .build(),
        );
        pipeline.add_many([
            camera.upcast_ref(),
            &tee,
            &preview_queue,
            &preview,
            &record_queue,
            samples.upcast_ref(),
        ])?;
        camera.link(&tee)?;
        gst::Element::link_many([&tee, &preview_queue, &preview])?;
        gst::Element::link_many([&tee, &record_queue, samples.upcast_ref()])?;
        let picture =
            gtk::Picture::for_paintable(&preview.property::<gtk::gdk::Paintable>("paintable"));
        picture.set_content_fit(gtk::ContentFit::Cover);
        picture.set_can_shrink(true);
        let handle = gtk::WindowHandle::new();
        handle.set_child(Some(&picture));
        let overlay = gtk::Overlay::new();
        overlay.set_child(Some(&handle));
        let size = size.max(1);
        let window = gtk::Window::builder()
            .application(&crate::Application::get())
            .title(WINDOW_TITLE)
            .decorated(false)
            .resizable(false)
            .default_width(size)
            .default_height(size)
            .child(&overlay)
            .build();
        window.add_css_class("quickcast-bubble");
        add_controls(&window, &overlay);
        let mirror = camera.by_name("mirror");
        let status_window = window.downgrade();
        let watch = pipeline
            .bus()
            .context("Camera has no bus")?
            .add_watch_local(move |_, message| {
                if let gst::MessageView::Error(error) = message.view() {
                    tracing::error!(error = %error.error(), "Camera preview failed");
                    if let Some(window) = status_window.upgrade() {
                        let message = gtk::Label::new(Some(&format!(
                            "Camera unavailable: {}",
                            error.error()
                        )));
                        message.set_wrap(true);
                        window.set_child(Some(&message));
                    }
                }
                glib::ControlFlow::Continue
            })?;
        if let Err(error) = pipeline.set_state(gst::State::Playing) {
            let _ = pipeline.set_state(gst::State::Null);
            return Err(error.into());
        }
        window.connect_scale_factor_notify(glib::clone!(
            #[strong]
            feed,
            move |window| feed.set_preview_size(window.default_width() * window.scale_factor())
        ));
        window.present();
        feed.set_preview_size(size * window.scale_factor());
        Ok(Self {
            window,
            feed,
            pipeline,
            mirror,
            _watch: watch,
        })
    }

    pub fn set_size(&self, size: i32) {
        self.window.set_default_size(size, size);
        self.feed
            .set_preview_size(size * self.window.scale_factor());
    }

    /// Flips the camera picture left to right, in the preview and in recordings.
    pub fn set_mirrored(&self, mirrored: bool) {
        if let Some(mirror) = &self.mirror {
            mirror.set_property_from_str(
                "video-direction",
                if mirrored { "horiz" } else { "identity" },
            );
        }
    }
}

/// The largest the camera picture can be shown: the bubble itself, or a fifth of
/// the widest monitor, which is its default size in a recording.
fn wanted_pixels(size: i32) -> i32 {
    let Some(display) = gtk::gdk::Display::default() else {
        return size;
    };
    let monitors = display.monitors();
    (0..monitors.n_items())
        .filter_map(|index| monitors.item(index).and_downcast::<gtk::gdk::Monitor>())
        .map(|monitor| {
            let scale = monitor.scale_factor();
            (monitor.geometry().width() * scale / 5).max(size * scale)
        })
        .max()
        .unwrap_or(size)
}

/// Buttons shown over the bubble while the pointer is on it.
fn add_controls(window: &gtk::Window, overlay: &gtk::Overlay) {
    let button = |icon: &str, tooltip: String| {
        let button = gtk::Button::from_icon_name(icon);
        button.set_tooltip_text(Some(&tooltip));
        button.update_property(&[gtk::accessible::Property::Label(&tooltip)]);
        button.add_css_class("osd");
        button.add_css_class("circular");
        button
    };

    let size = button("view-fullscreen-symbolic", gettext("Change Size"));
    size.connect_clicked(|_| {
        let settings = crate::Application::get().settings().clone();
        settings.set_camera_size((settings.camera_size() + 1) % 3);
    });
    let mirror = button("object-flip-horizontal-symbolic", gettext("Mirror"));
    mirror.connect_clicked(|_| {
        let settings = crate::Application::get().settings().clone();
        settings.set_camera_mirror(!settings.camera_mirror());
    });
    let close = button("window-close-symbolic", gettext("Turn Off Webcam"));
    let weak = window.downgrade();
    close.connect_clicked(move |_| {
        if let Some(window) = weak.upgrade() {
            window.close();
        }
    });

    let controls = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    controls.set_halign(gtk::Align::Center);
    controls.set_valign(gtk::Align::End);
    controls.set_margin_bottom(12);
    for button in [size, mirror, close] {
        controls.append(&button);
    }
    // Faded rather than hidden, so that the buttons stay reachable by keyboard.
    controls.set_opacity(0.0);
    overlay.add_overlay(&controls);

    let motion = gtk::EventControllerMotion::new();
    motion.connect_contains_pointer_notify(glib::clone!(
        #[weak]
        controls,
        move |motion| controls.set_opacity(if motion.contains_pointer() { 1.0 } else { 0.0 })
    ));
    overlay.add_controller(motion);
    let focus = gtk::EventControllerFocus::new();
    focus.connect_contains_focus_notify(glib::clone!(
        #[weak]
        controls,
        move |focus| controls.set_opacity(if focus.contains_focus() { 1.0 } else { 0.0 })
    ));
    controls.add_controller(focus);
}

impl Drop for Bubble {
    fn drop(&mut self) {
        let _ = self.pipeline.set_state(gst::State::Null);
        self.window.destroy();
    }
}
