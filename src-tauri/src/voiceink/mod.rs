//! What this fork adds to Handy, kept in one module so merges from upstream
//! stay small: VoiceInk-style prompts, automatic post-processing, word
//! replacements, the import from VoiceInk's iCloud sync folder and per-app
//! modes.

pub mod commands;
pub mod modes;
pub mod prompt;
pub mod replacements;
pub mod sync;

use crate::settings::{AppSettings, DictationMode};

/// Whether a dictation is post-processed: always when it was started with the
/// post-processing shortcut. Otherwise the mode it runs in decides, and
/// without a mode the "every dictation" setting does.
pub fn should_post_process(
    settings: &AppSettings,
    started_with_post_process_shortcut: bool,
    mode: Option<&DictationMode>,
) -> bool {
    if started_with_post_process_shortcut {
        return true;
    }
    settings.post_process_enabled
        && match mode {
            Some(mode) => mode.ai_enhancement_enabled,
            None => settings.post_process_auto,
        }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::get_default_settings;

    #[test]
    fn the_post_processing_shortcut_always_post_processes() {
        let mut settings = get_default_settings();
        settings.post_process_auto = false;
        assert!(should_post_process(&settings, true, None));
        assert!(!should_post_process(&settings, false, None));
    }

    #[test]
    fn automatic_post_processing_needs_the_feature_on() {
        let mut settings = get_default_settings();
        settings.post_process_auto = true;
        settings.post_process_enabled = true;
        assert!(should_post_process(&settings, false, None));

        settings.post_process_enabled = false;
        assert!(!should_post_process(&settings, false, None));
    }

    #[test]
    fn a_mode_decides_in_place_of_the_every_dictation_setting() {
        let mut settings = get_default_settings();
        settings.post_process_enabled = true;
        let mut mode = DictationMode {
            id: "m".to_string(),
            name: "Mode".to_string(),
            enabled: true,
            is_default: true,
            apps: Vec::new(),
            mac_apps: Vec::new(),
            ai_enhancement_enabled: true,
            prompt_id: None,
            provider_id: None,
            model: None,
            synced: false,
        };

        settings.post_process_auto = false;
        assert!(should_post_process(&settings, false, Some(&mode)));

        settings.post_process_auto = true;
        mode.ai_enhancement_enabled = false;
        assert!(!should_post_process(&settings, false, Some(&mode)));
        assert!(should_post_process(&settings, true, Some(&mode)));

        mode.ai_enhancement_enabled = true;
        settings.post_process_enabled = false;
        assert!(!should_post_process(&settings, false, Some(&mode)));
    }
}
