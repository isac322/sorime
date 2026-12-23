//! Merges the preedit of the input method with dictation text on the active input method context.
//!
//! The client always shows `its preedit + pending finals + interim remainder`. With no dictation
//! text pending every request is forwarded unchanged.

use crate::align::remainder;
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

/// Modifier, lock and Hangul/Latin toggle keys do not touch the text.
fn is_text_neutral(key: u32) -> bool {
    matches!(key, 29 | 42 | 54 | 56 | 58 | 69 | 70 | 94 | 97 | 100 | 122 | 125 | 126)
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
    if !frozen.is_empty() && !rest.contains(char::is_alphanumeric) { "" } else { rest }
}

struct Context {
    proxy: Rc<ZwpInputMethodContextV1>,
    activated: Instant,
    serial: Option<u32>,
    /// Text was entered since the activation or the last key that can leave an empty text.
    written: bool,
    /// The client has reported text around the cursor. Terminals never do.
    reports_text: bool,
}

impl Context {
    fn ready_at(&self) -> Instant {
        self.activated + if self.serial.is_some() { SETTLE } else { SETTLE_SILENT }
    }
}

pub struct Overlay {
    context: Option<Context>,
    /// Preedit last requested by the input method.
    composing: String,
    last_typed: Instant,
    /// Whether a segment has begun that has no final yet.
    in_segment: bool,
    /// The current segment is separated from the one before.
    spaced: bool,
    /// The last text came from dictation, not from the keyboard.
    follows_dictation: bool,
    /// Newest interim of the current segment, always the whole segment.
    interim: String,
    /// Leading part of the segment that was committed early and can no longer be revised.
    frozen: String,
    finals: String,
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
            in_segment: false,
            spaced: false,
            follows_dictation: false,
            interim: String::new(),
            frozen: String::new(),
            finals: String::new(),
            shown: false,
            after_blank: false,
            modifiers: 0,
        }
    }

    fn rest(&self) -> &str {
        let rest = unwritten(&self.interim, &self.frozen);
        if self.after_blank && self.finals.is_empty() { rest.trim_start() } else { rest }
    }

    fn pending_finals(&self) -> &str {
        if self.after_blank { self.finals.trim_start() } else { &self.finals }
    }

    fn pending(&self) -> bool {
        !self.finals.is_empty() || !self.rest().is_empty()
    }

    fn ready(&self) -> Option<&Context> {
        self.context.as_ref().filter(|c| c.ready_at() <= Instant::now())
    }

    fn written(&mut self) {
        self.after_blank = false;
        if let Some(c) = &mut self.context {
            c.written = true;
        }
    }

    // Dictation client

    fn set_segment(&mut self, text: &str) {
        if !self.in_segment {
            self.in_segment = true;
            self.spaced = self.follows_dictation;
        }
        self.interim.clear();
        if self.spaced && !text.is_empty() && !text.starts_with(char::is_whitespace) {
            self.interim.push(' ');
        }
        self.interim.push_str(text);
    }

    pub fn interim(&mut self, text: &str) {
        self.set_segment(text);
        self.update();
    }

    pub fn finish(&mut self, text: &str) {
        self.set_segment(text.trim_end());
        self.end_segment();
        self.update();
    }

    fn end_segment(&mut self) {
        self.follows_dictation |= !self.interim.is_empty();
        self.finals.push_str(unwritten(&self.interim, &self.frozen));
        self.interim.clear();
        self.frozen.clear();
        self.in_segment = false;
    }

    /// The dictation client went away: keep what it has said so far. Returns text that found no
    /// text field.
    pub fn hangup(&mut self) -> Option<String> {
        self.end_segment();
        if self.context.is_none() {
            return Some(mem::take(&mut self.finals)).filter(|t| !t.is_empty());
        }
        self.update();
        None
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
        c.proxy.send_commit_string(c.serial.unwrap_or(0), &self.composing);
        c.proxy.send_reset();
        self.composing.clear();
        self.written();
    }

    fn render(&mut self) {
        if self.composing.len() + self.finals.len() + self.rest().len() > MAX_PREEDIT {
            // Too long to be shown behind the composition.
            self.end_composition();
        }
        let Some(c) = self.ready() else { return };
        let (proxy, serial) = (c.proxy.clone(), c.serial.unwrap_or(0));
        if self.composing.is_empty() && !self.finals.is_empty() {
            commit(&proxy, serial, self.pending_finals());
            self.finals.clear();
            self.written();
        }
        let rest = self.rest();
        if rest.len() > MAX_PREEDIT {
            // Commit the older half. Its words are the least likely to be revised.
            let half = rest.floor_char_boundary(rest.len() - MAX_PREEDIT / 2);
            let cut = rest[..half]
                .rfind(char::is_whitespace)
                .filter(|i| *i > 0 && rest.len() - i <= MAX_PREEDIT)
                .unwrap_or(half);
            commit(&proxy, serial, &rest[..cut]);
            let end = self.interim.len() - (rest.len() - cut);
            self.frozen.clear();
            self.frozen.push_str(&self.interim[..end]);
            self.written();
        }
        let text = [&self.composing, self.pending_finals(), self.rest()].concat();
        if !text.is_empty() {
            let len = text.len() as u32;
            proxy.send_preedit_cursor(len as i32);
            proxy.send_preedit_styling(0, len, PREEDIT_STYLE_UNDERLINE);
        }
        // KWin commits the third argument itself when the focus leaves, so an emptied preedit has
        // to be sent even though commit_string already cleared the display.
        proxy.send_preedit_string(serial, &text, &text);
        self.shown = self.pending();
    }

    /// Commits the displayed dictation text because the user goes on typing behind it.
    fn freeze(&mut self) {
        if !self.shown || !self.composing.is_empty() {
            return;
        }
        let Some(c) = &self.context else { return };
        let serial = c.serial.unwrap_or(0);
        commit(&c.proxy, serial, &[self.pending_finals(), self.rest()].concat());
        c.proxy.send_preedit_string(serial, "", "");
        self.mark_frozen();
    }

    fn mark_frozen(&mut self) {
        self.finals.clear();
        self.frozen.clone_from(&self.interim);
        self.shown = false;
        self.written();
    }

    // Events from KWin

    pub fn activate(&mut self, proxy: &Rc<ZwpInputMethodContextV1>) {
        self.composing.clear();
        self.shown = false;
        self.after_blank = false;
        self.modifiers = 0;
        self.context = Some(Context {
            proxy: proxy.clone(),
            activated: Instant::now(),
            serial: None,
            written: false,
            reports_text: false,
        });
    }

    pub fn deactivate(&mut self) {
        self.reset();
        self.context = None;
    }

    /// The preedit is gone, and KWin or the client committed it.
    pub fn reset(&mut self) {
        self.composing.clear();
        if self.shown {
            self.mark_frozen();
        }
    }

    pub fn surrounding_text(&mut self, text: &str, cursor: u32, anchor: u32) {
        let Some(c) = &mut self.context else { return };
        c.reports_text |= !text.is_empty();
        // Terminals always report an empty text, and Qt does so for paragraphs over 2 kB.
        if (!text.is_empty() || !c.written)
            && let Some(before) = text.get(..cursor.min(anchor) as usize)
        {
            self.after_blank = before.chars().next_back().is_none_or(char::is_whitespace);
        }
    }

    pub fn commit_state(&mut self, serial: u32) {
        if let Some(c) = &mut self.context {
            c.serial = Some(serial);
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
        self.follows_dictation &= key == BACKSPACE;
        self.after_blank = is_blank_key(key) && self.modifiers == 0;
        if is_clearing_key(key)
            && let Some(c) = &mut self.context
            && c.reports_text
        {
            c.written = false;
        }
    }

    pub fn im_commit(&mut self, proxy: &ZwpInputMethodContextV1, serial: u32, text: &str) {
        self.last_typed = Instant::now();
        self.composing.clear();
        self.follows_dictation = false;
        self.written();
        // fcitx5 commits characters it does not compose, where kime passes the key on.
        self.after_blank = text.ends_with(char::is_whitespace);
        proxy.send_commit_string(serial, text);
        if self.pending() {
            self.render();
        }
    }

    pub fn im_preedit(&mut self, proxy: &ZwpInputMethodContextV1, serial: u32, text: &str, commit: &str) {
        self.last_typed = Instant::now();
        self.composing.clear();
        self.composing.push_str(text);
        self.follows_dictation &= text.is_empty();
        if self.pending() {
            self.render();
        } else {
            proxy.send_preedit_string(serial, text, commit);
        }
    }

    /// Whether cursor and styling requests of the input method describe the whole preedit.
    pub fn im_owns_preedit(&self) -> bool {
        !self.pending()
    }
}

fn commit(proxy: &ZwpInputMethodContextV1, serial: u32, mut text: &str) {
    while !text.is_empty() {
        let (head, tail) = text.split_at(text.floor_char_boundary(MAX_COMMIT));
        proxy.send_commit_string(serial, head);
        text = tail;
    }
}
