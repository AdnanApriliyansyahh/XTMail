//! Mengubah potongan email dari server menjadi data yang siap disimpan.

use async_imap::imap_proto::BodyStructure;
use mail_parser::{MessageParser, MessagePart, decoders};
use serde::{Deserialize, Serialize};

/// Bagian teks yang lebih besar dari ini diperlakukan sebagai lampiran.
const MAX_TEXT: u32 = 3 * 1024 * 1024;
/// Nomor bagian untuk email yang seluruh isinya adalah satu lampiran.
pub(crate) const WHOLE_BODY: &str = "TEXT";
const MAX_REFS: usize = 50;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Address {
    pub name: String,
    pub addr: String,
}

#[derive(Debug, Default)]
pub(crate) struct Headers {
    pub message_id: Option<String>,
    /// References dan In-Reply-To, dari yang paling lama.
    pub refs: Vec<String>,
    pub subject: String,
    pub from: Option<Address>,
    pub to: Vec<Address>,
    pub cc: Vec<Address>,
    /// Hanya ada di draf dan email terkirim.
    pub bcc: Vec<Address>,
    pub reply_to: Vec<Address>,
    pub date: Option<i64>,
    /// Dikirim mesin, misalnya balasan otomatis saat cuti.
    pub automatic: bool,
    /// Laporan pengiriman (`multipart/report`).
    pub report: bool,
}

#[derive(Debug, PartialEq)]
pub(crate) struct Attachment {
    pub part: String,
    pub filename: String,
    pub mime: String,
    pub size: u32,
    pub content_id: Option<String>,
    pub inline: bool,
    pub content: Option<Vec<u8>>,
}

#[derive(Debug, Default)]
pub(crate) struct Body {
    pub text: String,
    pub html: Option<String>,
    pub attachments: Vec<Attachment>,
}

impl Body {
    pub fn snippet(&self) -> String {
        let mut out = String::new();
        for word in self.text.split_whitespace().take(60) {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(word);
        }
        out.chars().take(200).collect()
    }
}

/// Nomor bagian teks dan lampiran, dibaca dari BODYSTRUCTURE tanpa mengunduh isinya.
#[derive(Debug, Default, Clone, PartialEq, Eq, Hash)]
pub(crate) struct Layout {
    pub texts: Vec<TextPart>,
    pub files: Vec<FilePart>,
    /// Email tanpa multipart: header bagian "1" sama dengan header emailnya.
    pub single: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct TextPart {
    pub part: Vec<u32>,
    pub html: bool,
    /// Versi teks dari HTML di sebelahnya, jadi tidak perlu ditampilkan dua kali.
    pub alternative: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct FilePart {
    pub part: Vec<u32>,
    pub size: u32,
}

pub(crate) fn part_name(part: &[u32]) -> String {
    part.iter().map(u32::to_string).collect::<Vec<_>>().join(".")
}

impl Layout {
    pub fn new(root: &BodyStructure) -> Self {
        let mut layout =
            Self { single: !matches!(root, BodyStructure::Multipart { .. }), ..Self::default() };
        let start = if layout.single { vec![1] } else { vec![] };
        layout.walk(root, start, false);
        layout
    }

    fn walk(&mut self, node: &BodyStructure, part: Vec<u32>, alternative: bool) {
        match node {
            BodyStructure::Multipart { common, bodies, .. } => {
                let alternative = alternative
                    || common.ty.subtype.eq_ignore_ascii_case("alternative")
                        && bodies.iter().any(has_html);
                for (child, number) in bodies.iter().zip(1..) {
                    let mut part = part.clone();
                    part.push(number);
                    self.walk(child, part, alternative);
                }
            }
            BodyStructure::Text { common, other, .. } => {
                let html = common.ty.subtype.eq_ignore_ascii_case("html");
                let shown = html || common.ty.subtype.eq_ignore_ascii_case("plain");
                let named = |params: &Option<Vec<_>>, key: &str| {
                    params.iter().flatten().any(|(k, _): &(std::borrow::Cow<str>, _)| {
                        k.to_ascii_lowercase().starts_with(key)
                    })
                };
                let file = common.disposition.as_ref().is_some_and(|d| {
                    d.ty.eq_ignore_ascii_case("attachment") || named(&d.params, "filename")
                }) || named(&common.ty.params, "name");
                if shown && !file && other.octets <= MAX_TEXT {
                    let alternative = alternative && !html;
                    self.texts.push(TextPart { part, html, alternative });
                } else {
                    self.files.push(FilePart { part, size: other.octets });
                }
            }
            BodyStructure::Basic { other, .. } | BodyStructure::Message { other, .. } => {
                self.files.push(FilePart { part, size: other.octets });
            }
        }
    }
}

fn has_html(node: &BodyStructure) -> bool {
    match node {
        BodyStructure::Text { common, .. } => common.ty.subtype.eq_ignore_ascii_case("html"),
        BodyStructure::Multipart { bodies, .. } => bodies.iter().any(has_html),
        _ => false,
    }
}

fn addresses(list: Option<mail_parser::AddressList>) -> Vec<Address> {
    list.iter()
        .flat_map(|list| list.mailboxes())
        .filter_map(|m| {
            Some(Address {
                name: clean_line(m.name().unwrap_or_default()),
                addr: clean_line(m.address()?),
            })
        })
        .collect()
}

/// Satu baris tanpa karakter kontrol atau pembalik arah teks yang bisa menipu pembaca.
pub(crate) fn clean_line(text: &str) -> String {
    let visible = |c: &char| !matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    let text: String =
        text.chars().filter(visible).map(|c| if c.is_control() { ' ' } else { c }).collect();
    text.trim().to_owned()
}

/// Message-ID akan ditulis lagi ke header balasan dan perintah IMAP, jadi harus aman.
fn valid_id(id: &str) -> Option<String> {
    let id = id.trim().trim_matches(['<', '>']);
    let safe = |b: u8| b.is_ascii_graphic() && !matches!(b, b'<' | b'>' | b'"' | b'\\');
    (!id.is_empty() && id.len() <= 400 && id.bytes().all(safe)).then(|| id.to_owned())
}

/// Nilai sebuah header dalam huruf kecil, termasuk sambungan barisnya.
fn raw_header(raw: &[u8], name: &str) -> Option<String> {
    let text = String::from_utf8_lossy(raw).to_lowercase();
    let mut lines = text.lines().take_while(|l| !l.is_empty()).skip_while(|l| !l.starts_with(name));
    let mut value = lines.next()?[name.len()..].trim().to_owned();
    for more in lines.take_while(|l| l.starts_with([' ', '\t'])) {
        value.push(' ');
        value.push_str(more.trim());
    }
    Some(value)
}

pub(crate) fn headers(raw: &[u8]) -> Headers {
    let Some(message) = MessageParser::new().parse_headers(raw) else {
        return Headers::default();
    };
    let mut refs: Vec<String> = Vec::new();
    for list in [message.references(), message.in_reply_to()].into_iter().flatten() {
        for id in list.iter().filter_map(valid_id) {
            if !refs.contains(&id) {
                refs.push(id);
            }
        }
    }
    // Simpan yang pertama (awal percakapan) dan yang terakhir (yang dibalas).
    if refs.len() > MAX_REFS {
        refs.drain(1..=refs.len() - MAX_REFS);
    }
    Headers {
        message_id: message.message_id().and_then(valid_id),
        refs,
        subject: clean_line(message.subject().unwrap_or_default()),
        from: addresses(message.from()).into_iter().next(),
        to: addresses(message.to()),
        cc: addresses(message.cc()),
        bcc: addresses(message.bcc()),
        reply_to: addresses(message.reply_to()),
        date: message.date().filter(|d| d.is_valid()).map(|d| d.to_timestamp()),
        automatic: raw_header(raw, "auto-submitted:").is_some_and(|v| !v.starts_with("no"))
            || raw_header(raw, "x-autoreply:").is_some()
            || raw_header(raw, "x-autorespond:").is_some()
            || raw_header(raw, "precedence:").is_some_and(|v| v.contains("auto")),
        report: raw_header(raw, "content-type:").is_some_and(|v| v.contains("multipart/report")),
    }
}

/// Menggabungkan header sebuah bagian dengan isinya supaya bisa dibaca mail-parser.
fn join(mime: &[u8], content: &[u8]) -> Vec<u8> {
    let mut raw = mime.trim_ascii_end().to_vec();
    raw.extend_from_slice(if raw.is_empty() { b"\r\n" } else { b"\r\n\r\n" });
    raw.extend_from_slice(content);
    raw
}

/// Potongan yang diunduh untuk satu email: header bagian dan isinya.
pub(crate) type Fetched<'a> = (&'a [u8], &'a [u8]);

/// `texts` dan `files` berurutan sama dengan yang ada di `layout`.
pub(crate) fn body(layout: &Layout, texts: &[Fetched], files: &[&[u8]]) -> Body {
    let mut plain = String::new();
    let mut html = String::new();
    let mut extra = Vec::new();
    for (part, (mime, content)) in layout.texts.iter().zip(texts) {
        let raw = join(mime, content);
        let Some(message) = MessageParser::new().parse(&raw) else { continue };
        let Some(text) = message.root_part().text() else { continue };
        if part.html {
            html.push_str(&text);
        } else {
            push_paragraph(&mut plain, &text);
            if !part.alternative {
                extra.push((html.len(), text.into_owned()));
            }
        }
    }
    // Teks di luar HTML, misalnya catatan kaki milis, disisipkan di tempat asalnya.
    if !html.is_empty() {
        for (at, text) in extra.iter().rev() {
            html.insert_str(*at, &decoders::html::text_to_html(text));
        }
    }
    let attachments = layout
        .files
        .iter()
        .zip(files)
        .map(|(file, mime)| {
            let raw = join(mime, b"");
            let message = MessageParser::new().parse_headers(&raw);
            let part = message.as_ref().map(|m| m.root_part());
            let number = if layout.single { WHOLE_BODY.into() } else { part_name(&file.part) };
            attachment(part, number, file.size, None)
        })
        .collect();
    finish(plain, html, attachments)
}

/// Untuk server yang BODYSTRUCTURE-nya tidak terbaca: seluruh email sudah diunduh.
pub(crate) fn whole(raw: &[u8]) -> Body {
    let Some(message) = MessageParser::new().parse(raw) else { return Body::default() };
    let mut plain = String::new();
    for text in message.text_bodies() {
        push_paragraph(&mut plain, &text);
    }
    let has_html = message.html_body().any(|p| p.is_content_type("text", "html"));
    let html = if has_html { message.html_bodies().collect() } else { String::new() };
    // `attachments()` melewatkan gambar di dalam isi, jadi pilih sendiri dari semua bagian.
    let attachments = message
        .root()
        .parts()
        .filter(|p| !p.is_multipart() && (p.is_attachment() || !p.is_text()))
        .map(|part| {
            let content = part.decoded().into_owned();
            attachment(Some(part), String::new(), content.len() as u32, Some(content))
        })
        .collect();
    finish(plain, html, attachments)
}

pub(crate) fn html_to_text(html: &str) -> String {
    decoders::html::html_to_text(html)
}

fn push_paragraph(out: &mut String, text: &str) {
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(text);
}

fn finish(plain: String, html: String, mut attachments: Vec<Attachment>) -> Body {
    // Sebuah gambar hanya "di dalam isi" jika isinya memang merujuk ke sana.
    let lower = html.to_ascii_lowercase();
    for file in &mut attachments {
        file.inline = file.mime.starts_with("image/")
            && file
                .content_id
                .as_ref()
                .is_some_and(|id| lower.contains(&format!("cid:{}", id.to_ascii_lowercase())));
    }
    let text =
        if plain.trim().is_empty() && !html.is_empty() { html_to_text(&html) } else { plain };
    // NUL membuat SQLite memotong teks.
    let text = text.replace("\r\n", "\n").replace('\0', "");
    let html = (!html.is_empty()).then(|| html.replace('\0', ""));
    Body { text, html, attachments }
}

fn attachment(
    part: Option<MessagePart>,
    number: String,
    size: u32,
    content: Option<Vec<u8>>,
) -> Attachment {
    let mime = part
        .and_then(|p| p.content_type())
        .map(|t| format!("{}/{}", t.ctype(), t.subtype().unwrap_or("octet-stream")))
        .unwrap_or_else(|| "application/octet-stream".into())
        .to_ascii_lowercase();
    let base64 = part
        .and_then(|p| p.content_transfer_encoding())
        .is_some_and(|e| e.trim().eq_ignore_ascii_case("base64"));
    // base64 memakai 4 karakter untuk 3 byte, ditambah CRLF tiap 76 karakter.
    let size = if base64 && content.is_none() { (u64::from(size) * 57 / 78) as u32 } else { size };
    let fallback = match mime.as_str() {
        "message/rfc822" => "email.eml",
        "text/calendar" => "undangan.ics",
        "text/html" => "lampiran.html",
        "text/plain" => "lampiran.txt",
        _ => "lampiran",
    };
    Attachment {
        part: number,
        filename: safe_filename(part.and_then(|p| p.attachment_name()).unwrap_or(fallback)),
        mime: clean_line(&mime),
        size,
        content_id: part
            .and_then(|p| p.content_id())
            .map(|id| id.trim().trim_matches(['<', '>']).to_owned()),
        inline: false,
        content,
    }
}

/// Isi lampiran yang diunduh terpisah, setelah base64 atau quoted-printable dibuka.
pub(crate) fn decode(mime: &[u8], content: &[u8]) -> Vec<u8> {
    let raw = join(mime, b"");
    let encoding = MessageParser::new()
        .parse_headers(&raw)
        .map(|m| m.root_part().encoding())
        .unwrap_or(mail_parser::Encoding::None);
    encoding.decode(content).into_owned()
}

/// Nama file dari pengirim tidak boleh menentukan folder tujuan atau menipu mata.
pub(crate) fn safe_filename(name: &str) -> String {
    let name = clean_line(name);
    let name = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let name: String =
        name.chars().map(|c| if r#"<>:"|?*"#.contains(c) { '_' } else { c }).collect();
    // Windows membuang titik dan spasi di akhir nama.
    let name = name.trim_end_matches(['.', ' ']).trim_start();
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && ext.chars().count() <= 20 => (stem, Some(ext)),
        _ => (name, None),
    };
    let mut stem: String = stem.chars().take(120).collect();
    let device = stem.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    let numbered = |p: &str| {
        device.strip_prefix(p).is_some_and(|n| n.len() == 1 && n.as_bytes()[0].is_ascii_digit())
    };
    if matches!(device.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || numbered("COM")
        || numbered("LPT")
    {
        stem.insert(0, '_');
    }
    match (stem.is_empty(), extension) {
        (true, _) => "lampiran".into(),
        (_, Some(ext)) => format!("{stem}.{ext}"),
        (_, None) => stem,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filenames_cannot_escape_or_deceive() {
        for (input, expected) in [
            ("../../Windows/evil.exe", "evil.exe"),
            (r"C:\a\b.pdf", "b.pdf"),
            ("laporan\u{202e}fdp.exe", "laporanfdp.exe"),
            ("nota.pdf. . ", "nota.pdf"),
            ("a:b?.txt", "a_b_.txt"),
            ("CON.txt", "_CON.txt"),
            ("com1", "_com1"),
            ("..", "lampiran"),
            ("", "lampiran"),
            ("Penawaran Kamar.pdf", "Penawaran Kamar.pdf"),
        ] {
            assert_eq!(safe_filename(input), expected, "{input:?}");
        }
    }

    #[test]
    fn headers_are_decoded_and_ids_are_safe() {
        let h = headers(
            b"From: =?utf-8?B?QnVkaQ==?= <budi@contoh.id>\r\n\
              Subject: =?iso-8859-1?Q?Caf=E9?=\r\n baris dua\r\n\
              Message-ID: <a@x>\r\nReferences: <r1@x> <r2@x>\r\nIn-Reply-To: <r2@x>\r\n\
              Date: Sat, 26 Dec 2026 08:30:00 +0700\r\n\r\n",
        );
        assert_eq!(h.from, Some(Address { name: "Budi".into(), addr: "budi@contoh.id".into() }));
        assert_eq!(h.subject, "Café baris dua");
        assert_eq!(h.message_id.as_deref(), Some("a@x"));
        assert_eq!(h.refs, ["r1@x", "r2@x"]);
        assert_eq!(h.date, Some(1_798_248_600));
        assert_eq!(valid_id("a\" b@x"), None);
    }

    #[test]
    fn whole_message_keeps_text_html_and_files() {
        let raw = b"Content-Type: multipart/mixed; boundary=b\r\n\r\n--b\r\nContent-Type: text/html\r\n\r\n<p>Halo <img src=\"cid:logo\"></p>\r\n--b\r\nContent-Type: image/png\r\nContent-ID: <logo>\r\nContent-Transfer-Encoding: base64\r\n\r\nAAEC\r\n--b\r\nContent-Type: application/pdf; name=x.pdf\r\n\r\nPDF\r\n--b--\r\n";
        let body = whole(raw);
        assert!(body.html.unwrap().contains("Halo"));
        assert!(body.text.contains("Halo"));
        assert_eq!(body.attachments.len(), 2);
        assert!(body.attachments[0].inline && !body.attachments[1].inline);
        assert_eq!(body.attachments[0].content.as_deref(), Some(&[0, 1, 2][..]));
        assert_eq!(body.attachments[1].filename, "x.pdf");
    }
}
