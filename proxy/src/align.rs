//! Finds where a revised transcript continues behind words that were already committed.

/// Letters compared at most. Older ones are assumed to line up.
const WINDOW: usize = 400;
/// Latin letters that one Hangul syllable may stand for, as in `리크` and `leak`.
const MAX_ROMANIZED: usize = 3;

struct Letter {
    folded: char,
    end: usize,
    ends_word: bool,
}

fn letters(text: &str) -> Vec<Letter> {
    text.char_indices()
        .filter(|(_, c)| c.is_alphanumeric())
        .map(|(i, c)| {
            let end = i + c.len_utf8();
            Letter {
                folded: c.to_lowercase().next().unwrap_or(c),
                end,
                ends_word: !text[end..].starts_with(char::is_alphanumeric),
            }
        })
        .collect()
}

fn is_hangul(c: char) -> bool {
    matches!(c, '가'..='힣')
}

/// The part of `text` behind `frozen`, where `frozen` is the beginning of an older version of `text`.
///
/// Recognizers move spaces and punctuation and respell words, so only letters are compared.
pub fn remainder<'a>(text: &'a str, frozen: &str) -> &'a str {
    if let Some(rest) = text.strip_prefix(frozen) {
        return rest;
    }
    let old = letters(frozen);
    let new = letters(text);
    let same = old.iter().zip(&new).take_while(|(a, b)| a.folded == b.folded).count();
    let (count, exact) = if same == old.len() {
        (same, true)
    } else {
        let skip = same.max(old.len().saturating_sub(WINDOW)).min(new.len());
        let at_word = skip == 0 || new[skip - 1].ends_word;
        let (count, exact) = closest_prefix(&old[skip..], &new[skip..], at_word);
        (skip + count, exact)
    };
    let Some(last) = count.checked_sub(1) else { return text };
    let mut rest = &text[new[last].end..];
    if !exact {
        // The last committed word was respelled, so none of its new letters are missing.
        rest = &rest[rest.find(char::is_whitespace).unwrap_or(rest.len())..];
    } else if frozen.ends_with(|c: char| !c.is_alphanumeric() && !c.is_whitespace()) {
        rest = rest.trim_start_matches(|c: char| !c.is_alphanumeric() && !c.is_whitespace());
    }
    rest
}

/// Length of the prefix of `new` with the smallest edit distance to `old`, and whether it ends with
/// the same letter. `at_word` tells whether the empty prefix ends a word.
fn closest_prefix(old: &[Letter], new: &[Letter], at_word: bool) -> (usize, bool) {
    let new = &new[..new.len().min(old.len() * MAX_ROMANIZED + MAX_ROMANIZED)];
    let width = new.len() + 1;
    let mut cost = vec![0u32; (old.len() + 1) * width];
    for i in 0..=old.len() {
        for j in 0..width {
            if i == 0 || j == 0 {
                cost[i * width + j] = (i + j) as u32;
                continue;
            }
            let at = |i: usize, j: usize| cost[i * width + j];
            let (a, b) = (old[i - 1].folded, new[j - 1].folded);
            let mut best = (at(i - 1, j) + 1).min(at(i, j - 1) + 1).min(at(i - 1, j - 1) + u32::from(a != b));
            if is_hangul(a) && b.is_ascii_alphabetic() {
                for n in 2..=MAX_ROMANIZED.min(j) {
                    if !new[j - n].folded.is_ascii_alphabetic() {
                        break;
                    }
                    best = best.min(at(i - 1, j - n) + 1);
                }
            } else if a.is_ascii_alphabetic() && is_hangul(b) {
                for n in 2..=MAX_ROMANIZED.min(i) {
                    if !old[i - n].folded.is_ascii_alphabetic() {
                        break;
                    }
                    best = best.min(at(i - n, j - 1) + 1);
                }
            }
            cost[i * width + j] = best;
        }
    }
    let ends_alike = |j: usize| j > 0 && old.last().is_some_and(|l| l.folded == new[j - 1].folded);
    let row = &cost[old.len() * width..];
    // Taking in the first letter of the next word would lose the rest of that word.
    let ends_word = |j: usize| if j == 0 { at_word } else { new[j - 1].ends_word };
    let count = (0..width).min_by_key(|&j| (row[j], !ends_word(j), !ends_alike(j), usize::MAX - j)).unwrap_or(0);
    (count, ends_alike(count))
}

#[cfg(test)]
mod tests {
    use super::remainder;

    #[test]
    fn continues_behind_committed_words() {
        for (text, frozen, rest) in [
            ("오늘 회의가 너무", "", "오늘 회의가 너무"),
            ("오늘 회의가 너무", "오늘 회의", "가 너무"),
            ("오늘 회의가 너무", "오늘 회이가", " 너무"),
            ("이 API는 rate limit이 걸려", "이 API 는", " rate limit이 걸려"),
            ("Memory leak야. The application", "메모리 리크야", ". The application"),
            ("메모리 리크야. 이 앱이", "memory leak야.", " 이 앱이"),
            ("길어졌어, 그래서", "길어졌어.", " 그래서"),
            ("오늘 회의 너무 길어", "오늘 회의가", " 너무 길어"),
            ("content 확산 전략", "contents", " 확산 전략"),
            ("She is obsessed with", "She is a", " obsessed with"),
            ("오늘", "어늘 회이가", ""),
            ("", "오늘", ""),
        ] {
            assert_eq!(remainder(text, frozen), rest, "{frozen:?} -> {text:?}");
        }
    }
}
