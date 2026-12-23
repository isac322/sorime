//! Translations through the gettext of the C library. Catalogs are in `../share/locale` as seen from
//! the program, so that any installation prefix works.

use std::{
    env,
    ffi::{CStr, CString, c_char},
    fmt::Display,
    os::unix::ffi::OsStrExt,
};

const DOMAIN: &CStr = c"sorime";

unsafe extern "C" {
    fn bindtextdomain(domain: *const c_char, dir: *const c_char) -> *mut c_char;
    fn bind_textdomain_codeset(domain: *const c_char, codeset: *const c_char) -> *mut c_char;
    fn dgettext(domain: *const c_char, message: *const c_char) -> *mut c_char;
}

/// Has to run before other threads start.
pub fn init() {
    let dir = env::current_exe().ok().and_then(|exe| Some(exe.parent()?.parent()?.join("share/locale")));
    let dir = dir.and_then(|d| CString::new(d.as_os_str().as_bytes()).ok());
    // SAFETY: all strings are NUL-terminated and copied by the C library.
    unsafe {
        libc::setlocale(libc::LC_CTYPE, c"".as_ptr());
        libc::setlocale(libc::LC_MESSAGES, c"".as_ptr());
        if let Some(dir) = dir {
            bindtextdomain(DOMAIN.as_ptr(), dir.as_ptr());
        }
        bind_textdomain_codeset(DOMAIN.as_ptr(), c"UTF-8".as_ptr());
    }
}

pub fn tr(message: &str) -> String {
    let Ok(id) = CString::new(message) else { return message.into() };
    if message.is_empty() {
        // Stands for the header of the catalog.
        return String::new();
    }
    // SAFETY: the result is `id` or a string of the catalog, which stays loaded.
    unsafe { CStr::from_ptr(dgettext(DOMAIN.as_ptr(), id.as_ptr())) }.to_string_lossy().into_owned()
}

/// Translates a message and puts `value` in the place of `{}`.
pub fn trf(message: &str, value: impl Display) -> String {
    tr(message).replacen("{}", &value.to_string(), 1)
}
