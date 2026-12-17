//! Read-only import of VoiceInk's settings from its iCloud Drive sync folder.
//!
//! VoiceInk on a Mac keeps prompts, dictionary, provider choice, API keys and
//! modes
//! in `iCloud Drive/VoiceInk/Sync`. iCloud for Windows mirrors that folder to
//! the PC, where this module reads it: when the files change, and on request.
//! Nothing is ever written to the folder.

pub mod format;
pub mod import;

use crate::settings::{self, AppSettings};
use format::{Envelope, Section};
use log::{info, warn};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};
use tauri::{AppHandle, Emitter, Manager};

/// How often the folder is checked for changed files.
const POLL_INTERVAL: Duration = Duration::from_secs(5);

/// The sync choices and bookkeeping kept in the settings store.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct VoiceInkSyncSettings {
    #[serde(default)]
    pub enabled: bool,
    /// The folder with VoiceInk's sync files. `None` means the usual place
    /// of iCloud Drive on this platform.
    #[serde(default)]
    pub folder: Option<String>,
    #[serde(default = "default_import_api_keys")]
    pub import_api_keys: bool,
    /// Revision of each section as last imported; a section whose file still
    /// has it is left alone, so changes made here survive until VoiceInk
    /// uploads that section again.
    #[serde(default)]
    pub revisions: HashMap<String, String>,
    /// Custom words the last import added, taken out again when VoiceInk
    /// drops them.
    #[serde(default)]
    pub imported_words: Vec<String>,
    /// When something was last imported (RFC 3339) and from which device.
    #[serde(default)]
    pub last_sync: Option<String>,
    #[serde(default)]
    pub last_source: Option<String>,
    #[serde(default)]
    pub last_error: Option<String>,
}

fn default_import_api_keys() -> bool {
    true
}

impl Default for VoiceInkSyncSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            folder: None,
            import_api_keys: default_import_api_keys(),
            revisions: HashMap::new(),
            imported_words: Vec::new(),
            last_sync: None,
            last_source: None,
            last_error: None,
        }
    }
}

/// What one import did, for the settings page.
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq, Type)]
pub struct VoiceInkSyncReport {
    /// Sections applied this time.
    pub sections: Vec<String>,
    pub prompts: u32,
    pub words: u32,
    pub replacements: u32,
    pub api_keys: u32,
    pub modes: u32,
    /// The post-processing provider selected to follow VoiceInk's choice.
    pub provider: Option<String>,
    /// Sections that could not be read, as "section: reason".
    pub problems: Vec<String>,
}

/// Where the sync folder is and whether it is there, for the settings page.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct VoiceInkSyncStatus {
    /// The folder in use: the chosen one or the default, down to the
    /// directory that holds the files.
    pub folder: Option<String>,
    pub folder_found: bool,
    pub default_folder: Option<String>,
}

/// Where iCloud Drive keeps VoiceInk's sync folder under `home`: iCloud for
/// Windows mirrors the drive to `iCloudDrive`, macOS has it in the Library.
/// `None` on platforms without iCloud Drive, where the folder must be chosen.
pub fn default_folder(home: &Path) -> Option<PathBuf> {
    let icloud_drive = if cfg!(target_os = "windows") {
        home.join("iCloudDrive")
    } else if cfg!(target_os = "macos") {
        home.join("Library")
            .join("Mobile Documents")
            .join("com~apple~CloudDocs")
    } else {
        return None;
    };
    Some(icloud_drive.join("VoiceInk").join("Sync"))
}

/// The directory that holds the section files: `chosen` itself, or the
/// `Sync` / `VoiceInk/Sync` folder inside it, so choosing iCloud Drive or its
/// VoiceInk folder works as well.
pub fn locate_sync_folder(chosen: &Path) -> PathBuf {
    [
        chosen.to_path_buf(),
        chosen.join("Sync"),
        chosen.join("VoiceInk").join("Sync"),
    ]
    .into_iter()
    .find(|candidate| {
        Section::ALL
            .iter()
            .any(|section| candidate.join(section.file_name()).is_file())
    })
    .unwrap_or_else(|| chosen.to_path_buf())
}

/// The folder to read for these settings, if one is set or known.
pub fn sync_folder(sync: &VoiceInkSyncSettings, home: Option<&Path>) -> Option<PathBuf> {
    let chosen = sync
        .folder
        .as_deref()
        .map(str::trim)
        .filter(|folder| !folder.is_empty())
        .map(PathBuf::from)
        .or_else(|| home.and_then(default_folder))?;
    Some(locate_sync_folder(&chosen))
}

/// The section files as found in the folder. A file that is not there has no
/// entry; one that cannot be read has the reason.
pub type FolderContents = HashMap<Section, Result<Envelope, String>>;

pub fn read_folder(folder: &Path) -> FolderContents {
    Section::ALL
        .into_iter()
        .filter_map(|section| {
            let path = folder.join(section.file_name());
            match std::fs::read(&path) {
                Ok(bytes) => Some((section, format::parse_envelope(&bytes))),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
                Err(error) => Some((section, Err(format!("cannot read the file ({error})")))),
            }
        })
        .collect()
}

/// Modification time and size of every section file: cheap to take, and
/// different whenever iCloud delivers a new version.
type Fingerprint = Vec<Option<(SystemTime, u64)>>;

fn fingerprint(folder: &Path) -> Fingerprint {
    Section::ALL
        .iter()
        .map(|section| {
            let metadata = std::fs::metadata(folder.join(section.file_name())).ok()?;
            Some((metadata.modified().ok()?, metadata.len()))
        })
        .collect()
}

/// Applies the folder's sections to `settings`. A section whose revision was
/// already imported is skipped unless `force`. API keys are only taken when
/// the user allows it.
pub fn apply_contents(
    settings: &mut AppSettings,
    contents: &FolderContents,
    force: bool,
) -> VoiceInkSyncReport {
    let mut report = VoiceInkSyncReport::default();
    let mut source = None;

    // The preferences say which custom provider an API key belongs to, so
    // they are parsed even when only the keys changed.
    let preferences = match contents.get(&Section::Preferences) {
        Some(Ok(envelope)) => match format::parse_preferences(&envelope.payload) {
            Ok(preferences) => Some(preferences),
            Err(problem) => {
                report
                    .problems
                    .push(format!("{}: {problem}", Section::Preferences.name()));
                None
            }
        },
        _ => None,
    };

    for section in Section::ALL {
        let envelope = match contents.get(&section) {
            Some(Ok(envelope)) => envelope,
            Some(Err(problem)) => {
                report
                    .problems
                    .push(format!("{}: {problem}", section.name()));
                continue;
            }
            None => continue,
        };
        if section == Section::ApiKeys && !settings.voiceink_sync.import_api_keys {
            continue;
        }
        let already_imported =
            settings.voiceink_sync.revisions.get(section.name()) == Some(&envelope.revision);
        if already_imported && !force {
            continue;
        }

        let applied = match section {
            Section::Prompts => format::parse_prompts(&envelope.payload).map(|prompts| {
                report.prompts = import::apply_prompts(settings, &prompts) as u32;
            }),
            Section::Dictionary => {
                format::parse_dictionary(&envelope.payload).map(|dictionary| {
                    let (words, replacements) = import::apply_dictionary(settings, &dictionary);
                    report.words = words as u32;
                    report.replacements = replacements as u32;
                })
            }
            Section::Preferences => match &preferences {
                Some(preferences) => {
                    report.provider = import::apply_preferences(settings, preferences);
                    Ok(())
                }
                // Already reported above.
                None => continue,
            },
            Section::Modes => format::parse_modes(&envelope.payload).map(|modes| {
                report.modes = import::apply_modes(settings, &modes) as u32;
            }),
            Section::ApiKeys => format::parse_api_keys(&envelope.payload).map(|keys| {
                let custom_provider = preferences
                    .as_ref()
                    .and_then(import::custom_endpoint)
                    .and_then(|endpoint| endpoint.provider_id);
                report.api_keys =
                    import::apply_api_keys(settings, &keys, custom_provider.as_deref()) as u32;
            }),
        };

        match applied {
            Ok(()) => {
                settings
                    .voiceink_sync
                    .revisions
                    .insert(section.name().to_string(), envelope.revision.clone());
                report.sections.push(section.name().to_string());
                if !envelope.device_name.is_empty() {
                    source = Some(envelope.device_name.clone());
                }
            }
            Err(problem) => report
                .problems
                .push(format!("{}: {problem}", section.name())),
        }
    }

    if !report.sections.is_empty() {
        settings.voiceink_sync.last_sync = Some(chrono::Utc::now().to_rfc3339());
        if source.is_some() {
            settings.voiceink_sync.last_source = source;
        }
    }
    settings.voiceink_sync.last_error = if report.problems.is_empty() {
        None
    } else {
        Some(report.problems.join("; "))
    };
    report
}

fn home_dir(app: &AppHandle) -> Option<PathBuf> {
    app.path().home_dir().ok()
}

pub fn status(app: &AppHandle) -> VoiceInkSyncStatus {
    let home = home_dir(app);
    let folder = sync_folder(&settings::get_settings(app).voiceink_sync, home.as_deref());
    VoiceInkSyncStatus {
        folder_found: folder.as_deref().is_some_and(Path::is_dir),
        folder: folder.map(|folder| folder.to_string_lossy().into_owned()),
        default_folder: home
            .as_deref()
            .and_then(default_folder)
            .map(|folder| folder.to_string_lossy().into_owned()),
    }
}

/// Tells the settings window to reload.
pub fn emit_settings_changed(app: &AppHandle) {
    let _ = app.emit(
        "settings-changed",
        serde_json::json!({ "setting": "voiceink_sync" }),
    );
}

fn record_error(app: &AppHandle, error: &str) {
    let mut settings = settings::get_settings(app);
    if settings.voiceink_sync.last_error.as_deref() != Some(error) {
        settings.voiceink_sync.last_error = Some(error.to_string());
        settings::write_settings(app, settings);
        emit_settings_changed(app);
    }
}

/// One import at a time: the watcher and "Sync now" may overlap.
static IMPORTING: Mutex<()> = Mutex::new(());

/// Reads the sync folder and applies it. `force` imports every section again
/// even when its revision was already imported.
pub fn sync(app: &AppHandle, force: bool) -> Result<VoiceInkSyncReport, String> {
    let _importing = IMPORTING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());

    let folder = sync_folder(
        &settings::get_settings(app).voiceink_sync,
        home_dir(app).as_deref(),
    );
    let folder = match folder {
        Some(folder) if folder.is_dir() => folder,
        Some(folder) => {
            let error = format!("Sync folder not found: {}", folder.display());
            record_error(app, &error);
            return Err(error);
        }
        None => {
            let error = "No sync folder is set".to_string();
            record_error(app, &error);
            return Err(error);
        }
    };

    // Reading may wait on iCloud to download a file, so it happens before the
    // settings are loaded: the read-change-write below stays short.
    let contents = read_folder(&folder);
    if contents.is_empty() {
        let error = format!("No VoiceInk sync files in {}", folder.display());
        record_error(app, &error);
        return Err(error);
    }

    let before = settings::get_settings(app);
    let mut after = before.clone();
    let report = apply_contents(&mut after, &contents, force);
    if !report.sections.is_empty() || after.voiceink_sync != before.voiceink_sync {
        settings::write_settings(app, after);
        emit_settings_changed(app);
    }

    if !report.sections.is_empty() {
        // Counts only: the sections hold prompts and API keys.
        info!(
            "VoiceInk sync imported {:?}: {} prompts, {} words, {} replacements, {} API keys, {} modes",
            report.sections,
            report.prompts,
            report.words,
            report.replacements,
            report.api_keys,
            report.modes
        );
    }
    for problem in &report.problems {
        warn!("VoiceInk sync skipped a section: {problem}");
    }
    Ok(report)
}

/// Starts the background check that imports whenever the files change.
pub fn start_watcher(app: AppHandle) {
    let spawned = std::thread::Builder::new()
        .name("voiceink-sync".to_string())
        .spawn(move || {
            let mut seen: Option<(PathBuf, Fingerprint)> = None;
            loop {
                std::thread::sleep(POLL_INTERVAL);
                let sync_settings = settings::get_settings(&app).voiceink_sync;
                if !sync_settings.enabled {
                    seen = None;
                    continue;
                }
                let Some(folder) = sync_folder(&sync_settings, home_dir(&app).as_deref()) else {
                    continue;
                };
                let current = (folder.clone(), fingerprint(&folder));
                if seen.as_ref() == Some(&current) {
                    continue;
                }
                // Errors are recorded in the settings by `sync`.
                let _ = sync(&app, false);
                seen = Some(current);
            }
        });
    if let Err(error) = spawned {
        warn!("Could not start the VoiceInk sync watcher: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::format::fixtures::*;
    use super::*;
    use crate::settings::get_default_settings;

    fn write_fixture_folder(folder: &Path, revision: &str) {
        std::fs::write(
            folder.join("prompts.json"),
            envelope(revision, &prompts_payload()),
        )
        .unwrap();
        std::fs::write(
            folder.join("dictionary.json"),
            envelope(revision, &dictionary_payload()),
        )
        .unwrap();
        std::fs::write(
            folder.join("preferences.json"),
            envelope(revision, &preferences_payload()),
        )
        .unwrap();
        std::fs::write(
            folder.join("apiKeys.json"),
            envelope(revision, &api_keys_payload()),
        )
        .unwrap();
        std::fs::write(
            folder.join("modes.json"),
            envelope(revision, &modes_payload()),
        )
        .unwrap();
    }

    #[test]
    fn a_whole_folder_is_imported() {
        let folder = tempfile::tempdir().unwrap();
        write_fixture_folder(folder.path(), "rev-1");
        // Sections this fork does not read are ignored.
        std::fs::write(folder.path().join("general.json"), b"not json").unwrap();
        let mut settings = get_default_settings();
        settings.post_process_provider_id = "openai".to_string();

        let report = apply_contents(&mut settings, &read_folder(folder.path()), false);

        assert_eq!(
            report,
            VoiceInkSyncReport {
                sections: vec![
                    "prompts".to_string(),
                    "dictionary".to_string(),
                    "preferences".to_string(),
                    "apiKeys".to_string(),
                    "modes".to_string(),
                ],
                prompts: 2,
                words: 2,
                replacements: 2,
                api_keys: 2,
                modes: 2,
                provider: Some("groq".to_string()),
                problems: Vec::new(),
            }
        );
        assert_eq!(settings.post_process_provider_id, "groq");
        assert_eq!(
            settings.post_process_api_keys.get("groq").map(String::as_str),
            Some(FAKE_GROQ_KEY)
        );
        assert_eq!(
            settings.post_process_api_keys.get("custom").map(String::as_str),
            Some(FAKE_CUSTOM_KEY)
        );
        assert_eq!(settings.voiceink_sync.revisions.len(), 5);
        assert_eq!(settings.dictation_modes.len(), 2);
        assert_eq!(
            settings.voiceink_sync.last_source.as_deref(),
            Some("Test Mac")
        );
        assert!(settings.voiceink_sync.last_sync.is_some());
        assert_eq!(settings.voiceink_sync.last_error, None);
    }

    #[test]
    fn an_imported_revision_is_skipped_until_it_changes_or_is_forced() {
        let folder = tempfile::tempdir().unwrap();
        write_fixture_folder(folder.path(), "rev-1");
        let mut settings = get_default_settings();
        apply_contents(&mut settings, &read_folder(folder.path()), false);

        // The user picks another provider here; the same files leave it be.
        settings.post_process_provider_id = "openai".to_string();
        let again = apply_contents(&mut settings, &read_folder(folder.path()), false);
        assert!(again.sections.is_empty());
        assert_eq!(settings.post_process_provider_id, "openai");

        // VoiceInk uploads the preferences again.
        std::fs::write(
            folder.path().join("preferences.json"),
            envelope("rev-2", &preferences_payload()),
        )
        .unwrap();
        let changed = apply_contents(&mut settings, &read_folder(folder.path()), false);
        assert_eq!(changed.sections, vec!["preferences"]);
        assert_eq!(settings.post_process_provider_id, "groq");

        settings.post_process_provider_id = "openai".to_string();
        let forced = apply_contents(&mut settings, &read_folder(folder.path()), true);
        assert_eq!(forced.sections.len(), 5);
        assert_eq!(settings.post_process_provider_id, "groq");
    }

    #[test]
    fn api_keys_stay_out_when_the_user_says_so() {
        let folder = tempfile::tempdir().unwrap();
        write_fixture_folder(folder.path(), "rev-1");
        let mut settings = get_default_settings();
        settings.voiceink_sync.import_api_keys = false;
        let key_before = settings.post_process_api_keys.get("groq").cloned();

        let report = apply_contents(&mut settings, &read_folder(folder.path()), true);

        assert_eq!(report.api_keys, 0);
        assert!(!report.sections.contains(&"apiKeys".to_string()));
        assert_eq!(
            settings.post_process_api_keys.get("groq").cloned(),
            key_before
        );
    }

    #[test]
    fn a_broken_file_is_reported_and_the_rest_still_imported() {
        let folder = tempfile::tempdir().unwrap();
        write_fixture_folder(folder.path(), "rev-1");
        std::fs::write(folder.path().join("prompts.json"), b"{ half a file").unwrap();
        std::fs::write(
            folder.path().join("apiKeys.json"),
            envelope("rev-1", b"encrypted-by-an-older-build"),
        )
        .unwrap();
        let mut settings = get_default_settings();

        let report = apply_contents(&mut settings, &read_folder(folder.path()), false);

        assert_eq!(report.sections, vec!["dictionary", "preferences", "modes"]);
        assert_eq!(report.problems.len(), 2);
        assert!(report.problems[0].starts_with("prompts: "));
        assert!(report.problems[1].starts_with("apiKeys: "));
        assert!(settings.voiceink_sync.last_error.is_some());
        // Not marked as imported, so they are tried again next time.
        assert!(!settings.voiceink_sync.revisions.contains_key("prompts"));
        assert!(!settings.voiceink_sync.revisions.contains_key("apiKeys"));
    }

    #[test]
    fn an_empty_folder_has_no_contents() {
        let folder = tempfile::tempdir().unwrap();
        assert!(read_folder(folder.path()).is_empty());
    }

    #[test]
    fn the_sync_folder_is_found_inside_the_chosen_one() {
        let icloud_drive = tempfile::tempdir().unwrap();
        let sync = icloud_drive.path().join("VoiceInk").join("Sync");
        std::fs::create_dir_all(&sync).unwrap();
        write_fixture_folder(&sync, "rev-1");

        assert_eq!(locate_sync_folder(icloud_drive.path()), sync);
        assert_eq!(
            locate_sync_folder(&icloud_drive.path().join("VoiceInk")),
            sync
        );
        assert_eq!(locate_sync_folder(&sync), sync);
        // Nothing to find: the choice is kept as it is.
        let elsewhere = icloud_drive.path().join("elsewhere");
        assert_eq!(locate_sync_folder(&elsewhere), elsewhere);
    }

    #[test]
    fn a_chosen_folder_wins_over_the_default_one() {
        let home = Path::new("/home/someone");
        let mut sync = VoiceInkSyncSettings::default();
        assert_eq!(sync_folder(&sync, Some(home)), default_folder(home));

        sync.folder = Some("  /data/voiceink  ".to_string());
        assert_eq!(
            sync_folder(&sync, Some(home)),
            Some(PathBuf::from("/data/voiceink"))
        );
        sync.folder = Some("   ".to_string());
        assert_eq!(sync_folder(&sync, Some(home)), default_folder(home));
        assert_eq!(sync_folder(&sync, None), None);
    }

    #[test]
    fn stored_settings_without_the_sync_fields_get_the_defaults() {
        let sync: VoiceInkSyncSettings = serde_json::from_str("{}").unwrap();
        assert_eq!(sync, VoiceInkSyncSettings::default());
        assert!(sync.import_api_keys);
        assert!(!sync.enabled);
    }
}
