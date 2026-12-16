use std::{error, fmt};

#[derive(Debug)]
pub struct Cancelled {
    task: String,
}

impl Cancelled {
    pub fn new(task: impl Into<String>) -> Self {
        Cancelled { task: task.into() }
    }
}

impl fmt::Display for Cancelled {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Cancelled {}", self.task)
    }
}

impl error::Error for Cancelled {}

#[cfg(test)]
mod tests {
    use anyhow::{Context, Error};

    use super::*;

    #[test]
    fn display_names_the_task() {
        assert_eq!(
            Cancelled::new("recording").to_string(),
            "Cancelled recording"
        );
    }

    #[test]
    fn is_found_through_anyhow() {
        let err = Error::from(Cancelled::new("area select"));
        assert!(err.is::<Cancelled>());
    }

    #[test]
    fn is_found_under_added_context() {
        // The portal wraps a user cancel with context; the window still has to
        // recognise it so it does not show an error dialog.
        let err = Err::<(), _>(Cancelled::new("select sources"))
            .context("Cancelled by user")
            .unwrap_err();

        assert!(err.is::<Cancelled>());
        assert_eq!(err.to_string(), "Cancelled by user");
    }

    #[test]
    fn other_errors_are_not_cancelled() {
        assert!(!anyhow::anyhow!("boom").is::<Cancelled>());
    }
}
