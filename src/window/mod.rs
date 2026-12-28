mod inhibitor;
mod progress_icon;
mod recording_session;
mod saved_recording;
mod toggle_button;
mod view_state;

use adw::{prelude::*, subclass::prelude::*};
use anyhow::{Error, Result};
use gettextrs::gettext;
use gtk::{
    gio,
    glib::{self, clone},
};

use std::cell::RefCell;

use self::{
    inhibitor::Inhibitor,
    progress_icon::ProgressIcon,
    recording_session::RecordingSession,
    saved_recording::SavedRecording,
    toggle_button::ToggleButton,
    view_state::{Page, ViewState},
};
use crate::{
    Application,
    cancelled::Cancelled,
    config::PROFILE,
    format,
    help::ContextWithHelp,
    preferences_dialog::PreferencesDialog,
    recording::{NoProfileError, Recording, RecordingState},
};

mod imp {
    use super::*;

    #[derive(Debug, Default, gtk::CompositeTemplate)]
    #[template(resource = "/io/github/seadve/Kooha/ui/window.ui")]
    pub struct Window {
        #[template_child]
        pub(super) title: TemplateChild<adw::WindowTitle>,
        #[template_child]
        pub(super) stack: TemplateChild<gtk::Stack>,
        #[template_child]
        pub(super) main_page: TemplateChild<adw::ToolbarView>,
        #[template_child]
        pub(super) forget_video_sources_revealer: TemplateChild<gtk::Revealer>,
        #[template_child]
        pub(super) recording_page: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) recording_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) recording_time_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) pause_record_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub(super) delay_page: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) delay_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) flushing_page: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) flushing_progress_icon: TemplateChild<ProgressIcon>,

        #[template_child]
        pub(super) desktop_audio_button: TemplateChild<ToggleButton>,
        #[template_child]
        pub(super) microphone_button: TemplateChild<ToggleButton>,
        #[template_child]
        pub(super) camera_button: TemplateChild<ToggleButton>,
        #[template_child]
        pub(super) camera_dropdown: TemplateChild<gtk::DropDown>,
        #[template_child]
        pub(super) corner_dropdown: TemplateChild<gtk::DropDown>,
        #[template_child]
        pub(super) size_dropdown: TemplateChild<gtk::DropDown>,
        #[template_child]
        pub(super) result_card: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) copy_status: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) file_name_label: TemplateChild<gtk::Label>,
        /// Name and device path of each webcam in `camera_dropdown`.
        pub(super) cameras: RefCell<Vec<(String, String)>>,
        pub(super) bubble: RefCell<Option<crate::bubble::Bubble>>,
        pub(super) saved: SavedRecording,

        pub(super) inhibitor: Inhibitor,
        pub(super) recording: RecordingSession,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Window {
        const NAME: &'static str = "KoohaWindow";
        type Type = super::Window;
        type ParentType = adw::ApplicationWindow;

        fn class_init(klass: &mut Self::Class) {
            ToggleButton::ensure_type();

            klass.bind_template();

            klass.install_action_async("win.toggle-record", None, |obj, _, _| async move {
                obj.toggle_record().await;
            });

            klass.install_action("win.toggle-pause", None, move |obj, _, _| {
                if let Err(err) = obj.toggle_pause() {
                    let err = err.context(gettext("Failed to toggle pause"));
                    tracing::error!("{:?}", err);
                    obj.present_recording_error_dialog(&err);
                }
            });

            klass.install_action("win.cancel-record", None, move |obj, _, _| {
                obj.cancel_record();
            });

            klass.install_action("win.forget-video-sources", None, move |_obj, _, _| {
                Application::get()
                    .settings()
                    .reset_screencast_restore_token();
            });

            klass.install_action("win.copy-recording", None, |obj, _, _| {
                obj.imp().saved.request_copy();
                obj.copy_pending_file();
            });

            klass.install_action("win.open-recording", None, |obj, _, _| {
                if let Some(file) = obj.imp().saved.file() {
                    Application::get()
                        .activate_action("launch-uri", Some(&file.uri().to_variant()));
                }
            });
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for Window {
        fn constructed(&self) {
            self.parent_constructed();

            let obj = self.obj();

            if PROFILE == "Devel" {
                obj.add_css_class("devel");
            }

            obj.setup_settings();
            obj.setup_camera_controls();
            let settings = Application::get().settings().clone();
            settings.connect_record_camera_changed(clone!(
                #[weak]
                obj,
                move |_| {
                    obj.refresh_bubble();
                }
            ));
            settings.connect_camera_mirror_changed(clone!(
                #[weak]
                obj,
                move |settings| {
                    if let Some(bubble) = obj.imp().bubble.borrow().as_ref() {
                        bubble.set_mirrored(settings.camera_mirror());
                    }
                }
            ));
            settings.connect_camera_device_changed(clone!(
                #[weak]
                obj,
                move |_| {
                    obj.refresh_bubble();
                }
            ));
            obj.refresh_bubble();
            obj.connect_is_active_notify(|window| {
                if window.is_active() {
                    window.update_cameras();
                    window.copy_pending_file();
                }
            });

            obj.update_view();
            obj.update_subtitle_label();
            obj.update_forget_video_sources_action();
        }
    }

    impl WidgetImpl for Window {
        fn map(&self) {
            self.parent_map();

            let obj = self.obj();

            obj.update_audio_actions();
        }
    }

    impl WindowImpl for Window {
        fn close_request(&self) -> glib::Propagation {
            let obj = self.obj();

            if obj.is_busy() {
                glib::spawn_future_local(clone!(
                    #[weak]
                    obj,
                    async move {
                        if obj.run_quit_confirmation_dialog().await.is_proceed() {
                            obj.destroy();
                        }
                    }
                ));
                return glib::Propagation::Stop;
            }

            self.parent_close_request()
        }
    }

    impl ApplicationWindowImpl for Window {}
    impl AdwApplicationWindowImpl for Window {}
}

glib::wrapper! {
    pub struct Window(ObjectSubclass<imp::Window>)
        @extends gtk::Widget, gtk::Window, gtk::ApplicationWindow, adw::ApplicationWindow,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gio::ActionMap, gtk::ShortcutManager, gio::ActionGroup, gtk::Native, gtk::Root;
}

impl Window {
    pub fn new(app: &Application) -> Self {
        glib::Object::builder().property("application", app).build()
    }

    fn copy_pending_file(&self) {
        let Some(result) = self.imp().saved.copy_pending(&self.clipboard()) else {
            return;
        };
        match result {
            Ok(()) => self
                .imp()
                .copy_status
                .set_label(&gettext("Video copied — paste it anywhere")),
            Err(err) => {
                tracing::warn!(?err, "Could not copy recording");
                self.imp()
                    .copy_status
                    .set_label(&gettext("Video saved, but not copied"));
            }
        }
    }

    fn setup_camera_controls(&self) {
        let imp = self.imp();
        let settings = Application::get().settings().clone();

        self.update_cameras();
        imp.camera_dropdown.connect_selected_notify(clone!(
            #[weak(rename_to = obj)]
            self,
            #[strong]
            settings,
            move |dropdown| {
                let path = obj
                    .imp()
                    .cameras
                    .borrow()
                    .get(dropdown.selected() as usize)
                    .map(|(_, path)| path.clone());
                if let Some(path) = path
                    && path != settings.camera_device()
                {
                    settings.set_camera_device(&path);
                }
            }
        ));

        settings
            .bind_camera_corner(&*imp.corner_dropdown, "selected")
            .build();

        imp.corner_dropdown.connect_selected_notify(clone!(
            #[weak(rename_to = obj)]
            self,
            move |dropdown| {
                obj.update_bubble_corner(dropdown.selected());
            }
        ));

        settings
            .bind_camera_size(&*imp.size_dropdown, "selected")
            .build();

        imp.size_dropdown.connect_selected_notify(clone!(
            #[weak(rename_to = obj)]
            self,
            move |_| {
                obj.update_bubble_size();
            }
        ));
    }

    /// Lists the webcams again, so that one plugged in while Quickcast is
    /// open can be used without a restart.
    fn update_cameras(&self) {
        if self.is_busy() {
            return;
        }

        let imp = self.imp();
        let settings = Application::get().settings().clone();
        let cameras = crate::camera::devices();

        if cameras.is_empty() {
            settings.set_record_camera(false);
        }
        // These are settings actions, which cannot be disabled themselves.
        imp.camera_button.set_sensitive(!cameras.is_empty());
        imp.camera_button
            .set_default_tooltip_text(if cameras.is_empty() {
                gettext("No Webcam Found")
            } else {
                gettext("Show the Webcam in the Video")
            });

        if cameras == *imp.cameras.borrow() {
            return;
        }

        let names: Vec<&str> = cameras.iter().map(|(name, _)| name.as_str()).collect();
        let model = gtk::StringList::new(&names);
        let device = settings.camera_device();
        let selected = cameras.iter().position(|(_, path)| *path == device);
        if device.is_empty()
            && let Some((_, path)) = cameras.first()
        {
            settings.set_camera_device(path);
        }

        // The list is empty while the model changes, so that selecting its
        // first row does not replace the saved webcam.
        imp.cameras.take();
        imp.camera_dropdown.set_model(Some(&model));
        imp.camera_dropdown.set_selected(match selected {
            Some(index) => index as u32,
            None if device.is_empty() => 0,
            None => gtk::INVALID_LIST_POSITION,
        });
        imp.cameras.replace(cameras);
    }

    fn selected_bubble_size(&self) -> i32 {
        [160, 240, 320][self.imp().size_dropdown.selected().min(2) as usize]
    }

    fn update_bubble_size(&self) {
        let width = self.selected_bubble_size();
        if let Some(bubble) = self.imp().bubble.borrow().as_ref() {
            bubble.set_size(width);
        }
    }

    fn update_bubble_corner(&self, corner: u32) {
        if let Some(bubble) = self.imp().bubble.borrow().as_ref() {
            let width = bubble.feed.placement.lock().unwrap().2;
            bubble
                .feed
                .place(f64::from(corner % 2), f64::from(corner / 2), width);
        }
    }

    fn refresh_bubble(&self) {
        if self.is_busy() {
            return;
        }
        let previous = self.imp().bubble.take();
        drop(previous);
        let settings = Application::get().settings().clone();
        if !settings.record_camera() {
            return;
        }
        let size = self.selected_bubble_size();
        match crate::bubble::Bubble::new(&settings.camera_device(), settings.camera_corner(), size)
        {
            Ok(bubble) => {
                bubble.set_mirrored(settings.camera_mirror());
                bubble.window.connect_close_request(clone!(
                    #[weak(rename_to = obj)]
                    self,
                    #[upgrade_or]
                    glib::Propagation::Proceed,
                    move |_| {
                        if !obj.is_busy() {
                            Application::get().settings().set_record_camera(false);
                        }
                        glib::Propagation::Stop
                    }
                ));
                self.imp().bubble.replace(Some(bubble));
                self.update_bubble_size();
            }
            Err(error) => {
                tracing::error!("Failed to start the webcam: {:?}", error);
                settings.set_record_camera(false);
                let error = error.context(ContextWithHelp::new(
                    gettext("Could Not Start the Webcam"),
                    gettext("Another app may be using it. Close that app, or choose another webcam, then try again."),
                ));
                self.present_recording_error_dialog(&error);
            }
        }
    }

    pub fn camera_feed(&self) -> Result<crate::camera::CameraFeed> {
        self.imp()
            .bubble
            .borrow()
            .as_ref()
            .map(|b| b.feed.clone())
            .ok_or_else(|| {
                anyhow::anyhow!("Enable the webcam and select a working camera before recording")
            })
    }

    pub fn place_bubble(&self, x: f64, y: f64, width: f64) {
        if let Some(bubble) = self.imp().bubble.borrow().as_ref() {
            bubble.feed.place(x, y, width);
        }
    }

    /// Returns `true` if the window is busy with a recording.
    pub fn is_busy(&self) -> bool {
        self.imp().recording.is_busy()
    }

    /// Returns `Proceed` if the user wants to proceed with the quit operation.
    pub async fn run_quit_confirmation_dialog(&self) -> glib::Propagation {
        const CANCEL_RESPONSE_ID: &str = "cancel";
        const QUIT_RESPONSE_ID: &str = "quit";

        debug_assert!(
            self.is_busy(),
            "quit confirmation dialog must only be presented when busy"
        );

        let body_text = match self.imp().recording.state() {
            Some(RecordingState::Recording) | Some(RecordingState::Paused) => gettext(
                "A recording is currently in progress. Quitting immediately may cause the recording to be unplayable. Please stop the recording before quitting.",
            ),
            Some(RecordingState::Flushing { .. }) => gettext(
                "Quitting will cancel the processing and may cause the recording to be unplayable.",
            ),
            state => unreachable!("unexpected recording state: {:?}", state),
        };

        let dialog = adw::AlertDialog::builder()
            .heading(gettext("Quit the Application?"))
            .body(body_text)
            .close_response(CANCEL_RESPONSE_ID)
            .default_response(CANCEL_RESPONSE_ID)
            .build();
        dialog.add_response(CANCEL_RESPONSE_ID, &gettext("Cancel"));

        dialog.add_response(QUIT_RESPONSE_ID, &gettext("Quit"));
        dialog.set_response_appearance(QUIT_RESPONSE_ID, adw::ResponseAppearance::Destructive);

        match dialog.choose_future(Some(self)).await.as_str() {
            CANCEL_RESPONSE_ID => glib::Propagation::Stop,
            QUIT_RESPONSE_ID => glib::Propagation::Proceed,
            _ => unreachable!(),
        }
    }

    fn present_recording_error_dialog(&self, err: &Error) {
        const OK_RESPONSE_ID: &str = "ok";

        let err_text = format!("{:?}", err);

        let err_view = gtk::TextView::builder()
            .buffer(&gtk::TextBuffer::builder().text(&err_text).build())
            .editable(false)
            .monospace(true)
            .top_margin(6)
            .bottom_margin(6)
            .left_margin(6)
            .right_margin(6)
            .build();

        let scrolled_window = gtk::ScrolledWindow::builder()
            .min_content_width(360)
            .min_content_height(120)
            .child(&err_view)
            .build();

        let scrolled_window_row = gtk::ListBoxRow::builder()
            .overflow(gtk::Overflow::Hidden)
            .activatable(false)
            .selectable(false)
            .child(&scrolled_window)
            .build();
        scrolled_window_row.add_css_class("error-view");

        let copy_button = gtk::Button::builder()
            .valign(gtk::Align::Center)
            .tooltip_text(gettext("Copy to Clipboard"))
            .icon_name("edit-copy-symbolic")
            .build();
        copy_button.connect_clicked(move |button| {
            button.clipboard().set_text(&err_text);
            button.set_tooltip_text(Some(&gettext("Copied to Clipboard")));
            button.set_icon_name("checkmark-symbolic");
            button.add_css_class("copy-done");
        });

        let expander = adw::ExpanderRow::builder()
            .title(gettext("Details"))
            .activatable(false)
            .build();
        expander.add_row(&scrolled_window_row);
        expander.add_suffix(&copy_button);

        let list_box = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .build();
        list_box.add_css_class("boxed-list");
        list_box.append(&expander);

        let dialog = adw::AlertDialog::builder()
            .heading(err.to_string())
            .body_use_markup(true)
            .default_response(OK_RESPONSE_ID)
            .extra_child(&list_box)
            .build();

        if let Some(context) = err.downcast_ref::<ContextWithHelp>() {
            dialog.set_body(&format!(
                "<b>{}</b>: {}",
                gettext("Help"),
                context.help_message()
            ));
        }

        dialog.add_response(OK_RESPONSE_ID, &gettext("Close"));
        dialog.present(Some(self));
    }

    fn present_no_profile_error_dialog(&self) {
        const OPEN_RESPONSE_ID: &str = "open";
        const LATER_RESPONSE_ID: &str = "later";

        let dialog = adw::AlertDialog::builder()
            .heading(gettext("Choose a Video Format"))
            .body(gettext("The selected format is not available on this computer. Choose another format in Preferences, then start recording again."))
            .default_response(OPEN_RESPONSE_ID)
            .build();

        dialog.add_response(LATER_RESPONSE_ID, &gettext("Not Now"));

        dialog.add_response(OPEN_RESPONSE_ID, &gettext("Open Preferences"));
        dialog.set_response_appearance(OPEN_RESPONSE_ID, adw::ResponseAppearance::Suggested);

        dialog.connect_response(
            Some(OPEN_RESPONSE_ID),
            clone!(
                #[weak(rename_to = obj)]
                self,
                move |dialog, _| {
                    dialog.close();

                    let app = Application::get();
                    let preferences_dialog = PreferencesDialog::new(app.settings());
                    preferences_dialog.present(Some(&obj));

                    let was_focused = preferences_dialog.profile_row_grab_focus();
                    debug_assert!(was_focused);
                }
            ),
        );

        dialog.present(Some(self));
    }

    async fn toggle_record(&self) {
        let imp = self.imp();

        if imp.recording.stop() {
            return;
        }

        let recording = Recording::new();
        let handler_ids = vec![
            recording.connect_state_notify(clone!(
                #[weak(rename_to = obj)]
                self,
                move |_| {
                    obj.update_view();
                    obj.update_inhibit();
                }
            )),
            recording.connect_duration_notify(clone!(
                #[weak(rename_to = obj)]
                self,
                move |recording| {
                    let formatted_time = format::digital_clock(recording.duration());
                    obj.imp().recording_time_label.set_label(&formatted_time);
                }
            )),
            recording.connect_finished(clone!(
                #[weak(rename_to = obj)]
                self,
                move |recording, res| {
                    obj.handle_recording_finished(recording, res);
                }
            )),
        ];
        imp.recording.set(recording.clone(), handler_ids);

        self.update_inhibit();

        recording
            .start(Some(self), Application::get().settings())
            .await;
    }

    fn toggle_pause(&self) -> Result<()> {
        self.imp().recording.toggle_pause()
    }

    fn cancel_record(&self) {
        self.imp().recording.cancel();
    }

    fn handle_recording_finished(
        &self,
        recording: &Recording,
        res: &Result<(gio::File, gst::ClockTime)>,
    ) {
        debug_assert_eq!(recording.state(), RecordingState::Finished);

        match res {
            Ok((recording_file, duration)) => {
                self.show_saved_recording(recording_file);
                self.present();
                if self.is_active() {
                    self.copy_pending_file();
                }
                let duration = *duration;
                glib::spawn_future_local(clone!(
                    #[strong]
                    recording_file,
                    async move {
                        let app = Application::get();
                        app.send_record_success_notification(&recording_file, duration)
                            .await;
                    }
                ));

                let recent_manager = gtk::RecentManager::default();
                recent_manager.add_item(&recording_file.uri());
            }
            Err(err) => {
                if err.is::<Cancelled>() {
                    tracing::debug!("{:?}", err);
                } else if err.is::<NoProfileError>() {
                    self.present_no_profile_error_dialog();
                } else {
                    tracing::error!("{:?}", err);

                    self.present_recording_error_dialog(err);

                    if let Some(surface) = self.surface() {
                        surface.beep();
                    }
                }
            }
        }

        if self.imp().recording.clear() {
            self.update_inhibit();
        } else {
            tracing::warn!("Recording finished but no stored recording");
        }
    }

    /// Shows the new video with its actions, and marks it to be copied when the
    /// window is active.
    fn show_saved_recording(&self, file: &gio::File) {
        let imp = self.imp();
        imp.saved.set(file);
        imp.copy_status.set_label(&gettext("Video saved"));
        imp.file_name_label
            .set_label(&file.basename().unwrap_or_default().to_string_lossy());
        imp.result_card.set_visible(true);
    }

    fn update_inhibit(&self) {
        let app = Application::get();

        self.imp().inhibitor.update(
            self.is_busy(),
            || {
                app.inhibit(
                    Some(self),
                    gtk::ApplicationInhibitFlags::LOGOUT | gtk::ApplicationInhibitFlags::IDLE,
                    Some(&gettext("A recording is in progress")),
                )
            },
            |cookie| app.uninhibit(cookie),
        );
    }

    fn update_view(&self) {
        let imp = self.imp();

        // TODO disregard ms granularity recording state change

        let view = ViewState::new(imp.recording.state());

        match view.page {
            Page::Main => {
                imp.stack.set_visible_child(&*imp.main_page);

                imp.recording_time_label
                    .set_label(&format::digital_clock(gst::ClockTime::ZERO));
            }
            Page::Delay { secs_left } => {
                imp.delay_label.set_label(&secs_left.to_string());

                imp.stack.set_visible_child(&*imp.delay_page);
            }
            Page::Recording { paused: false } => {
                imp.pause_record_button
                    .set_icon_name("media-playback-pause-symbolic");
                imp.recording_label.set_label(&gettext("Recording"));
                imp.recording_time_label.remove_css_class("paused");

                imp.stack.set_visible_child(&*imp.recording_page);
            }
            Page::Recording { paused: true } => {
                imp.pause_record_button
                    .set_icon_name("media-playback-start-symbolic");
                imp.recording_label.set_label(&gettext("Paused"));
                imp.recording_time_label.add_css_class("paused");

                imp.stack.set_visible_child(&*imp.recording_page);
            }
            Page::Flushing { fraction } => {
                imp.flushing_progress_icon.set_progress(fraction);

                imp.stack.set_visible_child(&*imp.flushing_page);
            }
        }

        self.action_set_enabled("win.toggle-record", view.can_toggle_record);
        self.action_set_enabled("win.toggle-pause", view.can_toggle_pause);
        self.action_set_enabled("win.cancel-record", view.can_cancel);
    }

    fn update_subtitle_label(&self) {
        let imp = self.imp();

        let app = Application::get();
        let settings = app.settings();

        let subtitle = settings.profile().map_or_else(
            || gettext("No Video Format Selected"),
            |profile| {
                let framerate = format::framerate(settings.framerate());
                format!("{} • {} FPS", profile.name(), framerate)
            },
        );
        imp.title.set_subtitle(&subtitle);
    }

    fn update_audio_actions(&self) {
        let is_enabled = Application::get()
            .settings()
            .profile()
            .is_none_or(|profile| profile.supports_audio());

        // These are settings actions, which cannot be disabled themselves.
        self.imp().desktop_audio_button.set_sensitive(is_enabled);
        self.imp().microphone_button.set_sensitive(is_enabled);
    }

    fn update_forget_video_sources_action(&self) {
        let has_restore_token = !Application::get()
            .settings()
            .screencast_restore_token()
            .is_empty();

        self.imp()
            .forget_video_sources_revealer
            .set_reveal_child(has_restore_token);

        self.action_set_enabled("win.forget-video-sources", has_restore_token);
    }

    fn setup_settings(&self) {
        let app = Application::get();
        let settings = app.settings();

        settings.connect_profile_changed(clone!(
            #[weak(rename_to = obj)]
            self,
            move |_| {
                obj.update_audio_actions();
                obj.update_subtitle_label();
            }
        ));

        settings.connect_framerate_changed(clone!(
            #[weak(rename_to = obj)]
            self,
            move |_| {
                obj.update_subtitle_label();
            }
        ));

        settings.connect_screencast_restore_token_changed(clone!(
            #[weak(rename_to = obj)]
            self,
            move |_| {
                obj.update_forget_video_sources_action();
            }
        ));

        self.add_action(&settings.create_record_desktop_audio_action());
        self.add_action(&settings.create_record_microphone_action());
        self.add_action(&settings.create_record_camera_action());
        self.add_action(&settings.create_show_pointer_action());
        self.add_action(&settings.create_capture_mode_action());
    }
}

#[cfg(test)]
mod quickcast_tests {
    use super::*;

    #[gtk::test]
    fn window_copies_file_formats_and_renders() {
        gst::init().unwrap();
        let resource = gio::Resource::load(crate::config::RESOURCES_FILE).unwrap();
        gio::resources_register(&resource);
        let app = Application::new();
        app.register(None::<&gio::Cancellable>).unwrap();
        app.activate();
        let window = app.window();
        let paintable = gtk::WidgetPaintable::new(Some(&window));
        window.present();
        let context = glib::MainContext::default();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(1);
        while std::time::Instant::now() < deadline {
            while context.pending() {
                context.iteration(false);
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let test_dir = std::env::var("QUICKCAST_TEST_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|_| {
                let nanos = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos())
                    .unwrap_or_default();
                // The name carries the process id and a timestamp, so it is not fixed.
                #[allow(clippy::disallowed_methods)]
                let temp_dir = std::env::temp_dir();
                temp_dir.join(format!("quickcast-test-{}-{nanos}", std::process::id()))
            });
        let file_path = test_dir.join("Quickcast test clip.mp4");
        let file = gio::File::for_path(file_path);
        assert!(!window.imp().result_card.is_visible());
        window.show_saved_recording(&file);
        assert!(window.imp().result_card.is_visible());
        window.copy_pending_file();
        let formats = window.clipboard().formats();
        assert!(formats.contains_type(gtk::gdk::FileList::static_type()));
        assert!(formats.contain_mime_type("text/uri-list"));
        assert!(formats.contain_mime_type("x-special/gnome-copied-files"));
        assert!(window.imp().copy_status.label().contains("Video copied"));
        for format in ["text/uri-list", "x-special/gnome-copied-files", "files"] {
            let mut child = std::process::Command::new("python3")
                .arg(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/scripts/read-clipboard.py"
                ))
                .args([format, file.uri().as_str()])
                .spawn()
                .unwrap();
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
            let status = loop {
                while context.pending() {
                    context.iteration(false);
                }
                if let Some(status) = child.try_wait().unwrap() {
                    break status;
                }
                if std::time::Instant::now() >= deadline {
                    let _ = child.kill();
                    panic!("Clipboard consumer did not exit");
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            };
            assert!(
                status.success(),
                "Clipboard format {format} failed in another process"
            );
        }
        // Exercise the floating window and the shared camera feed without a
        // physical camera. A second receiver must not open another camera.
        use gst::prelude::*;
        gstgtk4::plugin_register_static().unwrap();
        let source = gst::parse::bin_from_description(
            "videotestsrc is-live=true pattern=red ! video/x-raw,width=320,height=240,framerate=30/1 ! identity", true).unwrap();
        let circular = crate::camera::circular_filter().unwrap();
        let camera = gst::Bin::new();
        camera.add_many([&source, &circular]).unwrap();
        source.link(&circular).unwrap();
        camera
            .add_pad(&gst::GhostPad::with_target(&circular.static_pad("src").unwrap()).unwrap())
            .unwrap();
        let bubble = crate::bubble::Bubble::from_source(&camera, 3).unwrap();
        let bubble_paintable = gtk::WidgetPaintable::new(Some(&bubble.window));
        assert_eq!(app.window(), window);
        let capture = gst::Pipeline::new();
        let screen = gst::parse::bin_from_description(
            "videotestsrc is-live=true pattern=blue ! video/x-raw,width=640,height=360,framerate=30/1 ! identity", true).unwrap();
        let output = gst::ElementFactory::make("fakesink")
            .property("signal-handoffs", true)
            .build()
            .unwrap();
        let frames = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        output.connect("handoff", false, {
            let frames = frames.clone();
            move |_| {
                frames.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                None
            }
        });
        capture.add_many([screen.upcast_ref(), &output]).unwrap();
        crate::camera::attach(
            &capture,
            screen.upcast_ref(),
            &output,
            Some((&bubble.feed, 3)),
        )
        .unwrap();
        bubble.feed.place(0.25, 0.75, 0.2);
        capture.set_state(gst::State::Playing).unwrap();
        // Wait for frames rather than a fixed time: loaded CI runners can take
        // longer than a couple of seconds to start the pipeline.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        let min_end = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while std::time::Instant::now() < deadline
            && (std::time::Instant::now() < min_end
                || frames.load(std::sync::atomic::Ordering::Relaxed) < 5)
        {
            while context.pending() {
                context.iteration(false);
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let pad = capture
            .by_name("quickcast-compositor")
            .unwrap()
            .static_pad("sink_1")
            .unwrap();
        assert_eq!(pad.property::<i32>("xpos"), 128);
        assert_eq!(pad.property::<i32>("ypos"), 174);
        assert!(frames.load(std::sync::atomic::Ordering::Relaxed) >= 5);
        capture.set_state(gst::State::Null).unwrap();
        let snapshot = gtk::Snapshot::new();
        let width = bubble.window.width();
        let height = bubble.window.height();
        assert_eq!(width, height, "Bubble must remain square");
        bubble_paintable.snapshot(&snapshot, f64::from(width), f64::from(height));
        let node = snapshot.to_node().expect("Bubble rendered no content");
        let texture = bubble.window.renderer().unwrap().render_texture(
            &node,
            Some(&gtk::graphene::Rect::new(
                0.0,
                0.0,
                width as f32,
                height as f32,
            )),
        );
        let mut pixels = vec![0u8; (width * height * 4) as usize];
        texture.download(&mut pixels, (width * 4) as usize);
        assert_eq!(pixels[3], 0, "Bubble corner must be transparent");
        assert_eq!(
            pixels[((height / 2 * width + width / 2) * 4 + 3) as usize],
            255,
            "Bubble center must show the camera"
        );
        if let Ok(directory) = std::env::var("QUICKCAST_TEST_DIR") {
            texture
                .save_to_png(std::path::Path::new(&directory).join("bubble.png"))
                .unwrap();
        }
        drop(bubble);
        if let Ok(directory) = std::env::var("QUICKCAST_TEST_DIR") {
            let snapshot = gtk::Snapshot::new();
            paintable.snapshot(
                &snapshot,
                f64::from(window.width()),
                f64::from(window.height()),
            );
            let node = snapshot.to_node().expect("Window rendered no content");
            let renderer = window.renderer().expect("Window has no renderer");
            let texture = renderer.render_texture(&node, None);
            texture
                .save_to_png(std::path::Path::new(&directory).join("window.png"))
                .unwrap();
        }
        assert_activate_presents_main_window(&app, &window);
        window.destroy();
    }

    /// Reactivating the app must bring back the main window after it was
    /// closed, also when another window (like the webcam bubble) is listed first.
    fn assert_activate_presents_main_window(app: &Application, window: &Window) {
        let other = gtk::Window::builder().application(app).build();
        other.present();
        window.close();
        assert!(!window.is_visible());
        assert_eq!(app.windows().first(), Some(&other));
        app.activate();
        assert!(window.is_visible());
        other.destroy();
    }
}
