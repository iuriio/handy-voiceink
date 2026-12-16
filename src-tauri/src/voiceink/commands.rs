//! Tauri commands for the settings this fork adds.

use crate::settings::{self, POST_PROCESS_TIMEOUT_SECS};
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
