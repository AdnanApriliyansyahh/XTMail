//! Impor dan ekspor kontak lewat `.xlsx` dan `.csv` (KT-2 sampai KT-5).

use std::{
    collections::{HashMap, HashSet},
    fs,
    path::Path,
};

use calamine::{Data, Reader};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::{
    Error, Result,
    contacts::{self, Contact, ContactInput, Status},
    t,
};

const MAX_FILE: u64 = 50 * 1024 * 1024;
const MAX_ROWS: usize = 200_000;
/// Database dilepas di antara kelompok ini, supaya tampilan tetap bisa dipakai.
const BATCH: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Field {
    Name,
    Email,
    Company,
    Title,
    Phone,
    Tags,
    Notes,
    Consent,
}

pub(crate) struct Sheet {
    filename: String,
    headers: Vec<String>,
    /// Nomor baris di file, dan isinya.
    rows: Vec<(usize, Vec<String>)>,
}

#[derive(Debug, Serialize)]
pub struct SheetInfo {
    pub filename: String,
    pub headers: Vec<String>,
    pub sample: Vec<Vec<String>>,
    pub total: usize,
    /// Tebakan untuk tiap kolom.
    pub columns: Vec<Option<Field>>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ImportOptions {
    pub columns: Vec<Option<Field>>,
    /// Kontak yang sudah ada diperbarui, bukan dilewati.
    pub update: bool,
    pub list: Option<i64>,
    /// Membuat daftar baru dengan nama ini, jika diisi.
    pub new_list: String,
    pub tag: String,
    pub consent: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Rejected {
    pub row: usize,
    pub email: String,
    pub reason: String,
}

#[derive(Debug, Serialize)]
pub struct ImportPlan {
    pub new: usize,
    pub existing: usize,
    /// Berhenti langganan atau bounce. Statusnya tidak berubah karena impor.
    pub inactive: usize,
    pub rejected: Vec<Rejected>,
}

fn text(cell: &Data) -> String {
    match cell {
        Data::Empty | Data::Error(_) => String::new(),
        other => other.to_string(),
    }
}

fn decode(bytes: &[u8]) -> String {
    // UTF-8, atau UTF-16 jika ada penandanya. Selain itu pengodean Excel lama di Windows.
    if let Some((encoding, _)) = encoding_rs::Encoding::for_bom(bytes) {
        return encoding.decode(bytes).0.into_owned();
    }
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        Err(_) => encoding_rs::WINDOWS_1252.decode(bytes).0.into_owned(),
    }
}

fn read_csv(bytes: &[u8]) -> Result<Vec<(usize, Vec<String>)>> {
    // Tanpa ini nomor baris bergeser satu untuk file dari Windows.
    let text = decode(bytes).replace("\r\n", "\n");
    let first = text.lines().find(|l| !l.trim().is_empty()).unwrap_or_default();
    // Excel berbahasa Indonesia menulis CSV dengan titik koma.
    let delimiter = b";,\t"
        .iter()
        .copied()
        .max_by_key(|d| (first.matches(*d as char).count(), *d == b','))
        .unwrap_or(b',');
    csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .delimiter(delimiter)
        .from_reader(text.as_bytes())
        .records()
        .take(MAX_ROWS + 2)
        .map(|record| {
            let record =
                record.map_err(|_| Error::invalid(t!("File CSV ini tidak bisa dibaca.")))?;
            let line = record.position().map_or(0, |p| p.line() as usize);
            // Tanda petik di depan ditambahkan saat ekspor, lihat `safe_cell`.
            let cell = |c: &str| c.strip_prefix('\'').unwrap_or(c).trim().to_owned();
            Ok((line, record.iter().map(cell).collect()))
        })
        .collect()
}

fn read_excel(path: &Path) -> Result<Vec<(usize, Vec<String>)>> {
    let bad = |_| {
        Error::invalid(t!("File Excel ini tidak bisa dibaca. Mungkin rusak atau berkata sandi."))
    };
    let mut book = calamine::open_workbook_auto(path).map_err(bad)?;
    for name in book.sheet_names() {
        let range = book.worksheet_range(&name).map_err(bad)?;
        if range.is_empty() {
            continue;
        }
        let start = range.start().map_or(0, |(row, _)| row as usize) + 1;
        let row = |cells: &[Data]| cells.iter().map(|c| text(c).trim().to_owned()).collect();
        return Ok(range
            .rows()
            .zip(start..)
            .take(MAX_ROWS + 2)
            .map(|(r, n)| (n, row(r)))
            .collect());
    }
    Ok(Vec::new())
}

pub(crate) fn read(path: &Path) -> Result<Sheet> {
    let size = fs::metadata(path)?.len();
    if size > MAX_FILE {
        return Err(Error::invalid(t!("File terlalu besar. Batasnya 50 MB.")));
    }
    let extension = path.extension().map(|e| e.to_string_lossy().to_lowercase());
    let mut rows = match extension.as_deref() {
        Some("xlsx" | "xls" | "xlsm" | "ods") => read_excel(path)?,
        Some("csv" | "txt") => read_csv(&fs::read(path)?)?,
        _ => return Err(Error::invalid(t!("Pakai file .xlsx atau .csv."))),
    };
    rows.retain(|(_, cells)| cells.iter().any(|c| !c.is_empty()));
    if rows.is_empty() {
        return Err(Error::invalid(t!("File ini kosong.")));
    }
    let width = rows.iter().map(|(_, c)| c.len()).max().unwrap_or_default();
    // Baris pertama yang sudah berisi alamat berarti file ini tanpa judul kolom.
    let titled = !rows[0].1.iter().any(|c| c.contains('@'));
    let mut headers = if titled { rows.remove(0).1 } else { Vec::new() };
    headers.resize(width, String::new());
    for (i, header) in headers.iter_mut().enumerate() {
        if header.is_empty() {
            *header = t!("Kolom {number}", number = i + 1);
        }
    }
    if rows.len() > MAX_ROWS {
        return Err(Error::invalid(t!("Terlalu banyak baris. Batasnya 200.000 baris per file.")));
    }
    for (_, cells) in &mut rows {
        cells.resize(width, String::new());
    }
    let filename = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    Ok(Sheet { filename, headers, rows })
}

fn guess(header: &str) -> Option<Field> {
    let h: String = header.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
    let is = |names: &[&str]| names.contains(&h.as_str());
    let has = |names: &[&str]| names.iter().any(|n| h.contains(n));
    Some(if has(&["email", "surel"]) || is(&["mail", "alamatmail"]) {
        Field::Email
    } else if has(&["perusahaan", "company", "instansi", "organisasi", "organization"]) {
        Field::Company
    } else if has(&["jabatan", "posisi", "jobtitle", "position"]) || is(&["title"]) {
        Field::Title
    } else if has(&["telepon", "telp", "phone", "handphone", "ponsel", "whatsapp", "mobile"])
        || is(&["hp", "nohp", "wa", "nowa", "nomorhp"])
    {
        Field::Phone
    } else if is(&["tag", "tags", "label", "kategori"]) {
        Field::Tags
    } else if has(&["catatan", "keterangan", "notes"]) || is(&["note"]) {
        Field::Notes
    } else if has(&["izin", "consent", "sumber"]) {
        Field::Consent
    } else if has(&["nama", "name", "kontak"]) {
        Field::Name
    } else {
        return None;
    })
}

impl Sheet {
    pub fn info(&self) -> SheetInfo {
        let mut used = HashSet::new();
        let mut columns: Vec<_> =
            self.headers.iter().map(|h| guess(h).filter(|f| used.insert(*f))).collect();
        if !used.contains(&Field::Email) {
            // Judulnya tidak dikenali: kolom yang isinya alamat.
            let has_mail = |i: usize| self.rows.iter().take(20).any(|(_, c)| c[i].contains('@'));
            if let Some(i) = (0..columns.len()).find(|&i| has_mail(i)) {
                columns[i] = Some(Field::Email);
            }
        }
        SheetInfo {
            filename: self.filename.clone(),
            headers: self.headers.clone(),
            sample: self.rows.iter().take(5).map(|(_, c)| c.clone()).collect(),
            total: self.rows.len(),
            columns,
        }
    }

    /// Baris yang bisa dipakai dan yang ditolak.
    fn parse(&self, options: &ImportOptions) -> Result<(Vec<ContactInput>, Vec<Rejected>)> {
        let column = |field| options.columns.iter().position(|c| *c == Some(field));
        let email = column(Field::Email)
            .ok_or_else(|| Error::invalid(t!("Pilih kolom yang berisi alamat email.")))?;
        let mut seen: HashMap<String, usize> = HashMap::new();
        let (mut good, mut rejected) = (Vec::new(), Vec::new());
        for (row, cells) in &self.rows {
            let get = |field| column(field).and_then(|i| cells.get(i)).cloned().unwrap_or_default();
            let raw = cells.get(email).cloned().unwrap_or_default();
            let mut reject = |reason: String| {
                rejected.push(Rejected { row: *row, email: raw.clone(), reason });
            };
            let address = match contacts::valid_email(&raw) {
                Ok(address) => address,
                Err(e) => {
                    reject(e.to_string());
                    continue;
                }
            };
            if let Some(first) = seen.get(&address) {
                reject(t!("Sama dengan baris {first} di file ini.", first));
                continue;
            }
            seen.insert(address.clone(), *row);
            let consent = get(Field::Consent);
            let tags = get(Field::Tags);
            good.push(ContactInput {
                id: None,
                name: get(Field::Name),
                email: address,
                company: get(Field::Company),
                title: get(Field::Title),
                phone: get(Field::Phone),
                notes: get(Field::Notes),
                consent: if consent.is_empty() { options.consent.clone() } else { consent },
                tags: tags
                    .split([',', ';'])
                    .chain([options.tag.as_str()])
                    .map(contacts::clean_tag)
                    .filter(|t| !t.is_empty())
                    .collect(),
                lists: Vec::new(),
            });
        }
        Ok((good, rejected))
    }

    /// Yang akan terjadi, tanpa mengubah apa pun.
    pub fn plan(&self, conn: &Connection, options: &ImportOptions) -> Result<ImportPlan> {
        let (good, rejected) = self.parse(options)?;
        let mut plan = ImportPlan { new: 0, existing: 0, inactive: 0, rejected };
        let mut known = conn.prepare_cached("SELECT 1 FROM contacts WHERE email = ?1")?;
        for contact in &good {
            match known.exists([&contact.email])? {
                true => plan.existing += 1,
                false => plan.new += 1,
            }
            if contacts::status_of(conn, &contact.email)? != Status::Active {
                plan.inactive += 1;
            }
        }
        Ok(plan)
    }
}

/// `with` meminjamkan database untuk satu kelompok baris saja.
pub(crate) fn run(
    sheet: &Sheet,
    options: &ImportOptions,
    with: impl Fn(&dyn Fn(&Connection) -> Result<()>) -> Result<()>,
) -> Result<ImportPlan> {
    let (good, rejected) = sheet.parse(options)?;
    let list = std::cell::Cell::new(options.list);
    let counts = std::cell::Cell::new((0, 0, 0));
    if !options.new_list.trim().is_empty() {
        with(&|conn| {
            list.set(Some(contacts::save_list(conn, None, &options.new_list)?));
            Ok(())
        })?;
    }
    for batch in good.chunks(BATCH) {
        with(&|conn| {
            let tx = conn.unchecked_transaction()?;
            let (mut new, mut existing, mut inactive) = counts.get();
            for contact in batch {
                if store(&tx, contact, options.update, list.get())? {
                    new += 1;
                } else {
                    existing += 1;
                }
                if contacts::status_of(&tx, &contact.email)? != Status::Active {
                    inactive += 1;
                }
            }
            tx.commit()?;
            counts.set((new, existing, inactive));
            Ok(())
        })?;
    }
    with(&|conn| contacts::find_last_contacted(conn, None))?;
    let (new, existing, inactive) = counts.get();
    Ok(ImportPlan { new, existing, inactive, rejected })
}

/// `true` jika kontaknya baru. Sel kosong tidak pernah menghapus data yang sudah ada.
fn store(conn: &Connection, c: &ContactInput, update: bool, list: Option<i64>) -> Result<bool> {
    let now = crate::store::now();
    let line = crate::parse::clean_line;
    let new = conn
        .prepare_cached(
            "INSERT OR IGNORE INTO contacts (email, created_at, updated_at) VALUES (?1, ?2, ?2)",
        )?
        .execute(rusqlite::params![c.email, now])?
        > 0;
    let id: i64 = conn
        .prepare_cached("SELECT id FROM contacts WHERE email = ?1")?
        .query_row([&c.email], |r| r.get(0))?;
    if new || update {
        conn.prepare_cached(
            "UPDATE contacts SET name = iif(?2 = '', name, ?2),
                 company = iif(?3 = '', company, ?3), title = iif(?4 = '', title, ?4),
                 phone = iif(?5 = '', phone, ?5), notes = iif(?6 = '', notes, ?6),
                 consent = iif(?7 = '', consent, ?7), updated_at = ?8 WHERE id = ?1",
        )?
        .execute(rusqlite::params![
            id,
            line(&c.name),
            line(&c.company),
            line(&c.title),
            line(&c.phone),
            c.notes.trim(),
            line(&c.consent),
            now
        ])?;
        for tag in &c.tags {
            contacts::add_tag(conn, id, tag)?;
        }
    }
    if let Some(list) = list {
        contacts::add_to_list(conn, id, list)?;
    }
    Ok(new)
}

// ---------------------------------------------------------------- ekspor

/// Excel menjalankan sel CSV yang diawali tanda ini sebagai rumus.
fn safe_cell(text: &str) -> String {
    let number = text.chars().all(|c| c.is_ascii_digit() || " +-().".contains(c));
    match text.starts_with(['=', '+', '-', '@', '\t', '\r']) && !number {
        true => format!("'{text}"),
        false => text.to_owned(),
    }
}

/// Menulis tabel ke `.csv` atau `.xlsx`, sesuai akhiran nama filenya.
pub(crate) fn write(path: &Path, headers: &[&str], rows: &[Vec<Cell>]) -> Result<()> {
    let csv = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("csv"));
    if csv {
        // Penanda UTF-8, supaya Excel tidak salah membaca huruf beraksen.
        let mut out = "\u{feff}".as_bytes().to_vec();
        {
            let mut writer = csv::WriterBuilder::new().delimiter(b';').from_writer(&mut out);
            let failed = |_| Error::invalid(t!("File CSV tidak bisa ditulis."));
            writer.write_record(headers).map_err(failed)?;
            for row in rows {
                writer.write_record(row.iter().map(|c| safe_cell(&c.text()))).map_err(failed)?;
            }
            writer.flush()?;
        }
        fs::write(path, out)?;
        return Ok(());
    }
    let failed =
        |_| Error::invalid(t!("File Excel tidak bisa ditulis. Tutup dulu jika sedang dibuka."));
    let mut book = rust_xlsxwriter::Workbook::new();
    let bold = rust_xlsxwriter::Format::new().set_bold();
    let sheet = book.add_worksheet();
    for (i, header) in headers.iter().enumerate() {
        sheet.write_with_format(0, i as u16, *header, &bold).map_err(failed)?;
        sheet.set_column_width(i as u16, 22).map_err(failed)?;
    }
    for (r, row) in rows.iter().enumerate() {
        for (c, cell) in row.iter().enumerate() {
            let (r, c) = (r as u32 + 1, c as u16);
            match cell {
                Cell::Text(text) => {
                    // Batas panjang satu sel di Excel.
                    let text: String = text.chars().take(32_000).collect();
                    sheet.write_string(r, c, text).map_err(failed)?
                }
                Cell::Number(number) => sheet.write_number(r, c, *number).map_err(failed)?,
            };
        }
    }
    sheet.set_freeze_panes(1, 0).map_err(failed)?;
    book.save(path).map_err(failed)
}

pub(crate) enum Cell {
    Text(String),
    Number(f64),
}

impl Cell {
    fn text(&self) -> String {
        match self {
            Self::Text(text) => text.clone(),
            Self::Number(number) => number.to_string().replace('.', ","),
        }
    }
}

pub(crate) fn date(at: Option<i64>) -> String {
    use chrono::{Local, TimeZone};
    at.and_then(|at| Local.timestamp_opt(at, 0).single())
        .map(|d| d.format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_default()
}

/// Judul kolomnya dikenali lagi oleh `guess`, jadi hasil ekspor bisa diimpor kembali.
pub(crate) fn export(path: &Path, contacts: &[Contact]) -> Result<()> {
    let headers = [
        t!("Nama"),
        "Email",
        t!("Perusahaan"),
        t!("Jabatan"),
        t!("Telepon"),
        "Tag",
        "Status",
        t!("Catatan"),
        t!("Asal izin"),
        t!("Terakhir dihubungi"),
    ];
    let rows: Vec<Vec<Cell>> = contacts
        .iter()
        .map(|c| {
            [
                c.name.clone(),
                c.email.clone(),
                c.company.clone(),
                c.title.clone(),
                c.phone.clone(),
                c.tags.join(", "),
                c.status.label().to_owned(),
                c.notes.clone(),
                c.consent.clone(),
                date(c.last_contacted),
            ]
            .map(Cell::Text)
            .into()
        })
        .collect();
    write(path, &headers, &rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_are_guessed_from_common_titles() {
        for (title, field) in [
            ("Nama Lengkap", Some(Field::Name)),
            ("Alamat E-mail", Some(Field::Email)),
            ("Nama Perusahaan", Some(Field::Company)),
            ("No. HP", Some(Field::Phone)),
            ("Job Title", Some(Field::Title)),
            ("Asal izin", Some(Field::Consent)),
            ("Kota", None),
        ] {
            assert_eq!(guess(title), field, "{title}");
        }
    }

    #[test]
    fn formulas_are_defused_but_phones_are_kept() {
        assert_eq!(safe_cell("=HYPERLINK(1)"), "'=HYPERLINK(1)");
        assert_eq!(safe_cell("+62 812-3456"), "+62 812-3456");
        assert_eq!(safe_cell("Budi"), "Budi");
    }

    #[test]
    fn csv_variants_are_read() {
        let old = b"Nama;Email\r\nCaf\xe9;a@x.id\r\n";
        assert_eq!(read_csv(old).unwrap()[1], (2, vec!["Café".into(), "a@x.id".into()]));
        let quoted = "\u{feff}Nama,Email\n\"Budi, S.E.\",b@x.id\n";
        assert_eq!(read_csv(quoted.as_bytes()).unwrap()[1].1[0], "Budi, S.E.");
    }
}
