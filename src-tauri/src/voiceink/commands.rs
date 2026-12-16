//! Tauri commands for the settings this fork adds.

use crate::settings::{self, WordReplacement, POST_PROCESS_TIMEOUT_SECS};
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
