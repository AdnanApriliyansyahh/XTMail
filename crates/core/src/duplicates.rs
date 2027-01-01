//! Mencari dan menggabungkan kontak ganda (KT-11).

use std::collections::{BTreeMap, HashSet};

use rusqlite::{Connection, params};
use serde::Serialize;

use crate::{
    Error, Result,
    contacts::{self, Contact, ContactQuery, Status},
    store::now,
    t,
};

#[derive(Debug, Clone, Serialize)]
pub struct Duplicate {
    /// `email`, `name`, atau `phone`.
    pub reason: &'static str,
    /// `false` jika bisa saja orang yang berbeda, misalnya telepon kantor yang sama.
    pub sure: bool,
    pub contacts: Vec<Contact>,
}

fn words(text: &str) -> String {
    text.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Alamat Gmail yang berbeda tulisan tetapi masuk ke kotak yang sama.
fn mailbox(email: &str) -> Option<String> {
    let email = email.to_lowercase();
    let (user, domain) = email.split_once('@')?;
    ["gmail.com", "googlemail.com"]
        .contains(&domain)
        .then(|| user.split('+').next().unwrap_or_default().replace('.', ""))
}

/// `0812-3456-789` dan `+62 812 3456 789` adalah nomor yang sama.
fn phone(text: &str) -> Option<String> {
    let digits: String = text.chars().filter(char::is_ascii_digit).collect();
    let local = digits.strip_prefix("62").or_else(|| digits.strip_prefix('0')).unwrap_or(&digits);
    (local.len() >= 8).then(|| local.to_owned())
}

pub(crate) fn find(conn: &Connection) -> Result<Vec<Duplicate>> {
    let all = contacts::all(conn, &ContactQuery::default())?;
    let mut groups: BTreeMap<(u8, String), Vec<&Contact>> = BTreeMap::new();
    for c in &all {
        let name = words(&c.name);
        let keys = [
            mailbox(&c.email).map(|key| (0, key)),
            // Satu kata saja terlalu umum untuk dianggap orang yang sama.
            name.contains(' ').then(|| (1, name.clone())),
            phone(&c.phone).map(|key| (2, key)),
        ];
        for key in keys.into_iter().flatten() {
            groups.entry(key).or_default().push(c);
        }
    }
    let mut seen: Vec<HashSet<i64>> = Vec::new();
    let mut out = Vec::new();
    for ((kind, _), members) in groups.into_iter().filter(|(_, m)| m.len() > 1) {
        let ids: HashSet<i64> = members.iter().map(|c| c.id).collect();
        if seen.iter().any(|before| ids.is_subset(before)) {
            continue;
        }
        let same = |value: fn(&Contact) -> &str| {
            let first = words(value(members[0]));
            !first.is_empty() && members.iter().all(|c| words(value(c)) == first)
        };
        let (reason, sure) = match kind {
            0 => ("email", true),
            1 => ("name", same(|c| &c.company)),
            _ => ("phone", same(|c| &c.name)),
        };
        seen.push(ids);
        out.push(Duplicate { reason, sure, contacts: members.into_iter().cloned().collect() });
    }
    Ok(out)
}

/// Menggabungkan `others` ke `main`. Data yang sudah ada di `main` tidak diganti.
pub(crate) fn merge(conn: &Connection, main: i64, others: &[i64]) -> Result<()> {
    let others: Vec<i64> = others
        .iter()
        .copied()
        .filter(|id| *id != main)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    if others.is_empty() {
        return Err(Error::invalid(t!("Pilih minimal dua kontak untuk digabungkan.")));
    }
    let tx = conn.unchecked_transaction()?;
    let mut kept = contacts::get(&tx, main)?;
    let mut merged =
        others.iter().map(|id| contacts::get(&tx, *id)).collect::<Result<Vec<Contact>>>()?;
    merged.sort_by_key(|c| c.id);
    let mut notes = vec![kept.notes.clone()];
    for other in &merged {
        for (mine, theirs) in [
            (&mut kept.name, &other.name),
            (&mut kept.company, &other.company),
            (&mut kept.title, &other.title),
            (&mut kept.phone, &other.phone),
            (&mut kept.consent, &other.consent),
        ] {
            if mine.trim().is_empty() {
                mine.clone_from(theirs);
            }
        }
        if !notes.contains(&other.notes) {
            notes.push(other.notes.clone());
        }
        notes.push(t!("Alamat lain: {email}", email = other.email));
        if words(&other.phone) != words(&kept.phone) && !other.phone.trim().is_empty() {
            notes.push(t!("Telepon lain: {phone}", phone = other.phone));
        }
        kept.last_contacted = kept.last_contacted.max(other.last_contacted);
        // Orangnya sama, jadi permintaan berhentinya berlaku juga untuk alamat utama.
        // Bounce hanya berlaku untuk alamat yang bounce.
        if other.status == Status::Unsubscribed {
            contacts::suppress(&tx, &kept.email, Status::Unsubscribed)?;
        }
        for tag in &other.tags {
            contacts::add_tag(&tx, main, tag)?;
        }
        for list in &other.lists {
            contacts::add_to_list(&tx, main, *list)?;
        }
        // Yang masih menunggu di kampanye tetap menerima, lewat alamat utamanya, kecuali
        // alamat utama itu sudah menjadi penerima kampanye yang sama.
        tx.execute(
            "UPDATE campaign_recipients SET email = ?2 WHERE contact_id = ?1
                 AND status = 'pending' AND attempts = 0
                 AND campaign_id IN (SELECT id FROM campaigns WHERE parent_id IS NULL)
                 AND NOT EXISTS (SELECT 1 FROM campaign_recipients b
                     WHERE b.campaign_id = campaign_recipients.campaign_id AND b.email = ?2)",
            params![other.id, kept.email],
        )?;
        tx.execute(
            "UPDATE campaign_recipients SET contact_id = ?2 WHERE contact_id = ?1",
            [other.id, main],
        )?;
        tx.execute("DELETE FROM contacts WHERE id = ?1", [other.id])?;
    }
    notes.retain(|n| !n.trim().is_empty());
    tx.execute(
        "UPDATE contacts SET name = ?2, company = ?3, title = ?4, phone = ?5, consent = ?6,
             notes = ?7, last_contacted = ?8, updated_at = ?9 WHERE id = ?1",
        params![
            main,
            kept.name,
            kept.company,
            kept.title,
            kept.phone,
            kept.consent,
            notes.join("\n"),
            kept.last_contacted,
            now()
        ],
    )?;
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_number_and_mailbox_are_recognised() {
        assert_eq!(phone("0812-3456-789"), phone("+62 812 3456 789"));
        assert_ne!(phone("0812-3456-789"), phone("0812-3456-780"));
        assert_eq!(phone("ext. 12"), None);
        assert_eq!(mailbox("Budi.S+promo@gmail.com"), mailbox("budis@googlemail.com"));
        assert_eq!(mailbox("budi.s@hotel.id"), None);
    }
}
