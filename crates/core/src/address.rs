//! Memeriksa alamat kontak sebelum dikirimi (KT-10): domain salah ketik, dan domain yang
//! tidak bisa menerima email. Kotak suratnya sendiri tidak diperiksa, karena server
//! penerima tidak bisa ditanya tanpa mengirim email.

use std::{
    collections::HashMap,
    sync::atomic::{AtomicU32, Ordering},
    time::Duration,
};

use futures::StreamExt;
use hickory_resolver::{Resolver, proto::rr::RData};
use rusqlite::Connection;
use serde::Serialize;

use crate::Result;

/// Penyedia yang namanya cukup panjang, sehingga beda satu huruf hampir pasti salah ketik.
const POPULAR: [&str; 6] =
    ["gmail.com", "yahoo.com", "yahoo.co.id", "hotmail.com", "outlook.com", "icloud.com"];

/// Domain sungguhan yang mirip dengan penyedia di atas atau sama populernya.
const REAL: [&str; 14] = [
    "mail.com",
    "email.com",
    "ymail.com",
    "rocketmail.com",
    "googlemail.com",
    "live.com",
    "msn.com",
    "aol.com",
    "outlook.co.id",
    "yahoo.co.in",
    "yahoo.co.uk",
    "yahoo.co.jp",
    "me.com",
    "gmx.com",
];

const COMMON: [(&str, &str); 6] = [
    ("gmail.id", "gmail.com"),
    ("gmail.co.id", "gmail.com"),
    ("gmail.net", "gmail.com"),
    ("yahoo.id", "yahoo.co.id"),
    ("hotmail.id", "hotmail.com"),
    ("outlook.id", "outlook.com"),
];

const PARALLEL: usize = 20;
/// Sebanyak ini kegagalan tanpa satu pun jawaban berarti DNS-nya yang tidak terjangkau.
const GIVE_UP: u32 = 20;

/// Satu huruf ditambah, dihapus, diganti, atau dua huruf bersebelahan tertukar.
fn one_edit(a: &str, b: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let start = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let (a, b) = (&a[start..], &b[start..]);
    match (a, b) {
        ([], []) => false,
        ([x, y, rest @ ..], [p, q, other @ ..]) if x == q && y == p && rest == other => true,
        _ => {
            let rest = |s: &[char]| s.get(1..).unwrap_or_default().to_vec();
            rest(a) == rest(b) || rest(a) == b || a == rest(b)
        }
    }
}

/// Domain yang kemungkinan dimaksud, jika yang ini tampak salah ketik.
pub(crate) fn suggest(domain: &str) -> Option<&'static str> {
    if POPULAR.contains(&domain) || REAL.contains(&domain) {
        return None;
    }
    COMMON
        .iter()
        .find(|(wrong, _)| *wrong == domain)
        .map(|(_, right)| *right)
        .or_else(|| POPULAR.into_iter().find(|p| one_edit(domain, p)))
}

fn domain_of(email: &str) -> &str {
    email.rsplit_once('@').map_or("", |(_, d)| d)
}

pub(crate) fn looks_mistyped(email: &str) -> bool {
    suggest(&domain_of(email).to_lowercase()).is_some()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reach {
    Mail,
    /// DNS menjawab bahwa domain ini tidak ada atau tidak menerima email.
    Dead,
    /// DNS tidak menjawab. Tidak pernah dianggap salah.
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AddressIssue {
    pub contact: i64,
    pub name: String,
    pub email: String,
    /// `typo` atau `dead`.
    pub kind: &'static str,
    /// Alamat yang kemungkinan benar.
    pub suggestion: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AddressReport {
    pub checked: usize,
    pub issues: Vec<AddressIssue>,
    /// Alamat yang domainnya tidak bisa dipastikan sekarang.
    pub unknown: usize,
}

pub(crate) struct Entry {
    id: i64,
    name: String,
    email: String,
}

/// Yang sudah berhenti atau bounce tidak dikirimi lagi, jadi tidak perlu diperiksa.
pub(crate) fn entries(conn: &Connection) -> Result<Vec<Entry>> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, name, email FROM contacts WHERE email NOT IN (SELECT email FROM suppressions)
         ORDER BY iif(name = '', email, name) COLLATE NOCASE, id",
    )?;
    let rows =
        stmt.query_map([], |r| Ok(Entry { id: r.get(0)?, name: r.get(1)?, email: r.get(2)? }))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Domain yang perlu ditanyakan ke DNS, tanpa pengulangan.
fn unknown_domains(entries: &[Entry]) -> Vec<String> {
    let mut domains: Vec<String> = entries
        .iter()
        .map(|e| domain_of(&e.email).to_lowercase())
        .filter(|d| !POPULAR.contains(&d.as_str()) && !REAL.contains(&d.as_str()))
        .collect();
    domains.sort();
    domains.dedup();
    domains
}

fn judge(entries: Vec<Entry>, reach: &HashMap<String, Reach>) -> AddressReport {
    let checked = entries.len();
    let (mut issues, mut unknown) = (Vec::new(), 0);
    for Entry { id, name, email } in entries {
        let domain = domain_of(&email).to_lowercase();
        let found = reach.get(&domain).copied().unwrap_or(Reach::Mail);
        let suggestion = suggest(&domain).map(|right| {
            format!("{}@{right}", email.rsplit_once('@').map_or("", |(user, _)| user))
        });
        let kind = match (found, &suggestion) {
            (_, Some(_)) => "typo",
            (Reach::Dead, None) => "dead",
            (Reach::Unknown, None) => {
                unknown += 1;
                continue;
            }
            (Reach::Mail, None) => continue,
        };
        issues.push(AddressIssue { contact: id, name, email, kind, suggestion });
    }
    AddressReport { checked, issues, unknown }
}

/// `lookup` dipisah supaya bisa diuji tanpa internet.
async fn reach_all<F: Future<Output = Reach>>(
    domains: Vec<String>,
    lookup: impl Fn(String) -> F,
) -> HashMap<String, Reach> {
    // Kegagalan sejak awal. Jawaban pertama membuatnya tidak dihitung lagi.
    let failures = AtomicU32::new(0);
    const ANSWERED: u32 = u32::MAX / 2;
    futures::stream::iter(domains)
        .map(|domain| {
            let (lookup, failures) = (&lookup, &failures);
            async move {
                let failed = failures.load(Ordering::Relaxed);
                if (GIVE_UP..ANSWERED).contains(&failed) {
                    return (domain, Reach::Unknown);
                }
                let found = lookup(domain.clone()).await;
                match found {
                    Reach::Unknown if failures.load(Ordering::Relaxed) < ANSWERED => {
                        failures.fetch_add(1, Ordering::Relaxed);
                    }
                    Reach::Unknown => {}
                    _ => failures.store(ANSWERED, Ordering::Relaxed),
                }
                (domain, found)
            }
        })
        .buffer_unordered(PARALLEL)
        .collect()
        .await
}

pub(crate) async fn check(entries: Vec<Entry>) -> AddressReport {
    let resolver = Resolver::builder_tokio().and_then(|b| b.build()).ok();
    let lookup = async |domain: String| -> Reach {
        let Some(resolver) = &resolver else { return Reach::Unknown };
        let limit = Duration::from_secs(8);
        match tokio::time::timeout(limit, resolver.mx_lookup(format!("{domain}."))).await {
            Ok(Ok(found)) => {
                // MX yang menunjuk ke "." berarti domainnya menolak email (RFC 7505).
                let usable = found
                    .answers()
                    .iter()
                    .any(|r| matches!(&r.data, RData::MX(mx) if !mx.exchange.is_root()));
                return if usable { Reach::Mail } else { Reach::Dead };
            }
            Ok(Err(e)) if e.is_nx_domain() => return Reach::Dead,
            Ok(Err(e)) if e.is_no_records_found() => {}
            _ => return Reach::Unknown,
        }
        // Tanpa MX, email dikirim ke alamat domainnya langsung (RFC 5321).
        match tokio::time::timeout(limit, resolver.lookup_ip(format!("{domain}."))).await {
            Ok(Ok(found)) if found.iter().next().is_some() => Reach::Mail,
            Ok(Err(e)) if e.is_nx_domain() || e.is_no_records_found() => Reach::Dead,
            _ => Reach::Unknown,
        }
    };
    let reach = reach_all(unknown_domains(&entries), lookup).await;
    judge(entries, &reach)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typos_are_recognised_without_touching_real_domains() {
        for (wrong, right) in [
            ("gmial.com", "gmail.com"),
            ("gmail.con", "gmail.com"),
            ("gmai.com", "gmail.com"),
            ("gmaill.com", "gmail.com"),
            ("gmail.co.id", "gmail.com"),
            ("yaho.co.id", "yahoo.co.id"),
            ("hotnail.com", "hotmail.com"),
        ] {
            assert_eq!(suggest(wrong), Some(right), "{wrong}");
        }
        for fine in ["gmail.com", "ymail.com", "mail.com", "yahoo.co.in", "hotel.id", "gala.com"] {
            assert_eq!(suggest(fine), None, "{fine}");
        }
    }

    fn entry(id: i64, email: &str) -> Entry {
        Entry { id, name: String::new(), email: email.into() }
    }

    #[tokio::test]
    async fn only_certain_answers_are_called_wrong() {
        let entries = vec![
            entry(1, "a@gmial.com"),
            entry(2, "b@mati.id"),
            entry(3, "c@hidup.id"),
            entry(4, "d@entah.id"),
            entry(5, "e@gmail.com"),
        ];
        let domains = unknown_domains(&entries);
        assert_eq!(domains, ["entah.id", "gmial.com", "hidup.id", "mati.id"]);
        let reach = reach_all(domains, async |d| match d.as_str() {
            "mati.id" => Reach::Dead,
            "entah.id" => Reach::Unknown,
            _ => Reach::Mail,
        })
        .await;
        let report = judge(entries, &reach);
        assert_eq!((report.checked, report.unknown), (5, 1));
        let found: Vec<_> = report.issues.iter().map(|i| (i.contact, i.kind)).collect();
        assert_eq!(found, [(1, "typo"), (2, "dead")]);
        assert_eq!(report.issues[0].suggestion.as_deref(), Some("a@gmail.com"));
    }

    #[tokio::test]
    async fn an_unreachable_dns_is_not_asked_forever() {
        let asked = AtomicU32::new(0);
        let domains = (0..500).map(|i| format!("d{i}.id")).collect();
        let reach = reach_all(domains, async |_| {
            asked.fetch_add(1, Ordering::Relaxed);
            Reach::Unknown
        })
        .await;
        assert_eq!(reach.len(), 500);
        assert!(reach.values().all(|r| *r == Reach::Unknown));
        assert!(asked.load(Ordering::Relaxed) < 60);
    }
}
