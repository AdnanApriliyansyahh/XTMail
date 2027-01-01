//! Perkiraan risiko masuk folder Spam, dari isi email saja (KP-14). Penyedia menilai juga
//! reputasi dan keluhan penerima, jadi hasil ini bukan jaminan.

use serde::Serialize;

use crate::{html, t};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Low,
    Medium,
    High,
}

#[derive(Debug, Clone, Serialize)]
pub struct Spam {
    pub level: Level,
    /// Yang ditemukan, dari yang paling berpengaruh.
    pub findings: Vec<String>,
}

const WORDS: [&str; 44] = [
    "gratis",
    "klik di sini",
    "klik disini",
    "diskon besar",
    "promo terbatas",
    "uang tunai",
    "pinjaman",
    "tanpa jaminan",
    "tanpa syarat",
    "hadiah",
    "pemenang",
    "anda menang",
    "buruan",
    "100%",
    "uang kembali",
    "cepat kaya",
    "penghasilan tambahan",
    "kerja dari rumah",
    "judi",
    "slot",
    "kasino",
    "obat kuat",
    "pelangsing",
    "free",
    "winner",
    "act now",
    "click here",
    "limited time",
    "guaranteed",
    "cash",
    "viagra",
    "casino",
    "urgent",
    "congratulations",
    "risk free",
    "no obligation",
    "earn money",
    "make money",
    "bitcoin",
    "lottery",
    "prize",
    "cheap",
    "credit card",
    "buy now",
];

const SHORTENERS: [&str; 12] = [
    "bit.ly",
    "tinyurl.com",
    "goo.gl",
    "t.co",
    "ow.ly",
    "is.gd",
    "s.id",
    "cutt.ly",
    "rebrand.ly",
    "rb.gy",
    "shorturl.at",
    "tiny.cc",
];

/// Gmail memotong email yang HTML-nya lebih besar dari sekitar 102 KB.
const CLIPPED: usize = 100 * 1024;

fn found_words(text: &str) -> Vec<&'static str> {
    let plain: String = text
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '%' { c } else { ' ' })
        .collect();
    let plain = format!(" {} ", plain.split_whitespace().collect::<Vec<_>>().join(" "));
    WORDS.into_iter().filter(|w| plain.contains(&format!(" {w} "))).collect()
}

fn host(url: &str) -> Option<String> {
    let rest = url.trim().split_once("://")?.1;
    let host = rest.split(['/', '?', '#']).next()?.rsplit('@').next()?;
    let host = host.split(':').next()?.to_lowercase();
    Some(host.trim_start_matches("www.").to_owned()).filter(|h| !h.is_empty())
}

/// Alamat situs yang tertulis di teks link, jika teksnya memang berbentuk alamat.
fn written_host(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() || text.contains(char::is_whitespace) || text.contains('@') {
        return None;
    }
    let host = if text.contains("://") { host(text)? } else { host(&format!("http://{text}"))? };
    let (_, ending) = host.rsplit_once('.')?;
    (ending.len() >= 2 && ending.chars().all(|c| c.is_ascii_alphabetic())).then_some(host)
}

fn same_site(a: &str, b: &str) -> bool {
    a == b || a.ends_with(&format!(".{b}")) || b.ends_with(&format!(".{a}"))
}

/// Alamat dan teks tiap link. `html` sudah dibersihkan, jadi bentuknya seragam.
fn links(html: &str) -> Vec<(String, String)> {
    html.split("<a ")
        .skip(1)
        .filter_map(|piece| {
            let (tag, rest) = piece.split_once('>')?;
            let href = tag.split_once("href=\"")?.1.split('"').next()?.replace("&amp;", "&");
            let inside = rest.split("</a>").next().unwrap_or_default();
            Some((href, html::to_text(inside)))
        })
        .collect()
}

fn judge_subject(subject: &str) -> Vec<(u32, String)> {
    let mut out = Vec::new();
    // Nama variabel bukan bagian dari yang dibaca penerima.
    let text: String =
        subject.split("{{").map(|p| p.split_once("}}").map_or(p, |(_, rest)| rest)).collect();
    let letters = text.chars().filter(|c| c.is_alphabetic()).count();
    let capitals = text.chars().filter(|c| c.is_uppercase()).count();
    if letters >= 8 && capitals * 10 > letters * 6 {
        out.push((3, t!("Subjek hampir semuanya huruf besar.").into()));
    }
    if text.matches(['!', '?']).count() > 1 {
        out.push((1, t!("Subjek memakai lebih dari satu tanda seru atau tanda tanya.").into()));
    }
    let start = text.trim_start().to_lowercase();
    if ["re:", "fwd:", "fw:", "bls:"].iter().any(|p| start.starts_with(p)) {
        out.push((3, t!("Subjek dibuat seperti balasan, padahal ini email pertama.").into()));
    }
    if text.trim().chars().count() > 70 {
        out.push((1, t!("Subjek lebih dari 70 huruf, jadi terpotong di ponsel.").into()));
    }
    let words = found_words(&text);
    if !words.is_empty() {
        let points = words.len().min(3) as u32;
        out.push((points, t!("Kata yang sering ada di spam: {words}.", words = words.join(", "))));
    }
    out
}

fn judge_body(source: &str, body: &str) -> Vec<(u32, String)> {
    let mut out = Vec::new();
    let clean = html::outgoing(source, false, |id| Some(format!("cid:{id}")));
    let images = clean.matches("<img ").count();
    let length = body.chars().filter(|c| !c.is_whitespace()).count();
    if images > 0 && length < 100 {
        out.push((3, t!("Isinya hampir hanya gambar. Tambahkan teks yang menjelaskan.").into()));
    }
    let words = found_words(body);
    if words.len() >= 3 {
        let points = if words.len() >= 6 { 2 } else { 1 };
        let shown: Vec<_> = words.iter().take(8).copied().collect();
        out.push((
            points,
            t!("Banyak kata khas spam di isi email: {words}.", words = shown.join(", ")),
        ));
    }
    if body.contains("!!!") {
        out.push((1, t!("Ada tanda seru berturut-turut di isi email.").into()));
    }
    let links = links(&clean);
    let hosts: Vec<(String, &(String, String))> =
        links.iter().filter_map(|l| Some((host(&l.0)?, l))).collect();
    let short = |h: &str| SHORTENERS.contains(&h);
    if let Some((host, _)) = hosts.iter().find(|(h, _)| short(h)) {
        out.push((3, t!("Memakai pemendek link ({host}). Pakai alamat situs aslinya.", host)));
    }
    if let Some((target, written)) = hosts.iter().find_map(|(h, (_, text))| {
        Some((h, written_host(text)?)).filter(|(h, written)| !same_site(h, written))
    }) {
        out.push((3, t!("Link bertuliskan {written} tetapi membuka {target}.", written, target)));
    }
    if let Some((host, _)) = hosts.iter().find(|(h, _)| h.parse::<std::net::Ipv4Addr>().is_ok()) {
        out.push((3, t!("Link memakai alamat angka ({host}).", host)));
    }
    if links.iter().any(|(url, _)| url.to_lowercase().starts_with("http://")) {
        out.push((1, t!("Ada link tanpa https.").into()));
    }
    if links.len() > 15 {
        out.push((1, t!("Ada {count} link. Kurangi yang tidak perlu.", count = links.len())));
    }
    if source.len() > CLIPPED {
        out.push((1, t!("Kode HTML-nya lebih dari 100 KB, jadi Gmail akan memotongnya.").into()));
    }
    out
}

/// `source` adalah HTML, atau teks kosong untuk email teks biasa.
pub(crate) fn check(subjects: &[&str], source: &str, body: &str) -> Spam {
    let mut found: Vec<(u32, String)> = Vec::new();
    for (i, subject) in subjects.iter().enumerate() {
        for (points, text) in judge_subject(subject) {
            let text = if i == 0 { text } else { t!("Versi B: {text}", text) };
            found.push((points, text));
        }
    }
    found.extend(judge_body(source, body));
    found.sort_by_key(|(points, _)| std::cmp::Reverse(*points));
    let level = match found.iter().map(|(points, _)| points).sum::<u32>() {
        0..=2 => Level::Low,
        3..=5 => Level::Medium,
        _ => Level::High,
    };
    Spam { level, findings: found.into_iter().map(|(_, text)| text).collect() }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LONG: &str = "Kami mengundang Bapak dan Ibu untuk melihat ruang rapat baru di lantai \
        dua. Ruangannya cukup untuk empat puluh orang dan sudah termasuk makan siang.";

    #[test]
    fn an_ordinary_email_is_low_risk() {
        let html = format!(
            "<p>Halo {{{{nama}}}},</p><p>{LONG}</p><a href=\"https://www.hotel.id/rapat\">hotel.id</a>"
        );
        let spam = check(&["Ruang rapat baru untuk {{perusahaan}}"], &html, LONG);
        assert_eq!((spam.level, spam.findings.len()), (Level::Low, 0), "{:?}", spam.findings);
    }

    #[test]
    fn shouting_and_fake_replies_are_high_risk() {
        let spam = check(&["RE: GRATIS HADIAH UNTUK ANDA!!"], "", LONG);
        assert_eq!(spam.level, Level::High);
        assert_eq!(spam.findings.len(), 4, "{:?}", spam.findings);
        // Kata hanya dikenali utuh.
        assert!(found_words("Freelance di Slotermeer").is_empty());
        assert_eq!(found_words("Klik di sini, 100% GRATIS!"), ["gratis", "klik di sini", "100%"]);
    }

    #[test]
    fn misleading_links_are_named() {
        let html = "<a href=\"https://penipu.example/x\">www.bank.co.id</a>\
             <a href='http://bit.ly/abc'>promo</a><a href=\"https://10.0.0.1/\">x</a>\
             <a href=\"https://promo.hotel.id\">hotel.id</a><a href=\"mailto:a@b.id\">a@b.id</a>";
        let findings = check(&["Halo"], html, LONG).findings.join("\n");
        for part in ["bank.co.id tetapi membuka penipu.example", "bit.ly", "10.0.0.1", "https"] {
            assert!(findings.contains(part), "{part}: {findings}");
        }
        assert!(!findings.contains("hotel.id"));
    }

    #[test]
    fn an_image_needs_words_and_version_b_is_labelled() {
        let spam = check(&["Halo", "HALO SEMUANYA"], "<img src=\"cid:a@b\">", "Halo");
        assert_eq!(spam.level, Level::High);
        assert!(spam.findings.iter().any(|f| f.contains("hanya gambar")));
        assert!(spam.findings.iter().any(|f| f.starts_with("Versi B: ")));
    }
}
