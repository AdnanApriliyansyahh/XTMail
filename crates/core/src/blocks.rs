//! Rancangan editor blok (KP-12). Tampilan hanya mengirim data blok. HTML-nya disusun di
//! sini dengan tabel dan gaya langsung, yang paling luas didukung aplikasi email.

use serde::Deserialize;

use crate::{Error, Result, html, t};

const WIDTH: u32 = 600;
const PADDING: u32 = 32;
const FONT: &str = "font-family:Arial,Helvetica,sans-serif";
/// Teks putih di atas warna ini kontrasnya minimal 4,5:1.
const COLORS: [&str; 6] = ["#16653e", "#1d4f91", "#a63232", "#8a4b08", "#5b3a8c", "#141514"];
const MAX_BLOCKS: usize = 100;

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct Design {
    color: String,
    blocks: Vec<Block>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Align {
    #[default]
    Left,
    Center,
    Right,
}

impl Align {
    fn as_str(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Center => "center",
            Self::Right => "right",
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum Block {
    Heading {
        #[serde(default)]
        text: String,
        #[serde(default)]
        align: Align,
    },
    Text {
        #[serde(default)]
        text: String,
        #[serde(default)]
        align: Align,
    },
    Image {
        #[serde(default)]
        cid: String,
        #[serde(default)]
        alt: String,
        #[serde(default)]
        link: String,
        /// Persen dari lebar isi.
        #[serde(default)]
        width: u32,
    },
    Button {
        #[serde(default)]
        text: String,
        #[serde(default)]
        link: String,
        #[serde(default)]
        align: Align,
    },
    /// Gambar di samping teks.
    Columns {
        #[serde(default)]
        cid: String,
        #[serde(default)]
        alt: String,
        #[serde(default)]
        text: String,
        #[serde(default)]
        right: bool,
    },
    Divider,
    Space {
        #[serde(default)]
        height: u32,
    },
}

pub(crate) fn parse(text: &str) -> Result<Design> {
    let design: Design = serde_json::from_str(text)
        .map_err(|_| Error::invalid(t!("Rancangan email tidak bisa dibaca.")))?;
    if design.blocks.len() > MAX_BLOCKS {
        return Err(Error::invalid(t!(
            "Paling banyak {MAX_BLOCKS} blok dalam satu email.",
            MAX_BLOCKS
        )));
    }
    Ok(design)
}

/// Link dari pengguna. Alamat tanpa skema dianggap situs web.
fn address(link: &str) -> Option<String> {
    let link = link.trim();
    let lower = link.to_ascii_lowercase();
    if link.is_empty() || link.contains(char::is_whitespace) {
        return None;
    }
    if ["https://", "http://", "mailto:", "tel:"].iter().any(|s| lower.starts_with(s)) {
        return Some(html::escape(link));
    }
    // `javascript:` dan skema lain tidak pernah menjadi link.
    let before_path = link.split('/').next().unwrap_or_default();
    if before_path.contains(':') || !before_path.contains('.') {
        return None;
    }
    Some(html::escape(&format!("https://{link}")))
}

/// `**tebal**`, `[teks](alamat)`, dan baris baru. Selain itu teks biasa.
fn inline(text: &str, color: &str) -> String {
    let mut out = String::new();
    let mut bold = false;
    let pieces: Vec<&str> = text.split("**").collect();
    let last = pieces.len() - 1;
    for (i, piece) in pieces.iter().enumerate() {
        out.push_str(&with_links(piece, color));
        if i == last {
            break;
        }
        // Penanda terakhir yang tidak berpasangan tetap ditulis apa adanya.
        if !bold && i + 1 == last {
            out.push_str("**");
        } else {
            out.push_str(if bold { "</strong>" } else { "<strong>" });
            bold = !bold;
        }
    }
    out.replace("\r\n", "\n").replace('\n', "<br>")
}

fn with_links(text: &str, color: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        let found = rest[open + 1..].split_once("](").and_then(|(label, after)| {
            let (link, tail) = after.split_once(')')?;
            let valid = !label.contains(['[', '\n']) && !label.trim().is_empty();
            Some((label, address(link).filter(|_| valid)?, tail))
        });
        match found {
            Some((label, link, tail)) => {
                out.push_str(&html::escape(&rest[..open]));
                out.push_str(&format!(
                    "<a href=\"{link}\" style=\"color:{color}\">{}</a>",
                    html::escape(label)
                ));
                rest = tail;
            }
            None => {
                out.push_str(&html::escape(&rest[..=open]));
                rest = &rest[open + 1..];
            }
        }
    }
    out.push_str(&html::escape(rest));
    out
}

fn image(cid: &str, alt: &str, width: u32) -> String {
    format!(
        "<img src=\"cid:{}\" alt=\"{}\" width=\"{width}\" \
         style=\"display:block;width:100%;max-width:{width}px;height:auto;border:0\">",
        html::escape(cid),
        html::escape(alt)
    )
}

fn row(padding: &str, align: Align, inside: &str) -> String {
    let align = align.as_str();
    format!(
        "<tr><td align=\"{align}\" style=\"padding:{padding};text-align:{align}\">{inside}</td></tr>\n"
    )
}

fn block(block: &Block, color: &str) -> String {
    let inner = WIDTH - 2 * PADDING;
    let side = format!("8px {PADDING}px");
    match block {
        Block::Heading { text, .. } | Block::Text { text, .. } if text.trim().is_empty() => {
            String::new()
        }
        Block::Heading { text, align } => row(
            &format!("16px {PADDING}px 4px"),
            *align,
            &format!(
                "<h1 style=\"margin:0;{FONT};font-size:24px;line-height:1.3;color:#141514\">{}</h1>",
                inline(text.trim(), color)
            ),
        ),
        Block::Text { text, align } => row(&side, *align, &paragraph(text, color)),
        Block::Image { cid, .. } if cid.is_empty() => String::new(),
        Block::Image { cid, alt, link, width } => {
            let width = inner * (*width).clamp(20, 100) / 100;
            let picture = image(cid, alt, width);
            let picture = match address(link) {
                Some(link) => format!("<a href=\"{link}\">{picture}</a>"),
                None => picture,
            };
            // Lebar tabel menahan gambar di Outlook, yang mengabaikan max-width.
            let table = format!(
                "<table role=\"presentation\" width=\"{width}\" cellpadding=\"0\" cellspacing=\"0\" \
                 align=\"center\" style=\"width:100%;max-width:{width}px\"><tr><td>{picture}</td>\
                 </tr></table>"
            );
            row(&side, Align::Center, &table)
        }
        Block::Button { text, link, align } => {
            let (Some(link), false) = (address(link), text.trim().is_empty()) else {
                return String::new();
            };
            let button = format!(
                "<a href=\"{link}\" style=\"display:inline-block;padding:12px 24px;\
                 background-color:{color};border-radius:6px;{FONT};font-size:15px;\
                 font-weight:bold;line-height:1.2;color:#ffffff;text-decoration:none\">{}</a>",
                html::escape(text.trim())
            );
            row(&format!("12px {PADDING}px"), *align, &button)
        }
        Block::Columns { cid, alt, text, right } => {
            let half = (inner - 16) / 2;
            let picture = match cid.is_empty() {
                true => String::new(),
                false => image(cid, alt, half),
            };
            let cell = |inside: &str| {
                format!(
                    "<td width=\"50%\" valign=\"top\" style=\"width:50%;padding:0 8px;\
                     vertical-align:top\">{inside}</td>"
                )
            };
            let (picture, text) = (cell(&picture), cell(&paragraph(text, color)));
            let cells = if *right { text + &picture } else { picture + &text };
            row(
                &format!("8px {}px", PADDING - 8),
                Align::Left,
                &format!(
                    "<table role=\"presentation\" width=\"100%\" cellpadding=\"0\" \
                     cellspacing=\"0\"><tr>{cells}</tr></table>"
                ),
            )
        }
        Block::Divider => row(
            &format!("16px {PADDING}px"),
            Align::Left,
            "<div style=\"border-top:1px solid #d2cfc6;font-size:1px;line-height:1px\">&nbsp;</div>",
        ),
        Block::Space { height } => {
            let height = (*height).clamp(8, 96);
            format!(
                "<tr><td height=\"{height}\" style=\"height:{height}px;font-size:1px;\
                 line-height:1px\">&nbsp;</td></tr>\n"
            )
        }
    }
}

fn paragraph(text: &str, color: &str) -> String {
    format!(
        "<div style=\"{FONT};font-size:15px;line-height:1.6;color:#2b2d2a\">{}</div>",
        inline(text.trim(), color)
    )
}

pub(crate) fn render(design: &Design) -> String {
    let color =
        COLORS.into_iter().find(|c| c.eq_ignore_ascii_case(&design.color)).unwrap_or(COLORS[0]);
    let rows: String = design.blocks.iter().map(|b| block(b, color)).collect();
    if rows.is_empty() {
        return String::new();
    }
    format!(
        "<table role=\"presentation\" width=\"100%\" cellpadding=\"0\" cellspacing=\"0\" \
         style=\"width:100%;background-color:#ffffff\"><tr><td align=\"center\">\n\
         <table role=\"presentation\" width=\"{WIDTH}\" cellpadding=\"0\" cellspacing=\"0\" \
         style=\"width:100%;max-width:{WIDTH}px\">\n{rows}</table>\n</td></tr></table>"
    )
}

/// Yang masih kurang di rancangan dan akan hilang dari email.
pub(crate) fn unfinished(design: &Design) -> Vec<String> {
    let count = |test: fn(&Block) -> bool| design.blocks.iter().filter(|b| test(b)).count();
    let images = count(
        |b| matches!(b, Block::Image { cid, .. } | Block::Columns { cid, .. } if cid.is_empty()),
    );
    let buttons = count(|b| {
        matches!(b, Block::Button { text, link, .. }
            if text.trim().is_empty() || address(link).is_none())
    });
    let mut out = Vec::new();
    if images > 0 {
        out.push(t!("{images} blok gambar belum berisi gambar.", images));
    }
    if buttons > 0 {
        out.push(t!("{buttons} tombol belum punya teks atau link yang benar.", buttons));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn html(json: &str) -> String {
        render(&parse(json).unwrap())
    }

    #[test]
    fn user_text_never_becomes_markup() {
        let out = html(
            r##"{"color":"red;}","blocks":[
                {"kind":"heading","text":"<script>x</script>"},
                {"kind":"text","text":"a < b & {{nama|Bapak & Ibu}}"},
                {"kind":"image","cid":"x\"onerror=\"y","alt":"\"><b>"},
                {"kind":"button","text":"<i>","link":"javascript:alert(1)"},
                {"kind":"button","text":"Pesan","link":"hotel.id/a?b=1&c=\"2"}]}"##,
        );
        for bad in ["<script", "<b>", "<i>", "javascript", "\"onerror", "red;"] {
            assert!(!out.contains(bad), "{bad}: {out}");
        }
        assert!(out.contains("a &lt; b &amp; {{nama|Bapak &amp; Ibu}}"));
        assert!(out.contains("href=\"https://hotel.id/a?b=1&amp;c=&quot;2\""));
        assert!(out.contains(COLORS[0]));
    }

    #[test]
    fn simple_marks_are_turned_into_html() {
        assert_eq!(inline("**a** b\nc", "#1"), "<strong>a</strong> b<br>c");
        assert_eq!(inline("2 ** 3", "#1"), "2 ** 3");
        assert_eq!(inline("**a** 2 ** 3", "#1"), "<strong>a</strong> 2 ** 3");
        assert_eq!(
            inline("lihat [situs](hotel.id), [x](y) [", "#1"),
            "lihat <a href=\"https://hotel.id\" style=\"color:#1\">situs</a>, [x](y) ["
        );
    }

    #[test]
    fn empty_blocks_disappear_and_are_reported() {
        let json =
            r#"{"blocks":[{"kind":"image"},{"kind":"button","text":"Beli"},{"kind":"text"}]}"#;
        let design = parse(json).unwrap();
        assert_eq!(render(&design), "");
        assert_eq!(unfinished(&design).len(), 2);
        assert!(parse("{\"blocks\":[{\"kind\":\"video\"}]}").is_err());
    }

    #[test]
    fn the_result_survives_cleaning() {
        let out = html(
            r#"{"blocks":[{"kind":"columns","cid":"a@b","text":"Halo","right":true},
                {"kind":"divider"},{"kind":"space","height":24},
                {"kind":"image","cid":"a@b","width":50}]}"#,
        );
        let clean = html::outgoing(&out, true, |id| Some(format!("cid:{id}")));
        assert_eq!(clean.matches("cid:a@b").count(), 2);
        assert!(clean.contains("max-width:600px") && clean.contains("width=\"268\""));
        assert_eq!(html::to_text(&out).trim(), "Halo");
    }
}
