//! What the user reads aloud for the training of a wake word: the word, and what must not start a dictation.
use crate::{near::near_misses, sentences::sentences, text, wake::Word};

/// Only the letters, to find a word in any spacing.
fn letters(text: &str) -> String {
    text.chars().filter(|c| text::is_letter(*c)).flat_map(char::to_lowercase).collect()
}

/// Whether the wake word is in `text`.
pub fn contains(text: &str, word: &Word) -> bool {
    letters(text).contains(&letters(&word.text))
}

/// The word alone now and then, otherwise with a sentence after it, as in real use.
pub fn with_word(word: &Word, index: usize) -> String {
    let sentences = sentences(&word.language);
    if index % 5 == 4 || sentences.is_empty() {
        return word.text.clone();
    }
    format!("{}, {}", word.text, sentences[index % sentences.len()])
}

/// Two words that are similar to the wake word, then a sentence with neither.
pub fn without_word(word: &Word, index: usize) -> String {
    let near: Vec<_> = near_misses(word).into_iter().filter(|w| !contains(w, word)).collect();
    let sentences: Vec<_> = sentences(&word.language).iter().filter(|s| !contains(s, word)).collect();
    let (round, place) = (index / 3, index % 3);
    match (near.is_empty(), sentences.is_empty()) {
        (true, true) => String::new(),
        (false, true) => near[index % near.len()].clone(),
        (false, false) if place < 2 => {
            let similar = &near[(2 * round + place) % near.len()];
            // The start of the word and the next sentence can sound like the word together.
            let mut after = (0..sentences.len()).map(|i| format!("{similar}, {}", sentences[(round + i) % sentences.len()]));
            after.find(|t| place == 0 && !contains(t, word)).unwrap_or_else(|| similar.clone())
        }
        // Not the sentences that were just read after a similar word.
        _ => sentences[(round + sentences.len() / 2) % sentences.len()].to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn inv02_the_word_is_read_in_every_language_and_never_among_the_others() {
        for (language, text) in [
            ("ko", "아씨오"),
            ("ko", "음악"),
            ("ja", "ひらけごま"),
            ("en-US", "music"),
            ("zh", "芝麻开门"),
            ("ru", "сезам"),
            ("de", "Sesam"),
            ("fr", "sésame"),
            ("it", "sesamo"),
            ("es", "sésamo"),
            ("pt", "sésamo"),
        ] {
            let word = Word { text: text.into(), language: language.into() };
            let others: Vec<_> = (0..30).map(|i| without_word(&word, i)).collect();
            assert!((0..30).all(|i| contains(&with_word(&word, i), &word)), "{language}");
            assert!(others.iter().all(|t| !t.is_empty() && !contains(t, &word)), "{text}: {others:?}");
            assert!(others.iter().collect::<HashSet<_>>().len() >= 20, "{text}: {others:?}");
        }
    }
}
