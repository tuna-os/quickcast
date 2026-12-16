use std::fmt;

#[derive(Debug)]
pub struct ContextWithHelp {
    context: String,
    help_message: String,
}

impl ContextWithHelp {
    pub fn new(context: impl Into<String>, help_message: impl Into<String>) -> Self {
        ContextWithHelp {
            context: context.into(),
            help_message: help_message.into(),
        }
    }

    pub fn help_message(&self) -> &str {
        &self.help_message
    }
}

impl fmt::Display for ContextWithHelp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.context)
    }
}

#[cfg(test)]
mod tests {
    use anyhow::{Context, Error, anyhow};

    use super::*;

    #[test]
    fn display_shows_only_the_context() {
        let err = ContextWithHelp::new(
            "Failed to find the default audio device",
            "Install PulseAudio",
        );

        assert_eq!(err.to_string(), "Failed to find the default audio device");
        assert_eq!(err.help_message(), "Install PulseAudio");
    }

    #[test]
    fn help_is_found_on_the_outermost_context() {
        let err = Err::<(), _>(anyhow!("no such factory"))
            .with_context(|| ContextWithHelp::new("Failed to open the file", "Check the folder"))
            .unwrap_err();

        let help = err.downcast_ref::<ContextWithHelp>().unwrap();
        assert_eq!(help.help_message(), "Check the folder");
    }

    #[test]
    fn help_is_found_under_later_context() {
        // The recording error path adds more context after the help context.
        let err = Error::from(anyhow!("root cause"))
            .context(ContextWithHelp::new("Failed to open", "Check the folder"))
            .context("An error occurred while recording");

        assert_eq!(
            err.downcast_ref::<ContextWithHelp>()
                .unwrap()
                .help_message(),
            "Check the folder"
        );
    }

    #[test]
    fn plain_errors_carry_no_help() {
        assert!(anyhow!("boom").downcast_ref::<ContextWithHelp>().is_none());
    }
}
