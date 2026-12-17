//! The files VoiceInk writes to its iCloud Drive sync folder.
//!
//! One file per section (`prompts.json`, `dictionary.json`, ...). Each is a
//! JSON envelope whose `payload` is base64: a VoiceInk backup document (JSON)
//! for most sections, an XML property list of app preferences for
//! `preferences`, and a JSON object of API keys for `apiKeys`.
//!
//! Errors never quote file contents, since the files may hold API keys.

use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap};

/// The envelope format this reader understands.
pub const SUPPORTED_FORMAT: u32 = 1;

/// The sections this fork imports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Section {
    Prompts,
    Dictionary,
    Preferences,
    ApiKeys,
    Modes,
}

impl Section {
    /// In the order they are applied: modes last, since they refer to
    /// prompts and providers.
    pub const ALL: [Section; 5] = [
        Section::Prompts,
        Section::Dictionary,
        Section::Preferences,
        Section::ApiKeys,
        Section::Modes,
    ];

    /// VoiceInk's name for the section, also the file's base name.
    pub fn name(self) -> &'static str {
        match self {
            Section::Prompts => "prompts",
            Section::Dictionary => "dictionary",
            Section::Preferences => "preferences",
            Section::ApiKeys => "apiKeys",
            Section::Modes => "modes",
        }
    }

    pub fn file_name(self) -> String {
        format!("{}.json", self.name())
    }
}

/// A section file with its payload decoded.
#[derive(Clone, PartialEq, Eq)]
pub struct Envelope {
    /// Changes whenever a device uploads the section again.
    pub revision: String,
    pub device_name: String,
    pub payload: Vec<u8>,
}

// Not derived: a payload may be the API key list.
impl std::fmt::Debug for Envelope {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Envelope")
            .field("revision", &self.revision)
            .field("device_name", &self.device_name)
            .field("payload", &format_args!("{} bytes", self.payload.len()))
            .finish()
    }
}

#[derive(Deserialize)]
struct RawEnvelope {
    #[serde(default = "default_format")]
    format: u32,
    revision: String,
    #[serde(rename = "deviceName", default)]
    device_name: String,
    payload: String,
}

fn default_format() -> u32 {
    SUPPORTED_FORMAT
}

fn default_true() -> bool {
    true
}

/// Where a JSON document stopped making sense, without quoting it.
fn json_problem(error: &serde_json::Error) -> String {
    format!(
        "{:?} error at line {}, column {}",
        error.classify(),
        error.line(),
        error.column()
    )
}

pub fn parse_envelope(bytes: &[u8]) -> Result<Envelope, String> {
    let raw: RawEnvelope = serde_json::from_slice(bytes)
        .map_err(|error| format!("not a VoiceInk sync file ({})", json_problem(&error)))?;
    if raw.format > SUPPORTED_FORMAT {
        return Err(format!(
            "written by a newer VoiceInk (format {})",
            raw.format
        ));
    }
    let payload = BASE64
        .decode(raw.payload.trim().as_bytes())
        .map_err(|_| "the payload is not base64".to_string())?;
    Ok(Envelope {
        revision: raw.revision,
        device_name: raw.device_name,
        payload,
    })
}

/// A prompt from VoiceInk's prompt list.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct SyncedPrompt {
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(rename = "promptText", default)]
    pub prompt_text: String,
    /// VoiceInk treats a missing value as on.
    #[serde(rename = "useSystemInstructions", default = "default_true")]
    pub use_system_instructions: bool,
}

#[derive(Deserialize)]
struct SyncedWord {
    word: String,
}

/// An application a VoiceInk mode applies to.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct SyncedApp {
    #[serde(rename = "bundleIdentifier", default)]
    pub bundle_identifier: String,
    #[serde(rename = "appName", default)]
    pub app_name: String,
}

#[derive(Deserialize)]
struct SyncedTriggerGroup {
    #[serde(rename = "appConfigs")]
    app_configs: Option<Vec<SyncedApp>>,
}

#[derive(Deserialize)]
struct RawMode {
    id: String,
    #[serde(default)]
    name: String,
    #[serde(rename = "isEnabled", default = "default_true")]
    is_enabled: bool,
    #[serde(rename = "isDefault", default)]
    is_default: bool,
    #[serde(rename = "isAIEnhancementEnabled", default)]
    is_ai_enhancement_enabled: bool,
    #[serde(rename = "selectedPrompt")]
    selected_prompt: Option<String>,
    #[serde(rename = "selectedAIProvider")]
    selected_ai_provider: Option<String>,
    #[serde(rename = "selectedAIModel")]
    selected_ai_model: Option<String>,
    #[serde(rename = "appConfigs")]
    app_configs: Option<Vec<SyncedApp>>,
    #[serde(rename = "triggerGroups")]
    trigger_groups: Option<Vec<SyncedTriggerGroup>>,
}

/// One of VoiceInk's modes, with the parts this fork can apply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncedMode {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub is_default: bool,
    pub ai_enhancement_enabled: bool,
    /// Id of one of the synced prompts.
    pub prompt_id: Option<String>,
    /// VoiceInk's provider name, e.g. "Groq".
    pub ai_provider: Option<String>,
    pub ai_model: Option<String>,
    /// The applications of the mode itself and of its trigger groups.
    pub apps: Vec<SyncedApp>,
}

fn non_blank(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

pub fn parse_modes(payload: &[u8]) -> Result<Vec<SyncedMode>, String> {
    let modes = parse_backup(payload)?
        .mode_configs
        .unwrap_or_default()
        .into_iter()
        .map(|mode| {
            let mut apps = mode.app_configs.unwrap_or_default();
            for group in mode.trigger_groups.unwrap_or_default() {
                apps.extend(group.app_configs.unwrap_or_default());
            }
            apps.retain(|app| !app.bundle_identifier.trim().is_empty());
            apps.dedup_by(|later, earlier| {
                later
                    .bundle_identifier
                    .eq_ignore_ascii_case(&earlier.bundle_identifier)
            });
            SyncedMode {
                id: mode.id,
                name: mode.name,
                enabled: mode.is_enabled,
                is_default: mode.is_default,
                ai_enhancement_enabled: mode.is_ai_enhancement_enabled,
                prompt_id: non_blank(mode.selected_prompt),
                ai_provider: non_blank(mode.selected_ai_provider),
                ai_model: non_blank(mode.selected_ai_model),
                apps,
            }
        })
        .collect();
    Ok(modes)
}

/// The parts of a VoiceInk backup document this fork reads. Every section
/// file carries the same document type with only its own fields filled in.
#[derive(Deserialize)]
struct BackupFile {
    #[serde(rename = "customPrompts")]
    custom_prompts: Option<Vec<SyncedPrompt>>,
    #[serde(rename = "vocabularyWords")]
    vocabulary_words: Option<Vec<SyncedWord>>,
    #[serde(rename = "wordReplacements")]
    word_replacements: Option<BTreeMap<String, String>>,
    /// Named `powerModeConfigs` by older VoiceInk versions.
    #[serde(rename = "modeConfigs", alias = "powerModeConfigs")]
    mode_configs: Option<Vec<RawMode>>,
}

fn parse_backup(payload: &[u8]) -> Result<BackupFile, String> {
    serde_json::from_slice(payload)
        .map_err(|error| format!("unreadable backup document ({})", json_problem(&error)))
}

pub fn parse_prompts(payload: &[u8]) -> Result<Vec<SyncedPrompt>, String> {
    Ok(parse_backup(payload)?.custom_prompts.unwrap_or_default())
}

/// VoiceInk's dictionary: vocabulary words, and replacements as
/// `(spoken variants, text to write)`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SyncedDictionary {
    pub words: Vec<String>,
    pub replacements: Vec<(String, String)>,
}

pub fn parse_dictionary(payload: &[u8]) -> Result<SyncedDictionary, String> {
    let backup = parse_backup(payload)?;
    Ok(SyncedDictionary {
        words: backup
            .vocabulary_words
            .unwrap_or_default()
            .into_iter()
            .map(|entry| entry.word)
            .collect(),
        replacements: backup
            .word_replacements
            .unwrap_or_default()
            .into_iter()
            .collect(),
    })
}

/// One of VoiceInk's user-defined OpenAI-compatible providers.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct SyncedCustomProvider {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(rename = "baseURL", default)]
    pub base_url: String,
    #[serde(default)]
    pub models: Vec<String>,
    #[serde(rename = "selectedModel", default)]
    pub selected_model: String,
}

impl SyncedCustomProvider {
    /// The model in use: the selected one, else the first listed.
    pub fn model(&self) -> Option<&str> {
        std::iter::once(&self.selected_model)
            .chain(self.models.iter())
            .map(|model| model.trim())
            .find(|model| !model.is_empty())
    }
}

/// The app preferences this fork reads.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SyncedPreferences {
    /// VoiceInk's name for the provider used for enhancement, e.g. "Groq".
    pub selected_provider: Option<String>,
    /// Model chosen per provider, keyed by VoiceInk's provider name. Read
    /// from the `<Provider>SelectedModel` keys.
    pub selected_models: HashMap<String, String>,
    /// The single custom endpoint of older VoiceInk versions.
    pub custom_base_url: Option<String>,
    pub custom_model: Option<String>,
    pub custom_providers: Vec<SyncedCustomProvider>,
    pub enhancement_timeout_secs: Option<u64>,
}

const SELECTED_MODEL_SUFFIX: &str = "SelectedModel";

pub fn parse_preferences(payload: &[u8]) -> Result<SyncedPreferences, String> {
    let value = plist::Value::from_reader(std::io::Cursor::new(payload))
        .map_err(|_| "the preferences are not a property list".to_string())?;
    let preferences = value
        .as_dictionary()
        .ok_or_else(|| "the preferences are not a dictionary".to_string())?;

    let text = |key: &str| {
        preferences
            .get(key)
            .and_then(|value| value.as_string())
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    };

    let mut selected_models = HashMap::new();
    for (key, value) in preferences.iter() {
        let Some(provider) = key.strip_suffix(SELECTED_MODEL_SUFFIX) else {
            continue;
        };
        let Some(model) = value.as_string().map(str::trim) else {
            continue;
        };
        if !provider.is_empty() && !model.is_empty() {
            selected_models.insert(provider.to_string(), model.to_string());
        }
    }

    // Stored by VoiceInk as JSON inside a data value.
    let custom_providers = preferences
        .get("customAIProviders")
        .and_then(|value| value.as_data())
        .and_then(|data| serde_json::from_slice::<Vec<SyncedCustomProvider>>(data).ok())
        .unwrap_or_default();

    let enhancement_timeout_secs = preferences
        .get("EnhancementTimeoutSeconds")
        .and_then(|value| {
            value
                .as_unsigned_integer()
                .or_else(|| value.as_real().map(|seconds| seconds.max(0.0).round() as u64))
        })
        .filter(|seconds| *seconds > 0);

    Ok(SyncedPreferences {
        selected_provider: text("selectedAIProvider"),
        selected_models,
        custom_base_url: text("customProviderBaseURL"),
        custom_model: text("customProviderModel"),
        custom_providers,
        enhancement_timeout_secs,
    })
}

/// Whose key an entry of the `apiKeys` section is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApiKeyOwner {
    /// A built-in provider, by VoiceInk's lowercased name, e.g. "groq".
    Provider(String),
    /// One of the user-defined providers, by id.
    CustomProvider(String),
}

/// The keys of the `apiKeys` section this fork can place, with their values.
/// Entries of other kinds (transcription-only providers have the same
/// `provider:` form and are sorted out by the importer) are dropped.
pub fn parse_api_keys(payload: &[u8]) -> Result<Vec<(ApiKeyOwner, String)>, String> {
    // The error carries no detail: this document is nothing but secrets.
    let keys: BTreeMap<String, String> = serde_json::from_slice(payload)
        .map_err(|_| "unreadable API key list (older, encrypted format?)".to_string())?;
    Ok(keys
        .into_iter()
        .filter_map(|(identifier, value)| {
            let (kind, name) = identifier.split_once(':')?;
            let owner = match kind {
                "provider" => ApiKeyOwner::Provider(name.to_string()),
                "customAIProvider" => ApiKeyOwner::CustomProvider(name.to_string()),
                _ => return None,
            };
            (!value.trim().is_empty()).then(|| (owner, value.trim().to_string()))
        })
        .collect())
}

#[cfg(test)]
pub(crate) mod fixtures {
    //! Sync files with the structure VoiceInk writes and made-up values.

    use super::*;

    pub const FAKE_GROQ_KEY: &str = "gsk_FAKE_key_for_tests_only";
    pub const FAKE_CUSTOM_KEY: &str = "sk-FAKE-custom-endpoint-key";
    pub const CUSTOM_ENDPOINT_ID: &str = "0E1D5C1B-6C0F-4B5C-9E0A-111111111111";
    pub const EMAIL_PROMPT_ID: &str = "5B1E8E0C-2A53-4F3B-A1C3-222222222222";
    pub const NOTES_PROMPT_ID: &str = "9C4D7A2E-8B16-4D0F-B2D4-333333333333";

    /// Wraps a payload the way VoiceInk's JSON encoder does.
    pub fn envelope(revision: &str, payload: &[u8]) -> Vec<u8> {
        serde_json::to_vec_pretty(&serde_json::json!({
            "appVersion": "2.27",
            "deviceID": "7F3A0C55-0000-4000-8000-ABCDEFABCDEF",
            "deviceName": "Test Mac",
            "format": 1,
            "payload": BASE64.encode(payload),
            "revision": revision,
            "updatedAt": "2026-12-01T10:00:00Z",
        }))
        .unwrap()
    }

    pub fn prompts_payload() -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "version": "sync",
            "customPrompts": [
                {
                    "id": EMAIL_PROMPT_ID,
                    "title": "Email",
                    "promptText": "Rewrite as a short, polite email.",
                    "useSystemInstructions": true
                },
                {
                    "id": NOTES_PROMPT_ID,
                    "title": "Notes",
                    "promptText": "Turn the transcript into bullet points.",
                    "useSystemInstructions": false
                }
            ],
            "modeConfigs": []
        }))
        .unwrap()
    }

    pub const EMAIL_MODE_ID: &str = "A1B2C3D4-0000-4000-8000-555555555555";
    pub const DEFAULT_MODE_ID: &str = "E5F6A7B8-0000-4000-8000-666666666666";

    pub fn modes_payload() -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "version": "sync",
            "customPrompts": [],
            "modeConfigs": [
                {
                    "id": EMAIL_MODE_ID,
                    "name": "Email",
                    "icon": { "kind": "emoji", "value": "x" },
                    "appConfigs": [
                        {
                            "id": "11111111-0000-4000-8000-000000000001",
                            "bundleIdentifier": "com.microsoft.Outlook",
                            "appName": "Microsoft Outlook"
                        }
                    ],
                    "triggerGroups": [
                        {
                            "id": "22222222-0000-4000-8000-000000000002",
                            "name": "Chat",
                            "appConfigs": [
                                {
                                    "id": "33333333-0000-4000-8000-000000000003",
                                    "bundleIdentifier": "com.tinyspeck.slackmacgap",
                                    "appName": "Slack"
                                }
                            ]
                        }
                    ],
                    "isAIEnhancementEnabled": true,
                    "selectedPrompt": EMAIL_PROMPT_ID,
                    "selectedAIProvider": "OpenAI",
                    "selectedAIModel": "example-openai-model",
                    "selectedLanguage": "en",
                    "outputMode": "paste",
                    "isEnabled": true,
                    "isDefault": false
                },
                {
                    "id": DEFAULT_MODE_ID,
                    "name": "Default",
                    "isAIEnhancementEnabled": false,
                    "isEnabled": true,
                    "isDefault": true
                }
            ]
        }))
        .unwrap()
    }

    pub fn dictionary_payload() -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "version": "sync",
            "customPrompts": [],
            "modeConfigs": [],
            "vocabularyWords": [{ "word": "Tauri" }, { "word": "OpenRouter" }],
            "wordReplacements": {
                "open router, open rooter": "OpenRouter",
                "tory": "Tauri"
            }
        }))
        .unwrap()
    }

    pub fn preferences_payload() -> Vec<u8> {
        let custom_providers = serde_json::to_vec(&serde_json::json!([{
            "id": CUSTOM_ENDPOINT_ID,
            "name": "Local gateway",
            "baseURL": "https://llm.example.test/v1/chat/completions",
            "models": ["example-large"],
            "selectedModel": "example-large"
        }]))
        .unwrap();
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>EnhancementTimeoutSeconds</key>
	<integer>20</integer>
	<key>GroqSelectedModel</key>
	<string>example/groq-model</string>
	<key>OpenAISelectedModel</key>
	<string>example-openai-model</string>
	<key>TranscriptionPrompt</key>
	<string>ignored</string>
	<key>customAIProviders</key>
	<data>{}</data>
	<key>selectedAIProvider</key>
	<string>Groq</string>
	<key>useAppleScriptPaste</key>
	<false/>
</dict>
</plist>
"#,
            BASE64.encode(custom_providers)
        )
        .into_bytes()
    }

    pub fn api_keys_payload() -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "provider:groq": FAKE_GROQ_KEY,
            "provider:deepgram": "dg_FAKE_transcription_key",
            "provider:openai": "",
            (format!("customAIProvider:{CUSTOM_ENDPOINT_ID}")): FAKE_CUSTOM_KEY,
            "customModel:4D0C1A77-0000-4000-8000-444444444444": "fake-model-key",
        }))
        .unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::*;
    use super::*;

    #[test]
    fn an_envelope_gives_back_its_payload() {
        let envelope = parse_envelope(&envelope("rev-1", b"hello")).unwrap();
        assert_eq!(envelope.revision, "rev-1");
        assert_eq!(envelope.device_name, "Test Mac");
        assert_eq!(envelope.payload, b"hello");
    }

    #[test]
    fn a_newer_envelope_format_is_refused() {
        let file = br#"{"format":2,"revision":"r","payload":"aGk="}"#;
        assert!(parse_envelope(file).unwrap_err().contains("newer"));
    }

    #[test]
    fn a_broken_envelope_is_an_error_that_quotes_nothing() {
        let error = parse_envelope(br#"{"revision": "secret-looking-text", "#).unwrap_err();
        assert!(!error.contains("secret-looking-text"));
        assert!(parse_envelope(br#"{"revision":"r","payload":"***"}"#).is_err());
    }

    #[test]
    fn prompts_are_read_from_the_backup_document() {
        let prompts = parse_prompts(&prompts_payload()).unwrap();
        assert_eq!(prompts.len(), 2);
        assert_eq!(prompts[0].id, EMAIL_PROMPT_ID);
        assert_eq!(prompts[0].title, "Email");
        assert!(prompts[0].use_system_instructions);
        assert_eq!(
            prompts[1].prompt_text,
            "Turn the transcript into bullet points."
        );
        assert!(!prompts[1].use_system_instructions);
    }

    #[test]
    fn a_prompt_without_the_system_instructions_flag_has_it_on() {
        let payload = br#"{"customPrompts":[{"id":"a","title":"T","promptText":"P"}]}"#;
        assert!(parse_prompts(payload).unwrap()[0].use_system_instructions);
    }

    #[test]
    fn a_section_without_its_fields_is_empty() {
        let payload = br#"{"version":"sync","customPrompts":[],"modeConfigs":[]}"#;
        assert_eq!(
            parse_dictionary(payload).unwrap(),
            SyncedDictionary::default()
        );
        assert!(parse_prompts(br#"{"version":"sync"}"#).unwrap().is_empty());
    }

    #[test]
    fn modes_are_read_with_the_apps_of_their_trigger_groups() {
        let modes = parse_modes(&modes_payload()).unwrap();
        assert_eq!(modes.len(), 2);

        let email = &modes[0];
        assert_eq!(email.id, EMAIL_MODE_ID);
        assert_eq!(email.name, "Email");
        assert!(email.enabled && !email.is_default && email.ai_enhancement_enabled);
        assert_eq!(email.prompt_id.as_deref(), Some(EMAIL_PROMPT_ID));
        assert_eq!(email.ai_provider.as_deref(), Some("OpenAI"));
        assert_eq!(email.ai_model.as_deref(), Some("example-openai-model"));
        let bundles: Vec<&str> = email
            .apps
            .iter()
            .map(|app| app.bundle_identifier.as_str())
            .collect();
        assert_eq!(bundles, vec!["com.microsoft.Outlook", "com.tinyspeck.slackmacgap"]);

        let default = &modes[1];
        assert!(default.is_default && !default.ai_enhancement_enabled);
        assert_eq!(default.prompt_id, None);
        assert!(default.apps.is_empty());
    }

    #[test]
    fn modes_under_their_older_name_are_read_too() {
        let payload = br#"{"powerModeConfigs":[{"id":"a","name":"Old"}]}"#;
        let modes = parse_modes(payload).unwrap();
        assert_eq!(modes[0].name, "Old");
        assert!(modes[0].enabled);
    }

    #[test]
    fn the_dictionary_has_words_and_replacements() {
        let dictionary = parse_dictionary(&dictionary_payload()).unwrap();
        assert_eq!(dictionary.words, vec!["Tauri", "OpenRouter"]);
        assert_eq!(
            dictionary.replacements,
            vec![
                (
                    "open router, open rooter".to_string(),
                    "OpenRouter".to_string()
                ),
                ("tory".to_string(), "Tauri".to_string()),
            ]
        );
    }

    #[test]
    fn preferences_are_read_from_the_property_list() {
        let preferences = parse_preferences(&preferences_payload()).unwrap();
        assert_eq!(preferences.selected_provider.as_deref(), Some("Groq"));
        assert_eq!(
            preferences.selected_models.get("Groq").map(String::as_str),
            Some("example/groq-model")
        );
        assert_eq!(
            preferences
                .selected_models
                .get("OpenAI")
                .map(String::as_str),
            Some("example-openai-model")
        );
        assert_eq!(preferences.enhancement_timeout_secs, Some(20));
        assert_eq!(preferences.custom_base_url, None);
        assert_eq!(preferences.custom_providers.len(), 1);
        assert_eq!(preferences.custom_providers[0].id, CUSTOM_ENDPOINT_ID);
        assert_eq!(
            preferences.custom_providers[0].model(),
            Some("example-large")
        );
    }

    #[test]
    fn preferences_that_are_not_a_property_list_are_an_error() {
        assert!(parse_preferences(b"{\"selectedAIProvider\":\"Groq\"}").is_err());
    }

    #[test]
    fn api_keys_are_sorted_by_owner_and_blank_ones_dropped() {
        let keys = parse_api_keys(&api_keys_payload()).unwrap();
        assert!(keys.contains(&(
            ApiKeyOwner::Provider("groq".to_string()),
            FAKE_GROQ_KEY.to_string()
        )));
        assert!(keys.contains(&(
            ApiKeyOwner::CustomProvider(CUSTOM_ENDPOINT_ID.to_string()),
            FAKE_CUSTOM_KEY.to_string()
        )));
        // The blank OpenAI key and the transcription model key are gone.
        assert_eq!(keys.len(), 3);
    }

    #[test]
    fn an_unreadable_api_key_list_is_an_error_that_quotes_nothing() {
        let error = parse_api_keys(br#"{"provider:groq": 12345678}"#).unwrap_err();
        assert!(!error.contains("12345678"));
    }
}
