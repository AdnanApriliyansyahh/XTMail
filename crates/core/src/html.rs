//! Membersihkan isi email sebelum ditampilkan (KM-3, IN-9).
//!
//! Hasilnya dibuka di iframe `sandbox` tanpa izin script, lewat alamat sendiri dengan
//! CSP sendiri. Pembersihan di sini adalah lapisan pertama, bukan satu-satunya.

use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use ammonia::{Builder, UrlRelative};

use crate::{lang, t};

/// Alamat halaman isi email. Di Windows, WebView2 membuka skema `mailview` lewat http. Nilai ini
/// juga ada di `ui/js/dom.js`.
pub const ORIGIN: &str =
    if cfg!(windows) { "http://mailview.localhost" } else { "mailview://localhost" };

pub struct Document {
    pub html: String,
    /// Nilai header `Content-Security-Policy`.
    pub csp: String,
}

pub(crate) struct Cleaned {
    pub html: String,
    /// Ada gambar dari internet yang tidak ditampilkan.
    pub blocked: bool,
}

const STYLE_PROPERTIES: &[&str] = &[
    "background",
    "background-color",
    "border",
    "border-bottom",
    "border-collapse",
    "border-color",
    "border-left",
    "border-radius",
    "border-right",
    "border-spacing",
    "border-style",
    "border-top",
    "border-width",
    "box-sizing",
    "clear",
    "color",
    "direction",
    "display",
    "float",
    "font",
    "font-family",
    "font-size",
    "font-style",
    "font-weight",
    "height",
    "letter-spacing",
    "line-height",
    "list-style",
    "list-style-type",
    "margin",
    "margin-bottom",
    "margin-left",
    "margin-right",
    "margin-top",
    "max-width",
    "min-width",
    "overflow-wrap",
    "padding",
    "padding-bottom",
    "padding-left",
    "padding-right",
    "padding-top",
    "table-layout",
    "text-align",
    "text-decoration",
    "text-decoration-color",
    "text-decoration-line",
    "text-indent",
    "text-transform",
    "vertical-align",
    "white-space",
    "width",
    "word-break",
    "word-wrap",
];

/// `images` memetakan Content-ID (huruf kecil) ke nomor lampiran.
pub(crate) fn clean(source: &str, images: HashMap<String, i64>, allow_remote: bool) -> Cleaned {
    let blocked = Arc::new(AtomicBool::new(false));
    let seen = blocked.clone();
    let html = sanitize(source, move |src| image(src, &images, allow_remote, &seen));
    Cleaned { html, blocked: blocked.load(Ordering::Relaxed) }
}

/// Isi email orang lain untuk dikutip. Gambar internet yang belum diizinkan dibuang,
/// supaya pelacak di dalamnya tidak ikut termuat dan terkirim.
pub(crate) fn quote(source: &str, allow_remote: bool) -> String {
    sanitize(source, move |src| match scheme(src).as_str() {
        "cid" => Some(src.trim().to_owned()),
        "http" | "https" if allow_remote => Some(src.trim().to_owned()),
        _ => None,
    })
}

fn scheme(url: &str) -> String {
    url.trim().split_once(':').map_or("", |(s, _)| s).to_ascii_lowercase()
}

fn is_link(url: &str) -> bool {
    matches!(scheme(url).as_str(), "http" | "https" | "mailto" | "tel")
}

fn sanitize(
    source: &str,
    image: impl Fn(&str) -> Option<String> + Send + Sync + 'static,
) -> String {
    let layout = ["align", "bgcolor", "height", "valign", "width"];
    let table = ["border", "cellpadding", "cellspacing"];
    Builder::default()
        .add_tags(["font", "u"])
        .add_tag_attributes("font", ["color", "face", "size"])
        .add_tag_attributes("table", layout)
        .add_tag_attributes("table", table)
        .add_tag_attributes("tr", layout)
        .add_tag_attributes("td", layout)
        .add_tag_attributes("th", layout)
        .add_tag_attributes("div", ["align"])
        .add_tag_attributes("p", ["align"])
        .add_tag_attributes("img", ["border"])
        .add_generic_attributes(["dir", "style"])
        .rm_tags(["area", "map"])
        .url_schemes(HashSet::from(["http", "https", "mailto", "tel", "cid", "data"]))
        .url_relative(UrlRelative::Deny)
        .link_rel(Some("noopener noreferrer"))
        .attribute_filter(move |element, attribute, value| match (element, attribute) {
            ("img", "src") => image(value).map(Cow::Owned),
            (_, "style") => Some(style(value)).filter(|s| !s.is_empty()).map(Cow::Owned),
            (_, "href" | "cite") => is_link(value).then_some(value.into()),
            _ => Some(value.into()),
        })
        .clean(source)
        .to_string()
}

/// Isi email yang ditulis pengguna, sebelum dikirim atau dipratinjau. Tampilannya
/// dipertahankan, termasuk `<style>` dan gambar internet, tetapi isi aktif dibuang.
/// `image` menerima Content-ID dan mengembalikan alamat penggantinya.
pub(crate) fn outgoing(
    source: &str,
    keep_style: bool,
    image: impl Fn(&str) -> Option<String> + Send + Sync + 'static,
) -> String {
    let layout = ["align", "bgcolor", "height", "valign", "width"];
    let mut builder = Builder::default();
    builder
        .add_tags(["font", "main", "section", "u"])
        .add_tag_attributes("font", ["color", "face", "size"])
        .add_tag_attributes("table", ["border", "cellpadding", "cellspacing", "role"])
        .add_tag_attributes("img", ["border"])
        .add_generic_attributes(["class", "dir", "id", "style"])
        .add_generic_attributes(layout)
        .rm_tags(["area", "map"])
        .add_clean_content_tags(["title"])
        .url_schemes(HashSet::from(["http", "https", "mailto", "tel", "cid"]))
        .url_relative(UrlRelative::Deny)
        .link_rel(None)
        .attribute_filter(move |element, attribute, value| match (element, attribute) {
            ("img", "src") => match scheme(value).as_str() {
                "cid" => {
                    let id = value.trim().split_once(':').map_or("", |(_, id)| id);
                    image(&percent_decode(id)).map(Cow::Owned)
                }
                "http" | "https" => Some(value.into()),
                _ => None,
            },
            (_, "style") => {
                let lower = value.to_ascii_lowercase();
                let risky = ["expression", "javascript:", "behavior", "-moz-binding"];
                (!risky.iter().any(|r| lower.contains(r))).then_some(value.into())
            }
            (_, "href" | "cite") => is_link(value).then_some(value.into()),
            _ => Some(value.into()),
        });
    if keep_style {
        builder.rm_clean_content_tags(["style"]).add_tags(["style"]);
    }
    // Warna latar templat biasanya ada di `<body>`, yang tidak ikut dalam potongan HTML.
    builder.clean(&body_as_div(source)).to_string()
}

fn body_as_div(source: &str) -> String {
    let lower = source.to_ascii_lowercase();
    let mut out = String::with_capacity(source.len());
    let mut at = 0;
    for (tag, replacement) in [("<body", "<div"), ("</body", "</div")] {
        if let Some(found) = lower[at..].find(tag) {
            out.push_str(&source[at..at + found]);
            out.push_str(replacement);
            at += found + tag.len();
        }
    }
    out.push_str(&source[at..]);
    out
}

/// Hal yang akan dibuang `outgoing`, supaya pengguna tahu sebelum mengirim.
pub(crate) fn removed(source: &str) -> Vec<&'static str> {
    let lower = source.to_ascii_lowercase();
    let tag = |names: &[&str]| {
        names.iter().any(|name| {
            lower.match_indices(&format!("<{name}")).any(|(at, found)| {
                lower[at + found.len()..].starts_with(|c: char| !c.is_alphanumeric())
            })
        })
    };
    let handler = lower.split('<').skip(1).any(|piece| {
        let inside = piece.split('>').next().unwrap_or_default();
        inside.split_whitespace().skip(1).any(|word| {
            word.strip_prefix("on")
                .and_then(|w| w.split_once('='))
                .is_some_and(|(name, _)| name.chars().all(|c| c.is_ascii_alphabetic()))
        })
    });
    [
        (tag(&["script"]) || handler, "script"),
        (tag(&["form", "input", "button", "select", "textarea"]), t!("formulir")),
        (
            tag(&["iframe", "object", "embed", "video", "audio", "svg"]),
            t!("video, SVG, atau halaman yang disematkan"),
        ),
        (tag(&["link"]), t!("file CSS dari luar")),
        (lower.contains("src=\"data:") || lower.contains("src='data:"), t!("gambar data:")),
    ]
    .into_iter()
    .filter_map(|(found, name)| found.then_some(name))
    .collect()
}

pub(crate) fn has_remote_image(html: &str) -> bool {
    let lower = html.to_ascii_lowercase();
    let near = |start: &str, sources: &[&str]| {
        lower.split(start).skip(1).any(|p| {
            let p = p.split('>').next().unwrap_or_default();
            sources.iter().any(|s| p.contains(s))
        })
    };
    near("<img", &["src=\"http", "src='http", "src=http"])
        || lower.contains("url(http")
        || lower.contains("url(\"http")
        || lower.contains("url('http")
        || lower.contains("url(&quot;http")
}

/// Versi teks dari isi HTML.
pub(crate) fn to_text(html: &str) -> String {
    // Tanpa ini, isi `<style>` ikut terbaca sebagai teks.
    let text = crate::parse::html_to_text(&outgoing(html, false, |_| None));
    let text = text.replace("\r\n", "\n").replace('\u{a0}', " ");
    let lines: Vec<&str> = text.lines().map(str::trim_end).collect();
    lines.join("\n").trim_matches('\n').to_owned()
}

/// Halaman email lengkap untuk dikirim.
pub(crate) fn page(body: &str, rich: bool) -> String {
    let style = match rich {
        true => " style=\"font-family:Arial,sans-serif;font-size:13px;line-height:1.5\"",
        false => "",
    };
    let lang = lang::current().code();
    format!(
        "<!doctype html>\n<html lang=\"{lang}\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width\">\n</head>\n\
         <body{style}>\n{body}\n</body>\n</html>\n"
    )
}

/// Pratinjau email yang ditulis. Gambar internet ditahan oleh CSP, bukan dihapus.
pub(crate) fn preview(page: &str, allow_remote: bool) -> Document {
    Document {
        html: page.replacen("<head>", "<head><base target=\"_blank\">", 1),
        csp: csp(allow_remote),
    }
}

fn csp(allow_remote: bool) -> String {
    let remote = if allow_remote { " https: http:" } else { "" };
    format!(
        "default-src 'none'; img-src {ORIGIN} data:{remote}; style-src 'unsafe-inline'; \
         base-uri 'none'; form-action 'none'; script-src 'none'; frame-src 'none'"
    )
}

fn image(
    source: &str,
    images: &HashMap<String, i64>,
    allow_remote: bool,
    blocked: &AtomicBool,
) -> Option<String> {
    let source = source.trim();
    let (scheme, rest) = source.split_once(':')?;
    match scheme.to_ascii_lowercase().as_str() {
        "cid" => {
            let id = images.get(&percent_decode(rest).to_lowercase())?;
            Some(format!("{ORIGIN}/image/{id}"))
        }
        "data" => {
            let mime = rest.split([';', ',']).next().unwrap_or_default().to_ascii_lowercase();
            is_safe_image(&mime).then(|| source.to_owned())
        }
        "http" | "https" if allow_remote => Some(source.to_owned()),
        "http" | "https" => {
            blocked.store(true, Ordering::Relaxed);
            None
        }
        _ => None,
    }
}

/// SVG sengaja tidak termasuk karena bisa memuat script.
pub(crate) fn is_safe_image(mime: &str) -> bool {
    matches!(
        mime,
        "image/png" | "image/jpeg" | "image/jpg" | "image/gif" | "image/webp" | "image/bmp"
    )
}

fn style(value: &str) -> String {
    let mut out = String::new();
    for declaration in value.split(';') {
        let Some((name, value)) = declaration.split_once(':') else { continue };
        let name = name.trim().to_ascii_lowercase();
        let lower = value.to_ascii_lowercase();
        // `\` bisa menyamarkan `url(`, dan komentar bisa memecahnya.
        let risky = ["url", "image", "expression", "\\", "/*", "@", "<", "var("];
        if STYLE_PROPERTIES.contains(&&*name) && !risky.iter().any(|r| lower.contains(r)) {
            out.push_str(&format!("{name}:{};", value.trim()));
        }
    }
    out
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = (bytes[i] == b'%')
            .then(|| text.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok()))
            .flatten();
        out.push(hex.unwrap_or(bytes[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub(crate) fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Teks biasa dengan link http yang bisa diklik.
pub(crate) fn from_text(text: &str) -> String {
    format!("<div class=\"teks\">{}</div>", linked(text))
}

/// Teks biasa sebagai HTML yang bisa berdiri sendiri di email.
pub(crate) fn text_to_html(text: &str) -> String {
    linked(text).replace('\n', "<br>")
}

fn linked(text: &str) -> String {
    let mut out = String::new();
    for piece in text.split_inclusive(char::is_whitespace) {
        let word = piece.trim_end();
        let start = ["https://", "http://"].iter().filter_map(|s| word.find(s)).min();
        let Some(start) = start else {
            out.push_str(&escape(piece));
            continue;
        };
        let link = word[start..]
            .trim_end_matches(['.', ',', ')', '>', ']', ';', ':', '!', '?', '"', '\'']);
        let end = start + link.len();
        let link = escape(link);
        out.push_str(&escape(&piece[..start]));
        out.push_str(&format!("<a href=\"{link}\" rel=\"noopener noreferrer\">{link}</a>"));
        out.push_str(&escape(&piece[end..]));
    }
    out
}

pub(crate) fn document(body: &str, plain: bool, allow_remote: bool) -> Document {
    // Email HTML dirancang untuk latar putih. Teks biasa boleh mengikuti mode gelap.
    // Latarnya tembus pandang supaya menyatu dengan panel yang menampilkannya.
    let (scheme, paper) = if plain { ("light dark", "transparent") } else { ("light", "Canvas") };
    let (lang, title) = (lang::current().code(), t!("Isi email"));
    Document {
        html: format!(
            "<!doctype html><html lang=\"{lang}\"><head><meta charset=\"utf-8\"><title>{title}</title>\
             <base target=\"_blank\"><style>\
             :root{{color-scheme:{scheme};background:{paper};color:CanvasText}}\
             body{{margin:16px;font:15px/1.55 system-ui,sans-serif;overflow-wrap:anywhere}}\
             img{{max-width:100%;height:auto}}\
             .teks{{white-space:pre-wrap}}\
             blockquote{{margin:0 0 0 8px;padding-left:12px;border-left:2px solid GrayText}}\
             </style></head><body>{body}</body></html>"
        ),
        csp: csp(allow_remote),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cleaned(html: &str) -> Cleaned {
        clean(html, HashMap::from([("logo@x".to_owned(), 7)]), false)
    }

    #[test]
    fn active_content_is_removed() {
        for attack in [
            "<script>alert(1)</script>",
            "<img src=x onerror=alert(1)>",
            "<a href=\"javascript:alert(1)\">x</a>",
            "<a href=\"JaVa\tScRiPt:alert(1)\">x</a>",
            "<a href=\"data:text/html,<script>alert(1)</script>\">x</a>",
            "<iframe src=\"https://jahat.id\"></iframe>",
            "<form action=\"https://jahat.id\"><input name=sandi></form>",
            "<svg onload=alert(1)><script>alert(1)</script></svg>",
            "<style>body{background:url(https://jahat.id)}</style>",
            "<meta http-equiv=refresh content=\"0;url=https://jahat.id\">",
            "<base href=\"https://jahat.id\">",
            "<object data=\"https://jahat.id\"></object><embed src=\"https://jahat.id\">",
            "<math><mtext><table><mglyph><style><img src onerror=alert(1)>",
            "<div style=\"background:url(https://jahat.id/a.png)\">x</div>",
            "<div style=\"background:u\\72l(https://jahat.id/a.png)\">x</div>",
            "<img src=\"data:image/svg+xml,<svg onload=alert(1)>\">",
            "<img srcset=\"https://jahat.id/a.png 2x\">",
            "<link rel=stylesheet href=\"https://jahat.id/a.css\">",
        ] {
            let out = cleaned(attack).html.to_lowercase();
            for bad in ["script", "alert", "onerror", "onload", "jahat", "<form", "<input", "svg"] {
                assert!(!out.contains(bad), "{attack} -> {out}");
            }
        }
    }

    #[test]
    fn remote_images_wait_for_permission() {
        let html = "<img src=\"https://x.id/lacak.gif\"><img src=\"CID:Logo%40x\">";
        let out = cleaned(html);
        assert!(out.blocked && !out.html.contains("lacak"));
        assert!(out.html.contains(&format!("{ORIGIN}/image/7")));
        let out = clean(html, HashMap::new(), true);
        assert!(!out.blocked && out.html.contains("https://x.id/lacak.gif"));
        assert!(!document("", false, false).csp.contains("https:"));
    }

    #[test]
    fn ordinary_formatting_survives() {
        let out = cleaned(
            "<table width=\"600\" style=\"color:#333;position:fixed\"><tr><td align=\"center\">\
             <b>Promo</b> <a href=\"https://x.id/?a=1&amp;b=2\">Lihat</a></td></tr></table>",
        )
        .html;
        assert!(out.contains("color:#333") && !out.contains("position"));
        assert!(out.contains("href=\"https://x.id/?a=1&amp;b=2\"") && out.contains("<b>Promo</b>"));
    }

    #[test]
    fn written_mail_keeps_its_look_but_not_active_content() {
        let source = "<!doctype html><html><head><title>Judul</title><style>.a{color:red}</style>\
            <link rel=stylesheet href=https://x.id/a.css></head>\
            <body style=\"background:#eee\" onload=\"alert(1)\"><h1 class=\"a\">Promo</h1>\
            <img src=\"https://x.id/a.png\"><img src=\"cid:Foto@x\"><img src=\"cid:hilang\">\
            <a href=\"javascript:alert(1)\">x</a><script>alert(1)</script>\
            <form><input name=a></form><td style=\"width:expression(alert(1))\"></body></html>";
        let known = |id: &str| (id == "Foto@x").then(|| format!("cid:{id}"));
        let out = outgoing(source, true, known);
        for kept in [
            "<style>.a{color:red}</style>",
            "background:#eee",
            "class=\"a\"",
            "https://x.id/a.png",
            "cid:Foto@x",
        ] {
            assert!(out.contains(kept), "{kept}: {out}");
        }
        for bad in ["alert", "onload", "hilang", "<input", "Judul", "a.css"] {
            assert!(!out.contains(bad), "{bad}: {out}");
        }
        assert_eq!(removed(source), ["script", "formulir", "file CSS dari luar"]);
        assert!(removed("<p class=\"on\">Online = ya, <b>on=1</b></p>").is_empty());
        assert!(has_remote_image(source) && !has_remote_image("<a href=\"http://x\">x</a>"));
        assert!(!outgoing(source, false, |_| None).contains("color:red"));
        let text = to_text(source);
        assert!(text.contains("Promo") && !text.contains("color"), "{text}");
    }

    #[test]
    fn quotes_drop_trackers_until_allowed() {
        let source = "<img src=\"https://x.id/lacak.gif\"><img src=\"cid:logo\"><b>Isi</b>";
        let out = quote(source, false);
        assert!(!out.contains("lacak") && out.contains("cid:logo") && out.contains("<b>Isi</b>"));
        assert!(quote(source, true).contains("lacak"));
    }

    #[test]
    fn plain_text_is_escaped_and_linked() {
        let out = from_text("Halo <b>\nLihat https://x.id/a?b=1&c=2.");
        assert!(out.contains("Halo &lt;b&gt;\n"));
        assert!(out.contains("<a href=\"https://x.id/a?b=1&amp;c=2\""));
        assert!(out.ends_with("</a>.</div>"));
    }
}
