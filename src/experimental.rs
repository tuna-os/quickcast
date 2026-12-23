use std::{env, sync::OnceLock};

pub fn enabled_features() -> &'static [Feature] {
    static ENABLED_FEATURES: OnceLock<Vec<Feature>> = OnceLock::new();

    ENABLED_FEATURES.get_or_init(|| {
        env::var("KOOHA_EXPERIMENTAL")
            .map(|val| parse_features(&val))
            .unwrap_or_default()
    })
}

/// Parses a comma-separated list of feature names, dropping unknown ones with a
/// warning.
fn parse_features(val: &str) -> Vec<Feature> {
    val.split(',')
        .filter_map(|raw_feature_str| {
            let feature_str = raw_feature_str.trim().to_lowercase();
            let feature = Feature::from_str(&feature_str);
            if feature.is_none() {
                tracing::warn!("Unknown `{}` experimental feature", feature_str);
            }
            feature
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Feature {
    All,
    ExperimentalFormats,
    MultipleVideoSources,
    WindowRecording,
}

impl Feature {
    fn from_str(string: &str) -> Option<Self> {
        match string {
            "all" | "1" => Some(Self::All),
            "experimental-formats" => Some(Self::ExperimentalFormats),
            "multiple-video-sources" => Some(Self::MultipleVideoSources),
            "window-recording" => Some(Self::WindowRecording),
            _ => None,
        }
    }

    pub fn is_enabled(self) -> bool {
        let enabled_features = enabled_features();

        enabled_features.contains(&Self::All) || enabled_features.contains(&self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_and_all_enable_all() {
        assert_eq!(parse_features("1"), [Feature::All]);
        assert_eq!(parse_features("all"), [Feature::All]);
    }

    #[test]
    fn named_features_are_parsed_in_order() {
        assert_eq!(
            parse_features("window-recording,experimental-formats,multiple-video-sources"),
            [
                Feature::WindowRecording,
                Feature::ExperimentalFormats,
                Feature::MultipleVideoSources,
            ]
        );
    }

    #[test]
    fn whitespace_and_uppercase_are_accepted() {
        assert_eq!(
            parse_features("  Window-Recording , ALL\t"),
            [Feature::WindowRecording, Feature::All]
        );
    }

    #[test]
    fn unknown_names_are_dropped() {
        assert_eq!(parse_features("no-such-feature"), []);
        assert_eq!(
            parse_features("no-such-feature,window-recording"),
            [Feature::WindowRecording]
        );
    }

    #[test]
    fn empty_string_gives_no_features() {
        assert_eq!(parse_features(""), []);
    }
}
