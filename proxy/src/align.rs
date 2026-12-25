//! Finds where a revised transcript continues behind words that were already committed.

use sorime::text::{is_latin, is_letter, is_spaceless, is_word_end};

/// Letters compared at most. Older ones are assumed to line up.
const WINDOW: usize = 400;
/// Latin letters that one letter of another script may stand for, as in `리크` and `leak`.
const MAX_ROMANIZED: usize = 3;

struct Letter {
    folded: char,
    end: usize,
    ends_word: bool,
}

fn letters(text: &str) -> Vec<Letter> {
    text.char_indices()
        .filter(|(_, c)| is_letter(*c))
        .map(|(i, c)| {
            let end = i + c.len_utf8();
            Letter { folded: c.to_lowercase().next().unwrap_or(c), end, ends_word: is_word_end(c, text[end..].chars().next()) }
        })
        .collect()
}

fn is_other_script(c: char) -> bool {
    c.is_alphabetic() && !is_latin(c)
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
        let spaceless = text[..text.len() - rest.len()].chars().next_back().is_some_and(is_spaceless);
        let next = rest.find(|c: char| c.is_whitespace() || is_spaceless(c)).unwrap_or(rest.len());
        rest = &rest[if spaceless { 0 } else { next }..];
    }
    if frozen.ends_with(|c: char| !is_letter(c) && !c.is_whitespace()) {
        rest = rest.trim_start_matches(|c: char| !is_letter(c) && !c.is_whitespace());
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
            if is_other_script(a) && is_latin(b) {
                for n in 2..=MAX_ROMANIZED.min(j) {
                    if !is_latin(new[j - n].folded) {
                        break;
                    }
                    best = best.min(at(i - 1, j - n) + 1);
                }
            } else if is_latin(a) && is_other_script(b) {
                for n in 2..=MAX_ROMANIZED.min(i) {
                    if !is_latin(old[i - n].folded) {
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
    fn inv11_continues_behind_committed_words() {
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
            ("今日は会議があります", "今日の会議", "があります"),
            ("我们今天开会讨论", "我们金天", "开会讨论"),
            ("プッシュしてからデプロイ", "pushして", "からデプロイ"),
            ("Встреча завтра утром", "Встречи", " завтра утром"),
            ("नमस्ते दुनिया", "नमस्त", "े दुनिया"),
            ("مرحبا بالعالم اليوم", "مرحبا بالعلم", " اليوم"),
            ("สวัสดีครับวันนี้", "สวัสดีคับ", "วันนี้"),
        ] {
            assert_eq!(remainder(text, frozen), rest, "{frozen:?} -> {text:?}");
        }
    }
}
