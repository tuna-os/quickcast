use std::{
    env,
    fs::File,
    io::{BufRead, BufReader},
    path::Path,
    process::{Command, Stdio},
};

use adw::prelude::*;
use anyhow::Result;
use anyhow::anyhow;
use gettextrs::gettext;
use gst::prelude::*;
use gtk::glib;

use crate::{
    config::{APP_ID, VERSION},
    experimental,
};

pub fn present_dialog(parent: &impl IsA<gtk::Widget>) {
    let dialog = adw::AboutDialog::builder()
        .application_icon(APP_ID)
        .application_name(gettext("Quickcast"))
        .comments(gettext(
            "Record your screen and webcam, then paste the video. Based on Kooha by Dave Patrick Caberto.",
        ))
        .developer_name("TunaOS")
        .website("https://github.com/tuna-os/quickcast")
        .issue_url("https://github.com/tuna-os/quickcast/issues")
        .version(VERSION)
        .copyright("© 2024 Dave Patrick Caberto\n© 2026 TunaOS contributors")
        .license_type(gtk::License::Gpl30)
        .developers(vec![
            "Dave Patrick Caberto",
            "Mathiascode",
            "Felix Weilbach",
            "TunaOS contributors https://github.com/tuna-os/quickcast/graphs/contributors",
        ])
        // Translators: Replace "translator-credits" with your names. Put a comma between.
        .translator_credits(gettext("translator-credits"))
        .debug_info(debug_info())
        .debug_info_filename("quickcast-debug-info")
        .release_notes_version("0.1.0")
        .release_notes(release_notes())
        .build();

    dialog.present(Some(parent));
}

fn release_notes() -> &'static str {
    "<p>Initial release with webcam overlay, compact MP4 recording and automatic file copying.</p>"
}

fn cpu_model() -> Result<String> {
    let output = Command::new("lscpu")
        .stdout(Stdio::piped())
        .spawn()?
        .wait_with_output()?;

    for res in output.stdout.lines() {
        let line = res?;

        if line.contains("Model name:")
            && let Some((_, value)) = line.split_once(':')
        {
            return Ok(value.trim().to_string());
        }
    }

    Ok("<unknown>".into())
}

fn gpu_model() -> Result<String> {
    let output = Command::new("lspci")
        .stdout(Stdio::piped())
        .spawn()?
        .wait_with_output()?;

    for res in output.stdout.lines() {
        let line = res?;

        if line.contains("VGA")
            && let Some(value) = line.splitn(3, ':').last()
        {
            return Ok(value.trim().to_string());
        }
    }

    Ok("<unknown>".into())
}

fn is_flatpak() -> bool {
    Path::new("/.flatpak-info").exists()
}

fn debug_info() -> String {
    let container = env::var("container")
        .ok()
        .or_else(|| is_flatpak().then(|| "Flatpak".to_string()))
        .unwrap_or_else(|| "none".into());
    let experimental_features = experimental::enabled_features();

    let language_names = glib::language_names().join(", ");

    let cpu_model = cpu_model().unwrap_or_else(|e| format!("<{}>", e));
    let gpu_model = gpu_model().unwrap_or_else(|e| format!("<{}>", e));

    let distribution = os_info("PRETTY_NAME").unwrap_or_else(|e| format!("<{}>", e));
    let desktop_session = env::var("DESKTOP_SESSION").unwrap_or_else(|_| "<unknown>".into());
    let display_server = env::var("XDG_SESSION_TYPE").unwrap_or_else(|_| "<unknown>".into());

    let gtk_version = format!(
        "{}.{}.{}",
        gtk::major_version(),
        gtk::minor_version(),
        gtk::micro_version()
    );
    let adw_version = format!(
        "{}.{}.{}",
        adw::major_version(),
        adw::minor_version(),
        adw::micro_version()
    );
    let gst_version_string = gst::version_string();
    let pipewire_version = gst::Registry::get()
        .find_feature("pipewiresrc", gst::ElementFactory::static_type())
        .map_or("<Feature Not Found>".into(), |feature| {
            feature
                .plugin()
                .map_or("<Plugin Not Found>".into(), |plugin| plugin.version())
        });

    format!(
        r#"- {APP_ID} {VERSION}
- Container: {container}
- Experimental Features: {experimental_features:?}

- Language: {language_names}

- CPU: {cpu_model}
- GPU: {gpu_model}

- Distribution: {distribution}
- Desktop Session: {desktop_session}
- Display Server: {display_server}

- GTK {gtk_version}
- Libadwaita {adw_version}
- {gst_version_string}
- Pipewire {pipewire_version}"#
    )
}

fn os_info(key_name: &str) -> Result<String> {
    let os_release_path = if is_flatpak() {
        "/run/host/etc/os-release"
    } else {
        "/etc/os-release"
    };
    let file = File::open(os_release_path)?;

    for line in BufReader::new(file).lines() {
        let line = line?;
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };

        if key == key_name {
            return Ok(value.trim_matches('\"').to_string());
        }
    }

    Err(anyhow!("unknown"))
}
