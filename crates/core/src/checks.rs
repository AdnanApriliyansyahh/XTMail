//! Pemeriksaan SPF, DKIM, dan DMARC domain pengirim (KP-7).

use std::time::Duration;

use hickory_resolver::Resolver;
use serde::Serialize;

use crate::t;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Ok,
    Warning,
    /// Tidak bisa dipastikan dari sini.
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DomainCheck {
    pub title: &'static str,
    pub state: State,
    pub text: String,
}

/// `None` jika DNS tidak bisa dihubungi, kosong jika catatannya memang tidak ada.
type Records = Option<Vec<String>>;

struct Provider {
    name: &'static str,
    smtp: &'static [&'static str],
    /// Domain yang seluruh pengaturannya dipegang penyedia.
    domains: &'static [&'static str],
    spf: &'static str,
    selectors: &'static [&'static str],
}

const PROVIDERS: [Provider; 3] = [
    Provider {
        name: "Google",
        smtp: &["gmail.com", "google.com"],
        domains: &["gmail.com", "googlemail.com"],
        spf: "_spf.google.com",
        selectors: &["google"],
    },
    Provider {
        name: "Microsoft",
        smtp: &["office365.com", "outlook.com"],
        domains: &["outlook.com", "hotmail.com", "live.com", "outlook.co.id", "msn.com"],
        spf: "spf.protection.outlook.com",
        selectors: &["selector1", "selector2"],
    },
    Provider {
        name: "Yahoo",
        smtp: &["yahoo.com"],
        domains: &["yahoo.com", "yahoo.co.id", "ymail.com", "rocketmail.com"],
        spf: "_spf.mail.yahoo.com",
        selectors: &["s2048"],
    },
];

const COMMON_SELECTORS: [&str; 10] =
    ["default", "mail", "dkim", "google", "selector1", "selector2", "s1", "s2", "k1", "smtp"];

fn provider(host: &str) -> Option<&'static Provider> {
    let host = host.to_ascii_lowercase();
    PROVIDERS.iter().find(|p| p.smtp.iter().any(|d| host == *d || host.ends_with(&format!(".{d}"))))
}

fn judge_spf(domain: &str, provider: Option<&Provider>, records: &Records) -> (State, String) {
    let Some(records) = records else { return unreachable_dns() };
    let spf: Vec<String> =
        records.iter().map(|r| r.to_lowercase()).filter(|r| r.starts_with("v=spf1")).collect();
    match (spf.as_slice(), provider) {
        ([], _) => (
            State::Warning,
            t!("{domain} belum punya catatan SPF, jadi email mudah dianggap spam.", domain),
        ),
        ([one], Some(p)) if !one.contains(p.spf) && !one.contains("redirect=") => (
            State::Warning,
            t!(
                "SPF {domain} tidak menyebut {provider} (include:{spf}).",
                domain,
                provider = p.name,
                spf = p.spf
            ),
        ),
        ([_], _) => (State::Ok, t!("{domain} punya catatan SPF.", domain)),
        _ => (
            State::Warning,
            t!("{domain} punya lebih dari satu catatan SPF, jadi tidak berlaku.", domain),
        ),
    }
}

fn judge_dkim(domain: &str, found: &[(String, Records)]) -> (State, String) {
    let key = |records: &Records| {
        records.iter().flatten().any(|r| {
            r.split(';').any(|p| p.trim().strip_prefix("p=").is_some_and(|k| !k.trim().is_empty()))
        })
    };
    if let Some((selector, _)) = found.iter().find(|(_, r)| key(r)) {
        return (State::Ok, t!("Kunci DKIM {domain} ditemukan ({selector}).", domain, selector));
    }
    if !found.is_empty() && found.iter().all(|(_, r)| r.is_none()) {
        return unreachable_dns();
    }
    (
        State::Unknown,
        t!("Tidak bisa dipastikan, karena nama kuncinya berbeda di tiap penyedia. Periksa di \
         pengaturan email domain Anda.")
        .to_owned(),
    )
}

fn judge_dmarc(domain: &str, records: &Records) -> (State, String) {
    let Some(records) = records else { return unreachable_dns() };
    match records.iter().find(|r| r.to_lowercase().starts_with("v=dmarc1")) {
        None => (State::Warning, t!("{domain} belum punya kebijakan DMARC.", domain)),
        Some(record) => {
            let policy = record.split(';').map(str::trim).find(|p| p.starts_with("p="));
            (State::Ok, t!("Kebijakan {policy} ditemukan.", policy = policy.unwrap_or("DMARC")))
        }
    }
}

fn unreachable_dns() -> (State, String) {
    (State::Unknown, t!("Tidak bisa diperiksa sekarang. Periksa koneksi internet.").to_owned())
}

/// `hotel.co.id` dan `mail.hotel.co.id` sama-sama mewarisi DMARC dari domain induknya.
fn parents(domain: &str) -> Vec<&str> {
    let mut out = vec![domain];
    let mut rest = domain;
    while let Some((_, parent)) = rest.split_once('.') {
        if parent.contains('.') {
            out.push(parent);
        }
        rest = parent;
    }
    out
}

pub(crate) async fn domain(email: &str, smtp_host: &str) -> Vec<DomainCheck> {
    let domain = email.rsplit_once('@').map_or("", |(_, d)| d).to_lowercase();
    let check = |title, (state, text)| DomainCheck { title, state, text };
    if let Some(p) = PROVIDERS.iter().find(|p| p.domains.contains(&domain.as_str())) {
        let text = t!("Diatur oleh {provider} untuk {domain}.", domain, provider = p.name);
        return ["SPF", "DKIM", "DMARC"].map(|t| check(t, (State::Ok, text.clone()))).into();
    }
    let provider = provider(smtp_host);
    let resolver = Resolver::builder_tokio().and_then(|b| b.build()).ok();
    let lookup = async |name: String| -> Records {
        let query = resolver.as_ref()?.txt_lookup(format!("{name}."));
        match tokio::time::timeout(Duration::from_secs(8), query).await.ok()? {
            Ok(found) => Some(found.answers().iter().map(|r| txt(&r.data)).collect()),
            Err(e) if e.is_no_records_found() || e.is_nx_domain() => Some(Vec::new()),
            Err(_) => None,
        }
    };
    let selectors = provider.map_or(&COMMON_SELECTORS[..], |p| p.selectors);
    let dkim = futures::future::join_all(
        selectors
            .iter()
            .map(async |s| ((*s).to_owned(), lookup(format!("{s}._domainkey.{domain}")).await)),
    );
    let dmarc = async {
        let mut last = None;
        for parent in parents(&domain) {
            last = lookup(format!("_dmarc.{parent}")).await;
            if last.iter().flatten().any(|r| r.to_lowercase().starts_with("v=dmarc1")) {
                break;
            }
        }
        last
    };
    let (spf, dkim, dmarc) = futures::join!(lookup(domain.clone()), dkim, dmarc);
    vec![
        check("SPF", judge_spf(&domain, provider, &spf)),
        check("DKIM", judge_dkim(&domain, &dkim)),
        check("DMARC", judge_dmarc(&domain, &dmarc)),
    ]
}

fn txt(data: &hickory_resolver::proto::rr::RData) -> String {
    match data {
        // Catatan panjang dipecah menjadi beberapa potongan yang harus disambung lagi.
        hickory_resolver::proto::rr::RData::TXT(txt) => {
            txt.txt_data.iter().map(|part| String::from_utf8_lossy(part)).collect()
        }
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn records(list: &[&str]) -> Records {
        Some(list.iter().map(|r| (*r).to_owned()).collect())
    }

    #[test]
    fn spf_must_mention_the_provider_and_be_unique() {
        let google = provider("smtp.gmail.com");
        let ok = records(&["v=spf1 include:_spf.google.com ~all", "lain=1"]);
        assert_eq!(judge_spf("x.id", google, &ok).0, State::Ok);
        for bad in [&["lain=1"][..], &["v=spf1 mx -all"], &["v=spf1 a", "v=spf1 mx"]] {
            assert_eq!(judge_spf("x.id", google, &records(bad)).0, State::Warning);
        }
        assert_eq!(judge_spf("x.id", None, &records(&["v=spf1 mx -all"])).0, State::Ok);
        assert_eq!(judge_spf("x.id", None, &None).0, State::Unknown);
    }

    #[test]
    fn missing_dkim_is_never_called_wrong() {
        let revoked = [("s1".to_owned(), records(&["v=DKIM1; p="]))];
        assert_eq!(judge_dkim("x.id", &revoked).0, State::Unknown);
        let found = [("s1".to_owned(), records(&["v=DKIM1; k=rsa; p=MIGf"]))];
        assert_eq!(judge_dkim("x.id", &found).0, State::Ok);
    }

    #[test]
    fn dmarc_is_inherited_from_the_parent_domain() {
        assert_eq!(parents("news.hotel.co.id"), ["news.hotel.co.id", "hotel.co.id", "co.id"]);
        let (state, text) = judge_dmarc("x.id", &records(&["v=DMARC1; p=quarantine"]));
        assert_eq!((state, text.as_str()), (State::Ok, "Kebijakan p=quarantine ditemukan."));
    }
}
