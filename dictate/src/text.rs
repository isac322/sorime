//! Words and spaces in all writing systems. Nothing here may depend on a certain language.

use std::ops::RangeInclusive;

/// Letters of writing systems without spaces between words.
const SPACELESS: [RangeInclusive<char>; 11] = [
    '\u{0e00}'..='\u{0eff}', // Thai, Lao
    '\u{0f00}'..='\u{0fff}', // Tibetan
    '\u{1000}'..='\u{109f}', // Burmese
    '\u{1780}'..='\u{17ff}', // Khmer
    '\u{1980}'..='\u{19df}', // New Tai Lue
    '\u{3005}'..='\u{3007}', // 々〆〇
    '\u{3040}'..='\u{312f}', // Hiragana, Katakana, Bopomofo
    '\u{31f0}'..='\u{31ff}', // Katakana extension
    '\u{3400}'..='\u{9fff}', // Han
    '\u{f900}'..='\u{faff}', // Han
    '\u{20000}'..='\u{3ffff}', // Han
];

/// Marks that belong to the letter before them but do not count as alphabetic, such as the virama
/// of Hindi and the tone marks of Thai.
const MARKS: [RangeInclusive<char>; 9] = [
    '\u{0300}'..='\u{036f}',
    '\u{0483}'..='\u{0489}',
    '\u{0591}'..='\u{05c7}',
    '\u{0610}'..='\u{065f}',
    '\u{0900}'..='\u{0dff}',
    '\u{0e31}'..='\u{0e4e}',
    '\u{0eb1}'..='\u{0ece}',
    '\u{0f18}'..='\u{0fbc}',
    '\u{102b}'..='\u{17dd}',
];

pub fn is_spaceless(c: char) -> bool {
    SPACELESS.iter().any(|r| r.contains(&c)) && (c.is_alphabetic() || is_mark(c))
}

fn is_mark(c: char) -> bool {
    // Punctuation of these blocks.
    let other = matches!(c, '\u{05be}' | '\u{05c0}' | '\u{05c3}' | '\u{05c6}' | '\u{0964}' | '\u{0965}' | '\u{0970}' | '\u{0df4}')
        || matches!(c, '\u{0f3a}'..='\u{0f3d}' | '\u{0f85}' | '\u{104a}'..='\u{104f}' | '\u{10fb}' | '\u{1360}'..='\u{1368}' | '\u{1400}' | '\u{166d}'..='\u{1680}' | '\u{169b}' | '\u{169c}');
    // Joiners shape letters in Persian, Hindi and others.
    matches!(c, '\u{200c}' | '\u{200d}') || !c.is_alphanumeric() && !other && MARKS.iter().any(|r| r.contains(&c))
}

/// Whether a character is part of a word.
pub fn is_letter(c: char) -> bool {
    c.is_alphanumeric() || is_mark(c)
}

pub fn is_latin(c: char) -> bool {
    c.is_alphabetic() && matches!(c, '\0'..='\u{024f}' | '\u{1e00}'..='\u{1eff}')
}

/// Whether a word ends between two characters.
pub fn is_word_end(before: char, after: Option<char>) -> bool {
    match after {
        Some(after) if is_mark(after) => false,
        Some(after) => !is_letter(after) || is_spaceless(before) || is_spaceless(after),
        None => true,
    }
}

/// Whether two texts that were spoken one after the other are written with a space between them.
pub fn needs_space(before: &str, after: &str) -> bool {
    let (Some(a), Some(b)) = (before.chars().next_back(), after.chars().next()) else { return false };
    // Punctuation of Chinese and Japanese brings its own space.
    let wide = |c| matches!(c, '\u{3000}'..='\u{3004}' | '\u{3008}'..='\u{3020}' | '\u{30fb}' | '\u{ff01}'..='\u{ff0f}' | '\u{ff1a}'..='\u{ff20}' | '\u{ff3b}'..='\u{ff65}');
    !(a.is_whitespace() || b.is_whitespace() || wide(a) || wide(b) || is_spaceless(a) && is_spaceless(b))
}

/// Joins texts that were spoken one after the other.
pub fn join<T: AsRef<str>>(texts: impl IntoIterator<Item = T>) -> String {
    texts.into_iter().fold(String::new(), |mut all, text| {
        let text = text.as_ref().trim();
        if needs_space(&all, text) {
            all.push(' ');
        }
        all.push_str(text);
        all
    })
}

/// One line without control characters. Such characters could submit a line or run a command in a
/// terminal, and a line is the unit of the messages between the programs.
pub fn line(text: &str) -> String {
    let blank = |c: char| c.is_whitespace() || c.is_control();
    text.split(blank).filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" ")
}

/// Letters that only stand next to each other within a word have the same number. Korean attaches
/// particles to words of any writing system, and spaceless scripts have no visible words.
fn alphabet(c: char) -> Option<u32> {
    match c {
        _ if !is_letter(c) || is_spaceless(c) => None,
        '\u{1100}'..='\u{11ff}' | '\u{3130}'..='\u{318f}' | '\u{ac00}'..='\u{d7ff}' => None,
        _ if is_latin(c) => Some(0),
        '\u{0370}'..='\u{03ff}' | '\u{1f00}'..='\u{1fff}' => Some(1),
        '\u{0400}'..='\u{052f}' => Some(2),
        '\u{0600}'..='\u{06ff}' | '\u{0750}'..='\u{077f}' | '\u{08a0}'..='\u{08ff}' => Some(3),
        _ => Some(4 + (c as u32 >> 7)),
    }
}

fn within_word(before: Option<char>, after: Option<char>) -> bool {
    let (Some(a), Some(b)) = (before, after) else { return false };
    let (Some(x), Some(y)) = (alphabet(a), alphabet(b)) else { return is_mark(b) && is_letter(a) };
    is_mark(b) || x == y || a.is_numeric() || b.is_numeric()
}

/// Length of `prefix` at the start of `text`, in any case.
fn starts_with(text: &str, prefix: &str) -> Option<usize> {
    let mut chars = text.chars();
    let same = prefix.chars().all(|p| chars.next().is_some_and(|c| c == p || c.to_lowercase().eq(p.to_lowercase())));
    same.then(|| text.len() - chars.as_str().len())
}

/// Replaces whole words in any case.
pub fn replace(text: &str, from: &str, to: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let (mut pos, mut before) = (0, None);
    while let Some(c) = text[pos..].chars().next() {
        let found = starts_with(&text[pos..], from).filter(|len| {
            let after = text[pos + len..].chars().next();
            *len > 0 && !within_word(before, from.chars().next()) && !within_word(from.chars().next_back(), after)
        });
        let len = found.unwrap_or(c.len_utf8());
        out.push_str(if found.is_some() { to } else { &text[pos..pos + len] });
        pos += len;
        before = text[..pos].chars().next_back();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inv02_spaces_follow_the_writing_system() {
        for (parts, all) in [
            (["Hello.", "We go"], "Hello. We go"),
            (["오늘", "회의"], "오늘 회의"),
            (["今日は", "会議です"], "今日は会議です"),
            (["好的。", "OK"], "好的。OK"),
            (["วันนี้", "ประชุม"], "วันนี้ประชุม"),
            (["आज", "बैठक"], "आज बैठक"),
            (["اليوم", "اجتماع"], "اليوم اجتماع"),
            (["会議は", "Zoom"], "会議は Zoom"),
            (["", "a"], "a"),
        ] {
            assert_eq!(join(parts), all);
        }
    }

    #[test]
    fn inv02_replacement_respects_words_of_every_script() {
        for (text, from, to, result) in [
            ("깃허브에서 깃허브를", "깃허브", "GitHub", "GitHub에서 GitHub를"),
            ("git hub는 Git Hub", "git hub", "GitHub", "GitHub는 GitHub"),
            ("capital api APIs", "api", "API", "capital API APIs"),
            ("Übung ÜBUNG übungen", "übung", "X", "X X übungen"),
            ("Кот и который", "кот", "Кит", "Кит и который"),
            ("ギットハブで", "ギットハブ", "GitHub", "GitHubで"),
            ("कम कमल", "कम", "X", "X कमल"),
            ("가나다", "나", "", "가다"),
            ("aa a", "a", "a a", "aa a a"),
            ("İstanbul", "x", "y", "İstanbul"),
        ] {
            assert_eq!(replace(text, from, to), result, "{text}");
        }
    }

    #[test]
    fn inv12_a_text_is_one_harmless_line() {
        assert_eq!(line("ls\r\nrm -rf\u{2028}x\u{1b}[A\0 \u{85}y\t"), "ls rm -rf x [A y");
        assert_eq!(line("می\u{200c}خواهم नमस्ते"), "می\u{200c}خواهم नमस्ते");
    }
}
