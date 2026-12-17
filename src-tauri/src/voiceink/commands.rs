//! Tauri commands for the settings this fork adds.

use super::sync::{self, VoiceInkSyncReport, VoiceInkSyncStatus};
use crate::settings::{self, DictationMode, WordReplacement, POST_PROCESS_TIMEOUT_SECS};
use tauri::AppHandle;

#[tauri::command]
#[specta::specta]
pub fn change_post_process_auto_setting(app: AppHandle, enabled: bool) -> Result<(), String> {
    let mut settings = settings::get_settings(&app);
    settings.post_process_auto = enabled;
    settings::write_settings(&app, settings);
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn change_post_process_timeout_setting(app: AppHandle, seconds: u64) -> Result<(), String> {
    let (min, max) = POST_PROCESS_TIMEOUT_SECS.into_inner();
    let mut settings = settings::get_settings(&app);
    settings.post_process_timeout_secs = seconds.clamp(min, max);
    settings::write_settings(&app, settings);
    Ok(())
}

/// Replaces the whole list. Entries without an id get one, and entries with
/// nothing to match are dropped.
#[tauri::command]
#[specta::specta]
pub fn update_word_replacements(
    app: AppHandle,
    replacements: Vec<WordReplacement>,
) -> Result<(), String> {
    let mut settings = settings::get_settings(&app);
    settings.word_replacements = normalize_word_replacements(replacements);
    settings::write_settings(&app, settings);
    Ok(())
}

/// Turns the import from VoiceInk's sync folder on or off. The watcher picks
/// the change up on its next check.
#[tauri::command]
#[specta::specta]
pub fn change_voiceink_sync_enabled_setting(app: AppHandle, enabled: bool) -> Result<(), String> {
    let mut settings = settings::get_settings(&app);
    settings.voiceink_sync.enabled = enabled;
    settings::write_settings(&app, settings);
    sync::emit_settings_changed(&app);
    Ok(())
}

/// Sets the sync folder; `None` or blank goes back to the default place.
/// Everything is imported again from the new folder.
#[tauri::command]
#[specta::specta]
pub fn change_voiceink_sync_folder_setting(
    app: AppHandle,
    folder: Option<String>,
) -> Result<(), String> {
    let mut settings = settings::get_settings(&app);
    settings.voiceink_sync.folder = folder
        .map(|folder| folder.trim().to_string())
        .filter(|folder| !folder.is_empty());
    settings.voiceink_sync.revisions.clear();
    settings.voiceink_sync.last_error = None;
    settings::write_settings(&app, settings);
    sync::emit_settings_changed(&app);
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn change_voiceink_sync_api_keys_setting(app: AppHandle, enabled: bool) -> Result<(), String> {
    let mut settings = settings::get_settings(&app);
    settings.voiceink_sync.import_api_keys = enabled;
    if enabled {
        // Have the next import take the keys even if their file is unchanged.
        settings.voiceink_sync.revisions.remove("apiKeys");
    }
    settings::write_settings(&app, settings);
    sync::emit_settings_changed(&app);
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn get_voiceink_sync_status(app: AppHandle) -> Result<VoiceInkSyncStatus, String> {
    Ok(sync::status(&app))
}

/// Imports everything from the sync folder now, changed or not.
#[tauri::command]
#[specta::specta]
pub async fn voiceink_sync_now(app: AppHandle) -> Result<VoiceInkSyncReport, String> {
    tauri::async_runtime::spawn_blocking(move || sync::sync(&app, true))
        .await
        .map_err(|error| format!("The import did not finish: {error}"))?
}

#[tauri::command]
#[specta::specta]
pub fn change_dictation_modes_enabled_setting(app: AppHandle, enabled: bool) -> Result<(), String> {
    let mut settings = settings::get_settings(&app);
    settings.dictation_modes_enabled = enabled;
    settings::write_settings(&app, settings);
    Ok(())
}

/// Replaces the whole list of modes.
#[tauri::command]
#[specta::specta]
pub fn update_dictation_modes(app: AppHandle, modes: Vec<DictationMode>) -> Result<(), String> {
    let mut settings = settings::get_settings(&app);
    settings.dictation_modes = normalize_dictation_modes(modes);
    settings::write_settings(&app, settings);
    Ok(())
}

/// The application the last dictation was started in, as modes see it
/// (e.g. "chrome.exe"). `None` before the first dictation and on platforms
/// where the foreground application is not read.
#[tauri::command]
#[specta::specta]
pub fn get_last_dictation_app() -> Result<Option<String>, String> {
    Ok(super::modes::dictation_app())
}

/// Tidies modes before they are stored: ids for new ones, blank choices as
/// "use the global one", and at most one default mode (the first marked).
fn normalize_dictation_modes(modes: Vec<DictationMode>) -> Vec<DictationMode> {
    let now = chrono::Utc::now().timestamp_millis();
    let blank_as_none = |value: Option<String>| {
        value
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
    };
    let mut has_default = false;
    modes
        .into_iter()
        .enumerate()
        .map(|(index, mut mode)| {
            if mode.id.trim().is_empty() {
                mode.id = format!("mode_{now}_{index}");
            }
            mode.name = mode.name.trim().to_string();
            mode.apps = mode
                .apps
                .iter()
                .map(|app| app.trim().to_string())
                .filter(|app| !app.is_empty())
                .collect();
            mode.prompt_id = blank_as_none(mode.prompt_id);
            mode.provider_id = blank_as_none(mode.provider_id);
            mode.model = blank_as_none(mode.model);
            mode.is_default = mode.is_default && !has_default;
            has_default |= mode.is_default;
            mode
        })
        .collect()
}

fn normalize_word_replacements(replacements: Vec<WordReplacement>) -> Vec<WordReplacement> {
    let now = chrono::Utc::now().timestamp_millis();
    replacements
        .into_iter()
        .enumerate()
        .filter_map(|(index, mut entry)| {
            let variants = super::replacements::parse_variants(&entry.original);
            if variants.is_empty() {
                return None;
            }
            entry.original = variants.join(", ");
            if entry.id.trim().is_empty() {
                entry.id = format!("replacement_{now}_{index}");
            }
            Some(entry)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, original: &str) -> WordReplacement {
        WordReplacement {
            id: id.to_string(),
            original: original.to_string(),
            replacement: "x".to_string(),
            synced: false,
        }
    }

    #[test]
    fn saved_modes_are_tidied() {
        let mode = |id: &str, is_default: bool| DictationMode {
            id: id.to_string(),
            name: " Mail ".to_string(),
            enabled: true,
            is_default,
            apps: vec![" outlook.exe ".to_string(), "  ".to_string()],
            mac_apps: Vec::new(),
            ai_enhancement_enabled: true,
            prompt_id: Some("  ".to_string()),
            provider_id: Some(" groq ".to_string()),
            model: None,
            synced: false,
        };

        let saved = normalize_dictation_modes(vec![mode("", true), mode("b", true)]);

        assert!(saved[0].id.starts_with("mode_"));
        assert_eq!(saved[0].name, "Mail");
        assert_eq!(saved[0].apps, vec!["outlook.exe"]);
        assert_eq!(saved[0].prompt_id, None);
        assert_eq!(saved[0].provider_id.as_deref(), Some("groq"));
        // Only one mode can be the default.
        assert!(saved[0].is_default);
        assert!(!saved[1].is_default);
    }

    #[test]
    fn saved_replacements_are_tidied() {
        let saved = normalize_word_replacements(vec![
            entry("a", " one ,, two "),
            entry("b", " , "),
            entry("", "three"),
        ]);
        assert_eq!(saved.len(), 2);
        assert_eq!(saved[0].id, "a");
        assert_eq!(saved[0].original, "one, two");
        assert!(saved[1].id.starts_with("replacement_"));
        assert_eq!(saved[1].original, "three");
    }
}
