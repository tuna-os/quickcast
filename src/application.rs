use adw::{prelude::*, subclass::prelude::*};
use gettextrs::gettext;
use gtk::{
    gio,
    glib::{self, clone},
};

use crate::{
    about,
    config::{APP_ID, PKGDATADIR, PROFILE, VERSION},
    format,
    preferences_dialog::PreferencesDialog,
    settings::Settings,
    window::Window,
};

// The GNOME Shell extension (`extension/extension.js`) and
// `scripts/install-shortcut.py` activate these over `org.gtk.Actions`. Renaming
// one breaks them without a compile error; `tests::shell_ipc_names_match` checks.
pub const TOGGLE_RECORD_ACTION: &str = "toggle-record";
pub const BUBBLE_POSITION_ACTION: &str = "bubble-position";

// The settings key that holds the screencast restore token. Its value must not
// be written to a log; `tests::restore_token_is_not_logged` checks the name
// against the schema, so a renamed key cannot slip past.
const RESTORE_TOKEN_KEY: &str = "screencast-restore-token";

/// The value of a changed setting as the trace log shows it. The restore token
/// lets the app capture the screen again without asking, so the log says only
/// whether one is stored.
fn loggable_value(key: &str, value: &glib::Variant) -> String {
    if key == RESTORE_TOKEN_KEY {
        let is_set = value.str().is_some_and(|token| !token.is_empty());
        return format!("<redacted, set: {is_set}>");
    }

    value.to_string()
}

mod imp {
    use std::cell::OnceCell;

    use super::*;

    #[derive(Debug, Default)]
    pub struct Application {
        pub(super) settings: OnceCell<Settings>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Application {
        const NAME: &'static str = "KoohaApplication";
        type Type = super::Application;
        type ParentType = adw::Application;
    }

    impl ObjectImpl for Application {}

    impl ApplicationImpl for Application {
        fn activate(&self) {
            self.parent_activate();

            // Not `windows().first()`: that can be the webcam bubble.
            self.obj().window().present();
        }

        fn startup(&self) {
            self.parent_startup();

            gtk::Window::set_default_icon_name(APP_ID);

            let obj = self.obj();

            obj.setup_gactions();
            obj.setup_accels();
        }
    }

    impl GtkApplicationImpl for Application {}
    impl AdwApplicationImpl for Application {}
}

glib::wrapper! {
    pub struct Application(ObjectSubclass<imp::Application>)
        @extends gio::Application, gtk::Application, adw::Application,
        @implements gio::ActionMap, gio::ActionGroup;
}

impl Application {
    pub fn new() -> Self {
        glib::Object::builder()
            .property("application-id", APP_ID)
            .property("resource-base-path", "/io/github/seadve/Kooha/")
            .build()
    }

    /// Returns the global instance of `Application`.
    ///
    /// # Panics
    ///
    /// Panics if the app is not running or if this is called on a non-main thread.
    pub fn get() -> Self {
        debug_assert!(
            gtk::is_initialized_main_thread(),
            "application must only be accessed in the main thread"
        );

        gio::Application::default().unwrap().downcast().unwrap()
    }

    pub fn settings(&self) -> &Settings {
        self.imp().settings.get_or_init(|| {
            let settings = Settings::default();

            if tracing::enabled!(tracing::Level::TRACE) {
                settings.connect_changed(None, |settings, key| {
                    tracing::trace!(
                        "Settings `{}` changed to `{}`",
                        key,
                        loggable_value(key, &settings.value(key))
                    );
                });
            }

            settings
        })
    }

    pub fn window(&self) -> Window {
        self.windows()
            .into_iter()
            .find_map(|w| w.downcast::<Window>().ok())
            .unwrap_or_else(|| Window::new(self))
    }

    pub async fn send_record_success_notification(
        &self,
        recording_file: &gio::File,
        duration: gst::ClockTime,
    ) {
        let mut body_fragments = vec![format::duration(duration)];

        match recording_file
            .query_info_future(
                gio::FILE_ATTRIBUTE_STANDARD_SIZE,
                gio::FileQueryInfoFlags::NONE,
                glib::Priority::DEFAULT_IDLE,
            )
            .await
        {
            Ok(file_info) => {
                let formatted_size = glib::format_size(file_info.size() as u64);
                body_fragments.push(formatted_size.to_string());
            }
            Err(err) => tracing::warn!("Failed to get file size: {:?}", err),
        }

        // Translators: This is a message that the user will see when the recording is finished.
        let notification = gio::Notification::new(&gettext("Video Saved"));
        notification.set_body(Some(&body_fragments.join(", ")));
        notification.set_default_action_and_target_value(
            "app.launch-uri",
            Some(&recording_file.uri().to_variant()),
        );
        notification.add_button_with_target_value(
            &gettext("Show in Files"),
            "app.show-in-files",
            Some(&recording_file.uri().to_variant()),
        );

        self.send_notification(Some("record-success"), &notification);
    }

    pub fn run(&self) -> glib::ExitCode {
        tracing::info!("Quickcast ({})", APP_ID);
        tracing::info!("Version: {} ({})", VERSION, PROFILE);
        tracing::info!("Datadir: {}", PKGDATADIR);

        ApplicationExtManual::run(self)
    }

    pub fn quit(&self) {
        glib::spawn_future_local(clone!(
            #[weak(rename_to = obj)]
            self,
            async move {
                if obj.quit_request().await.is_proceed() {
                    ApplicationExt::quit(&obj);
                }
            }
        ));
    }

    async fn quit_request(&self) -> glib::Propagation {
        if let Some(window) = self
            .windows()
            .into_iter()
            .find_map(|w| w.downcast::<Window>().ok())
            && window.is_busy()
        {
            return window.run_quit_confirmation_dialog().await;
        }

        glib::Propagation::Proceed
    }

    fn setup_gactions(&self) {
        let launch_uri_action = gio::ActionEntry::builder("launch-uri")
            .parameter_type(Some(&String::static_variant_type()))
            .activate(|obj: &Self, _, param| {
                let uri = param.unwrap().get::<String>().unwrap();
                glib::spawn_future_local(clone!(
                    #[strong]
                    obj,
                    async move {
                        if let Err(err) = gtk::FileLauncher::new(Some(&gio::File::for_uri(&uri)))
                            .launch_future(obj.active_window().as_ref())
                            .await
                        {
                            tracing::error!("Failed to launch uri `{}`: {:?}", uri, err);
                        }
                    }
                ));
            })
            .build();
        let show_in_files_action = gio::ActionEntry::builder("show-in-files")
            .parameter_type(Some(&String::static_variant_type()))
            .activate(|obj: &Self, _, param| {
                let uri = param.unwrap().get::<String>().unwrap();
                glib::spawn_future_local(clone!(
                    #[strong]
                    obj,
                    async move {
                        if let Err(err) = gtk::FileLauncher::new(Some(&gio::File::for_uri(&uri)))
                            .open_containing_folder_future(obj.active_window().as_ref())
                            .await
                        {
                            tracing::warn!("Failed to show `{}` in files: {:?}", uri, err);
                        }
                    }
                ));
            })
            .build();
        let quit_action = gio::ActionEntry::builder("quit")
            .activate(|obj: &Self, _, _| {
                obj.quit();
            })
            .build();
        let show_preferences_action = gio::ActionEntry::builder("show-preferences")
            .activate(|obj: &Self, _, _| {
                let dialog = PreferencesDialog::new(obj.settings());
                dialog.present(Some(&obj.window()));
            })
            .build();
        let show_about_action = gio::ActionEntry::builder("show-about")
            .activate(|obj: &Self, _, _| {
                about::present_dialog(&obj.window());
            })
            .build();
        let toggle_record_action = gio::ActionEntry::builder(TOGGLE_RECORD_ACTION)
            .activate(|obj: &Self, _, _| {
                let window = obj.window();
                if !window.is_busy() {
                    window.present();
                }
                let _ =
                    gtk::prelude::WidgetExt::activate_action(&window, "win.toggle-record", None);
            })
            .build();
        let bubble_position_action = gio::ActionEntry::builder(BUBBLE_POSITION_ACTION)
            .parameter_type(Some(&<(f64, f64, f64)>::static_variant_type()))
            .activate(|obj: &Self, _, param| {
                if let Some((x, y, width)) = param.and_then(|p| p.get::<(f64, f64, f64)>()) {
                    obj.window().place_bubble(x, y, width);
                }
            })
            .build();
        self.add_action_entries([
            bubble_position_action,
            toggle_record_action,
            launch_uri_action,
            show_in_files_action,
            quit_action,
            show_preferences_action,
            show_about_action,
        ]);
    }

    fn setup_accels(&self) {
        self.set_accels_for_action("app.show-preferences", &["<Control>comma"]);
        self.set_accels_for_action("app.quit", &["<Control>q"]);
        self.set_accels_for_action("window.close", &["<Control>w"]);
        self.set_accels_for_action("win.record-desktop-audio", &["<Control>a"]);
        self.set_accels_for_action("win.record-microphone", &["<Control>m"]);
        self.set_accels_for_action("win.show-pointer", &["<Control>p"]);
        self.set_accels_for_action("win.toggle-record", &["<Control>r"]);
        // self.set_accels_for_action("win.toggle-pause", &["<Control>k"]); // See issue #112 in GitHub repo
        self.set_accels_for_action("win.cancel-record", &["<Control>c"]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXTENSION: &str = include_str!("../extension/extension.js");
    const INSTALL_EXTENSION: &str = include_str!("../scripts/install-extension.sh");
    const SHORTCUT: &str = include_str!("../scripts/install-shortcut.py");
    const SCHEMA: &str = include_str!("../data/io.github.seadve.Kooha.gschema.xml.in");

    #[test]
    fn restore_token_is_not_logged() {
        assert_eq!(
            loggable_value(RESTORE_TOKEN_KEY, &"secret-token".to_variant()),
            "<redacted, set: true>"
        );
        assert_eq!(
            loggable_value(RESTORE_TOKEN_KEY, &"".to_variant()),
            "<redacted, set: false>"
        );
        assert_eq!(loggable_value("profile-id", &"mp4".to_variant()), "'mp4'");
        assert!(
            SCHEMA.contains(&format!("name=\"{RESTORE_TOKEN_KEY}\"")),
            "the settings schema has no key named {RESTORE_TOKEN_KEY}"
        );
    }

    #[test]
    fn packed_extension_has_every_imported_module() {
        for import in EXTENSION.split("from './").skip(1) {
            let module = import.split('\'').next().unwrap();
            assert!(
                INSTALL_EXTENSION.contains(&format!("--extra-source={module} ")),
                "scripts/install-extension.sh does not pack {module}"
            );
        }
    }

    #[test]
    fn shell_ipc_names_match() {
        let object_path = format!("/{}", APP_ID.replace('.', "/"));
        let parameter = <(f64, f64, f64)>::static_variant_type();
        for name in [
            APP_ID,
            object_path.as_str(),
            TOGGLE_RECORD_ACTION,
            BUBBLE_POSITION_ACTION,
            parameter.as_str(),
            crate::bubble::WINDOW_TITLE,
        ] {
            assert!(
                EXTENSION.contains(&format!("'{name}'")),
                "extension/extension.js does not use '{name}'"
            );
        }
        assert!(
            SHORTCUT.contains(&format!("{APP_ID} {TOGGLE_RECORD_ACTION}")),
            "scripts/install-shortcut.py does not activate {TOGGLE_RECORD_ACTION}"
        );
    }
}
