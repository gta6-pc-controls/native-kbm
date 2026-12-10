//! The title's language: it asks the host for the user's locale
//! (`GetUserDefaultLocaleName`) and shows its text in that language.
//! `LARP_TITLE_LOCALE=<name>` (e.g. `en-US`) answers that name instead, so the
//! game can be played in another language than Windows'. Unset or empty: the
//! host answers, as before.

use std::sync::OnceLock;

use super::files::host;
use crate::HleModule;

/// The locale name asked for, as UTF-16 with its NUL, or `None` to ask the host.
fn wanted() -> Option<&'static [u16]> {
    static WANTED: OnceLock<Option<Vec<u16>>> = OnceLock::new();
    WANTED
        .get_or_init(|| {
            let name = std::env::var("LARP_TITLE_LOCALE").ok()?;
            let name = parse(&name)?;
            tracing::info!(locale = %name, "title locale: answering the title's locale as LARP_TITLE_LOCALE says");
            Some(name.encode_utf16().chain(std::iter::once(0)).collect())
        })
        .as_deref()
}

/// A usable locale name (`en-US`, `pt-BR`...): trimmed, ASCII letters, digits and dashes,
/// at most 84 characters (LOCALE_NAME_MAX_LENGTH with its NUL is 85).
fn parse(value: &str) -> Option<String> {
    let name = value.trim();
    let ok = !name.is_empty()
        && name.len() < 85
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    ok.then(|| name.replace('_', "-"))
}

/// Copies `name` (with its NUL) to `out` of `capacity` characters, like the host:
/// the count written with the NUL, or 0 when it does not fit.
fn answer(name: &[u16], out: *mut u16, capacity: i32) -> i32 {
    let length = name.len() as i32;
    if out.is_null() || capacity < length {
        return 0;
    }
    // SAFETY: the caller gave a buffer of `capacity` characters, at least `length`.
    unsafe { std::ptr::copy_nonoverlapping(name.as_ptr(), out, name.len()) };
    length
}

#[allow(non_snake_case)]
extern "system" fn GetUserDefaultLocaleName(out: *mut u16, capacity: i32) -> i32 {
    match wanted() {
        Some(name) => answer(name, out, capacity),
        None => host!("kernel32.dll", "GetUserDefaultLocaleName": extern "system" fn(*mut u16, i32) -> i32)(out, capacity),
    }
}

pub(crate) fn module() -> HleModule {
    HleModule {
        name: "locale",
        dlls: &["kernel32.dll", "kernelbase.dll", "api-ms-win-core-localization-*"],
        exports: vec![crate::hle_export!(GetUserDefaultLocaleName)],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_locale_names() {
        assert_eq!(parse(" en-US ").as_deref(), Some("en-US"));
        assert_eq!(parse("pt_BR").as_deref(), Some("pt-BR"));
        assert_eq!(parse(""), None);
        assert_eq!(parse("en US"), None);
        assert_eq!(parse(&"a".repeat(85)), None);
    }

    #[test]
    fn answers_like_the_host() {
        let name: Vec<u16> = "en-US\0".encode_utf16().collect();
        let mut out = [0u16; 8];
        assert_eq!(answer(&name, out.as_mut_ptr(), 8), 6);
        assert_eq!(&out[..6], &name[..]);
        assert_eq!(answer(&name, out.as_mut_ptr(), 5), 0);
        assert_eq!(answer(&name, std::ptr::null_mut(), 8), 0);
    }
}
