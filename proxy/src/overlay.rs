//! Merges the preedit of the input method with dictation text on the active input method context.
//!
//! The client always shows `its preedit + pending finals + interim remainder`. With no dictation
//! text pending every request is forwarded unchanged.

use crate::align::remainder;
use sorime::text::needs_space;
use std::{
    mem,
    rc::Rc,
    time::{Duration, Instant},
};
use wl_proxy::protocols::input_method_unstable_v1::zwp_input_method_context_v1::ZwpInputMethodContextV1;

const PREEDIT_STYLE_UNDERLINE: u32 = 5;
/// A composition older than this is committed before dictation text instead of growing with it.
const TYPING_IDLE: Duration = Duration::from_millis(500);
/// KWin sends `commit_state`, `reset` and another `commit_state` right behind `activate`. Text sent
/// before that `reset` would be lost.
const SETTLE: Duration = Duration::from_millis(10);
/// A restarted input method gets only `activate`.
const SETTLE_SILENT: Duration = Duration::from_millis(100);
/// Wayland messages are limited to 4096 bytes and preedit_string carries the text twice.
const MAX_PREEDIT: usize = 1800;
const MAX_COMMIT: usize = 3000;
/// A client that does not tell what it has entered, such as a terminal, may have dropped what it was
/// sent this shortly before it left the field. Nothing in the protocol tells, so this is a guess, and
/// the last word may appear twice. That is better than a lost word: between two views of Konsole on a
/// busy machine words were lost with 10 ms and none with 20 ms.
const SILENT: Duration = Duration::from_millis(20);
/// Messages that a client may be behind.
const MAX_HISTORY: usize = 100;

/// Modifier and lock keys, and keys that switch the typing mode, do not touch the text.
fn is_text_neutral(key: u32) -> bool {
    matches!(key, 29 | 42 | 54 | 56 | 58 | 69 | 70 | 85 | 93 | 94 | 97 | 100 | 122 | 125 | 126)
}

/// Tab, Enter, Space and keypad Enter.
fn is_blank_key(key: u32) -> bool {
    matches!(key, 15 | 28 | 57 | 96)
}

const BACKSPACE: u32 = 14;

/// Keys that can leave an empty text behind: Backspace, Enter, keypad Enter and Delete.
fn is_clearing_key(key: u32) -> bool {
    matches!(key, BACKSPACE | 28 | 96 | 111)
}

/// Bit of a modifier that turns other keys into shortcuts: Ctrl, left Alt and Meta.
fn shortcut_modifier(key: u32) -> u8 {
    match key {
        29 => 1,
        97 => 2,
        56 => 4,
        125 => 8,
        126 => 16,
        _ => 0,
    }
}

/// What is still to be entered of a segment whose beginning `frozen` was committed early.
fn unwritten<'a>(segment: &'a str, frozen: &str) -> &'a str {
    let rest = remainder(segment, frozen);
    // Punctuation alone would land behind the key press or in another field.
    if !frozen.is_empty() && !rest.contains(|c: char| c.is_alphanumeric() || is_symbol(c)) { "" } else { rest }
}

/// Currency signs, arrows, mathematical signs, pictures and emoji.
fn is_symbol(c: char) -> bool {
    matches!(c, '\u{20a0}'..='\u{2bff}' | '\u{1f000}'..='\u{1ffff}')
}

/// The active text field, as an input method sees it.
pub trait Field {
    fn commit(&self, serial: u32, text: &str);
    /// `commit` is what KWin enters by itself when the focus leaves.
    fn preedit(&self, serial: u32, text: &str, commit: &str);
    fn preedit_cursor(&self, index: i32);
    fn preedit_styling(&self, index: u32, length: u32, style: u32);
    /// Makes the input method forget its composition.
    fn reset_input_method(&self);
}

impl Field for ZwpInputMethodContextV1 {
    fn commit(&self, serial: u32, text: &str) {
        self.send_commit_string(serial, text);
    }

    fn preedit(&self, serial: u32, text: &str, commit: &str) {
        self.send_preedit_string(serial, text, commit);
    }

    fn preedit_cursor(&self, index: i32) {
        self.send_preedit_cursor(index);
    }

    fn preedit_styling(&self, index: u32, length: u32, style: u32) {
        self.send_preedit_styling(index, length, style);
    }

    fn reset_input_method(&self) {
        self.send_reset();
    }
}

struct Context {
    field: Rc<dyn Field>,
    /// A password field. Dictated text waits for another one.
    secret: bool,
    activated: Instant,
    serial: Option<u32>,
    /// Text was entered since the activation or the last key that can leave an empty text.
    written: bool,
    /// The client has reported text around the cursor. Terminals never do.
    reports_text: bool,
    /// The version of the text-input protocol that the client uses, once it is known. With 2, the
    /// client commits the preedit when it leaves the field. With 3, it drops the preedit, but KWin may
    /// have committed that before, and then has sent a reset.
    version: Option<u8>,
    /// The client has ended a preedit and said nothing since. It may be about to leave the field, and
    /// then drops what it is sent.
    was_reset: bool,
}

impl Context {
    fn ready_at(&self) -> Instant {
        self.activated + if self.serial.is_some() { SETTLE } else { SETTLE_SILENT }
    }
}

/// What was dictated and which part of it still has to be entered.
#[derive(Clone, Default)]
struct Speech {
    /// Whether a segment has begun that has no final yet.
    in_segment: bool,
    /// The end of the dictated text right before the current segment.
    before: Option<char>,
    /// The end of the last text if that came from dictation, not from the keyboard.
    dictated: Option<char>,
    /// Newest interim of the current segment, always the whole segment.
    interim: String,
    /// Leading part of the segment that was committed early and can no longer be revised.
    frozen: String,
    finals: String,
}

impl Speech {
    fn hear(&mut self, text: &str, is_final: bool) {
        if !self.in_segment {
            self.in_segment = true;
            self.before = self.dictated;
        }
        self.interim.clear();
        if self.before.is_some_and(|c| needs_space(c.encode_utf8(&mut [0; 4]), text)) {
            self.interim.push(' ');
        }
        self.interim.push_str(text);
        if is_final {
            self.dictated = self.interim.chars().next_back().or(self.dictated);
            self.finals.push_str(unwritten(&self.interim, &self.frozen));
            self.interim.clear();
            self.frozen.clear();
            self.in_segment = false;
        }
    }

    /// All of it is in a text field now.
    fn enter(&mut self) {
        self.finals.clear();
        self.frozen.clone_from(&self.interim);
    }
}

/// A message to the client. Those behind the last one that it has received have to be repeated.
struct Sent {
    /// When KWin had passed it on.
    arrived: Option<Instant>,
    /// What the client has entered since `History::base` if it leaves the field after this message.
    /// None: a key, whose effect is unknown, came later.
    text: Option<String>,
    /// The client shows dictation text.
    shown: bool,
    /// The state at that time.
    speech: Speech,
    /// Heard before the next message, with whether it is final.
    heard: Vec<(String, bool)>,
}

impl Sent {
    fn is_old(&self) -> bool {
        self.arrived.is_some_and(|at| at.elapsed() >= SILENT)
    }
}

#[derive(Default)]
struct History {
    /// The text before the cursor without what was sent since.
    base: Option<String>,
    /// Committed since `base`.
    committed: String,
    /// The text before the cursor as last reported.
    report: Option<String>,
    /// Never empty while there is a text field. The client has received the first one.
    sent: Vec<Sent>,
}

/// Who ended a preedit.
enum End {
    /// It has reported the text right before. It drops what KWin sent before it knew.
    Client,
    /// The field is gone after the client ended a preedit and said nothing since. It may have dropped
    /// what it was sent in between.
    ClientBefore,
    /// It ignores what comes later.
    KWin,
}

impl History {
    fn report(&mut self, before: &str) {
        self.report = Some(before.to_owned());
        let Some(last) = self.sent.last().filter(|s| !s.shown && s.text.as_ref() == Some(&self.committed)) else { return };
        let expected = self.base.as_ref().is_some_and(|base| before.strip_prefix(base.as_str()) == Some(&self.committed));
        // The user may have moved the cursor.
        if expected || self.committed.is_empty() || last.is_old() && before.ends_with(&self.committed) {
            // The client has received everything.
            self.sent.drain(..self.sent.len() - 1);
            self.sent[0].text = Some(String::new());
            self.committed.clear();
            self.base.clone_from(&self.report);
        }
    }

    /// Index of the last message that the client received before the preedit ended.
    fn last_received(&self, end: &End, reports_text: bool) -> usize {
        let told = || {
            let report = self.report.as_ref().filter(|_| reports_text)?;
            let entered = self.base.as_ref().and_then(|base| report.strip_prefix(base.as_str()));
            let exact = entered.and_then(|text| self.sent.iter().rposition(|s| s.text.as_deref() == Some(text)));
            // Without a known beginning, as in long paragraphs, the end of the report has to do.
            let ending = |s: &Sent| s.text.as_ref().filter(|text| report.ends_with(text.as_str())).map(String::len);
            let longest = || (0..self.sent.len()).filter_map(|i| Some((ending(&self.sent[i])?, i))).max();
            exact.or_else(|| longest().map(|(_, i)| i))
        };
        let received = match end {
            End::Client => told().or_else(|| self.sent.iter().rposition(Sent::is_old)),
            End::ClientBefore => self.sent.iter().rposition(Sent::is_old),
            End::KWin => self.sent.iter().rposition(|s| s.arrived.is_some()),
        };
        received.unwrap_or(0)
    }
}

pub struct Overlay {
    context: Option<Context>,
    /// Preedit last requested by the input method.
    composing: String,
    last_typed: Instant,
    speech: Speech,
    history: History,
    /// Numbers of messages: the last one, the last one with dictated text for good, the last one
    /// that KWin was asked about, and the last one that it has passed on.
    last: u64,
    last_commit: u64,
    last_asked: u64,
    last_arrived: u64,
    /// The client shows dictation text.
    shown: bool,
    /// The cursor is known to be at the start of the text or behind white space.
    after_blank: bool,
    /// Held keys, see `shortcut_modifier`.
    modifiers: u8,
}

impl Overlay {
    pub fn new() -> Self {
        Self {
            context: None,
            composing: String::new(),
            last_typed: Instant::now(),
            speech: Speech::default(),
            history: History::default(),
            last: 0,
            last_commit: 0,
            last_asked: 0,
            last_arrived: 0,
            shown: false,
            after_blank: false,
            modifiers: 0,
        }
    }

    fn rest(&self) -> &str {
        let rest = unwritten(&self.speech.interim, &self.speech.frozen);
        if self.after_blank && self.speech.finals.is_empty() { rest.trim_start() } else { rest }
    }

    fn pending_finals(&self) -> &str {
        if self.after_blank { self.speech.finals.trim_start() } else { &self.speech.finals }
    }

    /// All final text is in a text field.
    pub fn is_settled(&self) -> bool {
        self.speech.finals.is_empty() && self.last_commit <= self.last_arrived
    }

    fn pending(&self) -> bool {
        self.context.as_ref().is_some_and(|c| !c.secret) && self.has_text()
    }

    fn has_text(&self) -> bool {
        !self.speech.finals.is_empty() || !self.rest().is_empty()
    }

    fn ready(&self) -> Option<&Context> {
        self.context.as_ref().filter(|c| !c.secret && c.ready_at() <= Instant::now())
    }

    fn written(&mut self) {
        self.after_blank = false;
        if let Some(c) = &mut self.context {
            c.written = true;
        }
    }

    // Dictation client

    fn hear(&mut self, text: &str, is_final: bool) {
        self.speech.hear(text, is_final);
        if let Some(last) = self.history.sent.last_mut() {
            // An interim replaces the one before.
            last.heard.pop_if(|(_, is_final)| !*is_final);
            last.heard.push((text.to_owned(), is_final));
        }
    }

    pub fn interim(&mut self, text: &str) {
        self.hear(text, false);
        self.update();
    }

    pub fn finish(&mut self, text: &str) {
        self.hear(text.trim_end(), true);
        self.update();
    }

    /// The dictation client says nothing more: keep what it has said so far.
    pub fn hangup(&mut self) {
        let interim = mem::take(&mut self.speech.interim);
        self.finish(&interim);
    }

    /// After `hangup`: the text that found no text field. None: it is on its way to one.
    pub fn undelivered(&mut self) -> Option<String> {
        if self.context.as_ref().is_none_or(|c| c.secret) {
            let text = mem::take(&mut self.speech.finals);
            self.restart_history();
            return Some(text);
        }
        self.is_settled().then(String::new)
    }

    // Messages to the client

    /// Has to follow every message or group of messages to the client. `preedit` is what is entered
    /// if the client leaves the field now, besides the committed text.
    fn sent(&mut self, preedit: &str) {
        let text = Some([&self.history.committed, preedit].concat());
        self.history.sent.push(Sent { arrived: None, text, shown: self.shown, speech: self.speech.clone(), heard: Vec::new() });
        if self.history.sent.len() > MAX_HISTORY {
            self.history.sent.remove(0);
        }
        self.last += 1;
    }

    /// The client has received everything so far.
    fn restart_history(&mut self) {
        self.history = History::default();
        if self.context.is_some() {
            self.sent("");
            self.history.sent[0].arrived = Some(Instant::now());
        }
        self.last_commit = 0;
    }

    /// The number of the last message if KWin was not asked yet whether it has passed it on.
    pub fn ask(&mut self) -> Option<u64> {
        let new = self.last > self.last_asked;
        self.last_asked = self.last;
        new.then_some(self.last)
    }

    /// KWin has passed on all messages up to this one.
    pub fn arrived(&mut self, number: u64) {
        self.last_arrived = number;
        let first = self.last + 1 - self.history.sent.len() as u64;
        for (_, sent) in (first..=number).zip(&mut self.history.sent) {
            sent.arrived.get_or_insert_with(Instant::now);
        }
    }

    /// The preedit is gone, and KWin or the client may have committed it. What did not get into the
    /// field is said again.
    fn leave(&mut self, deactivated: bool) {
        let Some(c) = &self.context else { return };
        let committed = !(deactivated && c.version == Some(3));
        let end = match c.version {
            Some(2) if !deactivated => End::Client,
            Some(2) if c.was_reset => End::ClientBefore,
            _ => End::KWin,
        };
        let received = self.history.last_received(&end, c.reports_text);
        // The first one is known to be received from now on.
        self.history.sent.drain(..received);
        let sent = &self.history.sent;
        if !deactivated && !sent[0].shown && sent.len() > 1 && sent[1..].iter().all(|s| s.arrived.is_none()) {
            // Nothing was lost so far, and the rest arrives unless the field is deactivated.
            return;
        }
        let mut speech = sent[0].speech.clone();
        if sent[0].shown && committed {
            speech.enter();
        }
        for (text, is_final) in sent.iter().flat_map(|s| &s.heard) {
            speech.hear(text, *is_final);
        }
        self.speech = speech;
        if mem::take(&mut self.shown) {
            self.written();
        }
        let report = self.history.report.take().filter(|_| matches!(end, End::Client));
        self.restart_history();
        if let Some(report) = report {
            self.history.report(&report);
        }
    }

    // Timers

    pub fn deadline(&self) -> Option<Instant> {
        let c = self.context.as_ref()?;
        if !self.pending() {
            None
        } else if self.ready().is_none() {
            Some(c.ready_at())
        } else if !self.composing.is_empty() {
            Some(self.last_typed + TYPING_IDLE)
        } else {
            (!self.shown).then(Instant::now)
        }
    }

    // Output

    pub fn update(&mut self) {
        if self.pending() && self.last_typed.elapsed() >= TYPING_IDLE {
            self.end_composition();
        }
        self.render();
    }

    fn end_composition(&mut self) {
        if self.composing.is_empty() {
            return;
        }
        let Some(c) = self.ready() else { return };
        // Input methods discard their composition on reset, so committing it here is not a duplicate.
        c.field.commit(c.serial.unwrap_or(0), &self.composing);
        c.field.reset_input_method();
        self.history.committed.push_str(&self.composing);
        self.composing.clear();
        self.written();
    }

    fn render(&mut self) {
        if self.composing.len() + self.speech.finals.len() + self.rest().len() > MAX_PREEDIT {
            // Too long to be shown behind the composition.
            self.end_composition();
        }
        let Some(c) = self.ready() else { return };
        let (field, serial) = (c.field.clone(), c.serial.unwrap_or(0));
        if self.composing.is_empty() && !self.speech.finals.is_empty() {
            let finals = self.pending_finals().to_owned();
            self.commit(&*field, serial, &finals);
            self.speech.finals.clear();
        }
        let rest = self.rest();
        if rest.len() > MAX_PREEDIT {
            // Commit the older half. Its words are the least likely to be revised.
            let half = rest.floor_char_boundary(rest.len() - MAX_PREEDIT / 2);
            let cut = rest[..half]
                .rfind(char::is_whitespace)
                .filter(|i| *i > 0 && rest.len() - i <= MAX_PREEDIT)
                .unwrap_or(half);
            let end = self.speech.interim.len() - (rest.len() - cut);
            let head = rest[..cut].to_owned();
            self.commit(&*field, serial, &head);
            self.speech.frozen.clear();
            self.speech.frozen.push_str(&self.speech.interim[..end]);
        }
        let text = [&self.composing, self.pending_finals(), self.rest()].concat();
        if !text.is_empty() {
            let len = text.len() as u32;
            field.preedit_cursor(len as i32);
            field.preedit_styling(0, len, PREEDIT_STYLE_UNDERLINE);
        }
        // KWin commits the third argument itself when the focus leaves, so an emptied preedit has
        // to be sent even though commit_string already cleared the display.
        field.preedit(serial, &text, &text);
        self.shown = self.pending();
        self.sent(&text);
    }

    fn commit(&mut self, field: &dyn Field, serial: u32, text: &str) {
        let mut rest = text;
        while !rest.is_empty() {
            let (head, tail) = rest.split_at(rest.floor_char_boundary(MAX_COMMIT));
            field.commit(serial, head);
            rest = tail;
        }
        self.history.committed.push_str(text);
        self.last_commit = self.last + 1;
        self.written();
    }

    /// Commits the displayed dictation text because the user goes on typing behind it.
    fn freeze(&mut self) {
        if !self.shown || !self.composing.is_empty() {
            return;
        }
        let Some(c) = &self.context else { return };
        let (field, serial) = (c.field.clone(), c.serial.unwrap_or(0));
        let text = [self.pending_finals(), self.rest()].concat();
        self.commit(&*field, serial, &text);
        field.preedit(serial, "", "");
        self.speech.enter();
        self.shown = false;
        self.sent("");
    }

    // Events from KWin

    pub fn activate(&mut self, field: Rc<dyn Field>) {
        self.composing.clear();
        self.shown = false;
        self.after_blank = false;
        self.modifiers = 0;
        self.context = Some(Context {
            field,
            secret: false,
            activated: Instant::now(),
            serial: None,
            written: false,
            reports_text: false,
            version: None,
            was_reset: false,
        });
        self.restart_history();
    }

    pub fn deactivate(&mut self) {
        self.composing.clear();
        self.leave(true);
        self.context = None;
        self.history = History::default();
    }

    pub fn set_secret(&mut self, secret: bool) {
        let Some(c) = &mut self.context else { return };
        c.secret = secret;
        if secret && mem::take(&mut self.shown) {
            c.field.preedit(c.serial.unwrap_or(0), "", "");
            self.sent("");
        }
    }

    pub fn reset(&mut self) {
        self.composing.clear();
        self.leave(false);
        if let Some(c) = &mut self.context {
            c.was_reset = true;
        }
    }

    pub fn surrounding_text(&mut self, text: &str, cursor: u32, anchor: u32) {
        let Some(c) = &mut self.context else { return };
        c.reports_text |= !text.is_empty();
        c.was_reset = false;
        // Terminals always report an empty text, and Qt does so for paragraphs over 2 kB.
        if (!text.is_empty() || !c.written)
            && let Some(before) = text.get(..cursor.min(anchor) as usize)
        {
            self.after_blank = before.chars().next_back().is_none_or(char::is_whitespace);
        }
        if let Some(before) = text.get(..cursor.min(anchor) as usize) {
            self.history.report(before);
        }
    }

    /// KWin sends this only for text-input-v2, before the first `commit_state`.
    pub fn preferred_language(&mut self) {
        if let Some(c) = &mut self.context {
            c.version = Some(2);
        }
    }

    pub fn commit_state(&mut self, serial: u32) {
        if let Some(c) = &mut self.context {
            c.serial = Some(serial);
            c.version.get_or_insert(3);
        }
    }

    /// A key on its way to the input method, which may consume it.
    pub fn key_to_im(&mut self, key: u32, pressed: bool) {
        self.last_typed = Instant::now();
        let modifier = shortcut_modifier(key);
        self.modifiers = if pressed { self.modifiers | modifier } else { self.modifiers & !modifier };
        if pressed && !is_text_neutral(key) {
            self.freeze();
        }
    }

    // Requests from the input method

    /// A key that reaches the client.
    pub fn key_from_im(&mut self, key: u32, pressed: bool) {
        self.last_typed = Instant::now();
        if !pressed || is_text_neutral(key) {
            return;
        }
        self.freeze();
        self.speech.dictated = self.speech.dictated.filter(|_| key == BACKSPACE);
        self.history.base = None;
        self.history.report = None;
        self.history.committed.clear();
        for sent in &mut self.history.sent {
            sent.text = None;
        }
        self.sent("");
        self.after_blank = is_blank_key(key) && self.modifiers == 0;
        if is_clearing_key(key)
            && let Some(c) = &mut self.context
            && c.reports_text
        {
            c.written = false;
        }
    }

    pub fn im_commit(&mut self, field: &dyn Field, serial: u32, text: &str) {
        self.last_typed = Instant::now();
        self.composing.clear();
        self.speech.dictated = None;
        self.written();
        // fcitx5 commits characters it does not compose, where kime passes the key on.
        self.after_blank = text.ends_with(char::is_whitespace);
        field.commit(serial, text);
        self.history.committed.push_str(text);
        if self.pending() && self.ready().is_some() {
            self.render();
        } else {
            self.sent("");
        }
    }

    pub fn im_preedit(&mut self, field: &dyn Field, serial: u32, text: &str, commit: &str) {
        self.last_typed = Instant::now();
        self.composing.clear();
        self.composing.push_str(text);
        self.speech.dictated = self.speech.dictated.filter(|_| text.is_empty());
        if self.pending() {
            self.render();
        } else {
            field.preedit(serial, text, commit);
            self.sent(commit);
        }
    }

    /// Whether cursor and styling requests of the input method describe the whole preedit.
    pub fn im_owns_preedit(&self) -> bool {
        !self.pending()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, thread::sleep};

    const A: u32 = 30;

    /// A text field together with what KWin does for it.
    #[derive(Default)]
    struct Editor {
        text: RefCell<String>,
        preedit: RefCell<(String, String)>,
    }

    impl Field for Editor {
        fn commit(&self, _: u32, text: &str) {
            assert!(text.len() <= MAX_COMMIT, "Wayland closes the connection");
            self.text.borrow_mut().push_str(text);
            self.preedit.take();
        }

        fn preedit(&self, _: u32, text: &str, commit: &str) {
            assert!(text.len() + commit.len() < 4000, "Wayland closes the connection");
            self.preedit.replace((text.into(), commit.into()));
        }

        fn preedit_cursor(&self, _: i32) {}
        fn preedit_styling(&self, _: u32, _: u32, _: u32) {}
        fn reset_input_method(&self) {}
    }

    impl Editor {
        fn text(&self) -> String {
            self.text.borrow().clone()
        }

        fn shows(&self) -> String {
            self.text() + &self.preedit.borrow().0
        }
    }

    fn focus(overlay: &mut Overlay) -> Rc<Editor> {
        let editor = Rc::new(Editor::default());
        overlay.activate(editor.clone());
        overlay.preferred_language();
        overlay.commit_state(1);
        sleep(SETTLE);
        overlay.update();
        editor
    }

    /// Everything reaches the client.
    fn arrive(overlay: &mut Overlay) {
        if let Some(number) = overlay.ask() {
            overlay.arrived(number);
        }
    }

    fn leave(overlay: &mut Overlay, editor: &Editor) {
        arrive(overlay);
        let commit = editor.preedit.take().1;
        editor.text.borrow_mut().push_str(&commit);
        overlay.deactivate();
    }

    fn press(overlay: &mut Overlay, editor: &Editor, letter: &str) {
        overlay.key_to_im(A, true);
        overlay.key_from_im(A, true);
        editor.text.borrow_mut().push_str(letter);
    }

    #[test]
    fn inv01_text_is_visible_while_speaking_and_corrected_in_place() {
        let mut o = Overlay::new();
        let e = focus(&mut o);
        for text in ["오늘", "오늘 회이", "오늘 회의가 long"] {
            o.interim(text);
            assert_eq!((e.shows().as_str(), e.text().as_str()), (text, ""));
        }
        o.finish("오늘 회의가 길어.");
        assert_eq!((e.shows(), e.text()), ("오늘 회의가 길어.".into(), "오늘 회의가 길어.".into()));
    }

    #[test]
    fn inv02_utterances_are_joined_as_their_scripts_are() {
        for (parts, all) in [(["Hello.", "Bye"], "Hello. Bye"), (["今日は", "会議です"], "今日は会議です"), (["วันนี้", "ประชุม"], "วันนี้ประชุม")] {
            let mut o = Overlay::new();
            let e = focus(&mut o);
            for part in parts {
                o.interim(part);
                o.finish(part);
            }
            assert_eq!(e.text(), all);
        }
    }

    #[test]
    fn inv04_input_method_is_forwarded_unchanged_without_dictation() {
        let mut o = Overlay::new();
        let e = focus(&mut o);
        assert!(o.im_owns_preedit());
        o.im_preedit(&*e, 1, "ㅎ", "x");
        assert_eq!(*e.preedit.borrow(), ("ㅎ".into(), "x".into()));
        o.im_commit(&*e, 1, "하");
        assert_eq!(e.text(), "하");
        assert!(o.deadline().is_none(), "nothing may wake up the proxy");
    }

    #[test]
    fn inv09_a_key_finds_the_dictated_text_already_entered() {
        let mut o = Overlay::new();
        let e = focus(&mut o);
        o.interim("one two");
        // The input method may keep the key to itself and compose.
        o.key_to_im(A, true);
        assert_eq!((e.text(), e.shows()), ("one two".into(), "one two".into()));
        o.im_preedit(&*e, 1, "ㅎ", "ㅎ");
        assert_eq!(e.shows(), "one twoㅎ");
    }

    #[test]
    fn inv10_only_text_that_is_not_final_changes() {
        let mut o = Overlay::new();
        let e = focus(&mut o);
        e.text.replace("mine ".into());
        o.interim("one twu");
        press(&mut o, &e, "!");
        o.interim("one two three");
        o.finish("one two three");
        assert_eq!(e.text(), "mine one twu! three");
    }

    #[test]
    fn inv11_focus_change_neither_loses_nor_repeats() {
        for (heard, all) in [("one two", "one two three four"), ("今日は", "今日は会議です"), ("Встреча", "Встреча завтра утром"), ("fine", "fine 😀")] {
            let mut o = Overlay::new();
            let first = focus(&mut o);
            o.interim(heard);
            leave(&mut o, &first);
            o.interim(all);
            let second = focus(&mut o);
            o.finish(all);
            assert_eq!(first.text() + &second.text(), all);
            assert!(!o.is_settled(), "it must not be acknowledged yet");
            arrive(&mut o);
            assert!(o.is_settled());
        }
    }

    /// The client handles a click, tells what the field contains, and ends the preedit. It drops
    /// what KWin has sent since the click.
    #[test]
    fn inv11_words_sent_while_the_client_leaves_are_said_again() {
        let texts = ["one", "one two", "one two three."];
        // Before the text, how many of `texts` the client receives, and whether it reports text.
        for (mine, received, reports) in [("", 1, true), ("mine ", 0, true), ("mine ", 1, true), ("mine ", 2, true), ("mine ", 3, true), ("$ ", 1, false)] {
            for composing in ["", "か"] {
                let mut o = Overlay::new();
                let first = focus(&mut o);
                first.text.replace(mine.into());
                let report = |o: &mut Overlay| {
                    let text = if reports { first.text() } else { String::new() };
                    o.surrounding_text(&text, text.len() as u32, text.len() as u32);
                };
                report(&mut o);
                o.im_preedit(&*first, 1, composing, composing);
                let mut left = (first.text(), first.preedit.borrow().1.clone());
                for (n, text) in texts.into_iter().enumerate() {
                    if n == received && !reports {
                        // Such a client is known to have received only what is a little older.
                        arrive(&mut o);
                        sleep(SILENT);
                    }
                    if n + 1 == texts.len() { o.finish(text) } else { o.interim(text) }
                    arrive(&mut o);
                    if n < received {
                        left = (first.text(), first.preedit.borrow().1.clone());
                        report(&mut o);
                    }
                }
                first.text.replace(left.0 + &left.1);
                first.preedit.take();
                report(&mut o);
                o.reset();
                o.deactivate();
                let second = focus(&mut o);
                o.last_typed -= TYPING_IDLE;
                o.update();
                let all = first.text() + &second.text();
                assert_eq!(all, format!("{mine}{composing}one two three."), "{received} received, composing {composing:?}");
                assert!(received == 0 || first.text().contains("one"), "it stays where it was seen");
            }
        }
    }

    /// The client ends the preedit right before it leaves the field, and text is sent in between.
    #[test]
    fn inv11_words_sent_around_the_reset_are_said_again() {
        let ends: [fn(&mut Overlay, &str); 2] = [Overlay::interim, Overlay::finish];
        for (end, before_reset) in ends.into_iter().flat_map(|end| [(end, false), (end, true)]) {
            let mut o = Overlay::new();
            let first = focus(&mut o);
            o.surrounding_text("", 0, 0);
            o.interim("one");
            arrive(&mut o);
            let entered = first.preedit.take().1;
            o.surrounding_text(&entered, 3, 3);
            if before_reset {
                end(&mut o, "one two");
                arrive(&mut o);
            }
            o.reset();
            if !before_reset {
                end(&mut o, "one two");
                arrive(&mut o);
            }
            o.deactivate();
            let second = focus(&mut o);
            o.hangup();
            assert_eq!(entered + &second.text(), "one two");
        }
    }

    /// The report before the reset still counts when the field is gone right after it.
    #[test]
    fn inv11_words_reported_before_the_reset_are_not_repeated() {
        let mut o = Overlay::new();
        let first = focus(&mut o);
        o.surrounding_text("", 0, 0);
        o.finish("one");
        arrive(&mut o);
        let entered = first.text();
        o.finish("two");
        o.surrounding_text(&entered, 3, 3);
        o.reset();
        o.deactivate();
        let second = focus(&mut o);
        assert_eq!(entered + &second.text(), "one two");
    }

    /// KWin commits the preedit before a click, and the client drops what is shown after that.
    #[test]
    fn inv11_words_shown_while_a_v3_client_leaves_are_said_again() {
        let mut o = Overlay::new();
        let first = Rc::new(Editor::default());
        o.activate(first.clone());
        o.commit_state(1);
        sleep(SETTLE);
        o.interim("one");
        arrive(&mut o);
        let entered = first.preedit.take().1;
        o.reset();
        o.interim("one two");
        arrive(&mut o);
        o.deactivate();
        let second = focus(&mut o);
        o.finish("one two three");
        assert_eq!((entered + &second.text()).as_str(), "one two three");
    }

    /// KWin ignores what comes after it has deactivated the field.
    #[test]
    fn inv11_words_sent_to_a_field_that_is_gone_are_said_again() {
        for end in [Overlay::interim, Overlay::finish] {
            let mut o = Overlay::new();
            let first = focus(&mut o);
            o.interim("one");
            arrive(&mut o);
            let entered = first.preedit.borrow().1.clone();
            end(&mut o, "one two");
            o.deactivate();
            let second = focus(&mut o);
            o.hangup();
            assert_eq!(entered + &second.text(), "one two");
        }
    }

    #[test]
    fn inv11_text_without_a_field_waits_or_comes_back() {
        let mut o = Overlay::new();
        o.finish("one");
        assert!(!o.is_settled(), "it must not be acknowledged yet");
        o.interim("two");
        let e = focus(&mut o);
        assert_eq!(e.shows(), "one two");
        leave(&mut o, &e);
        o.finish("two three");
        o.hangup();
        assert_eq!(o.undelivered().as_deref(), Some(" three"));
        assert!(o.is_settled());
        assert_eq!(e.text(), "one two");
    }

    #[test]
    fn inv11_password_fields_get_nothing() {
        let mut o = Overlay::new();
        let e = Rc::new(Editor::default());
        o.activate(e.clone());
        o.set_secret(true);
        o.commit_state(1);
        sleep(SETTLE);
        o.interim("hello");
        o.finish("hello");
        assert_eq!(e.shows(), "");
        assert!(o.deadline().is_none());
        o.im_preedit(&*e, 1, "ㅎ", "ㅎ");
        assert_eq!(e.shows(), "ㅎ", "typing goes on");
        leave(&mut o, &e);
        e.text.take();
        let next = focus(&mut o);
        assert_eq!((e.text(), next.text()), (String::new(), "hello".into()));
    }

    #[test]
    fn inv11_long_text_survives_the_message_limit() {
        for word in ["말 ", "字", "word "] {
            let all = word.repeat(2500).trim_end().to_owned();
            let mut o = Overlay::new();
            let e = focus(&mut o);
            for end in (0..all.len()).step_by(997) {
                o.interim(&all[..all.floor_char_boundary(end)]);
            }
            o.finish(&all);
            assert!(e.text() == all, "{word}");
        }
    }

    /// Stable transcripts, with keys and focus changes at random moments.
    #[test]
    fn inv09_inv11_typing_and_speaking_at_once_keep_everything() {
        let mut seed = 1u32;
        let mut random = |n: u32| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 16) % n
        };
        let words = ["오늘", "meeting", "会議", "встреча", "बैठक", "اجتماع", "ประชุม", "réunion"];
        for round in 0..300 {
            let spoken: Vec<_> = (0..12).map(|_| words[random(8) as usize]).collect();
            let mut o = Overlay::new();
            let (mut e, mut all, mut typed) = (focus(&mut o), String::new(), 0);
            for segment in spoken.chunks(4) {
                for n in 1..=segment.len() {
                    o.interim(&segment[..n].join(" "));
                    match random(4) {
                        0 => {
                            press(&mut o, &e, "#");
                            typed += 1;
                        }
                        1 if random(4) == 0 => {
                            leave(&mut o, &e);
                            all += &e.text();
                            e = focus(&mut o);
                        }
                        _ => {}
                    }
                }
                o.finish(&segment.join(" "));
            }
            o.hangup();
            arrive(&mut o);
            assert_eq!(o.undelivered().as_deref(), Some(""));
            all += &e.text();
            assert_eq!(all.matches('#').count(), typed, "round {round}");
            let letters = |text: &str| text.chars().filter(|c| !matches!(c, ' ' | '#')).collect::<String>();
            assert_eq!(letters(&all), letters(&spoken.concat()), "round {round}: {all}");
        }
    }
}
