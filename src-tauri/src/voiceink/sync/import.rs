//! Applies what was read from VoiceInk's sync folder to Handy's settings.
//!
//! Imported items are marked as synced and replaced as a whole by the next
//! import, so the folder stays the source of truth for them. What the user
//! created here is never touched.

use super::format::{
    ApiKeyOwner, SyncedCustomProvider, SyncedDictionary, SyncedMode, SyncedPreferences,
    SyncedPrompt,
};
use crate::settings::{
    AppSettings, DictationMode, LLMPrompt, MacApp, WordReplacement, POST_PROCESS_TIMEOUT_SECS,
};
use std::collections::HashMap;
use crate::voiceink::replacements::parse_variants;
use std::collections::HashSet;

/// Handy's provider that takes VoiceInk's user-defined endpoint.
pub const CUSTOM_PROVIDER_ID: &str = "custom";

/// Handy's provider for one of VoiceInk's, by name. Preferences spell the
/// names capitalized ("Groq") and the API key list lowercased ("groq").
/// `None` for providers Handy cannot post-process with (transcription
/// services, Ollama on the Mac, VoiceInk's own).
pub fn handy_provider_id(voiceink_name: &str) -> Option<&'static str> {
    match voiceink_name.trim().to_lowercase().as_str() {
        "groq" => Some("groq"),
        "openai" => Some("openai"),
        "anthropic" => Some("anthropic"),
        "cerebras" => Some("cerebras"),
        "openrouter" => Some("openrouter"),
        "gemini" => Some("gemini"),
        "mistral" => Some("mistral"),
        "custom" => Some(CUSTOM_PROVIDER_ID),
        _ => None,
    }
}

fn has_provider(settings: &AppSettings, provider_id: &str) -> bool {
    settings
        .post_process_providers
        .iter()
        .any(|provider| provider.id == provider_id)
}

/// Replaces the synced prompts with `prompts`. Returns how many came in.
pub fn apply_prompts(settings: &mut AppSettings, prompts: &[SyncedPrompt]) -> usize {
    settings.post_process_prompts.retain(|prompt| !prompt.synced);
    let mut taken: HashSet<String> = settings
        .post_process_prompts
        .iter()
        .map(|prompt| prompt.id.clone())
        .collect();

    let mut imported = 0;
    for prompt in prompts {
        if prompt.prompt_text.trim().is_empty() || !taken.insert(prompt.id.clone()) {
            continue;
        }
        let title = prompt.title.trim();
        settings.post_process_prompts.push(LLMPrompt {
            id: prompt.id.clone(),
            name: if title.is_empty() {
                "VoiceInk prompt".to_string()
            } else {
                title.to_string()
            },
            prompt: prompt.prompt_text.clone(),
            use_system_instructions: prompt.use_system_instructions,
            synced: true,
        });
        imported += 1;
    }

    // The selected prompt may have been one VoiceInk deleted.
    let selection_exists = settings
        .post_process_selected_prompt_id
        .as_ref()
        .is_some_and(|id| settings.post_process_prompts.iter().any(|p| &p.id == id));
    if !selection_exists {
        settings.post_process_selected_prompt_id = settings
            .post_process_prompts
            .first()
            .map(|prompt| prompt.id.clone());
    }
    imported
}

/// Brings the dictionary in line with VoiceInk's: words go to the custom
/// words, replacements to the word replacements. Returns how many of each
/// came in.
pub fn apply_dictionary(
    settings: &mut AppSettings,
    dictionary: &SyncedDictionary,
) -> (usize, usize) {
    // Take out the words the last import added, so one VoiceInk dropped goes
    // away here too. Words the user typed here were never on that list.
    let added_before: HashSet<String> = settings
        .voiceink_sync
        .imported_words
        .iter()
        .map(|word| word.to_lowercase())
        .collect();
    settings
        .custom_words
        .retain(|word| !added_before.contains(&word.to_lowercase()));

    let mut present: HashSet<String> = settings
        .custom_words
        .iter()
        .map(|word| word.to_lowercase())
        .collect();
    let mut added = Vec::new();
    let mut word_count = 0;
    for word in &dictionary.words {
        let word = word.split_whitespace().collect::<Vec<_>>().join(" ");
        if word.is_empty() {
            continue;
        }
        word_count += 1;
        if present.insert(word.to_lowercase()) {
            settings.custom_words.push(word.clone());
            added.push(word);
        }
    }
    settings.voiceink_sync.imported_words = added;

    settings.word_replacements.retain(|entry| !entry.synced);
    // A spoken variant the user already handles here keeps their replacement.
    let mut taken: HashSet<String> = settings
        .word_replacements
        .iter()
        .flat_map(|entry| parse_variants(&entry.original))
        .map(|variant| variant.to_lowercase())
        .collect();
    let mut replacement_count = 0;
    for (original, replacement) in &dictionary.replacements {
        let variants: Vec<String> = parse_variants(original)
            .into_iter()
            .filter(|variant| taken.insert(variant.to_lowercase()))
            .collect();
        if variants.is_empty() {
            continue;
        }
        let original = variants.join(", ");
        settings.word_replacements.push(WordReplacement {
            id: format!("voiceink:{original}"),
            original,
            replacement: replacement.clone(),
            synced: true,
        });
        replacement_count += 1;
    }
    (word_count, replacement_count)
}

/// VoiceInk stores the full chat-completions URL; Handy wants the base.
fn normalize_base_url(url: &str) -> String {
    let url = url.trim().trim_end_matches('/');
    url.strip_suffix("/chat/completions")
        .unwrap_or(url)
        .trim_end_matches('/')
        .to_string()
}

/// The user-defined endpoint to put in Handy's single custom provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomEndpoint {
    pub base_url: String,
    pub model: Option<String>,
    /// The VoiceInk provider it came from; its API key is filed under this.
    pub provider_id: Option<String>,
}

/// VoiceInk can hold several custom providers and Handy one: the one whose
/// model is in use wins, else the first. Older versions had a single
/// endpoint in two plain preferences.
pub fn custom_endpoint(preferences: &SyncedPreferences) -> Option<CustomEndpoint> {
    let usable = |provider: &&SyncedCustomProvider| !provider.base_url.trim().is_empty();
    let in_use = preferences.custom_model.as_deref().and_then(|model| {
        preferences
            .custom_providers
            .iter()
            .filter(usable)
            .find(|provider| provider.model() == Some(model) || provider.models.iter().any(|m| m.trim() == model))
    });
    if let Some(provider) = in_use.or_else(|| preferences.custom_providers.iter().find(usable)) {
        return Some(CustomEndpoint {
            base_url: normalize_base_url(&provider.base_url),
            model: provider.model().map(str::to_string),
            provider_id: Some(provider.id.clone()),
        });
    }
    preferences
        .custom_base_url
        .as_deref()
        .map(|base_url| CustomEndpoint {
            base_url: normalize_base_url(base_url),
            model: preferences.custom_model.clone(),
            provider_id: None,
        })
}

/// Applies the provider choice, the model of every provider both apps know,
/// the custom endpoint and the reply timeout. Returns the provider now
/// selected when VoiceInk's choice could be followed.
pub fn apply_preferences(
    settings: &mut AppSettings,
    preferences: &SyncedPreferences,
) -> Option<String> {
    for (provider, model) in &preferences.selected_models {
        match handy_provider_id(provider) {
            Some(id) if id != CUSTOM_PROVIDER_ID && has_provider(settings, id) => {
                settings
                    .post_process_models
                    .insert(id.to_string(), model.clone());
            }
            _ => {}
        }
    }

    if let Some(endpoint) = custom_endpoint(preferences) {
        if let Some(provider) = settings
            .post_process_providers
            .iter_mut()
            .find(|provider| provider.id == CUSTOM_PROVIDER_ID)
        {
            provider.base_url = endpoint.base_url;
            if let Some(model) = endpoint.model {
                settings
                    .post_process_models
                    .insert(CUSTOM_PROVIDER_ID.to_string(), model);
            }
        }
    }

    if let Some(seconds) = preferences.enhancement_timeout_secs {
        let (min, max) = POST_PROCESS_TIMEOUT_SECS.into_inner();
        settings.post_process_timeout_secs = seconds.clamp(min, max);
    }

    let selected = preferences
        .selected_provider
        .as_deref()
        .and_then(handy_provider_id)
        .filter(|id| has_provider(settings, id))?;
    settings.post_process_provider_id = selected.to_string();
    Some(selected.to_string())
}

/// Files the API keys under Handy's providers. `custom_provider_id` is the
/// VoiceInk custom provider that [`custom_endpoint`] chose, whose key goes to
/// Handy's custom provider. Keys are added and updated, never removed, as on
/// VoiceInk's side. Returns how many keys were placed.
pub fn apply_api_keys(
    settings: &mut AppSettings,
    keys: &[(ApiKeyOwner, String)],
    custom_provider_id: Option<&str>,
) -> usize {
    let mut placed = 0;
    for (owner, key) in keys {
        let target = match owner {
            ApiKeyOwner::Provider(name) => handy_provider_id(name),
            ApiKeyOwner::CustomProvider(id) => custom_provider_id
                .filter(|chosen| chosen.eq_ignore_ascii_case(id))
                .map(|_| CUSTOM_PROVIDER_ID),
        };
        let Some(provider_id) = target.filter(|id| has_provider(settings, id)) else {
            continue;
        };
        settings
            .post_process_api_keys
            .insert(provider_id.to_string(), key.clone());
        placed += 1;
    }
    placed
}

/// Replaces the synced modes with `modes`. The Windows process names the
/// user added to a synced mode are kept, since VoiceInk knows nothing of
/// them. Returns how many came in.
pub fn apply_modes(settings: &mut AppSettings, modes: &[SyncedMode]) -> usize {
    let mut local_apps: HashMap<String, Vec<String>> = HashMap::new();
    settings.dictation_modes.retain(|mode| {
        if mode.synced {
            local_apps.insert(mode.id.clone(), mode.apps.clone());
        }
        !mode.synced
    });
    let mut taken: HashSet<String> = settings
        .dictation_modes
        .iter()
        .map(|mode| mode.id.clone())
        .collect();

    let mut imported = 0;
    for mode in modes {
        if !taken.insert(mode.id.clone()) {
            continue;
        }
        let provider_id = mode
            .ai_provider
            .as_deref()
            .and_then(handy_provider_id)
            .filter(|id| has_provider(settings, id))
            .map(str::to_string);
        let name = mode.name.trim();
        settings.dictation_modes.push(DictationMode {
            id: mode.id.clone(),
            name: if name.is_empty() {
                "VoiceInk mode".to_string()
            } else {
                name.to_string()
            },
            enabled: mode.enabled,
            is_default: mode.is_default,
            apps: local_apps.remove(&mode.id).unwrap_or_default(),
            mac_apps: mode
                .apps
                .iter()
                .map(|app| MacApp {
                    bundle_id: app.bundle_identifier.clone(),
                    name: app.app_name.clone(),
                })
                .collect(),
            ai_enhancement_enabled: mode.ai_enhancement_enabled,
            prompt_id: mode.prompt_id.clone(),
            // The model belongs to the provider: without one Handy can use,
            // it is left to the global choice too.
            model: provider_id.as_ref().and(mode.ai_model.clone()),
            provider_id,
            synced: true,
        });
        imported += 1;
    }
    imported
}

#[cfg(test)]
mod tests {
    use super::super::format::{self, fixtures::*};
    use super::*;
    use crate::settings::get_default_settings;

    fn prompts() -> Vec<SyncedPrompt> {
        format::parse_prompts(&prompts_payload()).unwrap()
    }

    fn local_prompt(id: &str) -> LLMPrompt {
        LLMPrompt {
            id: id.to_string(),
            name: "Mine".to_string(),
            prompt: "Local ${output}".to_string(),
            use_system_instructions: false,
            synced: false,
        }
    }

    #[test]
    fn prompts_come_in_marked_as_synced_next_to_local_ones() {
        let mut settings = get_default_settings();
        let local_before = settings.post_process_prompts.len();

        assert_eq!(apply_prompts(&mut settings, &prompts()), 2);

        assert_eq!(settings.post_process_prompts.len(), local_before + 2);
        let email = settings
            .post_process_prompts
            .iter()
            .find(|prompt| prompt.id == EMAIL_PROMPT_ID)
            .unwrap();
        assert_eq!(email.name, "Email");
        assert_eq!(email.prompt, "Rewrite as a short, polite email.");
        assert!(email.use_system_instructions);
        assert!(email.synced);
    }

    #[test]
    fn a_second_import_replaces_the_synced_prompts() {
        let mut settings = get_default_settings();
        settings.post_process_prompts.push(local_prompt("mine"));
        apply_prompts(&mut settings, &prompts());
        settings.post_process_selected_prompt_id = Some(NOTES_PROMPT_ID.to_string());

        // VoiceInk deleted "Notes" and renamed "Email".
        let mut remaining = prompts();
        remaining.truncate(1);
        remaining[0].title = "Mail".to_string();
        apply_prompts(&mut settings, &remaining);

        let names: Vec<&str> = settings
            .post_process_prompts
            .iter()
            .filter(|prompt| prompt.synced)
            .map(|prompt| prompt.name.as_str())
            .collect();
        assert_eq!(names, vec!["Mail"]);
        assert!(settings.post_process_prompts.iter().any(|p| p.id == "mine"));
        // The deleted prompt was selected: the selection moves to one that exists.
        let selected = settings.post_process_selected_prompt_id.clone().unwrap();
        assert!(settings
            .post_process_prompts
            .iter()
            .any(|prompt| prompt.id == selected));
    }

    #[test]
    fn a_selected_prompt_that_survives_stays_selected() {
        let mut settings = get_default_settings();
        apply_prompts(&mut settings, &prompts());
        settings.post_process_selected_prompt_id = Some(EMAIL_PROMPT_ID.to_string());
        apply_prompts(&mut settings, &prompts());
        assert_eq!(
            settings.post_process_selected_prompt_id.as_deref(),
            Some(EMAIL_PROMPT_ID)
        );
    }

    fn dictionary() -> SyncedDictionary {
        format::parse_dictionary(&dictionary_payload()).unwrap()
    }

    #[test]
    fn the_dictionary_fills_custom_words_and_replacements() {
        let mut settings = get_default_settings();
        settings.custom_words = vec!["Handy".to_string(), "tauri".to_string()];

        assert_eq!(apply_dictionary(&mut settings, &dictionary()), (2, 2));

        // "Tauri" was already there in another case, so only one word is new.
        assert_eq!(settings.custom_words, vec!["Handy", "tauri", "OpenRouter"]);
        assert_eq!(settings.voiceink_sync.imported_words, vec!["OpenRouter"]);
        assert_eq!(settings.word_replacements.len(), 2);
        assert!(settings.word_replacements.iter().all(|entry| entry.synced));
        assert_eq!(
            crate::voiceink::replacements::apply("open rooter and tory", &settings.word_replacements),
            "OpenRouter and Tauri"
        );
    }

    #[test]
    fn words_and_replacements_voiceink_dropped_go_away() {
        let mut settings = get_default_settings();
        settings.custom_words = vec!["Handy".to_string()];
        settings.word_replacements.push(WordReplacement {
            id: "local".to_string(),
            original: "tory".to_string(),
            replacement: "Tory".to_string(),
            synced: false,
        });
        apply_dictionary(&mut settings, &dictionary());
        // The local rule for "tory" wins over the synced one.
        assert_eq!(settings.word_replacements.len(), 2);

        apply_dictionary(&mut settings, &SyncedDictionary::default());

        assert_eq!(settings.custom_words, vec!["Handy"]);
        assert!(settings.voiceink_sync.imported_words.is_empty());
        assert_eq!(settings.word_replacements.len(), 1);
        assert_eq!(settings.word_replacements[0].id, "local");
    }

    fn preferences() -> SyncedPreferences {
        format::parse_preferences(&preferences_payload()).unwrap()
    }

    #[test]
    fn preferences_set_provider_models_custom_endpoint_and_timeout() {
        let mut settings = get_default_settings();
        settings.post_process_provider_id = "openai".to_string();

        assert_eq!(
            apply_preferences(&mut settings, &preferences()).as_deref(),
            Some("groq")
        );

        assert_eq!(settings.post_process_provider_id, "groq");
        assert_eq!(
            settings.post_process_models.get("groq").map(String::as_str),
            Some("example/groq-model")
        );
        assert_eq!(
            settings.post_process_models.get("openai").map(String::as_str),
            Some("example-openai-model")
        );
        let custom = settings
            .post_process_providers
            .iter()
            .find(|provider| provider.id == CUSTOM_PROVIDER_ID)
            .unwrap();
        assert_eq!(custom.base_url, "https://llm.example.test/v1");
        assert_eq!(
            settings
                .post_process_models
                .get(CUSTOM_PROVIDER_ID)
                .map(String::as_str),
            Some("example-large")
        );
        assert_eq!(settings.post_process_timeout_secs, 20);
    }

    #[test]
    fn a_provider_handy_lacks_leaves_the_choice_alone() {
        let mut settings = get_default_settings();
        let before = settings.post_process_provider_id.clone();
        let preferences = SyncedPreferences {
            selected_provider: Some("Deepgram".to_string()),
            ..Default::default()
        };
        assert_eq!(apply_preferences(&mut settings, &preferences), None);
        assert_eq!(settings.post_process_provider_id, before);
    }

    #[test]
    fn the_older_single_custom_endpoint_is_understood() {
        let preferences = SyncedPreferences {
            custom_base_url: Some("https://old.example.test/v1/chat/completions/".to_string()),
            custom_model: Some("old-model".to_string()),
            ..Default::default()
        };
        assert_eq!(
            custom_endpoint(&preferences),
            Some(CustomEndpoint {
                base_url: "https://old.example.test/v1".to_string(),
                model: Some("old-model".to_string()),
                provider_id: None,
            })
        );
        assert_eq!(custom_endpoint(&SyncedPreferences::default()), None);
    }

    #[test]
    fn api_keys_land_on_the_matching_providers() {
        let mut settings = get_default_settings();
        let keys = format::parse_api_keys(&api_keys_payload()).unwrap();
        let endpoint = custom_endpoint(&preferences()).unwrap();

        // Groq and the custom endpoint; Deepgram has no place in Handy.
        assert_eq!(
            apply_api_keys(&mut settings, &keys, endpoint.provider_id.as_deref()),
            2
        );
        assert_eq!(
            settings.post_process_api_keys.get("groq").map(String::as_str),
            Some(FAKE_GROQ_KEY)
        );
        assert_eq!(
            settings
                .post_process_api_keys
                .get(CUSTOM_PROVIDER_ID)
                .map(String::as_str),
            Some(FAKE_CUSTOM_KEY)
        );
    }

    fn modes() -> Vec<SyncedMode> {
        format::parse_modes(&modes_payload()).unwrap()
    }

    #[test]
    fn modes_come_in_with_provider_prompt_and_mac_apps() {
        let mut settings = get_default_settings();

        assert_eq!(apply_modes(&mut settings, &modes()), 2);

        let email = &settings.dictation_modes[0];
        assert_eq!(email.id, EMAIL_MODE_ID);
        assert_eq!(email.name, "Email");
        assert!(email.synced && email.enabled && email.ai_enhancement_enabled);
        assert_eq!(email.prompt_id.as_deref(), Some(EMAIL_PROMPT_ID));
        assert_eq!(email.provider_id.as_deref(), Some("openai"));
        assert_eq!(email.model.as_deref(), Some("example-openai-model"));
        assert_eq!(email.mac_apps.len(), 2);
        assert_eq!(email.mac_apps[0].bundle_id, "com.microsoft.Outlook");
        assert!(email.apps.is_empty());
        assert!(settings.dictation_modes[1].is_default);

        // Once modes are on, the synced mode applies to Outlook on Windows.
        settings.dictation_modes_enabled = true;
        let resolved = crate::voiceink::modes::resolve_mode(&settings, Some("OUTLOOK.EXE"));
        assert_eq!(resolved.map(|mode| mode.id.as_str()), Some(EMAIL_MODE_ID));
        let fallback = crate::voiceink::modes::resolve_mode(&settings, Some("notepad.exe"));
        assert_eq!(fallback.map(|mode| mode.id.as_str()), Some(DEFAULT_MODE_ID));
    }

    #[test]
    fn a_second_import_keeps_local_modes_and_added_process_names() {
        let mut settings = get_default_settings();
        apply_modes(&mut settings, &modes());
        settings.dictation_modes[0].apps = vec!["thunderbird.exe".to_string()];
        settings.dictation_modes.push(DictationMode {
            id: "local".to_string(),
            name: "Mine".to_string(),
            enabled: true,
            is_default: false,
            apps: vec!["notepad.exe".to_string()],
            mac_apps: Vec::new(),
            ai_enhancement_enabled: false,
            prompt_id: None,
            provider_id: None,
            model: None,
            synced: false,
        });

        // VoiceInk deleted the default mode.
        let mut remaining = modes();
        remaining.truncate(1);
        assert_eq!(apply_modes(&mut settings, &remaining), 1);

        let ids: Vec<&str> = settings
            .dictation_modes
            .iter()
            .map(|mode| mode.id.as_str())
            .collect();
        assert_eq!(ids, vec!["local", EMAIL_MODE_ID]);
        assert_eq!(settings.dictation_modes[1].apps, vec!["thunderbird.exe"]);
    }

    #[test]
    fn a_mode_with_a_provider_handy_lacks_keeps_the_global_one() {
        let mut settings = get_default_settings();
        let mut modes = modes();
        modes[0].ai_provider = Some("Ollama".to_string());
        apply_modes(&mut settings, &modes);
        assert_eq!(settings.dictation_modes[0].provider_id, None);
        assert_eq!(settings.dictation_modes[0].model, None);
    }

    #[test]
    fn a_custom_key_without_its_endpoint_is_not_placed() {
        let mut settings = get_default_settings();
        let before = settings.post_process_api_keys.get(CUSTOM_PROVIDER_ID).cloned();
        let keys = format::parse_api_keys(&api_keys_payload()).unwrap();
        assert_eq!(apply_api_keys(&mut settings, &keys, None), 1);
        assert_eq!(
            settings.post_process_api_keys.get(CUSTOM_PROVIDER_ID).cloned(),
            before
        );
    }
}
