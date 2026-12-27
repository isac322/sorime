//! Words that sound almost like a wake word. The user reads them, so that the training teaches the
//! detector to ignore them, and the second look compares with them.
use crate::{languages, text, wake::Word};
use pinyin::ToPinyin;
use std::collections::{HashMap, HashSet};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

/// Sounds that people mix up, each with the spellings that sound the same. The first spelling is
/// the one that replaces others. Sounds after `|` are replaced but do not replace others: they
/// would only add more of what is there already.
const VOWELS: &[&str] = &[
    // Hangul, as the letters of a decomposed syllable.
    "ᅡ ᅥ ᅦ=ᅢ ᅩ ᅮ ᅳ ᅵ | ᅣ ᅧ ᅨ=ᅤ ᅪ ᅬ=ᅫ=ᅰ ᅭ ᅯ ᅱ ᅲ ᅴ",
    "a e i=y o u=oo",
    "а е=э и=ы о у | я ё ю",
];
const CONSONANTS: &[&str] = &[
    "ᄀ=ᄁ=ᄏ ᄂ ᄃ=ᄄ=ᄐ ᄅ ᄆ ᄇ=ᄈ=ᄑ ᄉ=ᄊ ᄋ ᄌ=ᄍ=ᄎ ᄒ",
    "b=bb d=dd f=ff=ph g=gg h j k=c=cc=ck=kk=q l=ll m=mm n=nn p=pp r=rr s=ss=z=zz sh=sch t=tt v w ch=tch | th x",
    "б в г д ж з к л м н п р с т ф х ц ч ш=щ | й",
];
/// At the end of a syllable. `_` is a syllable without such a sound.
const ENDINGS: &[&str] = &["_ ᆨ=ᆩ=ᆪ=ᆰ=ᆿ ᆫ=ᆬ=ᆭ ᆯ=ᆲ=ᆳ=ᆴ=ᆶ ᆷ=ᆱ ᆸ=ᆵ=ᆹ=ᇁ ᆺ=ᆮ=ᆻ=ᆽ=ᆾ=ᇀ=ᇂ ᆼ"];
/// Whole syllables: people mix up those of a row and those of a column. `_` is an empty place.
const SYLLABLES: &[&[&str]] = &[
    &[
        "あ い う え お=を",
        "か き く け こ",
        "が ぎ ぐ げ ご",
        "さ し す せ そ",
        "ざ じ=ぢ ず=づ ぜ ぞ",
        "た ち つ て と",
        "だ _ _ で ど",
        "な に ぬ ね の",
        "は ひ ふ へ ほ",
        "ば び ぶ べ ぼ",
        "ぱ ぴ ぷ ぺ ぽ",
        "ま み む め も",
        "や _ ゆ _ よ",
        "ら り る れ ろ",
        "わ _ _ _ _",
    ],
    &[
        "きゃ きゅ きょ",
        "ぎゃ ぎゅ ぎょ",
        "しゃ しゅ しょ",
        "じゃ じゅ じょ",
        "ちゃ ちゅ ちょ",
        "にゃ にゅ にょ",
        "ひゃ ひゅ ひょ",
        "びゃ びゅ びょ",
        "ぴゃ ぴゅ ぴょ",
        "みゃ みゅ みょ",
        "りゃ りゅ りょ",
    ],
];
/// Pairs that sound the same in some languages, such as Spanish and German.
const ALIKE: &[&str] = &["b v", "v w", "f v", "g j", "h j", "k s", "k ch"];
/// A frequent character for each frequent syllable of Mandarin.
const CHARACTERS: &str = "的一是了在人有我他这中大来上国个到说们为子和你地出也年就那要下生会去之家学对可里后小么心多天而能好都然没日于起还发成作当想看文无开手用主行方如前所本见经头面公同三老从动两长民样现分将外但身些高进把此点月明全己话情部正定女给等很最便因被走四口教西平真听少关并内却代军产山太水万眼体别总才场书比员目报马活难安表车白应路感更反光王亲界风战许特觉服毛林度色爱让算论吃怎社六非连跟快条该领传红周办运强求品转空派满呢黄双片容找早则据若组落虽坏怕春黑跑票破盘冷热龙鸟牛狗虎楼桥草茶糖瓜桃脑牙腿肉骨汗泪窗梦魂波浪沙村港奶孙娃扔拉扛哭吵怒愁忙困饿疼松软粗宽窄浓嫩胖帅懒乖顺乱";

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Vowel,
    Consonant,
    Syllable,
    Other,
}

/// A part of the word that is replaced as a whole.
#[derive(Clone)]
struct Unit {
    text: String,
    /// The same for everything that sounds the same.
    sound: String,
    kind: Kind,
    /// What people mix it up with, as text and sound.
    others: Vec<(String, String)>,
}

/// The sounds of all tables by their spelling.
struct Sounds(HashMap<String, Unit>);

impl Sounds {
    fn new() -> Self {
        let mut all = Self(HashMap::new());
        for (rows, kind) in [(VOWELS, Kind::Vowel), (CONSONANTS, Kind::Consonant), (ENDINGS, Kind::Other)] {
            rows.iter().for_each(|row| all.add(row, kind));
        }
        for grid in SYLLABLES {
            let katakana: Vec<String> = grid.iter().map(|row| row.chars().map(katakana).collect()).collect();
            for grid in [grid.to_vec(), katakana.iter().map(String::as_str).collect()] {
                let cells: Vec<Vec<&str>> = grid.iter().map(|row| row.split(' ').collect()).collect();
                let columns = (0..cells[0].len()).map(|i| cells.iter().map(|row| row[i]).filter(|c| *c != "_").collect::<Vec<_>>().join(" "));
                let rows = cells.iter().map(|row| row.iter().filter(|c| **c != "_").copied().collect::<Vec<_>>().join(" "));
                rows.chain(columns).for_each(|line| all.add(&line, Kind::Syllable));
            }
        }
        all
    }

    fn add(&mut self, row: &str, kind: Kind) {
        let (offered, rest) = row.split_once(" | ").unwrap_or((row, ""));
        let spell = |sound: &str| -> Vec<String> { sound.split('=').map(|s| s.replace('_', "").nfd().collect()).collect() };
        let offered: Vec<_> = offered.split(' ').map(spell).collect();
        let others: Vec<_> = offered.iter().map(|s| (s[0].clone(), s[0].clone())).collect();
        for spellings in offered.into_iter().chain(rest.split_whitespace().map(spell)) {
            for text in &spellings {
                let unit = Unit { text: text.clone(), sound: spellings[0].clone(), kind, others: Vec::new() };
                self.0.entry(text.clone()).or_insert(unit).others.extend_from_slice(&others);
            }
        }
    }

    /// The longest known spelling at the start of `text`, with the marks on it.
    fn first(&self, text: &str) -> Option<Unit> {
        let ends = text.char_indices().map(|(i, c)| i + c.len_utf8()).take(4).collect::<Vec<_>>();
        let (end, unit) = ends.into_iter().rev().find_map(|end| Some((end, self.0.get(&text[..end])?)))?;
        let marks: usize = text[end..].chars().take_while(|c| is_combining_mark(*c)).map(char::len_utf8).sum();
        Some(Unit { text: text[..end + marks].to_owned(), ..unit.clone() })
    }
}

fn katakana(c: char) -> char {
    if ('ぁ'..='ゖ').contains(&c) { char::from_u32(c as u32 + 0x60).unwrap_or(c) } else { c }
}

/// Start and rest of a Mandarin syllable, without differences that many speakers do not make.
fn mandarin(c: char) -> Option<(&'static str, &'static str)> {
    let syllable = c.to_pinyin()?.plain();
    let start = syllable.find(['a', 'e', 'i', 'o', 'u', 'ü']).unwrap_or(0);
    let (start, rest) = syllable.split_at(start);
    let start = match start {
        "zh" => "z",
        "ch" => "c",
        "sh" => "s",
        start => start,
    };
    Some((start, rest.strip_suffix('g').filter(|r| r.ends_with("in") || r.ends_with("en")).unwrap_or(rest)))
}

fn character(c: char) -> Option<Unit> {
    let (start, rest) = mandarin(c)?;
    let near = CHARACTERS.chars().filter_map(|o| Some((o, mandarin(o)?))).filter(|(_, (s, r))| (*s == start) != (*r == rest));
    let others = near.map(|(o, (s, r))| (o.into(), format!("{s}{r}"))).collect();
    Some(Unit { text: c.into(), sound: format!("{start}{rest}"), kind: Kind::Syllable, others })
}

fn units(word: &Word) -> Vec<Unit> {
    let sounds = Sounds::new();
    let mandarin = languages::base(&word.language) == "zh";
    let spelled: String = word.text.to_lowercase().nfd().collect();
    let mut units: Vec<Unit> = Vec::new();
    let mut rest = spelled.as_str();
    while let Some(c) = rest.chars().next() {
        let unit = sounds.first(rest).or_else(|| character(c).filter(|_| mandarin));
        // A Hangul syllable without a last letter can get one.
        if ('\u{1161}'..='\u{1175}').contains(&c) && !rest[c.len_utf8()..].starts_with(|n| ('\u{11a8}'..='\u{11c2}').contains(&n)) {
            units.extend(unit);
            units.extend(sounds.0.get("").cloned());
            rest = &rest[c.len_utf8()..];
            continue;
        }
        let unit = unit.unwrap_or_else(|| {
            let sound = if text::is_letter(c) { c.to_string() } else { String::new() };
            // Only Han characters have a reading.
            let kind = if c.to_pinyin().is_some() { Kind::Syllable } else { Kind::Other };
            let marks: String = rest.chars().skip(1).take_while(|c| is_combining_mark(*c)).collect();
            Unit { text: format!("{c}{marks}"), sound, kind, others: Vec::new() }
        });
        rest = &rest[unit.text.len()..];
        units.push(unit);
    }
    // Letters of which nothing is known take the place of each other.
    let unknown = |u: &Unit| u.others.is_empty() && !u.sound.is_empty();
    let letters: Vec<_> = units.iter().filter(|u| unknown(u)).map(|u| (u.text.clone(), u.sound.clone())).collect();
    for unit in units.iter_mut().filter(|u| unknown(u)) {
        unit.others.clone_from(&letters);
    }
    units
}

fn is_alike(a: &str, b: &str) -> bool {
    ALIKE.iter().filter_map(|p| p.split_once(' ')).any(|p| p == (a, b) || p == (b, a))
}

/// A fixed order that looks random, the same on every computer.
fn hash(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(32)
}

/// All of them, also parts of the word, in an order that mixes them.
pub fn near_misses(word: &Word) -> Vec<String> {
    let units = units(word);
    let mut found = Found::new(&units);
    found.add_variants();
    found.add_parts();
    let mut words = found.words;
    words.sort_by_cached_key(|w| (hash(&format!("{} {w}", word.text)), w.clone()));
    words
}

/// Only the words that are as long as `word`.
pub fn variants(word: &Word) -> Vec<String> {
    let units = units(word);
    let mut found = Found::new(&units);
    found.add_variants();
    found.words
}

struct Found<'a> {
    units: &'a [Unit],
    /// The sounds of the words so far, and of the wake word itself.
    seen: HashSet<Vec<&'a str>>,
    words: Vec<String>,
}

impl<'a> Found<'a> {
    fn new(units: &'a [Unit]) -> Self {
        let mut found = Self { units, seen: HashSet::new(), words: Vec::new() };
        found.add(units.iter().map(|u| (u.text.as_str(), u.sound.as_str())));
        found.words.clear();
        found
    }

    /// Adds a word unless one that sounds the same is there.
    fn add(&mut self, parts: impl Iterator<Item = (&'a str, &'a str)>) {
        let (texts, sounds): (Vec<_>, Vec<_>) = parts.unzip();
        let sounds: Vec<_> = sounds.into_iter().filter(|s| !s.is_empty()).collect();
        if !sounds.is_empty() && self.seen.insert(sounds) {
            self.words.push(texts.concat().nfc().collect::<String>().trim().to_owned());
        }
    }

    fn add_variants(&mut self) {
        let units = self.units;
        for (i, unit) in units.iter().enumerate() {
            for (text, sound) in unit.others.iter().filter(|(_, sound)| !is_alike(sound, &unit.sound)) {
                self.add(units.iter().enumerate().map(|(k, u)| if k == i { (text.as_str(), sound.as_str()) } else { (&*u.text, &*u.sound) }));
            }
        }
    }

    /// Beginnings and ends, cut between syllables, and the words of a phrase.
    fn add_parts(&mut self) {
        let units = self.units;
        let starts = |i: &usize| match units[*i].kind {
            Kind::Syllable => true,
            Kind::Consonant => units.get(i + 1).is_some_and(|next| next.kind == Kind::Vowel),
            _ => units[i - 1].text == " ",
        };
        let cuts = (1..units.len()).filter(starts).flat_map(|i| [&units[..i], &units[i..]]);
        for part in cuts.chain(units.split(|u| u.text == " ")) {
            // A single letter is no word.
            if part.len() > 1 || part.iter().any(|u| u.kind == Kind::Syllable) {
                self.add(part.iter().map(|u| (u.text.as_str(), u.sound.as_str())));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(text: &str, language: &str) -> Word {
        Word { text: text.into(), language: language.into() }
    }

    #[test]
    fn inv02_every_script_has_near_misses() {
        for (text, language, near, same) in [
            ("소리메", "ko-KR", "소리네", "쏘리메"),
            ("hey computer", "en-US", "hey combuter", "hey komputer"),
            ("Привет", "ru-RU", "привот", "привет"),
            ("ひらけごま", "ja-JP", "ひらけどま", "ひらけごま"),
            ("コンピュータ", "ja-JP", "コンピョータ", "コンピュータ"),
            ("你好小明", "cmn-Hans-CN", "你好小林", "你好小名"),
            ("καλημέρα", "el-GR", "λαλημέρα", "καλημέρα"),
        ] {
            let all = near_misses(&word(text, language));
            assert!(all.iter().any(|w| w == near), "{text}: {all:?}");
            assert!(!all.iter().any(|w| w == same), "{same} sounds like {text}");
            assert!(all.len() > 20, "{text}: {all:?}");
            assert_eq!(all.iter().collect::<HashSet<_>>().len(), all.len());
        }
    }

    #[test]
    fn near_misses_have_the_parts_of_the_word() {
        for (text, language, parts) in [("아씨오", "ko", ["아", "씨오"]), ("hey jarvis", "en", ["hey jar", "jarvis"]), ("你好小明", "zh", ["你好", "小明"])] {
            let all = near_misses(&word(text, language));
            assert!(parts.iter().all(|p| all.iter().any(|w| w == p)), "{text}");
            assert!(variants(&word(text, language)).iter().all(|w| w.chars().count() + 1 >= text.chars().count()));
        }
    }
}
