//! Bahasa pesan dari inti dan dari `src-tauri`. Teks sumbernya bahasa Indonesia dan sekaligus
//! menjadi kunci di `en.rs`, sama seperti di tampilan (`ui/js/i18n.js`).
//!
//! `t!("Isi subjek email.")` menghasilkan `&'static str`. `t!("{days} hari", days = n)`
//! menghasilkan `String`; `{days|day|days}` di terjemahannya memilih kata dari angkanya.

use std::{
    collections::HashMap,
    fmt::{Display, Write},
    sync::{
        LazyLock,
        atomic::{AtomicBool, Ordering},
    },
};

use serde::{Deserialize, Serialize};

use crate::en::EN;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Language {
    #[default]
    #[serde(rename = "id")]
    Indonesian,
    #[serde(rename = "en")]
    English,
}

impl Language {
    /// Kode untuk atribut `lang` di HTML.
    pub fn code(self) -> &'static str {
        match self {
            Self::Indonesian => "id",
            Self::English => "en",
        }
    }
}

static ENGLISH: AtomicBool = AtomicBool::new(false);
static TEXTS: LazyLock<HashMap<&str, &str>> = LazyLock::new(|| EN.iter().copied().collect());

/// Berlaku untuk seluruh aplikasi, karena hanya ada satu pengguna.
pub fn set(language: Language) {
    ENGLISH.store(language == Language::English, Ordering::Relaxed);
}

pub fn current() -> Language {
    match ENGLISH.load(Ordering::Relaxed) {
        true => Language::English,
        false => Language::Indonesian,
    }
}

/// Teks tanpa terjemahan tampil apa adanya. Kelengkapannya dijaga `scripts/check-language.mjs`.
pub fn text(source: &'static str) -> &'static str {
    translated(source, current())
}

fn translated(source: &'static str, language: Language) -> &'static str {
    match language {
        Language::English => TEXTS.get(source).copied().unwrap_or(source),
        Language::Indonesian => source,
    }
}

pub fn fill(source: &'static str, values: &[(&str, &dyn Display)]) -> String {
    filled(text(source), values)
}

/// Nilainya tidak dibaca lagi sebagai pola, jadi data berisi `{...}` tetap utuh.
fn filled(pattern: &str, values: &[(&str, &dyn Display)]) -> String {
    let mut out = String::with_capacity(pattern.len() + 32);
    let mut rest = pattern;
    while let Some((before, after)) = rest.split_once('{') {
        let (inside, tail) = after.split_once('}').unwrap_or((after, ""));
        out.push_str(before);
        let mut parts = inside.split('|');
        let name = parts.next().unwrap_or_default();
        let value = values.iter().find(|(n, _)| *n == name).map(|(_, value)| value);
        let _ = match (value, parts.next(), parts.next()) {
            (Some(value), Some(one), Some(many)) => {
                out.write_str(if value.to_string() == "1" { one } else { many })
            }
            (Some(value), ..) => write!(out, "{value}"),
            (None, ..) => write!(out, "{{{inside}}}"),
        };
        rest = tail;
    }
    out.push_str(rest);
    out
}

#[macro_export]
macro_rules! t {
    (@value $name:ident) => { $name };
    (@value $name:ident $value:expr) => { $value };
    ($text:literal) => { $crate::lang::text($text) };
    ($text:literal, $($name:ident $(= $value:expr)?),+ $(,)?) => {
        $crate::lang::fill(
            $text,
            &[$((stringify!($name), &$crate::t!(@value $name $($value)?) as &dyn ::std::fmt::Display)),+],
        )
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_placed_by_name_and_choose_the_word() {
        let pattern = "{name}: {count} {count|email|emails}";
        let fill = |count: i32, name: &str| filled(pattern, &[("count", &count), ("name", &name)]);
        assert_eq!(fill(1, "A"), "A: 1 email");
        assert_eq!(fill(2, "{count}"), "{count}: 2 emails");
    }

    #[test]
    fn indonesian_is_the_source_and_english_falls_back_to_it() {
        assert_eq!(translated("Isi subjek email.", Language::Indonesian), "Isi subjek email.");
        assert_eq!(translated("Isi subjek email.", Language::English), "Enter the email subject.");
        assert_eq!(translated("tidak ada di kamus", Language::English), "tidak ada di kamus");
    }
}
