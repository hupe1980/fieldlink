//! What the operator decides about work requests, as files of the data directory:
//! `work-requests.toml` says which job type a requested line becomes, `sites.csv`
//! gives the address of a site whose register keeps none.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use fieldlink_core::catalog::{CaptureKind, DEVICE_CHANGE_V1};
use fieldlink_core::{Catalog, Id, JobType, ResultField};
use serde::{Deserialize, Serialize};

/// The file that maps a requested line to a job type.
pub const FILE: &str = "work-requests.toml";
/// The file with the addresses of the sites.
pub const SITES: &str = "sites.csv";
/// The largest `sites.csv`: about 400,000 sites.
const SITES_MAX: u64 = 32 * 1024 * 1024;
/// The most faulty rows of a site table named one by one; the rest are counted.
const SITES_NAMED: usize = 20;
/// The intake profile of work that is known by a device and not by a customer.
const PROFILE: &str = "device-work.v1";

/// What a requested line asks for, as far as a job type can do it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    /// The device is replaced in one visit.
    Exchange,
    /// The device is looked at and stays.
    Inspect,
}

/// The medium a device measures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Medium {
    /// Electricity.
    Electricity,
    /// Gas.
    Gas,
    /// Water.
    Water,
    /// Heat.
    Heat,
}

/// What an observation means for the verification period.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Concern {
    /// A seal is broken.
    SealBroken,
    /// Somebody opened the device.
    InterventionVisible,
    /// Something else.
    Other,
}

/// How one kind of work on one medium is done.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Line {
    /// The kind of work.
    pub kind: Kind,
    /// The medium.
    pub medium: Medium,
    /// The job type that does it.
    pub job_type: Id,
    /// The option of the seals capture that says the seals are whole.
    pub intact: Option<Id>,
    /// `capture.option` → what a person should decide about.
    #[serde(default)]
    pub concerns: BTreeMap<String, Concern>,
}

/// Every line of `work-requests.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mapping {
    #[serde(rename = "line", default)]
    lines: Vec<Line>,
}

impl Mapping {
    /// The line for this kind and medium.
    pub fn line(&self, kind: Kind, medium: Medium) -> Option<&Line> {
        self.lines
            .iter()
            .find(|line| line.kind == kind && line.medium == medium)
    }
}

impl Medium {
    /// The OBIS medium with channel 0; water has two, cold and hot.
    const fn obis_prefix(self) -> Option<&'static str> {
        match self {
            Self::Electricity => Some("1-0:"),
            Self::Gas => Some("7-0:"),
            Self::Heat => Some("6-0:"),
            Self::Water => None,
        }
    }
}

/// The full OBIS code of a register: `1.8.0` of an electricity meter is
/// `1-0:1.8.0`. `None` for a code that is none.
pub fn obis(code: &str, medium: Medium) -> Option<String> {
    let numbers = |text: &str, separator: char, count: std::ops::RangeInclusive<usize>| {
        let parts: Vec<&str> = text.split(separator).collect();
        count.contains(&parts.len())
            && parts.iter().all(|part| {
                (1..=3).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit())
            })
    };
    let (group, rest) = match code.split_once(':') {
        Some((group, rest)) if numbers(group, '-', 2..=2) => (format!("{group}:"), rest),
        Some(_) => return None,
        None => (medium.obis_prefix()?.to_owned(), code),
    };
    let (value, storage) = match rest.split_once('*') {
        Some((value, storage)) => (value, Some(storage)),
        None => (rest, None),
    };
    (numbers(value, '.', 3..=3) && storage.is_none_or(|storage| numbers(storage, '.', 1..=1)))
        .then(|| format!("{group}{rest}"))
}

/// The mapping `text` states, or every reason why it cannot work.
pub fn compile(text: &str, catalog: &Catalog) -> Result<Mapping, Vec<String>> {
    let mapping: Mapping = toml::from_str(text).map_err(|error| {
        let line = error
            .span()
            .map_or(1, |span| 1 + text[..span.start].matches('\n').count());
        vec![format!("{FILE}:{line}: {}", error.message())]
    })?;
    let mut faults = Vec::new();
    let mut seen = BTreeSet::new();
    for line in &mapping.lines {
        let mut fault = |why: String| {
            faults.push(format!("{FILE}: ‚{}‘: {why}", line.job_type.as_str()));
        };
        if !seen.insert((line.kind, line.medium)) {
            fault("Diese Art und dieses Medium sind schon zugeordnet.".to_owned());
        }
        match catalog.job(&line.job_type) {
            Some(job) => check(line, job, &mut fault),
            None => fault("Der Katalog kennt diesen Auftragstyp nicht.".to_owned()),
        }
    }
    if faults.is_empty() {
        Ok(mapping)
    } else {
        Err(faults)
    }
}

fn check(line: &Line, job: &JobType, fault: &mut impl FnMut(String)) {
    if job.profile().id != PROFILE {
        fault(format!(
            "Der Auftragstyp braucht `profile = \"{PROFILE}\"`."
        ));
        return;
    }
    let exchanges = job.result == DEVICE_CHANGE_V1;
    if exchanges != (line.kind == Kind::Exchange) {
        fault("Art der Arbeit und Ergebnisformat passen nicht zusammen.".to_owned());
    }
    // The outcome repeats the requested device: only a compared scan proves it was that one.
    let compared = |(_, capture): (_, &fieldlink_core::Capture)| {
        matches!(capture.kind, CaptureKind::Scan { expect: Some(_) })
            && (!exchanges || capture.fills == Some(ResultField::OldSerial))
    };
    if !job.captures().any(compared) {
        fault(
            "Keine Erfassung vergleicht die Zählernummer (`expect = \"device.serial\"`)."
                .to_owned(),
        );
    }
    for register in &job.registers {
        if obis(&register.code, line.medium).is_none() {
            fault(format!(
                "Das Zählwerk ‚{}‘ lässt sich nicht als OBIS-Kennzahl schreiben.",
                register.code
            ));
        }
    }
    let option = |capture: &str, option: &str| {
        job.captures().any(|(_, c)| {
            c.id.as_str() == capture
                && matches!(&c.kind, CaptureKind::Choice { options }
                    if options.iter().any(|o| o.id.as_str() == option))
        })
    };
    let seals = job.filler(ResultField::Seals).map(|(_, capture)| capture);
    match (seals, &line.intact) {
        (Some(seals), Some(intact)) if option(seals.id.as_str(), intact.as_str()) => {}
        (None, None) => {}
        (Some(_), _) => {
            fault("`intact` nennt keine Auswahl der Plombenerfassung.".to_owned());
        }
        (None, Some(_)) => fault("`intact` braucht eine Erfassung der Plomben.".to_owned()),
    }
    for key in line.concerns.keys() {
        if !key.split_once('.').is_some_and(|(c, o)| option(c, o)) {
            fault(format!(
                "`concerns` nennt ‚{key}‘, das der Auftragstyp nicht kennt."
            ));
        }
    }
}

/// The address of a site.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SiteAddress {
    #[serde(skip_serializing)]
    site: String,
    street: String,
    house_number: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    addition: Option<String>,
    postcode: String,
    town: String,
}

/// The addresses of `sites.csv` in `directory` by site; none without the file.
pub fn sites(directory: &Path) -> Result<BTreeMap<String, SiteAddress>, Vec<String>> {
    let path = directory.join(SITES);
    if !path.try_exists().unwrap_or(true) {
        return Ok(BTreeMap::new());
    }
    read_sites(&path)
}

/// The addresses of one site table by site, or a line for each faulty row: the first
/// 20, then how many more. Two rows for one site say nothing certain, so
/// the second is a fault.
pub fn read_sites(path: &Path) -> Result<BTreeMap<String, SiteAddress>, Vec<String>> {
    let name = path
        .file_name()
        .map_or_else(|| SITES.into(), |name| name.to_string_lossy());
    match std::fs::metadata(path) {
        Ok(meta) if meta.len() > SITES_MAX => {
            return Err(vec![format!("{name}: Die Datei ist größer als 32 MB.")]);
        }
        Ok(_) => {}
        Err(_) => return Err(vec![format!("{name}: Die Datei ist nicht lesbar.")]),
    }
    let mut reader = csv::ReaderBuilder::new()
        .delimiter(b';')
        .trim(csv::Trim::All)
        .from_path(path)
        .map_err(|_| vec![format!("{name}: Die Datei ist nicht lesbar.")])?;
    let mut sites = BTreeMap::new();
    let (mut faults, mut more) = (Vec::new(), 0_usize);
    for (index, row) in reader.deserialize::<SiteAddress>().enumerate() {
        // The header is row 1.
        let row_number = index + 2;
        let why = match row {
            Err(_) => {
                Some("Erwartet werden die Spalten site;street;house_number;addition;postcode;town.")
            }
            Ok(row) => {
                let empty = [&row.site, &row.street, &row.house_number, &row.town]
                    .into_iter()
                    .any(String::is_empty);
                if empty || !fieldlink_core::job::is_postcode(&row.postcode) {
                    Some("Die Adresse ist unvollständig.")
                } else if sites.contains_key(&row.site) {
                    Some("Der Standort steht schon weiter oben.")
                } else {
                    sites.insert(row.site.clone(), row);
                    None
                }
            }
        };
        match why {
            Some(why) if faults.len() < SITES_NAMED => {
                faults.push(format!("{name}:{row_number}: {why}"));
            }
            Some(_) => more += 1,
            None => {}
        }
    }
    if more > 0 {
        faults.push(format!("{name}: {more} weitere fehlerhafte Zeilen."));
    }
    if faults.is_empty() {
        Ok(sites)
    } else {
        Err(faults)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalog() -> Catalog {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../catalog/example-field-work");
        let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/field-work");
        crate::load::load(&dir, &data).unwrap().catalog
    }

    #[test]
    fn a_register_code_becomes_a_full_obis_code_or_none() {
        for (code, medium, full) in [
            ("1.8.0", Medium::Electricity, Some("1-0:1.8.0")),
            ("1-0:2.8.0*255", Medium::Electricity, Some("1-0:2.8.0*255")),
            ("3.0.0", Medium::Gas, Some("7-0:3.0.0")),
            ("1.0.0", Medium::Heat, Some("6-0:1.0.0")),
            ("8-0:1.0.0", Medium::Water, Some("8-0:1.0.0")),
            ("1.0.0", Medium::Water, None),
            ("HT", Medium::Electricity, None),
            ("1-0:1.8", Medium::Electricity, None),
            ("1.8.0000", Medium::Electricity, None),
        ] {
            assert_eq!(obis(code, medium).as_deref(), full, "{code}");
        }
    }

    #[test]
    fn a_mapping_that_cannot_work_stops_the_start() {
        let catalog = catalog();
        let good = "[[line]]\nkind = \"exchange\"\nmedium = \"electricity\"\n\
                    job_type = \"turnuswechsel\"\nintact = \"intact\"\n\
                    concerns = { \"marks.damaged\" = \"seal-broken\" }\n";
        let mapping = compile(good, &catalog).unwrap();
        assert!(mapping.line(Kind::Exchange, Medium::Electricity).is_some());
        assert!(mapping.line(Kind::Exchange, Medium::Gas).is_none());
        for (from, to, says) in [
            ("turnuswechsel", "heizung", "kennt diesen Auftragstyp nicht"),
            ("turnuswechsel", "zaehlerwechsel", "device-work.v1"),
            ("exchange", "inspect", "Ergebnisformat"),
            ("exchange", "sample-removal", "work-requests.toml:2"),
            ("electricity", "water", "OBIS"),
            ("\"intact\"\n", "\"whole\"\n", "`intact`"),
            ("marks.damaged", "marks.lost", "marks.lost"),
        ] {
            let faults = compile(&good.replace(from, to), &catalog).unwrap_err();
            assert!(
                faults.iter().any(|fault| fault.contains(says)),
                "{faults:?}"
            );
        }
        assert!(compile(&good.repeat(2), &catalog).is_err());
    }

    #[test]
    fn sites_are_complete_and_stand_once() {
        let dir = std::env::temp_dir().join(format!("fieldlink-sites-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let read = |rows: &str| {
            let text = format!("site;street;house_number;addition;postcode;town\n{rows}");
            std::fs::write(dir.join(SITES), text).unwrap();
            sites(&dir)
        };
        let good = "site-1;Lindenstraße;12;;48143;Musterstadt\n";
        let found = read(good).unwrap();
        assert_eq!(found["site-1"].street, "Lindenstraße");
        assert_eq!(found["site-1"].addition, None);
        assert_eq!(
            read(&good.repeat(2)).unwrap_err(),
            ["sites.csv:3: Der Standort steht schon weiter oben."]
        );
        // Every faulty row is named, not only the first, up to 20 and then a count.
        let faults = read(&format!(
            "{good}site-2;Lindenstraße;;;48143;Musterstadt\n{good}site-3;x\n"
        ))
        .unwrap_err();
        assert_eq!(
            faults,
            [
                "sites.csv:3: Die Adresse ist unvollständig.",
                "sites.csv:4: Der Standort steht schon weiter oben.",
                "sites.csv:5: Erwartet werden die Spalten site;street;house_number;addition;postcode;town.",
            ]
        );
        let faults = read(&"site-9;;1;;48143;Musterstadt\n".repeat(25)).unwrap_err();
        assert_eq!(faults.len(), 21);
        assert_eq!(faults[20], "sites.csv: 5 weitere fehlerhafte Zeilen.");
        assert!(read("site-1;Lindenstraße;;;48143;Musterstadt\n").is_err());
        assert!(read("site-1;Lindenstraße;12;;4814;Musterstadt\n").is_err());
        assert!(read("site-1;Lindenstraße\n").is_err());
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(sites(&dir).unwrap().is_empty());
    }
}
