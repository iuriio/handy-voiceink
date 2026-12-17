//! Per-app modes: which prompt, provider and model a dictation is
//! post-processed with depends on the application it was dictated into.
//!
//! The counterpart of VoiceInk's modes. A mode lists applications; the first
//! enabled mode that lists the foreground application applies, else the
//! default mode, else the global post-processing settings. Applications are
//! told apart by process name, read when the recording starts (Windows only;
//! elsewhere only a default mode can apply). VoiceInk's website rules are not
//! supported.

use crate::settings::{AppSettings, DictationMode};
use std::sync::Mutex;

/// The application the current or last dictation was started in.
static DICTATION_APP: Mutex<Option<String>> = Mutex::new(None);

/// Records the foreground application; called when a recording starts.
pub fn remember_dictation_app() {
    let app = foreground_process_name();
    *DICTATION_APP
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = app;
}

pub fn dictation_app() -> Option<String> {
    DICTATION_APP
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
}

/// The file name of the process that owns the foreground window, e.g.
/// "chrome.exe".
#[cfg(target_os = "windows")]
pub fn foreground_process_name() -> Option<String> {
    use windows::core::PWSTR;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

    // SAFETY: the window handle is checked before use, the buffer outlives
    // the call that fills it, and the process handle is closed before
    // returning.
    let path = unsafe {
        let window = GetForegroundWindow();
        if window.is_invalid() {
            return None;
        }
        let mut process_id = 0u32;
        if GetWindowThreadProcessId(window, Some(&mut process_id)) == 0 {
            return None;
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process_id).ok()?;
        let mut buffer = [0u16; 1024];
        let mut length = buffer.len() as u32;
        let queried = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut length,
        );
        let _ = CloseHandle(process);
        queried.ok()?;
        String::from_utf16_lossy(&buffer[..length as usize])
    };
    path.rsplit(['\\', '/'])
        .next()
        .map(str::to_string)
        .filter(|name| !name.is_empty())
}

#[cfg(not(target_os = "windows"))]
pub fn foreground_process_name() -> Option<String> {
    None
}

/// An application name as modes compare it: the file name without folder or
/// ".exe", lowercased. "C:\Apps\Chrome.EXE" and "chrome" are the same.
pub fn normalize_app_name(name: &str) -> String {
    let file_name = name.trim().rsplit(['\\', '/']).next().unwrap_or_default();
    let lowercased = file_name.to_lowercase();
    lowercased
        .strip_suffix(".exe")
        .unwrap_or(&lowercased)
        .to_string()
}

/// Windows process names of applications VoiceInk knows by macOS bundle id,
/// so a mode synced from a Mac applies to the same application on a PC.
fn windows_names_for_bundle(bundle_id: &str) -> &'static [&'static str] {
    match bundle_id.to_lowercase().as_str() {
        "com.google.chrome" => &["chrome"],
        "com.microsoft.edgemac" => &["msedge"],
        "org.mozilla.firefox" => &["firefox"],
        "com.brave.browser" => &["brave"],
        "company.thebrowser.browser" => &["arc"],
        "com.microsoft.vscode" => &["code"],
        "com.todesktop.230313mzl4w4u92" => &["cursor"],
        "com.tinyspeck.slackmacgap" => &["slack"],
        "com.microsoft.teams2" | "com.microsoft.teams" => &["ms-teams", "teams"],
        "com.hnc.discord" => &["discord"],
        "com.microsoft.word" => &["winword"],
        "com.microsoft.excel" => &["excel"],
        "com.microsoft.powerpoint" => &["powerpnt"],
        "com.microsoft.outlook" => &["outlook", "olk"],
        "com.microsoft.onenote.mac" => &["onenote"],
        "notion.id" => &["notion"],
        "md.obsidian" => &["obsidian"],
        "com.openai.chat" => &["chatgpt"],
        "com.anthropic.claudefordesktop" => &["claude"],
        "ru.keepcoder.telegram" => &["telegram"],
        "net.whatsapp.whatsapp" => &["whatsapp", "whatsapp.root"],
        "us.zoom.xos" => &["zoom"],
        "com.figma.desktop" => &["figma"],
        "com.linear" => &["linear"],
        "com.spotify.client" => &["spotify"],
        "com.apple.terminal" | "com.googlecode.iterm2" => &["windowsterminal", "wt"],
        _ => &[],
    }
}

fn mode_lists_app(mode: &DictationMode, app: &str) -> bool {
    let app = normalize_app_name(app);
    if app.is_empty() {
        return false;
    }
    mode.apps.iter().any(|listed| normalize_app_name(listed) == app)
        || mode.mac_apps.iter().any(|mac_app| {
            windows_names_for_bundle(&mac_app.bundle_id).contains(&app.as_str())
                // Many applications are simply named after themselves.
                || mac_app.name.to_lowercase().replace(' ', "") == app
        })
}

/// The mode for a dictation started in `app`: the first enabled mode that
/// lists it, else the enabled default mode. `None` when modes are off or
/// nothing applies, and the global settings are used.
pub fn resolve_mode<'a>(settings: &'a AppSettings, app: Option<&str>) -> Option<&'a DictationMode> {
    if !settings.dictation_modes_enabled {
        return None;
    }
    let enabled = || settings.dictation_modes.iter().filter(|mode| mode.enabled);
    app.and_then(|app| enabled().find(|mode| mode_lists_app(mode, app)))
        .or_else(|| enabled().find(|mode| mode.is_default))
}

/// `settings` with the mode's prompt, provider and model in place of the
/// global choices. A choice the mode leaves open, or one that no longer
/// exists, keeps the global one.
pub fn settings_for_mode(settings: &AppSettings, mode: &DictationMode) -> AppSettings {
    let mut effective = settings.clone();

    if let Some(prompt_id) = mode.prompt_id.as_ref().filter(|id| {
        settings
            .post_process_prompts
            .iter()
            .any(|prompt| &prompt.id == *id)
    }) {
        effective.post_process_selected_prompt_id = Some(prompt_id.clone());
    }

    if let Some(provider_id) = mode.provider_id.as_ref().filter(|id| {
        settings
            .post_process_providers
            .iter()
            .any(|provider| &provider.id == *id)
    }) {
        effective.post_process_provider_id = provider_id.clone();
        if let Some(model) = mode
            .model
            .as_deref()
            .map(str::trim)
            .filter(|model| !model.is_empty())
        {
            effective
                .post_process_models
                .insert(provider_id.clone(), model.to_string());
        }
    }

    effective
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{get_default_settings, LLMPrompt, MacApp};

    fn mode(id: &str, apps: &[&str]) -> DictationMode {
        DictationMode {
            id: id.to_string(),
            name: id.to_string(),
            enabled: true,
            is_default: false,
            apps: apps.iter().map(|app| app.to_string()).collect(),
            mac_apps: Vec::new(),
            ai_enhancement_enabled: true,
            prompt_id: None,
            provider_id: None,
            model: None,
            synced: false,
        }
    }

    fn settings_with(modes: Vec<DictationMode>) -> AppSettings {
        let mut settings = get_default_settings();
        settings.dictation_modes_enabled = true;
        settings.dictation_modes = modes;
        settings
    }

    fn resolved(settings: &AppSettings, app: Option<&str>) -> Option<String> {
        resolve_mode(settings, app).map(|mode| mode.id.clone())
    }

    #[test]
    fn app_names_are_compared_without_folder_case_or_extension() {
        assert_eq!(normalize_app_name(r"C:\Apps\Chrome.EXE"), "chrome");
        assert_eq!(normalize_app_name(" chrome "), "chrome");
        assert_eq!(normalize_app_name("/usr/bin/Code"), "code");
        assert_eq!(normalize_app_name("ms-teams.exe"), "ms-teams");
    }

    #[test]
    fn the_mode_that_lists_the_app_applies() {
        let settings = settings_with(vec![
            mode("mail", &["outlook.exe", "thunderbird"]),
            mode("code", &["Code.exe"]),
        ]);
        assert_eq!(resolved(&settings, Some("OUTLOOK.EXE")).as_deref(), Some("mail"));
        assert_eq!(resolved(&settings, Some("code.exe")).as_deref(), Some("code"));
        assert_eq!(resolved(&settings, Some("notepad.exe")), None);
        assert_eq!(resolved(&settings, None), None);
    }

    #[test]
    fn the_default_mode_applies_when_no_mode_lists_the_app() {
        let mut fallback = mode("fallback", &[]);
        fallback.is_default = true;
        let settings = settings_with(vec![fallback, mode("code", &["code"])]);
        assert_eq!(resolved(&settings, Some("code.exe")).as_deref(), Some("code"));
        assert_eq!(
            resolved(&settings, Some("notepad.exe")).as_deref(),
            Some("fallback")
        );
        assert_eq!(resolved(&settings, None).as_deref(), Some("fallback"));
    }

    #[test]
    fn disabled_modes_and_the_main_switch_are_respected() {
        let mut off = mode("off", &["code"]);
        off.enabled = false;
        let mut settings = settings_with(vec![off, mode("on", &["code"])]);
        assert_eq!(resolved(&settings, Some("code.exe")).as_deref(), Some("on"));

        settings.dictation_modes_enabled = false;
        assert_eq!(resolved(&settings, Some("code.exe")), None);
    }

    #[test]
    fn a_synced_mode_applies_to_the_same_app_on_windows() {
        let mut synced = mode("chat", &[]);
        synced.mac_apps = vec![
            MacApp {
                bundle_id: "com.tinyspeck.slackmacgap".to_string(),
                name: "Slack".to_string(),
            },
            MacApp {
                bundle_id: "com.example.unknown".to_string(),
                name: "Some Editor".to_string(),
            },
        ];
        let settings = settings_with(vec![synced]);
        assert_eq!(resolved(&settings, Some("slack.exe")).as_deref(), Some("chat"));
        // Not in the table: the application's own name is tried.
        assert_eq!(
            resolved(&settings, Some("SomeEditor.exe")).as_deref(),
            Some("chat")
        );
        assert_eq!(resolved(&settings, Some("chrome.exe")), None);
    }

    #[test]
    fn a_mode_overrides_prompt_provider_and_model() {
        let mut settings = get_default_settings();
        settings.post_process_provider_id = "groq".to_string();
        settings.post_process_prompts.push(LLMPrompt {
            id: "email".to_string(),
            name: "Email".to_string(),
            prompt: "Write as an email.".to_string(),
            use_system_instructions: true,
            synced: false,
        });
        let global_prompt = settings.post_process_selected_prompt_id.clone();
        let mut email = mode("mail", &["outlook"]);
        email.prompt_id = Some("email".to_string());
        email.provider_id = Some("openai".to_string());
        email.model = Some(" example-model ".to_string());

        let effective = settings_for_mode(&settings, &email);

        assert_eq!(
            effective.post_process_selected_prompt_id.as_deref(),
            Some("email")
        );
        assert_eq!(effective.post_process_provider_id, "openai");
        assert_eq!(
            effective.post_process_models.get("openai").map(String::as_str),
            Some("example-model")
        );
        // The stored settings are untouched.
        assert_eq!(settings.post_process_provider_id, "groq");
        assert_eq!(settings.post_process_selected_prompt_id, global_prompt);
    }

    #[test]
    fn choices_a_mode_leaves_open_or_that_are_gone_stay_global() {
        let settings = get_default_settings();
        let mut stale = mode("stale", &[]);
        stale.prompt_id = Some("deleted-prompt".to_string());
        stale.provider_id = Some("no-such-provider".to_string());
        stale.model = Some("model".to_string());

        for candidate in [mode("open", &[]), stale] {
            let effective = settings_for_mode(&settings, &candidate);
            assert_eq!(
                effective.post_process_selected_prompt_id,
                settings.post_process_selected_prompt_id
            );
            assert_eq!(
                effective.post_process_provider_id,
                settings.post_process_provider_id
            );
            assert_eq!(effective.post_process_models, settings.post_process_models);
        }
    }
}
