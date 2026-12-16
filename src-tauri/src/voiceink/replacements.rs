//! Word replacements: "when the transcript says X, write Y".
//!
//! Follows VoiceInk's rules so a synced list behaves the same on both sides:
//! one entry may list several spoken variants separated by commas, longer
//! variants win over shorter ones, matching ignores case, a match never starts
//! or ends inside a larger word, and the replacement is inserted literally.
//! Variants in scripts written without spaces (Chinese, Japanese, Korean,
//! Thai) match anywhere.

use crate::settings::WordReplacement;
use once_cell::sync::Lazy;
use regex::{Regex, RegexBuilder};
use std::collections::HashSet;

static MARK: Lazy<Regex> = Lazy::new(|| Regex::new(r"^\p{M}$").expect("valid regex"));

/// The spoken variants of one entry: split on commas, trimmed, blanks and
/// repeats (ignoring case) dropped.
pub fn parse_variants(original: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    original
        .split(',')
        .map(str::trim)
        .filter(|variant| !variant.is_empty() && seen.insert(variant.to_lowercase()))
        .map(str::to_string)
        .collect()
}

fn is_unspaced_script(c: char) -> bool {
    matches!(
        c as u32,
        0x3040..=0x309F     // Hiragana
            | 0x30A0..=0x30FF // Katakana
            | 0x4E00..=0x9FFF // CJK Unified Ideographs
            | 0xAC00..=0xD7AF // Hangul Syllables
            | 0x0E00..=0x0E7F // Thai
    )
}

/// A character that makes the text next to it part of the same word.
fn is_word_char(c: char) -> bool {
    if is_unspaced_script(c) {
        return false;
    }
    c.is_alphanumeric() || MARK.is_match(c.encode_utf8(&mut [0; 4]))
}

fn replace_variant(text: &str, variant: &str, replacement: &str) -> String {
    let Ok(matcher) = RegexBuilder::new(&regex::escape(variant))
        .case_insensitive(true)
        .build()
    else {
        return text.to_string();
    };
    let bounded = !variant.chars().any(is_unspaced_script);

    let mut result = String::with_capacity(text.len());
    let mut copied_up_to = 0;
    for found in matcher.find_iter(text) {
        if bounded {
            let before = text[..found.start()].chars().next_back();
            let after = text[found.end()..].chars().next();
            if before.is_some_and(is_word_char) || after.is_some_and(is_word_char) {
                continue;
            }
        }
        result.push_str(&text[copied_up_to..found.start()]);
        result.push_str(replacement);
        copied_up_to = found.end();
    }
    result.push_str(&text[copied_up_to..]);
    result
}

/// `text` with every replacement applied, longest spoken variant first.
pub fn apply(text: &str, replacements: &[WordReplacement]) -> String {
    let mut rules: Vec<(String, &str)> = replacements
        .iter()
        .flat_map(|entry| {
            parse_variants(&entry.original)
                .into_iter()
                .map(move |variant| (variant, entry.replacement.as_str()))
        })
        .collect();
    rules.sort_by(|(left, _), (right, _)| {
        right
            .chars()
            .count()
            .cmp(&left.chars().count())
            .then_with(|| left.to_lowercase().cmp(&right.to_lowercase()))
    });

    let mut result = text.to_string();
    for (variant, replacement) in &rules {
        result = replace_variant(&result, variant, replacement);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(original: &str, replacement: &str) -> WordReplacement {
        WordReplacement {
            id: original.to_string(),
            original: original.to_string(),
            replacement: replacement.to_string(),
            synced: false,
        }
    }

    #[test]
    fn variants_are_split_on_commas_and_deduplicated() {
        assert_eq!(
            parse_variants(" open ai , OpenAI,, open AI ,openai"),
            vec!["open ai", "OpenAI"]
        );
        assert!(parse_variants(" , ").is_empty());
    }

    #[test]
    fn matching_ignores_case_and_keeps_the_replacement_as_written() {
        let rules = [rule("tory", "Tauri")];
        assert_eq!(apply("Tory and TORY.", &rules), "Tauri and Tauri.");
    }

    #[test]
    fn a_match_never_sits_inside_a_larger_word() {
        let rules = [rule("art", "Art")];
        assert_eq!(
            apply("art, smart art-house start", &rules),
            "Art, smart Art-house start"
        );
    }

    #[test]
    fn accented_letters_count_as_part_of_a_word() {
        let rules = [rule("caf", "X")];
        assert_eq!(apply("café caf", &rules), "café X");
    }

    #[test]
    fn every_variant_of_an_entry_is_replaced() {
        let rules = [rule("open router, open rooter", "OpenRouter")];
        assert_eq!(
            apply("Open router or open rooter", &rules),
            "OpenRouter or OpenRouter"
        );
    }

    #[test]
    fn longer_variants_win_over_shorter_ones() {
        let rules = [rule("new", "old"), rule("new york", "NYC")];
        assert_eq!(apply("new york is new", &rules), "NYC is old");
    }

    #[test]
    fn the_replacement_is_literal() {
        let rules = [rule("dollar sign", "$1 \\0"), rule("c plus plus", "C++")];
        assert_eq!(
            apply("dollar sign and c plus plus", &rules),
            "$1 \\0 and C++"
        );
    }

    #[test]
    fn punctuation_in_a_variant_is_matched_literally() {
        let rules = [rule("a.b", "X")];
        assert_eq!(apply("a.b axb", &rules), "X axb");
    }

    #[test]
    fn scripts_without_spaces_match_anywhere() {
        let rules = [rule("東京", "Tokyo")];
        assert_eq!(apply("私は東京に行く", &rules), "私はTokyoに行く");
    }

    #[test]
    fn an_empty_replacement_removes_the_word() {
        let rules = [rule("um", "")];
        assert_eq!(apply("um, hello", &rules), ", hello");
    }

    #[test]
    fn no_rules_leave_the_text_alone() {
        assert_eq!(apply("hello", &[]), "hello");
    }
}
