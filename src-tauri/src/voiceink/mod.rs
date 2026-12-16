//! What this fork adds to Handy, kept in one module so merges from upstream
//! stay small: VoiceInk-style prompts, automatic post-processing, word
//! replacements and the import from VoiceInk's iCloud sync folder.

pub mod commands;
pub mod prompt;
pub mod replacements;
pub mod sync;

use crate::settings::AppSettings;

/// Whether a dictation is post-processed: always when it was started with the
/// post-processing shortcut, otherwise only when the user asked for every
/// dictation to be.
pub fn should_post_process(
    settings: &AppSettings,
    started_with_post_process_shortcut: bool,
) -> bool {
    started_with_post_process_shortcut
        || (settings.post_process_enabled && settings.post_process_auto)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::get_default_settings;

    #[test]
    fn the_post_processing_shortcut_always_post_processes() {
        let mut settings = get_default_settings();
        settings.post_process_auto = false;
        assert!(should_post_process(&settings, true));
        assert!(!should_post_process(&settings, false));
    }

    #[test]
    fn automatic_post_processing_needs_the_feature_on() {
        let mut settings = get_default_settings();
        settings.post_process_auto = true;
        settings.post_process_enabled = true;
        assert!(should_post_process(&settings, false));

        settings.post_process_enabled = false;
        assert!(!should_post_process(&settings, false));
    }
}
