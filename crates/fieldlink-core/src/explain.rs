//! Every code's German sentence, and the refusal of input that is not well-formed.
//!
//! The sentence is part of the answer, so the command line and the browser print the
//! same words. No sentence addresses the reader, and none carries a document number or
//! an issuer.

use std::fmt;

use serde::{Serialize, Serializer};

use crate::catalog::{CompileCode, RESULT_SHAPES, ResultField, Shape, Subject};
use crate::date::Date;
use crate::ids::clip;
use crate::job::{FlagKind, HistoryCause, JobState};
use crate::limits::{
    Limit, MAX_ANSWER_WORKING_DAYS, MAX_ASSETS, MAX_CELL_CHARS, MAX_DOCUMENTS, MAX_PERSON_ID_CHARS,
    MAX_REFERENCE_CHARS, MAX_REGISTER_CHARS, MAX_SHEET_COLUMNS, MAX_SHEET_ROWS, PAGE_MAX,
};
use crate::package::{DeclineReason, PackageState};
use crate::subscription::{AddressFault, DeliveryError, PauseReason};
use crate::visit::{KeepReason, Outcome, OutcomeReason, Party};

/// `‚text‘`, the quotation marks of every sentence.
fn quoted(text: &str) -> String {
    format!("\u{201A}{text}\u{2018}")
}

/// `nachweis-missing`.
pub fn nachweis_missing(label: &str) -> String {
    format!("Der Nachweis {} fehlt.", quoted(label))
}

/// `nachweis-not-reviewed`.
pub fn nachweis_not_reviewed(label: &str) -> String {
    format!("Der Nachweis {} ist noch nicht geprüft.", quoted(label))
}

/// `nachweis-not-yet-valid`.
pub fn nachweis_not_yet_valid(label: &str, from: Date) -> String {
    format!(
        "Der Nachweis {} gilt erst ab {}.",
        quoted(label),
        from.german()
    )
}

/// `nachweis-expired`.
pub fn nachweis_expired(label: &str, until: Date) -> String {
    format!(
        "Der Nachweis {} ist am {} abgelaufen.",
        quoted(label),
        until.german()
    )
}

/// `nachweis-out-of-scope`.
pub fn nachweis_out_of_scope(label: &str, scope: &str) -> String {
    format!(
        "Der Nachweis {} deckt {} nicht ab.",
        quoted(label),
        quoted(scope)
    )
}

/// `missing`, for a whole capture or for one register of a reading.
pub fn missing(step: &str, label: &str, register: Option<&str>) -> String {
    match register {
        Some(register) => format!("{step}: {} fehlt für Zählwerk {register}.", quoted(label)),
        None => format!("{step}: {} fehlt.", quoted(label)),
    }
}

/// `mismatch`.
pub fn mismatch(step: &str) -> String {
    format!("{step}: Die gescannte Zählernummer passt nicht zum Auftrag.")
}

/// `not-a-number`.
pub fn not_a_number(step: &str, label: &str, register: &str) -> String {
    format!(
        "{step}: {} für Zählwerk {register} ist keine Zahl.",
        quoted(label)
    )
}

/// `unknown-register`.
pub fn unknown_register(step: &str, label: &str, register: &str) -> String {
    format!(
        "{step}: {} für Zählwerk {register} gehört nicht zu diesem Auftrag.",
        quoted(label)
    )
}

/// `check-failed`.
pub fn check_failed(step: &str, label: &str) -> String {
    format!("{step}: {} ist unscharf.", quoted(label))
}

/// `not-an-option`.
pub fn not_an_option(step: &str, label: &str) -> String {
    format!(
        "{step}: Die Auswahl bei {} ist nicht vorgesehen.",
        quoted(label)
    )
}

/// `unknown-capture`; the capture has no step.
pub fn unknown_capture(id: &str) -> String {
    format!("{} gehört nicht zu diesem Auftragstyp.", quoted(id))
}

/// `photo-kept`.
pub fn photo_kept(step: &str, label: &str, reason: &str) -> String {
    format!(
        "{step}: {} wurde trotz Prüfhinweis verwendet ({reason}).",
        quoted(label)
    )
}

/// The sentence of a `limit-*` code.
pub fn limit(limit: Limit) -> String {
    match limit {
        Limit::FileSize => "Die Datei ist größer als 256 KiB.",
        Limit::Files => "Ein Katalog hat höchstens 200 Dateien.",
        Limit::Steps => "Ein Auftragstyp hat höchstens 50 Schritte.",
        Limit::Captures => "Ein Schritt hat höchstens 20 Erfassungen.",
        Limit::Options => "Eine Auswahl hat höchstens 20 Möglichkeiten.",
        Limit::Label => "Ein Text im Katalog hat höchstens 200 Zeichen.",
        Limit::Records => "Eine Firma oder Person hat höchstens 1.000 Nachweise.",
        Limit::Registers => "Ein Auftrag hat höchstens 16 Zählwerke.",
        Limit::Evidence => "Ein Besuch hat höchstens 1.000 Erfassungen.",
        Limit::Text => "Ein Text hat höchstens 500 Zeichen.",
        Limit::PhotoBytes => "Das Foto ist zu groß (höchstens 6 MB).",
        Limit::PhotoSide => "Das Foto hat zu viele Bildpunkte (höchstens 4.096 je Seite).",
        Limit::PhotosPerVisit => "Ein Besuch nimmt höchstens 40 Fotos an.",
        Limit::Note => "Eine Notiz hat höchstens 500 Zeichen.",
        Limit::KeepNote => "Die Begründung für ein Foto hat höchstens 200 Zeichen.",
        Limit::AssignJobs => "Eine Zuteilung umfasst höchstens 500 Aufträge.",
        Limit::Subscriptions => "Es gibt höchstens 20 Abos.",
        Limit::Filters => "Ein Abo hat höchstens 10 Filter.",
        Limit::FilterBytes => "Die Filter eines Abos sind zusammen höchstens 4 KiB groß.",
        Limit::Url => "Die Adresse hat höchstens 2.000 Zeichen.",
        Limit::Name => "Der Name hat höchstens 100 Zeichen.",
        Limit::ReplayEvents => "Auf einmal werden höchstens 10.000 Ereignisse erneut gesendet.",
        Limit::DayRequests => {
            "Heute sind für diesen Termin keine weiteren Wünsche möglich, morgen wieder."
        }
    }
    .to_owned()
}

/// The sentence of a compile error; `detail` is the offending key or id, if there is one.
#[allow(
    clippy::too_many_lines,
    reason = "one arm per code, so that a code without a sentence does not compile"
)]
pub fn compile_error(code: CompileCode, detail: &str) -> String {
    let q = quoted(&clip(detail));
    match code {
        CompileCode::TomlSyntax => "Die Datei ist kein gültiges TOML.".to_owned(),
        CompileCode::UnknownKey => format!("Der Schlüssel {q} ist nicht vorgesehen."),
        CompileCode::MissingKey => format!("Der Schlüssel {q} fehlt."),
        CompileCode::WrongType(shape) => {
            let shape = match shape {
                Shape::Text => "ein Text",
                Shape::List => "eine Liste",
                Shape::Table => "eine Tabelle",
                Shape::Date => "ein Datum (JJJJ-MM-TT)",
                Shape::Flag => "true oder false",
                Shape::Whole => "eine ganze Zahl",
            };
            format!("Der Wert von {q} muss {shape} sein.")
        }
        CompileCode::InvalidId => format!(
            "{q} ist kein Bezeichner: Kleinbuchstaben, Ziffern und Bindestriche, \
             beginnend mit einem Buchstaben, höchstens 64 Zeichen."
        ),
        CompileCode::DuplicateId => format!("{q} kommt mehrfach vor."),
        CompileCode::UnknownNachweis => {
            format!("Der Nachweis {q} ist im Katalog nicht erklärt.")
        }
        CompileCode::WrongSubject => format!(
            "{q} passt nicht: Ein Nachweis gilt entweder für die Firma (firm) oder für \
             die Person (person)."
        ),
        CompileCode::UnknownScope => format!("Der Nachweis kennt den Umfang {q} nicht."),
        CompileCode::UnknownCaptureKind => format!("Die Erfassungsart {q} gibt es nicht."),
        CompileCode::UnknownCheck => format!("Die Prüfung {q} gibt es nicht."),
        CompileCode::UnknownFact => format!("Die Angabe {q} gibt es nicht."),
        CompileCode::UnknownPer => format!("Einen Zählerstand je {q} gibt es nicht."),
        CompileCode::UnknownRetention => {
            format!("Die Aufbewahrungsklasse {q} gibt es nicht.")
        }
        CompileCode::InvalidRuleId => format!("{q} ist keine Regelkennung wie DE-NAV-13-2."),
        CompileCode::Empty => format!("{q} hat zu wenige Einträge."),
        CompileCode::UnexpectedFile => {
            "Die Datei gehört nicht an diese Stelle eines Katalogs.".to_owned()
        }
        CompileCode::JobIdMismatch => {
            format!("Die Kennung {q} passt nicht zum Dateinamen.")
        }
        CompileCode::UnknownJob => format!("Den Auftragstyp {q} gibt es nicht."),
        CompileCode::InvalidTest => format!(
            "Der Test passt nicht zu seiner Frage: {q} fehlt, ist hier nicht vorgesehen \
             oder hat einen unzulässigen Wert."
        ),
        CompileCode::InvalidText => {
            format!("Der Wert von {q} ist leer oder enthält Steuerzeichen.")
        }
        CompileCode::InvalidRegister => format!(
            "{q} passt nicht zu einem Zählwerk: eine Kennzahl aus 1 bis {MAX_REGISTER_CHARS} \
             Ziffern und den Zeichen . : * und -, mit der Einheit kWh oder m3."
        ),
        CompileCode::InvalidEmail => format!("{q} ist keine E-Mail-Adresse."),
        CompileCode::UnknownBundesland => {
            format!("Das Bundesland {q} gibt es nicht: erwartet wird ein Kürzel wie NW oder BY.")
        }
        CompileCode::UnknownAnrede => format!("Die Anrede {q} gibt es nicht."),
        CompileCode::InvalidValidity => format!("Der Nachweis {q} endet vor seinem Beginn."),
        CompileCode::OutOfRange => {
            format!("Der Wert von {q} liegt nicht zwischen 1 und {MAX_ANSWER_WORKING_DAYS}.")
        }
        CompileCode::InvalidPostcodeRange => format!(
            "{q} ist kein Postleitzahlenbereich: fünf Ziffern oder von-bis wie 48143-48149."
        ),
        CompileCode::OverlappingLots => {
            format!("Die Postleitzahlen {q} gehören schon zu einem anderen Los.")
        }
        CompileCode::UnlistedJob => format!("Der Auftragstyp {q} steht nicht unter jobs."),
        CompileCode::UnknownPriceItem => {
            format!("Die Preisposition {q} hat der Auftragstyp nicht.")
        }
        CompileCode::MissingPrice => format!("Für die Preisposition {q} fehlt der Preis."),
        CompileCode::InvalidPrice => {
            format!("{q} ist kein Preis: Ziffern mit höchstens zwei Nachkommastellen wie 38.50.")
        }
        CompileCode::UnknownFirm => {
            format!("Für die Firma {q} gibt es keine Datei unter firms.")
        }
        CompileCode::UnknownResult => format!(
            "Die Ergebnisform {q} gibt es nicht. Bekannt ist: {}.",
            RESULT_SHAPES.join(", ")
        ),
        CompileCode::UnknownResultField => format!(
            "Das Ergebnisfeld {q} gibt es nicht. Bekannt sind: {}.",
            ResultField::ALL.map(ResultField::as_str).join(", ")
        ),
        CompileCode::ResultFieldKind => {
            format!("Das Ergebnisfeld {q} passt nicht zur Art der Erfassung.")
        }
        CompileCode::ResultFieldTwice => {
            format!("Das Ergebnisfeld {q} wird von mehr als einer Erfassung gefüllt.")
        }
        CompileCode::ResultFieldMissing => {
            format!("Keine Erfassung füllt das Ergebnisfeld {q}.")
        }
        CompileCode::InvalidValue => format!("Der Wert von {q} ist nicht zulässig."),
        CompileCode::UnknownParty => {
            format!("Die Partei {q} gibt es nicht: customer, client, nobody oder firm.")
        }
        CompileCode::Limit(l) => limit(l),
    }
}

/// `invalid-value`: a whole number outside `min..=max`.
pub fn invalid_value(key: &str, min: u64, max: u64) -> String {
    format!(
        "Der Wert von {} liegt nicht zwischen {} und {}.",
        quoted(key),
        thousands(usize::try_from(min).unwrap_or(usize::MAX)),
        thousands(usize::try_from(max).unwrap_or(usize::MAX))
    )
}

/// `result-field-kind`: `field` is filled by a capture of another kind than it needs.
pub fn result_field_kind(field: ResultField) -> String {
    let kind = match field.kind() {
        "scan" => "Scan (scan)",
        "reading" => "Zählerstand (reading)",
        "photo" => "Foto (photo)",
        _ => "Auswahl (choice)",
    };
    format!(
        "Das Ergebnisfeld {} füllt nur eine Erfassung der Art {kind}.",
        quoted(field.as_str())
    )
}

/// `unexpected-file` in a data directory.
pub fn unexpected_data_file() -> String {
    "Die Datei gehört nicht an diese Stelle eines Datenverzeichnisses.".to_owned()
}

/// `overlapping-lots`: the range is already part of `lot` of the firm `firm`.
pub fn overlapping_lots(range: &str, lot: &str, firm: &str) -> String {
    format!(
        "Die Postleitzahlen {} gehören schon zum Los {} der Firma {}.",
        quoted(range),
        quoted(lot),
        quoted(firm)
    )
}

/// `out-of-range` for the acceptance window: more than 15 working days could exceed
/// 30 days, which only an express agreement allows (`DE-BGB-271a-3`).
pub fn acceptance_window_out_of_range() -> String {
    format!(
        "Der Wert von {} liegt nicht zwischen 1 und 15: höchstens 15 Arbeitstage; mehr \
         als 30 Tage für die Abnahme müssen ausdrücklich vereinbart werden (DE-BGB-271a-3).",
        quoted("acceptance_working_days")
    )
}

/// `invalid-value` for `statement`: the only rhythm is weekly.
pub fn statement_rhythm() -> String {
    format!(
        "Der Wert von {} ist weekly; einen anderen Rhythmus gibt es nicht.",
        quoted("statement")
    )
}

/// The payment term as an offer states it.
pub fn payment_term(days: u8) -> String {
    format!("Zahlung {days} Tage nach der Wochenabrechnung")
}

/// `missing-price`: the price item `item` of the job type `job` has no price.
pub fn missing_price(job: &str, item: &str) -> String {
    format!(
        "Für die Preisposition {} des Auftragstyps {} fehlt der Preis.",
        quoted(item),
        quoted(job)
    )
}

/// What a field of a job document is called, as the subject of a sentence. Positions
/// in a list are not said.
fn field_name(field: &str) -> String {
    let path: Vec<&str> = field
        .split('/')
        .skip(1)
        .filter(|part| !part.bytes().all(|b| b.is_ascii_digit()) || part.is_empty())
        .collect();
    match path.as_slice() {
        [] => "Der Auftrag",
        ["type"] => "Der Auftragstyp",
        ["reference"] => "Die Auftragsnummer",
        ["assets"] => "Die Kennung der Mess- oder Marktlokation",
        ["not_before"] => "Der früheste Tag",
        ["due"] => "Das Fälligkeitsdatum",
        ["site"] => "Die Adresse",
        ["site", "street"] => "Die Straße",
        ["site", "house_number"] => "Die Hausnummer",
        ["site", "addition"] => "Der Hausnummernzusatz",
        ["site", "postcode"] => "Die Postleitzahl",
        ["site", "town"] => "Der Ort",
        ["customer"] => "Der Kunde",
        ["customer", "name"] => "Der Name des Kunden",
        ["device"] => "Der Zähler",
        ["device", "serial"] => "Die Zählernummer",
        ["registers"] => "Das Zählwerk",
        ["registers", "code"] => "Die Kennzahl des Zählwerks",
        ["registers", "unit"] => "Die Einheit des Zählwerks",
        ["facts"] => "Die Angabe zum Besuch",
        _ => return format!("Das Feld {}", quoted(&clip(field))),
    }
    .to_owned()
}

/// `missing`: a field of a job document is absent or empty.
pub fn field_missing(field: &str) -> String {
    format!("{} fehlt.", field_name(field))
}

/// `wrong-type`: a field of a job document is not text, a list or an object as expected.
pub fn field_wrong_type(field: &str) -> String {
    format!("{} hat nicht die erwartete Form.", field_name(field))
}

/// `invalid-reference`.
pub fn invalid_reference() -> String {
    format!(
        "Die Auftragsnummer hat 1 bis {MAX_REFERENCE_CHARS} Zeichen, ohne Steuerzeichen und ohne ungültige Unicode-Zeichen."
    )
}

/// `invalid-postcode`.
pub fn invalid_postcode() -> String {
    "Die Postleitzahl hat fünf Ziffern.".to_owned()
}

/// `invalid-date`.
pub fn invalid_date(field: &str) -> String {
    format!("{} ist kein Kalendertag.", field_name(field))
}

/// `window-inverted`.
pub fn window_inverted() -> String {
    "Der früheste Tag liegt nach dem Fälligkeitsdatum.".to_owned()
}

/// `due-in-the-past`.
pub fn due_in_the_past() -> String {
    "Das Fälligkeitsdatum liegt in der Vergangenheit.".to_owned()
}

/// `invalid-register`, for a code.
pub fn invalid_register_code() -> String {
    format!(
        "Die Kennzahl eines Zählwerks besteht aus 1 bis {MAX_REGISTER_CHARS} Ziffern und den \
         Zeichen . : * und -."
    )
}

/// `invalid-register`, for a unit.
pub fn invalid_register_unit() -> String {
    "Die Einheit eines Zählwerks ist kWh oder m3.".to_owned()
}

/// `duplicate-register`.
pub fn duplicate_register(code: &str) -> String {
    format!("Das Zählwerk {} ist doppelt genannt.", quoted(&clip(code)))
}

/// `missing-unit`.
pub fn missing_unit(code: &str) -> String {
    format!(
        "Dem Zählwerk {} fehlt die Einheit: kWh oder m3.",
        quoted(&clip(code))
    )
}

/// `registers-required`: neither the job nor its job type names a register.
pub fn registers_required() -> String {
    "Der Auftragstyp verlangt einen Zählerstand je Zählwerk, der Auftrag nennt aber kein Zählwerk."
        .to_owned()
}

/// `invalid-text`: a text of a job document holds a control character.
pub fn invalid_text(field: &str) -> String {
    format!(
        "{} enthält ein Steuerzeichen, etwa einen Zeilenumbruch.",
        field_name(field)
    )
}

/// `serial-required`.
pub fn serial_required() -> String {
    "Der Auftragstyp vergleicht die gescannte Zählernummer, der Auftrag nennt aber keine."
        .to_owned()
}

/// `unknown-fact`, for a visit fact the job type does not name.
pub fn unknown_visit_fact(fact: &str) -> String {
    compile_error(CompileCode::UnknownFact, fact)
}

/// `too-long`, for a text of more than `max` characters.
pub fn too_long(field: &str, max: usize) -> String {
    format!("{} hat höchstens {max} Zeichen.", field_name(field))
}

/// `too-long`, for more asset identifiers than a job may name.
pub fn too_many_assets() -> String {
    format!("Ein Auftrag nennt höchstens {MAX_ASSETS} Mess- oder Marktlokationen.")
}

/// `unknown-field`.
pub fn unknown_field(name: &str) -> String {
    format!("Das Feld {} ist nicht vorgesehen.", quoted(&clip(name)))
}

/// `scientific-notation`.
pub fn scientific_notation(field: &str) -> String {
    format!(
        "{} steht in Exponentialschreibweise. Bitte die Spalte als Text formatieren und die \
         Liste erneut exportieren.",
        field_name(field)
    )
}

/// `unmapped-required-column`; `label` is the field as the mapping shows it.
pub fn unmapped_required_column(label: &str) -> String {
    format!("Für {} fehlt noch eine Spalte.", quoted(label))
}

/// `field-mapped-twice`; `label` is the field as the mapping shows it.
pub fn field_mapped_twice(label: &str) -> String {
    format!("{} ist mehr als einer Spalte zugeordnet.", quoted(label))
}

/// `duplicate-reference-in-file`.
pub fn duplicate_reference_in_file() -> String {
    "Die Auftragsnummer kommt in dieser Datei mehrfach vor.".to_owned()
}

/// A fault of a spreadsheet row as one line: the row as the spreadsheet numbers it,
/// the column's header if the fault has a column, the sentence and the cell's value.
pub fn row_fault(row: u32, header: Option<&str>, sentence: &str, value: Option<&str>) -> String {
    let column = header
        .map(|header| format!(", Spalte \u{201E}{header}\u{201C}"))
        .unwrap_or_default();
    let value = value
        .filter(|value| !value.is_empty())
        .map(|value| format!(" ({value})"))
        .unwrap_or_default();
    format!("Zeile {row}{column}: {sentence}{value}")
}

/// Why a job has no firm: no framework covers its postcode for its job type.
pub fn uncovered(postcode: &str) -> String {
    format!("Kein Rahmenvertrag deckt {} ab.", clip(postcode))
}

/// Why a job has its firm: the firm's framework covers its postcode in `lot`.
pub fn covered(firm: &str, postcode: &str, lot: &str) -> String {
    format!(
        "Der Rahmenvertrag mit {firm} deckt {} im Los {} ab.",
        clip(postcode),
        quoted(lot)
    )
}

/// The label of a reason a firm gives for not taking a package.
pub const fn decline_reason(reason: DeclineReason) -> &'static str {
    match reason {
        DeclineReason::NoCapacity => "Keine Kapazität",
        DeclineReason::OutsideArea => "Außerhalb unseres Gebiets",
        DeclineReason::Price => "Der Preis passt nicht",
        DeclineReason::Other => "Anderes",
    }
}

/// That a firm cannot take a package, with its reason.
pub fn declined(reason: DeclineReason) -> String {
    format!("Die Firma schafft es nicht: {}.", decline_reason(reason))
}

/// The label of `no-answer`: the firm did not answer by `until`.
pub fn no_answer(until: Date) -> String {
    format!("Keine Antwort bis {}", until.german())
}

/// The label of `mail-not-sent`: the offer e-mail could not be delivered.
pub const fn mail_not_sent() -> &'static str {
    "E-Mail nicht zustellbar"
}

/// That the offer e-mail of a package could not be delivered.
pub fn mail_not_delivered() -> String {
    "Die E-Mail an die Firma konnte nicht zugestellt werden.".to_owned()
}

/// The label of a price item, as an offer states it beside the amount.
pub fn price_label(item: &str) -> String {
    match item {
        "done" => "je erledigtem Auftrag".to_owned(),
        "wasted-trip" => "je Fehlfahrt".to_owned(),
        other => format!("je {}", quoted(&clip(other))),
    }
}

/// The label of a job's state.
pub const fn job_state(state: JobState) -> &'static str {
    match state {
        JobState::Created => "Angelegt",
        JobState::Offered => "Abgerufen",
        JobState::Placed => "Vergeben",
        JobState::Unplaced => "Offen",
        JobState::Cancelled => "Storniert",
        JobState::Submitted => "Eingereicht",
        JobState::Failed => "Gescheitert",
        JobState::Accepted => "Abgenommen",
        JobState::Settled => "Abgerechnet",
    }
}

/// The label of a package's state.
pub const fn package_state(state: PackageState) -> &'static str {
    match state {
        PackageState::Proposed => "Vorgeschlagen",
        PackageState::Offered => "Abgerufen",
        PackageState::Taken => "Angenommen",
        PackageState::Unplaced => "Offen",
    }
}

/// The label of what changed a job's state, as its history shows it.
pub const fn history_cause(cause: HistoryCause) -> &'static str {
    match cause {
        HistoryCause::Arrived => "Auftrag angelegt",
        HistoryCause::CalledOff => "Paket abgerufen",
        HistoryCause::Taken => "Von der Firma angenommen",
        HistoryCause::Declined => "Von der Firma abgelehnt",
        HistoryCause::NoAnswer => "Keine Antwort der Firma",
        HistoryCause::MailNotSent => mail_not_sent(),
        HistoryCause::Cancelled => "Vom Auftraggeber storniert",
        HistoryCause::Submitted => "Besuch eingereicht",
        HistoryCause::VisitFailed => "Besuch gescheitert",
        HistoryCause::Failed => "Auftrag gescheitert",
        HistoryCause::VisitAbandoned => "Besuch doch nicht begonnen",
        HistoryCause::FlagSeen => "Hinweis gesehen",
        HistoryCause::Accepted => "Abgenommen",
        HistoryCause::Returned => "Zur Nacharbeit zurückgegeben",
        HistoryCause::Settled => "Abgerechnet",
        HistoryCause::LineObjected => "Widerspruch der Firma zur Abrechnung",
        HistoryCause::Agreed => "Termin mit dem Kunden vereinbart",
        HistoryCause::Announced => "Termin schriftlich angekündigt, mit Ersatztermin",
        HistoryCause::DayRequested => "Der Haushalt wünscht einen anderen Tag",
        HistoryCause::AlternativeTaken => "Der Haushalt hat den Ersatztermin gewählt",
        HistoryCause::ClientStated => "Der Auftraggeber hat den Termin bestätigt",
        HistoryCause::Disputed => "Widerspruch zum erfolglosen Besuch erfasst",
        HistoryCause::Resolved => "Widerspruch geklärt",
        HistoryCause::Erased => "Daten des Haushalts auf Verlangen des Auftraggebers gelöscht",
    }
}

// ── The visit ────────────────────────────────────────────────────────────────

/// The label of an outcome.
pub const fn outcome(outcome: Outcome) -> &'static str {
    match outcome {
        Outcome::NoAccess => "Kein Zugang",
        Outcome::NobodyHome => "Niemand angetroffen",
        Outcome::Finding => "Befund vor Ort",
        Outcome::Aborted => "Abgebrochen",
    }
}

/// The label of an outcome's reason.
pub const fn outcome_reason(reason: OutcomeReason) -> &'static str {
    match reason {
        OutcomeReason::RoomLocked => "Zählerraum verschlossen",
        OutcomeReason::MeterBlocked => "Zähler verstellt oder verbaut",
        OutcomeReason::AccessRefused => "Zutritt verweigert",
        OutcomeReason::CabinetNotCompliant => "Zählerschrank nicht normgerecht",
        OutcomeReason::InstallationDamaged => "Anlage beschädigt",
        OutcomeReason::WrongDevice => "Anderer Zähler als im Auftrag",
        OutcomeReason::Unsafe => "Arbeiten nicht sicher möglich",
        OutcomeReason::MaterialMissing => "Material fehlt",
        OutcomeReason::Other => "Anderes",
    }
}

/// The label of who is responsible for a failed visit.
pub const fn party(party: Party) -> &'static str {
    match party {
        Party::Customer => "Kunde",
        Party::Firm => "Firma",
        Party::Client => "Auftraggeber",
        Party::Nobody => "niemand",
    }
}

/// The label of a reason for keeping a photo that is not sharp.
pub const fn keep_reason(reason: KeepReason) -> &'static str {
    match reason {
        KeepReason::TooDark => "Zu dunkel im Raum",
        KeepReason::NoSpace => "Kein Platz für Abstand",
        KeepReason::Glare => "Anzeige spiegelt",
        KeepReason::Other => "Anderes",
    }
}

/// `not-an-outcome`.
pub fn not_an_outcome() -> String {
    format!(
        "Das Ergebnis des Besuchs ist eines von: {}.",
        Outcome::ALL.map(Outcome::as_str).join(", ")
    )
}

/// `not-a-reason`: the reason does not belong to the outcome, which may be unknown.
pub fn not_a_reason(outcome: Option<Outcome>) -> String {
    let reasons = |outcome: Outcome| {
        let codes: Vec<&str> = outcome
            .reasons()
            .iter()
            .map(|reason| reason.as_str())
            .collect();
        codes.join(", ")
    };
    match outcome {
        Some(outcome) if outcome.reasons().is_empty() => {
            format!("{} hat keinen Grund.", quoted(self::outcome(outcome)))
        }
        Some(outcome) => format!(
            "Der Grund passt nicht zu {}. Möglich ist: {}.",
            quoted(self::outcome(outcome)),
            reasons(outcome)
        ),
        None => "Diesen Grund gibt es nicht.".to_owned(),
    }
}

/// `missing`: an outcome that has reasons was sent without one.
pub fn reason_needed() -> String {
    "Bitte einen Grund wählen.".to_owned()
}

/// `missing`: „Anderes" without a note.
pub fn note_needed() -> String {
    "Bei „Anderes“ bitte in einem Satz sagen, was los ist.".to_owned()
}

/// `missing`: a photo kept for „Anderes" without a note.
pub fn keep_note_needed() -> String {
    "Bei „Anderes“ bitte in einem Satz sagen, warum es nicht schärfer geht.".to_owned()
}

/// `too-long`: a note of more than `max` characters.
pub fn note_too_long(max: usize) -> String {
    format!("Die Notiz hat höchstens {max} Zeichen.")
}

/// `missing`: an outcome that requires a photo was sent without one.
pub fn outcome_photo_needed() -> String {
    "Für dieses Ergebnis ist ein Foto Pflicht.".to_owned()
}

/// A photo's verdict as its screen says it.
pub fn photo_verdict(sharpness: u32, threshold: u32) -> String {
    if sharpness >= threshold {
        format!("Scharf ({sharpness}).")
    } else {
        format!("Unscharf ({sharpness} von mindestens {threshold}).")
    }
}

/// The label of the mark `photo-kept`, as an event and a result carry it.
pub const fn photo_kept_label() -> &'static str {
    "Foto mit Begründung behalten"
}

/// The label of a flag's kind.
pub const fn flag_kind(kind: FlagKind) -> &'static str {
    match kind {
        FlagKind::PhotoKept => photo_kept_label(),
        FlagKind::JobFailed => "Auftrag gescheitert",
        FlagKind::FirmLinkNotSent => "Arbeitsbereich-Link nicht zugestellt",
        FlagKind::Sample => "Stichprobe",
        FlagKind::ReturnedAgain => "Wieder zurückgegeben",
        FlagKind::LineObjected => "Widerspruch zur Abrechnung",
        FlagKind::StatementRefused => "Abrechnung nicht berechenbar",
    }
}

/// The flag `photo-kept` on a job's page; `reason` is what was said on site.
pub fn flag_photo_kept(reason: &str) -> String {
    format!("Ein Foto wurde mit Begründung behalten: {reason}.")
}

/// The flag `photo-kept` as Eingang's row says it.
pub fn inbox_photo_kept(reason: &str) -> String {
    format!("{}: {reason}.", photo_kept_label())
}

/// The flag `job-failed` on a job's page.
pub fn flag_job_failed(outcome: Outcome) -> String {
    format!("Der Auftrag ist gescheitert: {}.", self::outcome(outcome))
}

/// The flag `job-failed` as Eingang's row says it.
pub fn inbox_job_failed(visits: usize, outcome: Outcome, party: Party) -> String {
    let visits = if visits == 1 {
        "1 Besuch".to_owned()
    } else {
        format!("{} Besuchen", thousands(visits))
    };
    format!(
        "Gescheitert nach {visits}: {}. Verantwortlich: {}.",
        self::outcome(outcome),
        self::party(party)
    )
}

/// The title of Eingang's row for a firm link that was not sent.
pub fn inbox_firm_link_title(firm: &str) -> String {
    format!("Link an {firm} nicht zugestellt")
}

/// The flag `firm-link-not-sent` as Eingang's row says it.
pub fn inbox_firm_link_not_sent() -> String {
    "Die E-Mail mit dem Arbeitsbereich-Link konnte nicht gesendet werden.".to_owned()
}

// ── The firm's workspace and the field app ─────────────────────────────────────────

/// `wrong-state`: a workspace link is asked for a firm that has no placed job.
pub fn firm_without_jobs() -> String {
    "Diese Firma hat gerade keinen vergebenen Auftrag; ein Arbeitsbereich wäre leer.".to_owned()
}

/// `not-eligible`: a person may not do a job type on a day.
pub fn person_not_eligible(name: &str, job_type: &str, day: Date) -> String {
    format!(
        "{name} darf {job_type} am {} nicht ausführen.",
        day.german()
    )
}

/// `forbidden`: a link of a person the firm's entry no longer holds.
pub fn person_gone() -> String {
    "Diese Person steht nicht mehr im Verzeichnis der Firma.".to_owned()
}

/// `invalid-value`: a notice's lead time outside its range; the floor is statutory.
pub fn lead_days(min: u16, max: u16) -> String {
    format!(
        "Der Wert von „lead_days“ liegt nicht zwischen {min} und {max}: eine schriftliche \
         Ankündigung geht mindestens zwei Wochen voraus (MsbG § 38)."
    )
}

/// `invalid-value`: an appointment policy the catalogue does not know.
pub fn unknown_policy(given: &str) -> String {
    format!(
        "Die Terminregel {} gibt es nicht: none, agreed, notice oder client.",
        quoted(given)
    )
}

/// `one-of`: an assignment both agrees and announces the day.
pub fn agreed_or_announced() -> String {
    "Ein Tag ist entweder mit dem Haushalt vereinbart oder schriftlich angekündigt, nicht beides."
        .to_owned()
}

/// `range`: the places of an Ersatztermin are fewer than one or more than its jobs.
pub fn alternative_places(jobs: usize) -> String {
    format!(
        "Der Ersatztermin hat mindestens einen Platz und höchstens so viele, wie Aufträge \
         angekündigt werden: hier {}.",
        thousands(jobs.max(1))
    )
}

/// `invalid-input`: an assignment names both jobs and a street, or neither.
pub fn assignment_one_of() -> String {
    "Eine Zuteilung nennt entweder Aufträge oder eine Straße.".to_owned()
}

/// `invalid-input`: an assignment with faults; the faults name them.
pub fn assignment_refused() -> String {
    "Die Zuteilung geht so nicht; es wurde nichts zugeteilt.".to_owned()
}

/// `not-open`: a job that is begun, or no longer placed with the firm.
pub fn assignment_not_open() -> String {
    "Dieser Auftrag ist schon begonnen oder nicht mehr offen.".to_owned()
}

/// `before-not-before`: the day lies before the job's earliest day.
pub fn assignment_before(not_before: Date) -> String {
    format!(
        "Der Auftrag darf erst ab {} ausgeführt werden.",
        not_before.german()
    )
}

/// `agreed-elsewhere`: the job is agreed with the customer for another day.
pub fn assignment_agreed_elsewhere(agreed: Date, by_client: bool) -> String {
    if by_client {
        format!(
            "Den {} hat der Auftraggeber mit dem Kunden vereinbart; nur er kann den Termin \
             verlegen. Teilt jemanden für diesen Tag ein.",
            agreed.german()
        )
    } else {
        format!(
            "Mit dem Kunden ist der {} vereinbart. Vereinbart den neuen Tag mit ihm und wählt \
             bei „Termin“ „Mit dem Kunden vereinbart“.",
            agreed.german()
        )
    }
}

/// `window`: the agreement is neither two times `HH:MM` with the end after the start,
/// nor a half day alone, nor nothing.
pub fn agreed_window() -> String {
    "Bitte beide Uhrzeiten als SS:MM angeben, „bis“ nach „von“, oder einen halben Tag, \
     oder nichts davon."
        .to_owned()
}

/// `in-the-past`.
pub fn assignment_in_the_past() -> String {
    "Der Tag liegt in der Vergangenheit.".to_owned()
}

/// `invalid-date`: a day of a request that the calendar lacks.
pub fn not_a_day() -> String {
    "Der Tag ist kein Kalendertag in der Form JJJJ-MM-TT.".to_owned()
}

/// The label of a job's state in a firm's workspace.
pub const fn firm_job_state(state: &str) -> &'static str {
    match state.as_bytes() {
        b"assigned" => "zugeteilt",
        b"started" => "begonnen",
        b"done" => "erledigt",
        b"failed" => "gescheitert",
        _ => "offen",
    }
}

/// `wrong-state`: a visit is begun for a job that is no longer placed.
pub fn job_not_placed() -> String {
    "Dieser Auftrag ist nicht mehr vergeben.".to_owned()
}

/// `wrong-state`: a visit is begun before the job's earliest day.
pub fn visit_before(not_before: Date) -> String {
    format!(
        "Dieser Auftrag darf erst ab dem {} ausgeführt werden.",
        not_before.german()
    )
}

/// `conflict`: another visit of the job is open.
pub fn visit_conflict() -> String {
    "Diesen Auftrag hat gerade jemand anderes begonnen.".to_owned()
}

/// `wrong-state`: a visit that has ended takes nothing more.
pub fn visit_closed() -> String {
    "Dieser Besuch ist schon beendet.".to_owned()
}

/// `invalid-input` at `/finished_at`: no RFC 3339 time.
pub const fn finished_not_a_time() -> &'static str {
    "Die Zeit des Abschlusses ist keine gültige Uhrzeit."
}

/// `invalid-input` at `/finished_at`: before the visit began.
pub const fn finished_before_start() -> &'static str {
    "Der Besuch kann nicht vor seinem Beginn abgeschlossen sein. Prüf die Uhr des Telefons."
}

/// `invalid-input` at `/finished_at`: ahead of the service's clock.
pub const fn finished_in_future() -> &'static str {
    "Die Uhr des Telefons geht vor: Der Abschluss liegt in der Zukunft. Stell die Uhr richtig und sende noch einmal."
}

/// `invalid-input`: a photo asked for in a width the service does not make.
pub fn photo_width_unknown(width: u32) -> String {
    format!("`w` ist {width} oder fehlt; ohne `w` kommt das Foto in voller Größe.")
}

/// `invalid-input`: a photo for a capture that takes none.
pub fn photo_capture_unknown() -> String {
    "Für diese Erfassung ist kein Foto vorgesehen.".to_owned()
}

/// `not-complete`: a submission whose evidence is not complete; the faults name
/// the items.
pub fn not_complete() -> String {
    "Der Besuch ist noch nicht vollständig.".to_owned()
}

/// `invalid-input`: a submission that cannot be read as evidence; the faults say where.
pub fn submission_invalid() -> String {
    "Die Erfassungen des Besuchs passen so nicht.".to_owned()
}

/// `invalid-input`: an outcome with faults; the faults name them.
pub fn outcome_invalid() -> String {
    "So lässt sich der Besuch nicht beenden.".to_owned()
}

/// `too-long`: a scan above the limit of its bytes.
pub fn scan_too_long() -> String {
    "Ein Scan hat höchstens 4.096 Bytes.".to_owned()
}

/// `not-found`: a job without a result.
pub fn no_result_yet() -> String {
    "Für diesen Auftrag gibt es noch kein Ergebnis.".to_owned()
}

/// `already-started`: a cancel while a visit is open; `since` is its start as local
/// time.
pub fn cancel_while_visiting(since: &str) -> String {
    format!(
        "Für diesen Auftrag läuft seit {since} ein Besuch. Stornieren geht erst, wenn er \
         beendet ist."
    )
}

/// `wrong-state`: a cancel of a job that is submitted or has failed.
pub fn cancel_after_end() -> String {
    "Der Auftrag ist schon eingereicht oder gescheitert und lässt sich nicht mehr stornieren."
        .to_owned()
}

/// `wrong-state`: a cancel of an accepted or settled job.
pub fn cancel_after_acceptance() -> String {
    "Die Arbeit ist abgenommen und wird abgerechnet; der Auftrag lässt sich nicht mehr stornieren."
        .to_owned()
}

/// `conflict`: a statement of a client-owned appointment that is not newer than the
/// stored one.
pub fn revision_stale(current: u32) -> String {
    format!(
        "Der Auftraggeber hat für diesen Auftrag schon Stand {current} bestätigt; nur ein \
         höherer Stand ersetzt ihn."
    )
}

/// `range`: a revision below 1 or beyond what is stored.
pub fn revision_range() -> String {
    "Der Stand ist eine ganze Zahl von 1 bis 2.147.483.647.".to_owned()
}

/// `wrong-state`: a statement for a job whose visit is under way.
pub fn statement_under_way() -> String {
    "Der Besuch hat begonnen; der Termin lässt sich jetzt nicht mehr ändern.".to_owned()
}

/// `wrong-state`: a statement for a job that ended or was cancelled.
pub fn statement_closed() -> String {
    "Der Auftrag ist beendet oder storniert; er hat keinen Termin mehr.".to_owned()
}

/// The refusal of a statement of a client-owned appointment.
pub fn statement_refused() -> String {
    "Der Termin lässt sich so nicht festhalten.".to_owned()
}

/// The title of what a submitted visit sent.
pub const fn summary_done() -> &'static str {
    "Erledigt."
}

/// The title of what a visit that ended with an outcome sent.
pub const fn summary_ended() -> &'static str {
    "Besuch beendet."
}

/// The labels of a summary's lines.
pub mod summary {
    /// The removed device's serial.
    pub const OLD: &str = "Alter Zähler";
    /// The installed device's serial.
    pub const NEW: &str = "Neuer Zähler";
    /// The state of the seals.
    pub const SEALS: &str = "Plomben";
    /// The number of photos.
    pub const PHOTOS: &str = "Fotos";
    /// The outcome.
    pub const OUTCOME: &str = "Ergebnis";
    /// The outcome's reason.
    pub const REASON: &str = "Grund";
    /// Who is responsible.
    pub const RESPONSIBLE: &str = "Verantwortlich";
    /// Which visit it was.
    pub const VISIT: &str = "Besuch";
}

/// `2 von 2`: a visit among those a job type allows.
pub fn attempt_of(attempt: u32, allowed: u32) -> String {
    format!("{attempt} von {allowed}")
}

/// A reading as German text writes it: `45210.5` and `kWh` give `45.210,5 kWh`.
/// Text that is no reading is given as it is.
pub fn reading_german(value: &str, unit: &str) -> String {
    let (integer, fraction) = value.split_once('.').unwrap_or((value, ""));
    let plain = !integer.is_empty() && integer.bytes().all(|b| b.is_ascii_digit());
    if !plain {
        return format!("{value} {unit}");
    }
    let mut out = String::new();
    for (index, digit) in integer.chars().enumerate() {
        if index > 0 && (integer.len() - index).is_multiple_of(3) {
            out.push('.');
        }
        out.push(digit);
    }
    if !fraction.is_empty() {
        out.push(',');
        out.push_str(fraction);
    }
    format!("{out} {unit}")
}

// ── Deliveries ───────────────────────────────────────────────────────────────

/// The sentence of an address fault.
pub fn address_fault(fault: AddressFault) -> String {
    match fault {
        AddressFault::NotHttps => "Die Adresse muss mit https beginnen.".to_owned(),
        AddressFault::Credentials => "Die Adresse darf keine Zugangsdaten enthalten.".to_owned(),
        AddressFault::NoHost => "Die Adresse nennt keinen Rechner.".to_owned(),
        AddressFault::NotPublic => "Diese Adresse ist nicht öffentlich erreichbar. Interne \
                                    Adressen trägt der Betrieb in der Konfiguration ein."
            .to_owned(),
        AddressFault::TooLong => limit(Limit::Url),
    }
}

/// The label of a failed delivery attempt; `status` is the receiver's answer.
pub fn delivery_error(error: DeliveryError, status: Option<u16>) -> String {
    match (error, status) {
        (DeliveryError::Timeout, _) => "Zeitüberschreitung".to_owned(),
        (DeliveryError::Connect, _) => "Keine Verbindung".to_owned(),
        (DeliveryError::Tls, _) => "Zertifikat ungültig".to_owned(),
        (DeliveryError::AddressRefused, _) => "Adresse nicht erlaubt".to_owned(),
        (DeliveryError::Redirect, _) => "Weiterleitung".to_owned(),
        (DeliveryError::Status, Some(status)) => format!("Antwort {status}"),
        (DeliveryError::Status, None) => "Antwort ohne Erfolg".to_owned(),
        (DeliveryError::Gone, _) => "Adresse gibt es nicht mehr".to_owned(),
    }
}

/// `invalid-input`: a subscription with faults; the faults name them.
pub fn subscription_invalid() -> String {
    "Das Abo lässt sich so nicht speichern.".to_owned()
}

/// `address-refused`: a subscription whose address is not allowed; the fault says why.
pub fn subscription_address_refused() -> String {
    "An diese Adresse wird nichts zugestellt.".to_owned()
}

/// `missing`: a subscription without a name.
pub fn subscription_name_needed() -> String {
    "Bitte einen Namen angeben.".to_owned()
}

/// `missing`: a subscription without a filter; `namespace` is what every type starts with.
pub fn filters_needed(namespace: &str) -> String {
    format!(
        "Bitte mindestens einen Filter angeben, für alle Ereignisse \
         {{\"prefix\": {{\"type\": \"{namespace}\"}}}}."
    )
}

/// Why a subscription's filter cannot be evaluated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterFault {
    /// Not a filter of the Subscriptions API: no object, no or several dialects, a
    /// value of the wrong kind.
    Shape,
    /// A dialect the Subscriptions API does not define.
    Dialect,
    /// An empty `all` or `any`, which would match everything.
    Empty,
    /// An empty value, or an attribute name CloudEvents does not allow.
    Value,
    /// A CloudEvents SQL expression that does not parse, at a character.
    Expression(usize),
    /// Nested deeper or larger than the service evaluates.
    TooLarge,
}

/// `invalid-filter`: a filter the service cannot evaluate.
pub fn filter_refused(fault: FilterFault) -> String {
    match fault {
        FilterFault::Shape => "Das ist kein Filter der CloudEvents Subscriptions API: ein Objekt \
                               mit genau einem Dialekt (exact, prefix, suffix, all, any, not, sql)."
            .to_owned(),
        FilterFault::Dialect => {
            "Diesen Dialekt gibt es nicht; möglich sind exact, prefix, suffix, all, any, not \
             und sql."
                .to_owned()
        }
        FilterFault::Empty => {
            "Ein all oder any braucht mindestens einen Filter; leer passte es auf alles.".to_owned()
        }
        FilterFault::Value => "Ein Attributname muss ein CloudEvents-Name sein (Kleinbuchstaben \
                               und Ziffern) und ein Wert darf nicht leer sein."
            .to_owned(),
        FilterFault::Expression(at) => {
            format!("Der CESQL-Ausdruck ist ab Zeichen {at} nicht auswertbar.")
        }
        FilterFault::TooLarge => "Der Filter ist zu groß oder zu tief verschachtelt.".to_owned(),
    }
}

/// `wrong-state`: a test event is asked to be delivered again.
pub fn ping_not_redelivered() -> String {
    "Ein Testereignis wird nicht erneut gesendet. Bitte ein neues Testereignis senden.".to_owned()
}

/// `invalid-input`: a replay from a position that is none.
pub fn not_a_position() -> String {
    "Die Position ist eine ganze Zahl ab 0.".to_owned()
}

/// The label of why a subscription is paused.
pub const fn pause_reason(reason: PauseReason) -> &'static str {
    match reason {
        PauseReason::Manual => "Von Hand angehalten",
        PauseReason::Gone => "Adresse gibt es nicht mehr",
        PauseReason::Exhausted => "Zustellung fehlgeschlagen",
    }
}

/// The title of Eingang's row for a paused subscription.
pub fn inbox_subscription_title(name: &str) -> String {
    format!("Abo {} angehalten", quoted(name))
}

/// Why a subscription paused by itself, as Eingang's row says it; `since` is the day
/// its delivery first failed.
pub fn inbox_subscription_paused(reason: PauseReason, since: Date) -> String {
    match reason {
        PauseReason::Gone => "Der Empfänger meldet: Adresse gibt es nicht mehr.".to_owned(),
        PauseReason::Manual | PauseReason::Exhausted => {
            format!("Zustellung seit {} fehlgeschlagen.", since.german())
        }
    }
}

/// `invalid-id`: the id of a firm's person is longer than a person's id may be.
pub fn person_id_too_long() -> String {
    format!("Die Kennung einer Person hat höchstens {MAX_PERSON_ID_CHARS} Zeichen.")
}

// ── What a service says when it refuses ──────────────────────────────────────

/// `limit`: an upload above [`MAX_UPLOAD_BYTES`](crate::limits::MAX_UPLOAD_BYTES).
pub fn upload_too_large() -> String {
    "Die Datei ist größer als 20 MB. Bitte die Liste teilen und die Teile einzeln importieren."
        .to_owned()
}

/// `limit`: a compressed spreadsheet that expands beyond [`MAX_DECOMPRESSED_BYTES`](crate::limits::MAX_DECOMPRESSED_BYTES).
pub fn decompressed_too_large() -> String {
    "Die Datei ist entpackt größer als 200 MB. Bitte nur das Tabellenblatt mit der Liste als \
     eigene Datei speichern."
        .to_owned()
}

/// `limit`: more rows than [`MAX_SHEET_ROWS`].
pub fn too_many_rows() -> String {
    format!(
        "Die Liste hat mehr als {} Zeilen. Bitte die Liste teilen und die Teile einzeln \
         importieren.",
        thousands(MAX_SHEET_ROWS)
    )
}

/// `limit`: more columns than [`MAX_SHEET_COLUMNS`].
pub fn too_many_columns() -> String {
    format!(
        "Die Liste hat mehr als {MAX_SHEET_COLUMNS} Spalten. Bitte nur die benötigten Spalten exportieren."
    )
}

/// `limit`: a cell of more than [`MAX_CELL_CHARS`] characters in spreadsheet row `row`.
pub fn cell_too_long(row: usize) -> String {
    format!("In Zeile {row} hat eine Zelle mehr als {MAX_CELL_CHARS} Zeichen.")
}

/// `limit`: a request body above [`MAX_REQUEST_BYTES`](crate::limits::MAX_REQUEST_BYTES).
pub fn json_too_large() -> String {
    "Die Anfrage ist größer als 5 MB. Bitte die Aufträge auf mehrere Anfragen verteilen.".to_owned()
}

/// `limit`: more documents in one request than [`MAX_DOCUMENTS`].
pub fn too_many_documents() -> String {
    format!(
        "Eine Anfrage nimmt höchstens {} Aufträge an. Bitte auf mehrere Anfragen verteilen.",
        thousands(MAX_DOCUMENTS)
    )
}

/// `invalid-input`: a page larger than [`PAGE_MAX`].
pub fn page_too_large() -> String {
    format!("`limit` ist höchstens {PAGE_MAX}. Weitere Einträge liefert die nächste Seite.")
}

/// `invalid-input`: a request body that is not the expected JSON.
pub fn unreadable_json() -> String {
    "Der Inhalt der Anfrage ist kein lesbares JSON in der erwarteten Form.".to_owned()
}

/// `invalid-input`: a parameter of the address that cannot be read.
pub fn unreadable_query() -> String {
    "Ein Parameter in der Adresse hat nicht die erwartete Form.".to_owned()
}

/// `unsupported-file`: an upload that is neither delimited text nor a workbook.
pub fn not_a_spreadsheet() -> String {
    "Die Datei ist keine Tabelle. Angenommen werden CSV aus Excel und XLSX.".to_owned()
}

/// `invalid-input`: an upload without its file.
pub fn no_file() -> String {
    "Die Anfrage enthält keine Datei im Feld `file`.".to_owned()
}

/// `invalid-input`: a spreadsheet without any row.
pub fn no_header() -> String {
    "Die Liste ist leer: Es gibt keine Kopfzeile mit Spaltenüberschriften.".to_owned()
}

/// `invalid-input`: a spreadsheet with the same header in two columns.
pub fn duplicate_header(header: &str) -> String {
    format!(
        "Die Spaltenüberschrift „{header}“ kommt zweimal vor. Bitte eine der beiden Spalten \
         umbenennen oder entfernen."
    )
}

/// `invalid-input`: a chosen job type the catalogue lacks.
pub fn unknown_job_type() -> String {
    "Diesen Auftragstyp gibt es im Katalog nicht.".to_owned()
}

/// `invalid-input`: a mapping that names a column the spreadsheet lacks.
pub fn unknown_column() -> String {
    "Die Zuordnung nennt eine Spalte, die die Liste nicht hat.".to_owned()
}

/// `invalid-input`: a mapping that lacks required columns; the faults name them.
pub fn mapping_incomplete() -> String {
    "Der Zuordnung fehlen noch Spalten.".to_owned()
}

/// `invalid-input`: a mapping that holds a field twice; the faults name it.
pub fn mapping_invalid() -> String {
    "Die Zuordnung der Spalten passt so nicht.".to_owned()
}

/// `wrong-state`: an arrival that is committed has no rows left to check or export.
pub fn arrival_committed() -> String {
    "Diese Liste ist schon importiert. Für die Fehlerliste oder eine neue Prüfung bitte die \
     Datei erneut hochladen."
        .to_owned()
}

/// The outcome `conflict`: the reference exists with other content.
pub fn reference_conflict() -> String {
    "Die Auftragsnummer gibt es schon mit anderem Inhalt. Der gespeicherte Auftrag bleibt \
     unverändert."
        .to_owned()
}

/// `wrong-state`: a job that is cancelled cannot be cancelled again.
pub fn already_cancelled() -> String {
    "Der Auftrag ist schon storniert.".to_owned()
}

/// `erased`: the household's data of the job is gone.
pub fn erased(day: &str) -> String {
    format!("Die Daten des Haushalts wurden am {day} auf Verlangen des Auftraggebers gelöscht.")
}

/// `invalid-input`: the reason of a cancellation.
pub fn cancel_reason() -> String {
    "Der Grund der Stornierung hat 1 bis 500 Zeichen und keine Steuerzeichen.".to_owned()
}

/// `wrong-state`: a package can be called off only while proposed or unplaced.
pub fn package_not_callable(state_label: &str) -> String {
    format!(
        "Das Paket ist im Zustand „{state_label}“. Abrufen geht nur, solange es vorgeschlagen \
         oder offen ist."
    )
}

/// `wrong-state`: a package whose jobs were all cancelled.
pub fn package_empty() -> String {
    "Das Paket hat keine Aufträge mehr; alle wurden storniert.".to_owned()
}

/// `conflict`: the data directory no longer has the firm of a package.
pub fn firm_gone(firm: &str) -> String {
    format!("Für die Firma „{firm}“ gibt es im Datenverzeichnis keinen Rahmenvertrag mehr.")
}

/// `conflict`: a stored job no longer fits the catalogue.
pub fn jobs_no_longer_valid() -> String {
    "Ein Auftrag des Pakets passt nicht mehr zum Katalog. Bitte den Katalog prüfen.".to_owned()
}

/// `not-eligible`: the firm may not do the work on the last due day.
pub fn not_eligible(firm: &str, day: &str) -> String {
    format!("{firm} darf diese Arbeit am {day}, dem letzten Fälligkeitstag, nicht ausführen.")
}

/// `not-found`, for every offer key that leads nowhere.
pub fn offer_unknown() -> String {
    "Diesen Link gibt es nicht (mehr).".to_owned()
}

// ── The household's appointment page ─────────────────────────────────────────
// A household reads these: they need neither „Sie" nor „du".

/// `not-found`: a household link that leads nowhere, whatever was wrong with it.
pub fn household_unknown() -> String {
    "Dieser Link gilt nicht mehr. Ein neuer kommt vom Auftraggeber.".to_owned()
}

/// `forbidden`: a wish for another day that does not come from the page.
pub fn household_foreign_origin() -> String {
    "Ein Terminwunsch geht nur von der Terminseite aus.".to_owned()
}

/// `wrong-state`: a household link for a job that ended or was erased.
pub fn household_link_ended() -> String {
    "Für einen beendeten oder gelöschten Auftrag gibt es keinen Termin-Link.".to_owned()
}

/// `wrong-state`: a household link for work that needs no appointment.
pub fn household_link_none() -> String {
    "Für diese Arbeit wird kein Termin vereinbart; einen Termin-Link gibt es dafür nicht."
        .to_owned()
}

/// `wrong-state`: a take where the announcement offers no Ersatztermin.
pub fn alternative_none() -> String {
    "Für diesen Termin gibt es keinen Ersatztermin.".to_owned()
}

/// `conflict`: every place of the Ersatztermin is taken. Neutral, for either Anrede.
pub fn alternative_gone() -> String {
    "Der Ersatztermin ist inzwischen vergeben. Der angekündigte Tag bleibt; ein anderer \
     Tag lässt sich unten wünschen."
        .to_owned()
}

/// `wrong-state`: the time to take the Ersatztermin is over.
pub fn alternative_too_late(take_until: Date) -> String {
    format!(
        "Der Ersatztermin war bis zum {} wählbar. Der angekündigte Tag bleibt.",
        take_until.german()
    )
}

/// `wrong-state`: a wish for a job that no longer takes one.
pub fn day_request_closed() -> String {
    "Für diesen Auftrag sind keine Terminwünsche mehr möglich.".to_owned()
}

/// `wrong-state`: a wish while the Monteur is at work.
pub fn day_request_under_way() -> String {
    "Der Besuch hat schon begonnen.".to_owned()
}

/// `invalid-input`: a wish with faults.
pub fn day_request_refused() -> String {
    "Der Terminwunsch lässt sich so nicht annehmen.".to_owned()
}

/// `/days` `count`.
pub fn day_request_count(most: usize) -> String {
    format!("Bitte einen bis {most} Tage wählen.")
}

/// `/days` `twice`.
pub fn day_request_twice() -> String {
    "Bitte jeden Tag nur einmal wählen.".to_owned()
}

/// `/days/<i>` `not-choosable`.
pub fn day_request_not_choosable(day: &str) -> String {
    format!("{day} ist nicht wählbar: bitte einen der angebotenen Tage wählen.")
}

/// `/half_day` `unknown`.
pub fn day_request_half_day() -> String {
    "Bitte „vormittags“, „nachmittags“ oder keins von beidem wählen.".to_owned()
}

/// `forbidden`: an answer to an offer that does not come from its page.
pub fn offer_foreign_origin() -> String {
    "Annehmen und Absagen geht nur von der Seite des Angebots aus.".to_owned()
}

/// `wrong-state`: an offer that is answered or past its deadline.
pub fn offer_answered() -> String {
    "Dieses Paket ist schon beantwortet oder die Antwortfrist ist abgelaufen.".to_owned()
}

/// `forbidden`: a change in development mode asked for by another site.
pub fn dev_foreign_origin() -> String {
    "Die Entwicklungsseiten lassen sich nur von ihnen selbst aus bedienen.".to_owned()
}

/// `forbidden`: a request in development mode under a host name that is not the
/// service's own.
pub fn dev_foreign_host() -> String {
    "Die Entwicklungsumgebung antwortet nur unter ihrer eigenen Adresse.".to_owned()
}

/// `invalid-input`: a reason outside the fixed list.
pub fn decline_reason_unknown() -> String {
    "Der Grund ist einer von: no-capacity, outside-area, price, other.".to_owned()
}

/// `invalid-input`: „Anderes" without a note.
pub fn decline_note_needed() -> String {
    "Bei „Anderes“ bitte in einem Satz sagen, woran es liegt.".to_owned()
}

/// `invalid-input`: a note that is too long or holds a control character.
pub fn decline_note_invalid() -> String {
    "Die Anmerkung hat höchstens 500 Zeichen und keine Steuerzeichen.".to_owned()
}

/// `invalid-input`: a role development mode does not know.
pub fn dev_role() -> String {
    "`role` ist `coordinator`, `system`, `subscriber`, `firm` oder `monteur`.".to_owned()
}

/// `unavailable`: a route the interface declares and the service does not serve.
pub fn not_served() -> String {
    "Diese Funktion steht in diesem Dienst noch nicht bereit.".to_owned()
}

/// `invalid-input`: a clock setting that cannot be read.
pub fn dev_clock() -> String {
    "`now` ist ein Zeitpunkt wie 2026-11-19T08:00:00+01:00; `days` und `hours` sind ganze \
     Zahlen von 0 bis 3650."
        .to_owned()
}

/// `wrong-state`: a clock that is not simulated cannot be set.
pub fn clock_is_real() -> String {
    "Die Uhr ist nicht simuliert und lässt sich nicht stellen.".to_owned()
}

/// The title of a package: count, job type and firm.
pub fn package_title(count: usize, job_type: &str, firm: &str) -> String {
    format!("{} {job_type} · {firm}", thousands(count))
}

/// The title of jobs no framework covers.
pub fn uncovered_title(count: usize) -> String {
    if count == 1 {
        "1 Auftrag ohne Rahmenvertrag".to_owned()
    } else {
        format!("{} Aufträge ohne Rahmenvertrag", thousands(count))
    }
}

/// `5.400`: a count as German text writes it.
pub fn thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push('.');
        }
        out.push(digit);
    }
    out
}

/// `wrong-subject` for a requirement: the kind `id` is about the other subject than
/// the one it is `required_of`.
pub fn wrong_subject_required(id: &str, required_of: Subject) -> String {
    let q = quoted(&clip(id));
    match required_of {
        Subject::Firm => format!(
            "{q} ist ein Nachweis für Personen und kann nicht von der Firma verlangt werden."
        ),
        Subject::Person => format!(
            "{q} ist ein Nachweis für Firmen und kann nicht von der Person verlangt werden."
        ),
    }
}

// ── Acceptance ───────────────────────────────────────────────────────────────

/// The label of a defect.
pub const fn defect(defect: crate::accept::Defect) -> &'static str {
    use crate::accept::Defect;
    match defect {
        Defect::SerialMismatch => "Zählernummer stimmt nicht",
        Defect::ReadingImplausible => "Zählerstand nicht plausibel",
        Defect::PhotoUnusable => "Foto nicht verwertbar",
        Defect::SealsDamaged => "Eichmarken oder Plomben beschädigt",
        Defect::InstallationFaulty => "Einbau fehlerhaft",
        Defect::Other => "Anderer Mangel",
    }
}

/// The label of how a job was accepted.
pub const fn how(how: crate::accept::How) -> &'static str {
    use crate::accept::How;
    match how {
        How::Lapsed => "Frist abgelaufen",
        How::Person => "von einer Person",
        How::System => "vom System des Auftraggebers",
    }
}

/// `missing`: an objection without a defect (`DE-BGB-640-2`).
pub fn defects_missing() -> String {
    "Bitte mindestens einen Mangel nennen.".to_owned()
}

/// `not-a-defect`.
pub fn not_a_defect() -> String {
    format!(
        "Diesen Mangel gibt es nicht. Möglich ist: {}.",
        crate::accept::Defect::ALL
            .map(crate::accept::Defect::as_str)
            .join(", ")
    )
}

/// `duplicate`: a defect named twice.
pub fn defect_twice() -> String {
    "Der Mangel ist doppelt genannt.".to_owned()
}

/// `missing`: „Anderer Mangel" without a note.
pub fn defect_note_missing() -> String {
    "Bitte den Mangel kurz beschreiben.".to_owned()
}

/// The completion notice (`DE-BGB-640-2`).
pub fn notice(firm_name: &str, reference: &str, accept_by: Date) -> String {
    format!(
        "{firm_name} meldet den Auftrag {reference} als fertiggestellt und bittet um Abnahme \
         bis zum {}. Wird die Abnahme bis dahin nicht unter Angabe mindestens eines Mangels \
         verweigert, gilt die Leistung als abgenommen (§ 640 Abs. 2 BGB).",
        accept_by.german()
    )
}

// ── What is owed and the statement ───────────────────────────────────────────

/// The label of a price item, as a line names it.
pub fn item_label(item: &str) -> String {
    match item {
        "done" => "Erledigt".to_owned(),
        "wasted-trip" => "Fehlfahrt".to_owned(),
        other => clip(other),
    }
}

/// The cause of an accepted-job line.
pub fn cause_accepted(on: Date) -> String {
    format!("Abgenommen am {}.", on.german())
}

/// The cause of a failed-visit line.
pub fn cause_failed_visit(attempt: u32, on: Date, party: Party) -> String {
    format!(
        "Besuch {attempt} am {} gescheitert, verantwortlich: {}.",
        on.german(),
        self::party(party)
    )
}

/// The label of a money line's state.
pub const fn line_state(state: crate::settle::LineState) -> &'static str {
    use crate::settle::LineState;
    match state {
        LineState::Expected => "erwartet",
        LineState::Owed => "abgenommen",
        LineState::Sealed => "abgerechnet",
        LineState::Paid => "bezahlt",
        LineState::NotPaid => "nicht vergütet",
        LineState::Refused => "Preis fehlt",
    }
}

/// `price-missing`: stored terms that lack a price.
pub fn price_missing(job_type: &str, item: &str) -> String {
    format!(
        "Für {job_type} fehlt der Preis für {}. Die Auftraggeber klären das.",
        quoted(item)
    )
}

/// `framework-unknown`: a job's framework version is not stored.
pub fn framework_unknown(version: &str) -> String {
    format!(
        "Die Fassung {} des Rahmenvertrags ist nicht gespeichert.",
        clip(version)
    )
}

/// `amount-too-large`.
pub fn amount_too_large() -> String {
    "Der Betrag ist größer als 99.999.999.999,99 €.".to_owned()
}

/// The trace of a line: what it is, at what price, under which version and why.
pub fn line_why(
    job_type: &str,
    item: &str,
    quantity: u32,
    unit: crate::money::Cents,
    version: &str,
    cause: &crate::owed::Cause,
    carried_from: Option<crate::week::Week>,
) -> String {
    let because = match cause {
        crate::owed::Cause::Accepted { on } => format!("abgenommen am {}", on.german()),
        crate::owed::Cause::FailedVisit { attempt, on, party } => format!(
            "Besuch {attempt} am {} gescheitert, verantwortlich: {}",
            on.german(),
            self::party(*party)
        ),
    };
    let carried = carried_from
        .map(|week| format!(" (nachgetragen aus {})", week.label()))
        .unwrap_or_default();
    format!(
        "{job_type}, Posten \u{201E}{item}\u{201C}: {quantity} × {} nach Rahmenvertrag {version}, \
         weil {because}{carried}.",
        unit.german()
    )
}

/// An expected line: the amount, the acceptance date, the week and the due day.
pub fn line_expected(
    amount: crate::money::Cents,
    accept_by: Date,
    week: crate::week::Week,
    due_on: Date,
) -> String {
    format!(
        "{} · Abnahme bis {} · Abrechnung {} · zahlbar bis {}.",
        amount.german(),
        accept_by.german(),
        week.label(),
        due_on.german()
    )
}

/// An accepted line before its week is sealed.
pub fn line_owed_accepted(
    amount: crate::money::Cents,
    on: Date,
    how: crate::accept::How,
    week: crate::week::Week,
    seal_on: Date,
) -> String {
    format!(
        "{} · abgenommen am {} ({}) · Abrechnung {} wird am {} abgeschlossen.",
        amount.german(),
        on.german(),
        self::how(how),
        week.label(),
        seal_on.german()
    )
}

/// A line on a sealed statement, with its paid day once there is one.
pub fn line_sealed(
    amount: crate::money::Cents,
    week: crate::week::Week,
    sealed_on: Date,
    due_on: Date,
    paid_on: Option<Date>,
) -> String {
    match paid_on {
        Some(paid) => format!(
            "{} · Abrechnung {} abgeschlossen am {} · bezahlt am {}.",
            amount.german(),
            week.label(),
            sealed_on.german(),
            paid.german()
        ),
        None => format!(
            "{} · Abrechnung {} abgeschlossen am {} · zahlbar bis {}.",
            amount.german(),
            week.label(),
            sealed_on.german(),
            due_on.german()
        ),
    }
}

/// A paid failed visit: amount, item and cause.
pub fn line_failed_visit(
    amount: crate::money::Cents,
    item: &str,
    cause: &crate::owed::Cause,
) -> String {
    format!("{} {item} · {}", amount.german(), cause.sentence())
}

/// A failed visit the framework does not pay; a rework visit earns nothing.
pub fn line_not_paid(cause: &crate::owed::Cause, before_first_submission: bool) -> String {
    let sentence = cause.sentence();
    if before_first_submission {
        format!("Nicht vergütet: {sentence}")
    } else {
        format!("Nicht vergütet (Nacharbeit): {sentence}")
    }
}

// ── The record ─────────────────────────────────────────────────────────────────

/// „Durfte er?" yes: one clause per visit, the last first.
pub fn allowed_yes(visits: &[(String, String, Date)], job_type: &str) -> String {
    if visits.is_empty() {
        return "Nein: Für diesen Auftrag gibt es keinen eingereichten Besuch.".to_owned();
    }
    let clauses: Vec<String> = visits
        .iter()
        .map(|(firm, person, day)| {
            format!(
                "{firm} und {person} durften am {} {job_type} ausführen",
                day.german()
            )
        })
        .collect();
    format!("Ja: {}.", clauses.join("; "))
}

/// „Durfte er?" no, with the first reason.
pub fn allowed_no(who: &str, day: Date, job_type: &str, reason: &str) -> String {
    format!(
        "Nein: {who} durfte am {} {job_type} nicht ausführen: {reason}.",
        day.german()
    )
}

/// „Erledigt?" yes.
pub fn done_yes(submitted: Date, accepted_on: Date, how: &str, reserved: &[&str]) -> String {
    let reserved = if reserved.is_empty() {
        String::new()
    } else {
        format!(", unter Vorbehalt: {}", reserved.join(", "))
    };
    format!(
        "Ja: eingereicht am {}, abgenommen am {} ({how}){reserved}.",
        submitted.german(),
        accepted_on.german()
    )
}

/// „Erledigt?" while the acceptance date runs.
pub fn done_waiting(submitted: Date, accept_by: Date) -> String {
    format!(
        "Noch offen: eingereicht am {}; ohne Einwand gilt er am {} als abgenommen.",
        submitted.german(),
        accept_by.german()
    )
}

/// „Erledigt?" after a return.
pub fn done_returned(on: Date, defects: &[&str]) -> String {
    format!(
        "Noch offen: zurückgegeben am {} wegen {}; Nacharbeit steht aus.",
        on.german(),
        defects.join(", ")
    )
}

/// „Erledigt?" of a failed job.
pub fn done_failed(outcome: &str) -> String {
    format!("Nein: Der Auftrag ist gescheitert: {outcome}.")
}

/// „Erledigt?" of a cancelled job.
pub fn done_cancelled() -> String {
    "Nein: Der Auftrag wurde storniert.".to_owned()
}

/// „Erledigt?" of a job with a failed visit and no submission yet.
pub fn done_not_yet(failed: Option<(u32, Date)>) -> String {
    match failed {
        Some((attempt, day)) => format!(
            "Noch offen: Besuch {attempt} am {} gescheitert; ein weiterer Besuch steht aus.",
            day.german()
        ),
        None => "Noch offen: Der Auftrag ist noch nicht eingereicht.".to_owned(),
    }
}

/// „Was ist geschuldet?" before acceptance.
pub fn owed_expected(total: crate::money::Cents, week: crate::week::Week, due_on: Date) -> String {
    format!(
        "Noch offen: {} nach Abnahme, voraussichtlich Abrechnung {}, zahlbar bis {}.",
        total.german(),
        week.label(),
        due_on.german()
    )
}

/// „Was ist geschuldet?" after acceptance, before sealing.
pub fn owed_owed(total: crate::money::Cents, week: crate::week::Week, seal_on: Date) -> String {
    format!(
        "{}, Abrechnung {} wird am {} abgeschlossen.",
        total.german(),
        week.label(),
        seal_on.german()
    )
}

/// „Was ist geschuldet?" once sealed, with the paid day once there is one.
pub fn owed_yes(
    total: crate::money::Cents,
    week: crate::week::Week,
    sealed_on: Date,
    due_on: Date,
    paid_on: Option<Date>,
) -> String {
    let paid = paid_on
        .map(|day| format!(", bezahlt am {}", day.german()))
        .unwrap_or_default();
    format!(
        "{}, Abrechnung {}, abgeschlossen am {}, zahlbar bis {}{paid}.",
        total.german(),
        week.label(),
        sealed_on.german(),
        due_on.german()
    )
}

/// „Was ist geschuldet?" of a failed job without a paid visit.
pub fn owed_nothing() -> String {
    "Nichts: Kein Besuch wird nach dem Rahmenvertrag vergütet.".to_owned()
}

/// „Was ist geschuldet?" of a job that is not submitted.
pub fn owed_not_submitted() -> String {
    "Noch offen: Geschuldet wird erst nach Einreichung und Abnahme.".to_owned()
}

// ── The bundle and its verification ─────────────────────────────────────────

/// A name or digest as a sentence shows it: at most 200 characters, no control
/// characters.
fn shown(text: &str) -> String {
    text.chars()
        .take(crate::bundle::MAX_NAME)
        .map(|c| if c.is_control() { '\u{fffd}' } else { c })
        .collect()
}

/// `limit`: a bundle above 64 MB or 256 entries.
pub fn bundle_too_large() -> String {
    "Die Akte wäre größer als 64 MB.".to_owned()
}

/// What a check's subject is called in a sentence.
fn subject_word(subject: &str) -> &str {
    match subject {
        "archive" => "Archiv",
        "signature" => "Signatur",
        other => other,
    }
}

/// A check that held.
pub fn check_ok(subject: &str) -> String {
    format!("{}: stimmt.", subject_word(subject))
}

/// A check that could not run because an earlier one failed.
pub fn check_skipped(subject: &str) -> String {
    format!("{}: nicht geprüft.", subject_word(subject))
}

/// The archive as a whole is refused.
pub fn archive_fault(code: &str) -> String {
    match code {
        "too-large" => "Die Datei ist größer als 64 MB.",
        "not-a-bundle" => "Die Datei ist keine Akte (kein ZIP-Archiv).",
        "too-many-entries" => "Die Datei hat mehr als 256 Einträge.",
        _ => "Das Archiv ist beschädigt oder enthält mehr als seine Einträge.",
    }
    .to_owned()
}

/// `compressed`.
pub fn entry_compressed(name: &str) -> String {
    format!(
        "{} ist komprimiert; eine Akte enthält nur gespeicherte Einträge.",
        shown(name)
    )
}

/// `bad-name`.
pub fn entry_bad_name(name: &str) -> String {
    format!("Der Name {} ist in einer Akte nicht erlaubt.", shown(name))
}

/// `duplicate`.
pub fn entry_duplicate(name: &str) -> String {
    format!("{} kommt zweimal vor.", shown(name))
}

/// `crc`.
pub fn entry_crc(name: &str) -> String {
    format!(
        "Die Prüfsumme des Archivs für {} stimmt nicht.",
        shown(name)
    )
}

/// A fault of `manifest.json`.
pub fn manifest_fault(code: &str) -> String {
    match code {
        "missing" => "Das Inhaltsverzeichnis fehlt.",
        "not-canonical" => {
            "Das Inhaltsverzeichnis ist verändert worden (nicht in kanonischer Form)."
        }
        "wrong-format" => "Diese Akte hat ein unbekanntes Format.",
        _ => "Das Inhaltsverzeichnis ist nicht lesbar.",
    }
    .to_owned()
}

/// A fault of `signature.json`.
pub fn signature_file_fault(code: &str) -> String {
    if code == "missing" {
        "Die Signatur fehlt.".to_owned()
    } else {
        "Die Signatur ist nicht lesbar.".to_owned()
    }
}

/// `invalid`: the signature does not verify.
pub fn signature_invalid() -> String {
    "Die Signatur passt nicht zum Inhaltsverzeichnis.".to_owned()
}

/// `not-listed`.
pub fn file_not_listed(path: &str) -> String {
    format!("{} steht nicht im Inhaltsverzeichnis.", shown(path))
}

/// `not-allowed`: a file the format has no place for.
pub fn file_not_allowed(path: &str) -> String {
    format!("{} gehört nicht in eine Akte.", shown(path))
}

/// `missing`, for a listed or a required file.
pub fn file_missing(path: &str) -> String {
    format!("{} fehlt.", shown(path))
}

/// `size`.
pub fn file_size(path: &str) -> String {
    format!("Die Größe von {} stimmt nicht.", shown(path))
}

/// `digest`.
pub fn file_digest(path: &str) -> String {
    format!("Die Prüfsumme von {} stimmt nicht.", shown(path))
}

/// `photo-name`.
pub fn file_name_content(path: &str) -> String {
    format!("Der Name von {} passt nicht zu seinem Inhalt.", shown(path))
}

/// `unreadable`, for `record.json`.
pub fn record_unreadable() -> String {
    "Die Akte ist nicht lesbar.".to_owned()
}

/// `refers-missing`.
pub fn record_refers_missing(digest: &str) -> String {
    format!("Die Akte nennt {}, das in der Datei fehlt.", shown(digest))
}

/// The verdict of a bundle with a failed check.
pub fn verdict_invalid(first: &str) -> String {
    format!("Ungültig: {first}")
}

/// The verdict of a valid bundle by a published key.
pub fn verdict_trusted(fingerprint: &str) -> String {
    format!("Gültig. Signiert mit dem veröffentlichten Schlüssel {fingerprint}.")
}

/// The verdict of a bundle whose signature holds by a key not among those given: a
/// refusal.
pub fn verdict_unknown_key(fingerprint: &str) -> String {
    format!(
        "Nicht bestätigt: Die Signatur stimmt, aber der Schlüssel {fingerprint} ist keiner \
         der angegebenen veröffentlichten Schlüssel."
    )
}

/// The verdict of a valid bundle when no key was given: a warning.
pub fn verdict_not_compared(fingerprint: &str) -> String {
    format!(
        "Signatur stimmt; ob der Schlüssel der Stadtwerke gehört, ist nicht geprüft. \
         Fingerabdruck zum Vergleich: {fingerprint}."
    )
}

/// The CLI's warning beside a verdict whose key was not compared.
pub fn verdict_not_compared_warning() -> String {
    "Achtung: Der Schlüssel ist nicht geprüft. Mit --keys und den veröffentlichten \
     Schlüsseln des Auftraggebers prüfen."
        .to_owned()
}

/// The verdict of a valid bundle by the development key.
pub fn verdict_development() -> String {
    "Gültig, aber mit dem Entwicklungsschlüssel signiert: nur zum Ausprobieren.".to_owned()
}

// ── What the service says of acceptance, statements and the record ─────────────

/// `wrong-state`: the job is accepted, or its acceptance date has ended.
pub fn accepted_since(on: Date) -> String {
    format!("Der Auftrag ist seit dem {} abgenommen.", on.german())
}

/// `wrong-state`: an objection returned the job before this decision.
pub fn objected_meanwhile() -> String {
    "Der Auftrag wurde inzwischen beanstandet; eine Abnahme ist nicht mehr möglich.".to_owned()
}

/// `wrong-state`: the job is not submitted.
pub fn not_waiting_for_acceptance() -> String {
    "Der Auftrag wartet nicht auf eine Abnahme.".to_owned()
}

/// `invalid-input`: an acceptance with a note.
pub fn acceptance_without_note() -> String {
    "Beim Abnehmen gibt es keine Notiz; vorbehaltene Mängel stehen unter defects.".to_owned()
}

/// `invalid-input`: an objection or acceptance with faults.
pub fn decision_refused() -> String {
    "So geht es nicht; es wurde nichts geändert.".to_owned()
}

/// `missing`: a bulk acceptance without a job.
pub fn jobs_missing() -> String {
    "Bitte mindestens einen Auftrag wählen.".to_owned()
}

/// `duplicate`: a job chosen twice.
pub fn job_twice() -> String {
    "Der Auftrag ist doppelt gewählt.".to_owned()
}

/// `limit`: more jobs than one bulk acceptance takes.
pub fn too_many_acceptances() -> String {
    "Auf einmal werden höchstens 500 Aufträge abgenommen.".to_owned()
}

/// Eingang's title of a job's row: reference and address of the building.
pub fn inbox_job_title(reference: &str, street: &str, house_number: &str) -> String {
    format!("{reference} · {street} {house_number}")
}

/// Eingang's reason of a job the sample picked.
pub fn inbox_sample(accept_by: Date) -> String {
    format!(
        "Stichprobe: Bitte ansehen. Ohne Einwand gilt der Auftrag am {} als abgenommen.",
        accept_by.german()
    )
}

/// What silence does, said after a kept photo's reason while the job is submitted.
pub fn silence_accepts(accept_by: Date) -> String {
    format!(
        "Ohne Einwand gilt der Auftrag am {} als abgenommen.",
        accept_by.german()
    )
}

/// Eingang's reason of a job returned the second time or more.
pub fn inbox_returned_again(returns: u32, defects: &[&str]) -> String {
    format!("Zum {returns}. Mal zurückgegeben: {}.", defects.join(", "))
}

/// Eingang's title of a firm's objection.
pub fn inbox_line_objected_title(firm: &str, week: &str) -> String {
    format!("Widerspruch von {firm} · {week}")
}

/// Eingang's title of a statement that could not be computed.
pub fn inbox_statement_refused_title(week: &str, firm: &str) -> String {
    format!("Abrechnung {week} · {firm} nicht abgeschlossen")
}

/// The label of a statement's state.
pub const fn statement_state(code: &str) -> &'static str {
    match code.as_bytes() {
        b"open" => "vorläufig",
        b"review" => "vorläufig, in Prüfung",
        b"sealed" => "abgeschlossen",
        _ => "bezahlt",
    }
}

/// That a statement names net amounts and is neither an invoice nor a Gutschrift
/// (`DE-UStG-14-1`: every document that settles a service is an invoice).
pub fn statement_notice(auftraggeber: &str) -> String {
    format!(
        "Diese Abrechnung nennt die Nettobeträge aus dem Rahmenvertrag und ist keine Rechnung \
         und keine Gutschrift; abgerechnet wird mit dem Beleg, den {auftraggeber} gesondert \
         ausstellt."
    )
}

/// The name of a statement on screen and in a document's title.
pub fn statement_title(week: &str) -> String {
    format!("Abrechnung {week} – keine Rechnung, keine Gutschrift")
}

fn posten(count: usize) -> String {
    if count == 1 {
        "1 Posten".to_owned()
    } else {
        format!("{} Posten", thousands(count))
    }
}

/// An open statement in one sentence.
pub fn statement_open(count: usize, total: crate::money::Cents, seal_on: Date) -> String {
    format!(
        "Vorläufig: {}, {}. Wird am {} abgeschlossen.",
        posten(count),
        total.german(),
        seal_on.german()
    )
}

/// A sealed statement in one sentence.
pub fn statement_sealed(
    sealed_on: Date,
    count: usize,
    total: crate::money::Cents,
    due_on: Date,
    paid_on: Option<Date>,
) -> String {
    let paid = paid_on
        .map(|day| format!(" Bezahlt am {}.", day.german()))
        .unwrap_or_default();
    format!(
        "Abgeschlossen am {}: {}, {}, zahlbar bis {}.{paid}",
        sealed_on.german(),
        posten(count),
        total.german(),
        due_on.german()
    )
}

/// `wrong-state`: a paid date for a statement that is not sealed.
pub fn statement_not_sealed() -> String {
    "Die Abrechnung ist noch nicht abgeschlossen.".to_owned()
}

/// `wrong-state`: a second paid date with another day.
pub fn paid_already(on: Date) -> String {
    format!(
        "Für diese Abrechnung ist schon der {} als Zahltag eingetragen.",
        on.german()
    )
}

/// `before-sealing`.
pub fn paid_before_sealing(sealed_on: Date) -> String {
    format!(
        "Der Zahltag liegt vor dem Abschluss am {}.",
        sealed_on.german()
    )
}

/// `in-the-future`.
pub fn paid_in_future() -> String {
    "Der Zahltag liegt in der Zukunft.".to_owned()
}

/// `invalid-input`: a paid date with a fault.
pub fn paid_refused() -> String {
    "Der Zahltag lässt sich so nicht eintragen.".to_owned()
}

/// The label of a reason of a firm's objection.
pub fn line_objection_reason(code: &str) -> &'static str {
    match code {
        "price-wrong" => "Preis stimmt nicht",
        "party-wrong" => "Verantwortung falsch zugeordnet",
        "missing-line" => "Es fehlt ein Auftrag",
        _ => "Anderes",
    }
}

/// `not-a-reason` for a firm's objection.
pub fn line_objection_not_a_reason() -> String {
    "Der Grund ist einer von: price-wrong, party-wrong, missing-line, other.".to_owned()
}

/// `unknown-line`.
pub fn unknown_line() -> String {
    "Diese Zeile gibt es in der Abrechnung nicht.".to_owned()
}

/// `missing`: a missing line or „Anderes" without a note.
pub fn line_objection_note_needed() -> String {
    "Bitte kurz beschreiben, was nicht stimmt.".to_owned()
}

/// `invalid-input`: a firm's objection with faults.
pub fn line_objection_refused() -> String {
    "Der Widerspruch lässt sich so nicht senden.".to_owned()
}

/// `limit`: a firm's 21st objection on one statement.
pub fn line_objection_limit() -> String {
    "Zu dieser Abrechnung habt ihr schon 20 Widersprüche geschickt.".to_owned()
}

/// `wrong-state`: a second answer.
pub fn answered_already() -> String {
    "Dieser Widerspruch ist schon beantwortet.".to_owned()
}

/// `invalid-input`: an answer that is empty or too long.
pub fn answer_invalid() -> String {
    "Die Antwort hat 1 bis 500 Zeichen.".to_owned()
}

/// `not-found`: a job without a submission or a failed visit has no record.
pub fn no_record_yet() -> String {
    "Für diesen Auftrag gibt es noch keine Akte.".to_owned()
}

/// `unavailable`: too many exports at once.
pub fn exports_busy() -> String {
    "Gerade werden schon Akten erstellt. Bitte gleich noch einmal.".to_owned()
}

/// The stable code of a [`Refusal`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefusalCode {
    /// The input could not be read: not the expected JSON, an unknown field, a date
    /// the calendar lacks, a validity that ends before it begins.
    InvalidInput,
    /// The catalogue has no job type of that id.
    UnknownJob,
    /// A record names a Nachweis kind the catalogue does not declare.
    UnknownNachweis,
    /// A record's kind is about the other subject than its holder.
    WrongSubject,
    /// The job's facts do not fit the job type.
    InconsistentFacts,
    /// A file or directory could not be read. This crate reads none: the code is for
    /// a caller that does, so that it refuses in the same form.
    Unreadable,
    /// A file is not what it is taken as: a photo that is no JPEG.
    UnsupportedFile,
    /// A stated limit was exceeded.
    Limit(Limit),
}

impl RefusalCode {
    /// Every code a refusal can carry.
    pub const ALL: [Self; 13] = [
        Self::InvalidInput,
        Self::UnknownJob,
        Self::UnknownNachweis,
        Self::WrongSubject,
        Self::InconsistentFacts,
        Self::Unreadable,
        Self::UnsupportedFile,
        Self::Limit(Limit::FileSize),
        Self::Limit(Limit::Records),
        Self::Limit(Limit::Registers),
        Self::Limit(Limit::Evidence),
        Self::Limit(Limit::Text),
        Self::Limit(Limit::PhotoSide),
    ];

    /// The stable code.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InvalidInput => "invalid-input",
            Self::UnknownJob => "unknown-job",
            Self::UnknownNachweis => "unknown-nachweis",
            Self::WrongSubject => "wrong-subject",
            Self::InconsistentFacts => "inconsistent-facts",
            Self::Unreadable => "unreadable",
            Self::UnsupportedFile => "unsupported-file",
            Self::Limit(l) => l.code(),
        }
    }
}

impl Serialize for RefusalCode {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

/// Input that is not well-formed: no answer is given, only why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Refusal {
    /// The stable code.
    pub code: RefusalCode,
    /// The German sentence.
    pub sentence: String,
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.sentence)
    }
}

impl std::error::Error for Refusal {}

/// Which input could not be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Input {
    /// A request to the WebAssembly interface.
    Request,
    /// The Nachweise of firm and person.
    Parties,
    /// A job's facts.
    Facts,
    /// A visit's evidence.
    Evidence,
    /// A date.
    Date,
    /// A job document.
    Document,
}

impl Input {
    /// Every input.
    pub const ALL: [Self; 6] = [
        Self::Request,
        Self::Parties,
        Self::Facts,
        Self::Evidence,
        Self::Date,
        Self::Document,
    ];
}

impl Refusal {
    fn new(code: RefusalCode, sentence: impl Into<String>) -> Self {
        Self {
            code,
            sentence: sentence.into(),
        }
    }

    /// `invalid-input`: the input is not the expected JSON or date.
    pub fn unreadable(input: Input) -> Self {
        Self::new(
            RefusalCode::InvalidInput,
            match input {
                Input::Request => "Die Anfrage ist nicht lesbar.",
                Input::Parties => "Die Nachweise von Firma und Person sind nicht lesbar.",
                Input::Facts => "Die Angaben zum Auftrag sind nicht lesbar.",
                Input::Evidence => "Die Erfassungen des Besuchs sind nicht lesbar.",
                Input::Date => "Das Datum ist kein Kalendertag in der Form JJJJ-MM-TT.",
                Input::Document => "Der Auftrag ist nicht lesbar.",
            },
        )
    }

    /// `invalid-input`: a person was asked about and none was given.
    pub fn no_person() -> Self {
        Self::new(
            RefusalCode::InvalidInput,
            "Die Angaben nennen keine Person.",
        )
    }

    /// `unreadable`: what the caller could not read, as the caller says it.
    pub fn unreadable_file(sentence: impl Into<String>) -> Self {
        Self::new(RefusalCode::Unreadable, sentence)
    }

    /// `invalid-input`: a Nachweis ends before it begins.
    pub fn ends_before_start(label: &str) -> Self {
        Self::new(
            RefusalCode::InvalidInput,
            format!("Der Nachweis {} endet vor seinem Beginn.", quoted(label)),
        )
    }

    /// `invalid-input`: a register is not a register's name, or is named twice.
    pub fn invalid_registers() -> Self {
        Self::new(
            RefusalCode::InvalidInput,
            "Die Zählwerke des Auftrags sind ungültig oder doppelt genannt.",
        )
    }

    /// `unknown-job`.
    pub fn unknown_job(id: &str) -> Self {
        Self::new(
            RefusalCode::UnknownJob,
            compile_error(CompileCode::UnknownJob, id),
        )
    }

    /// `unknown-nachweis`.
    pub fn unknown_nachweis(id: &str) -> Self {
        Self::new(
            RefusalCode::UnknownNachweis,
            compile_error(CompileCode::UnknownNachweis, id),
        )
    }

    /// `wrong-subject`: a record of this kind was found with a holder of `holder`.
    pub fn wrong_subject(label: &str, holder: Subject) -> Self {
        let sentence = match holder {
            Subject::Firm => format!(
                "Der Nachweis {} gehört zu einer Person, nicht zu einer Firma.",
                quoted(label)
            ),
            Subject::Person => format!(
                "Der Nachweis {} gehört zu einer Firma, nicht zu einer Person.",
                quoted(label)
            ),
        };
        Self::new(RefusalCode::WrongSubject, sentence)
    }

    /// `inconsistent-facts`: a reading per register is asked and the job has no register.
    pub fn no_registers() -> Self {
        Self::new(
            RefusalCode::InconsistentFacts,
            "Der Auftrag nennt kein Zählwerk, der Auftragstyp verlangt aber einen \
             Zählerstand je Zählwerk.",
        )
    }

    /// `inconsistent-facts`: a scan is compared with a serial the job does not name.
    pub fn no_device() -> Self {
        Self::new(
            RefusalCode::InconsistentFacts,
            "Der Auftrag nennt keine Zählernummer, der Auftragstyp vergleicht aber \
             die gescannte mit ihr.",
        )
    }

    /// `unsupported-file`: a photo that is not a JPEG this service decodes.
    pub fn not_a_jpeg() -> Self {
        Self::new(RefusalCode::UnsupportedFile, "Das ist kein JPEG-Foto.")
    }

    /// `unsupported-file`: a progressive JPEG, which the field app never sends.
    pub fn progressive_jpeg() -> Self {
        Self::new(
            RefusalCode::UnsupportedFile,
            "Das Foto ist ein progressives JPEG. Angenommen werden nur Baseline-JPEGs.",
        )
    }

    /// `invalid-input`: a photo whose long side is shorter than a photo's may be.
    pub fn photo_too_small() -> Self {
        Self::new(RefusalCode::InvalidInput, "Das Foto ist zu klein.")
    }

    /// `invalid-input`: pixels that are not as many as width and height say.
    pub fn photo_length() -> Self {
        Self::new(
            RefusalCode::InvalidInput,
            "Die Bildpunkte passen nicht zu Breite und Höhe.",
        )
    }

    /// `invalid-input`: a result asked for a job type that fills none.
    pub fn no_result_shape(job: &str) -> Self {
        Self::new(
            RefusalCode::InvalidInput,
            format!(
                "Für den Auftragstyp {} lässt sich kein Ergebnis bilden.",
                quoted(&clip(job))
            ),
        )
    }

    /// `invalid-input`: a submitted visit lacks what fills a field of its result.
    pub fn result_incomplete(field: &str) -> Self {
        Self::new(
            RefusalCode::InvalidInput,
            format!(
                "Dem Besuch fehlt, was das Ergebnisfeld {} füllt.",
                quoted(field)
            ),
        )
    }

    /// A `limit-*` refusal.
    pub fn limit(l: Limit) -> Self {
        Self::new(RefusalCode::Limit(l), limit(l))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::complete::ItemCode;
    use crate::eligible::EligibilityCode;
    use crate::job::FaultCode;

    fn day() -> Date {
        Date::parse("2026-12-31").unwrap()
    }

    fn eligibility(code: EligibilityCode) -> String {
        match code {
            EligibilityCode::Missing => nachweis_missing("Eintrag"),
            EligibilityCode::NotReviewed => nachweis_not_reviewed("Eintrag"),
            EligibilityCode::NotYetValid => nachweis_not_yet_valid("Eintrag", day()),
            EligibilityCode::Expired => nachweis_expired("Eintrag", day()),
            EligibilityCode::OutOfScope => nachweis_out_of_scope("Eintrag", "niederspannung"),
        }
    }

    fn item(code: ItemCode) -> String {
        match code {
            ItemCode::Missing => missing("Ablesen", "Zählerstand", Some("1.8.1")),
            ItemCode::Mismatch => mismatch("Ablesen"),
            ItemCode::NotANumber => not_a_number("Ablesen", "Zählerstand", "1.8.1"),
            ItemCode::UnknownRegister => unknown_register("Ablesen", "Zählerstand", "2.8.0"),
            ItemCode::CheckFailed => check_failed("Ablesen", "Foto"),
            ItemCode::NotAnOption => not_an_option("Einbauen", "Plomben"),
            ItemCode::UnknownCapture => unknown_capture("extra"),
        }
    }

    fn refusal(code: RefusalCode) -> Vec<Refusal> {
        match code {
            RefusalCode::InvalidInput => Input::ALL
                .into_iter()
                .map(Refusal::unreadable)
                .chain([
                    Refusal::no_person(),
                    Refusal::ends_before_start("Eintrag"),
                    Refusal::invalid_registers(),
                    Refusal::photo_too_small(),
                    Refusal::photo_length(),
                    Refusal::no_result_shape("heizung"),
                    Refusal::result_incomplete("old.serial"),
                ])
                .collect(),
            RefusalCode::UnknownJob => vec![Refusal::unknown_job("x")],
            RefusalCode::UnknownNachweis => vec![Refusal::unknown_nachweis("x")],
            RefusalCode::WrongSubject => vec![
                Refusal::wrong_subject("Eintrag", Subject::Firm),
                Refusal::wrong_subject("Eintrag", Subject::Person),
            ],
            RefusalCode::InconsistentFacts => vec![Refusal::no_registers(), Refusal::no_device()],
            RefusalCode::Unreadable => {
                vec![Refusal::unreadable_file("x: Die Datei ist nicht lesbar.")]
            }
            RefusalCode::UnsupportedFile => {
                vec![Refusal::not_a_jpeg(), Refusal::progressive_jpeg()]
            }
            RefusalCode::Limit(l) => vec![Refusal::limit(l)],
        }
    }

    fn fault(code: FaultCode) -> Vec<String> {
        match code {
            FaultCode::Missing => vec![
                field_missing("/reference"),
                field_missing("/registers/0/code"),
                field_missing("/x"),
            ],
            FaultCode::WrongType => vec![field_wrong_type("/site"), field_wrong_type("")],
            FaultCode::UnknownJobType => vec![compile_error(CompileCode::UnknownJob, "heizung")],
            FaultCode::InvalidReference => vec![invalid_reference()],
            FaultCode::InvalidPostcode => vec![invalid_postcode()],
            FaultCode::InvalidDate => vec![invalid_date("/due"), invalid_date("/not_before")],
            FaultCode::WindowInverted => vec![window_inverted()],
            FaultCode::DueInThePast => vec![due_in_the_past()],
            FaultCode::InvalidRegister => vec![invalid_register_code(), invalid_register_unit()],
            FaultCode::DuplicateRegister => vec![duplicate_register("1.8.1")],
            FaultCode::MissingUnit => vec![missing_unit("1.8.1")],
            FaultCode::RegistersRequired => vec![registers_required()],
            FaultCode::SerialRequired => vec![serial_required()],
            FaultCode::UnknownFact => vec![unknown_visit_fact("dog-present")],
            FaultCode::InvalidText => vec![invalid_text("/site/street")],
            FaultCode::TooLong => vec![
                too_long("/site/street", 120),
                too_many_assets(),
                limit(Limit::Registers),
            ],
            FaultCode::UnknownField => vec![unknown_field("colour")],
            FaultCode::ScientificNotation => vec![scientific_notation("/device/serial")],
            FaultCode::UnmappedRequiredColumn => vec![unmapped_required_column("Fällig bis")],
            FaultCode::FieldMappedTwice => vec![field_mapped_twice("PLZ")],
            FaultCode::DuplicateReferenceInFile => vec![duplicate_reference_in_file()],
            FaultCode::NotAnOutcome => vec![not_an_outcome()],
            FaultCode::NotADefect => vec![not_a_defect()],
            FaultCode::Duplicate => vec![defect_twice()],
            FaultCode::NotAReason => vec![
                not_a_reason(None),
                not_a_reason(Some(Outcome::NobodyHome)),
                not_a_reason(Some(Outcome::Aborted)),
            ],
        }
    }

    /// Labels are shorter than sentences and end without a full stop.
    fn all_labels() -> Vec<(String, String)> {
        let mut out = Vec::new();
        for reason in DeclineReason::ALL {
            out.push((
                reason.as_str().to_owned(),
                decline_reason(reason).to_owned(),
            ));
        }
        out.push((crate::package::NO_ANSWER.to_owned(), no_answer(day())));
        out.push((
            crate::package::MAIL_NOT_SENT.to_owned(),
            mail_not_sent().to_owned(),
        ));
        for item in ["done", "wasted-trip", "extra"] {
            out.push((item.to_owned(), price_label(item)));
        }
        for state in JobState::ALL {
            out.push((state.as_str().to_owned(), job_state(state).to_owned()));
        }
        for state in PackageState::ALL {
            out.push((state.as_str().to_owned(), package_state(state).to_owned()));
        }
        for cause in HistoryCause::ALL {
            out.push((cause.as_str().to_owned(), history_cause(cause).to_owned()));
        }
        for o in Outcome::ALL {
            out.push((o.as_str().to_owned(), outcome(o).to_owned()));
        }
        for reason in OutcomeReason::ALL {
            out.push((
                reason.as_str().to_owned(),
                outcome_reason(reason).to_owned(),
            ));
        }
        for p in Party::ALL {
            out.push((p.as_str().to_owned(), party(p).to_owned()));
        }
        for reason in KeepReason::ALL {
            out.push((reason.as_str().to_owned(), keep_reason(reason).to_owned()));
        }
        for kind in FlagKind::ALL {
            out.push((kind.as_str().to_owned(), flag_kind(kind).to_owned()));
        }
        for error in DeliveryError::ALL {
            for status in [None, Some(502)] {
                out.push((error.as_str().to_owned(), delivery_error(error, status)));
            }
        }
        for reason in PauseReason::ALL {
            out.push((reason.as_str().to_owned(), pause_reason(reason).to_owned()));
        }
        out.push((
            "subscription-paused".to_owned(),
            inbox_subscription_title("Abrechnung"),
        ));
        out.push((
            "firm-link-not-sent".to_owned(),
            inbox_firm_link_title("Elektro Meier GmbH"),
        ));
        out.push((
            "package".to_owned(),
            package_title(36, "Zählerwechsel Strom", "Elektro Meier GmbH"),
        ));
        for count in [1, 5_400] {
            out.push(("uncovered".to_owned(), uncovered_title(count)));
        }
        for d in crate::accept::Defect::ALL {
            out.push((d.as_str().to_owned(), defect(d).to_owned()));
        }
        for h in crate::accept::How::ALL {
            out.push((h.as_str().to_owned(), how(h).to_owned()));
        }
        for state in crate::settle::LineState::ALL {
            out.push((state.as_str().to_owned(), line_state(state).to_owned()));
        }
        for item in ["done", "wasted-trip"] {
            out.push((item.to_owned(), item_label(item)));
        }
        out.push(("payment-term".to_owned(), payment_term(14)));
        for code in ["open", "review", "sealed", "paid"] {
            out.push((code.to_owned(), statement_state(code).to_owned()));
        }
        for code in ["price-wrong", "party-wrong", "missing-line", "other"] {
            out.push((code.to_owned(), line_objection_reason(code).to_owned()));
        }
        out.push((
            "job".to_owned(),
            inbox_job_title("PM-4712", "Hafenweg", "12"),
        ));
        out.push((
            "line-objected".to_owned(),
            inbox_line_objected_title("Elektro Meier GmbH", "KW 50/2026"),
        ));
        out.push((
            "statement-refused".to_owned(),
            inbox_statement_refused_title("KW 50/2026", "Elektro Meier GmbH"),
        ));
        out.push(("statement".to_owned(), statement_title("KW 50/2026")));
        out
    }

    /// The sentences of acceptance, money, the record and the bundle.
    #[allow(clippy::too_many_lines, reason = "one sentence per line")]
    fn money_sentences() -> Vec<String> {
        use crate::money::Cents;
        use crate::owed::Cause;
        use crate::week::Week;
        let amount = Cents::new(3850).unwrap();
        let week = Week::of(day());
        let accepted = Cause::Accepted { on: day() };
        let failed = Cause::FailedVisit {
            attempt: 1,
            on: day(),
            party: Party::Customer,
        };
        let mut out = vec![
            defects_missing(),
            not_a_defect(),
            defect_twice(),
            defect_note_missing(),
            notice("Elektro Meier GmbH", "PM-4712", day()),
            acceptance_window_out_of_range(),
            statement_rhythm(),
            cause_accepted(day()),
            cause_failed_visit(1, day(), Party::Nobody),
            price_missing("Zählerwechsel Strom", "Erledigt"),
            framework_unknown("sha256:ab"),
            amount_too_large(),
            line_why(
                "Zählerwechsel Strom",
                "Erledigt",
                1,
                amount,
                "sha256:ab",
                &accepted,
                Some(week),
            ),
            line_expected(amount, day(), week, day()),
            line_owed_accepted(amount, day(), crate::accept::How::Lapsed, week, day()),
            line_sealed(amount, week, day(), day(), None),
            line_sealed(amount, week, day(), day(), Some(day())),
            line_failed_visit(amount, "Fehlfahrt", &failed),
            line_not_paid(&failed, true),
            line_not_paid(&failed, false),
            allowed_yes(
                &[(
                    "Elektro Meier GmbH".to_owned(),
                    "Jonas Keller".to_owned(),
                    day(),
                )],
                "Zählerwechsel Strom",
            ),
            allowed_yes(&[], "Zählerwechsel Strom"),
            allowed_no("Elektro Meier GmbH", day(), "Zählerwechsel Strom", "Grund"),
            done_yes(day(), day(), "Frist abgelaufen", &["Einbau fehlerhaft"]),
            done_waiting(day(), day()),
            done_returned(day(), &["Einbau fehlerhaft"]),
            done_failed("Kein Zugang"),
            done_cancelled(),
            done_not_yet(Some((1, day()))),
            done_not_yet(None),
            owed_expected(amount, week, day()),
            owed_owed(amount, week, day()),
            owed_yes(amount, week, day(), day(), Some(day())),
            owed_nothing(),
            owed_not_submitted(),
            bundle_too_large(),
            check_ok("archive"),
            check_skipped("signature"),
            entry_compressed("a.txt"),
            entry_bad_name("../x"),
            entry_duplicate("record.json"),
            entry_crc("record.json"),
            signature_invalid(),
            file_not_listed("x.txt"),
            file_missing("record.html"),
            file_not_allowed("extra.txt"),
            file_size("record.html"),
            file_digest("record.html"),
            file_name_content("photos/sha256-ab.jpg"),
            record_unreadable(),
            record_refers_missing("sha256:ab"),
            verdict_invalid("Die Signatur fehlt."),
            verdict_trusted("3f2a 9c11"),
            verdict_unknown_key("3f2a 9c11"),
            verdict_not_compared_warning(),
            verdict_not_compared("3f2a 9c11"),
            verdict_development(),
        ];
        for code in [
            "too-large",
            "not-a-bundle",
            "too-many-entries",
            "bad-structure",
        ] {
            out.push(archive_fault(code));
        }
        for code in ["missing", "unreadable", "not-canonical", "wrong-format"] {
            out.push(manifest_fault(code));
        }
        for code in ["missing", "unreadable"] {
            out.push(signature_file_fault(code));
        }
        out.extend([
            accepted_since(day()),
            not_waiting_for_acceptance(),
            acceptance_without_note(),
            decision_refused(),
            jobs_missing(),
            job_twice(),
            too_many_acceptances(),
            inbox_sample(day()),
            silence_accepts(day()),
            inbox_returned_again(2, &["Einbau fehlerhaft"]),
            statement_notice("Stadtwerke Musterstadt"),
            statement_open(4, amount, day()),
            statement_sealed(day(), 1, amount, day(), Some(day())),
            statement_not_sealed(),
            paid_already(day()),
            paid_before_sealing(day()),
            paid_in_future(),
            paid_refused(),
            line_objection_not_a_reason(),
            unknown_line(),
            line_objection_note_needed(),
            line_objection_refused(),
            line_objection_limit(),
            answered_already(),
            answer_invalid(),
            no_record_yet(),
            exports_busy(),
        ]);
        out
    }

    #[allow(
        clippy::too_many_lines,
        reason = "one list of every sentence, for the one test that reads them all"
    )]
    fn all_sentences() -> Vec<(String, String)> {
        let mut out = Vec::new();
        for c in FaultCode::ALL {
            for sentence in fault(c) {
                out.push((c.as_str().to_owned(), sentence));
            }
        }
        for reason in DeclineReason::ALL {
            out.push((reason.as_str().to_owned(), declined(reason)));
        }
        out.push((
            crate::package::MAIL_NOT_SENT.to_owned(),
            mail_not_delivered(),
        ));
        out.push(("uncovered".to_owned(), uncovered("48231")));
        out.push((
            "covered".to_owned(),
            covered("Elektro Meier GmbH", "48143", "innenstadt"),
        ));
        for sentence in [
            upload_too_large(),
            decompressed_too_large(),
            too_many_rows(),
            too_many_columns(),
            cell_too_long(12),
            json_too_large(),
            too_many_documents(),
            page_too_large(),
            unreadable_json(),
            unreadable_query(),
            not_a_spreadsheet(),
            no_file(),
            no_header(),
            duplicate_header("PLZ"),
            unknown_job_type(),
            unknown_column(),
            mapping_incomplete(),
            mapping_invalid(),
            arrival_committed(),
            reference_conflict(),
            already_cancelled(),
            cancel_reason(),
            package_not_callable("Angenommen"),
            package_empty(),
            firm_gone("elektro-meier"),
            jobs_no_longer_valid(),
            not_eligible("Elektro Meier GmbH", "31.01.2027"),
            offer_unknown(),
            offer_foreign_origin(),
            offer_answered(),
            decline_reason_unknown(),
            decline_note_needed(),
            decline_note_invalid(),
            dev_foreign_origin(),
            dev_role(),
            not_served(),
            firm_without_jobs(),
            person_not_eligible("Lea Brandt", "Zählerwechsel Strom", day()),
            person_gone(),
            assignment_one_of(),
            assignment_refused(),
            assignment_not_open(),
            assignment_before(day()),
            assignment_in_the_past(),
            not_a_day(),
            visit_before(day()),
            dev_foreign_host(),
            ping_not_redelivered(),
            job_not_placed(),
            visit_conflict(),
            visit_closed(),
            photo_capture_unknown(),
            not_complete(),
            submission_invalid(),
            outcome_invalid(),
            scan_too_long(),
            no_result_yet(),
            cancel_while_visiting("24.11.2026, 09:31"),
            cancel_after_end(),
            cancel_after_acceptance(),
            objected_meanwhile(),
            dev_clock(),
            clock_is_real(),
        ] {
            out.push(("service".to_owned(), sentence));
        }
        for sentence in [
            reason_needed(),
            note_needed(),
            keep_note_needed(),
            note_too_long(500),
            outcome_photo_needed(),
            photo_verdict(412, 100),
            photo_verdict(31, 100),
            flag_photo_kept("Zu dunkel im Raum"),
            inbox_photo_kept("Zu dunkel im Raum"),
            flag_job_failed(Outcome::Finding),
            inbox_job_failed(1, Outcome::Finding, Party::Client),
            inbox_job_failed(2, Outcome::NoAccess, Party::Customer),
            inbox_firm_link_not_sent(),
            person_id_too_long(),
            invalid_value("attempts", 1, 9),
        ] {
            out.push(("visit".to_owned(), sentence));
        }
        for field in ResultField::ALL {
            out.push(("result-field-kind".to_owned(), result_field_kind(field)));
        }
        for fault in AddressFault::ALL {
            out.push((fault.as_str().to_owned(), address_fault(fault)));
        }
        for reason in PauseReason::ALL {
            out.push((
                reason.as_str().to_owned(),
                inbox_subscription_paused(reason, day()),
            ));
        }
        out.push(("unexpected-file".to_owned(), unexpected_data_file()));
        out.push((
            "overlapping-lots".to_owned(),
            overlapping_lots("48143-48149", "innenstadt", "elektro-meier"),
        ));
        out.push((
            "missing-price".to_owned(),
            missing_price("zaehlerwechsel", "wasted-trip"),
        ));
        out.push((
            "row".to_owned(),
            row_fault(12, Some("PLZ"), &invalid_postcode(), Some("4814")),
        ));
        for c in EligibilityCode::ALL {
            out.push((c.as_str().to_owned(), eligibility(c)));
        }
        for c in ItemCode::ALL {
            out.push((c.as_str().to_owned(), item(c)));
        }
        out.push(("missing".to_owned(), missing("Kunde", "Unterschrift", None)));
        out.push((
            "photo-kept".to_owned(),
            photo_kept("Ablesen", "Foto", "zu dunkel"),
        ));
        for subject in [Subject::Firm, Subject::Person] {
            out.push((
                "wrong-subject".to_owned(),
                wrong_subject_required("eintrag", subject),
            ));
        }
        for c in CompileCode::ALL {
            out.push((c.as_str().to_owned(), compile_error(c, "")));
            out.push((c.as_str().to_owned(), compile_error(c, "pirce")));
        }
        for l in Limit::ALL {
            out.push((l.code().to_owned(), limit(l)));
        }
        for c in RefusalCode::ALL {
            for r in refusal(c) {
                assert_eq!(r.code, c);
                out.push((c.as_str().to_owned(), r.sentence));
            }
        }
        for sentence in money_sentences() {
            out.push(("money".to_owned(), sentence));
        }
        out
    }

    #[test]
    fn every_code_has_a_sentence_that_addresses_nobody() {
        for (code, label) in all_labels() {
            assert!(
                label.trim().len() >= 5 && !label.ends_with('.'),
                "{code}: {label}"
            );
        }
        for (code, sentence) in all_sentences() {
            assert!(sentence.trim().len() > 10, "{code}: {sentence}");
        }
        for (code, sentence) in all_sentences().into_iter().chain(all_labels()) {
            assert!(!code.is_empty());
            for word in sentence.split(|c: char| !c.is_alphanumeric()) {
                assert!(
                    !matches!(
                        word,
                        "Sie" | "Ihr" | "Ihre" | "Ihnen" | "du" | "Du" | "dein" | "dir" // anrede: sie
                    ),
                    "{code}: {sentence}"
                );
            }
        }
    }

    #[test]
    fn sentences_are_the_contract_s_words() {
        assert_eq!(
            nachweis_expired("Eintrag im Installateurverzeichnis", day()),
            "Der Nachweis \u{201A}Eintrag im Installateurverzeichnis\u{2018} ist am 31.12.2026 abgelaufen."
        );
        assert_eq!(
            nachweis_missing("X"),
            "Der Nachweis \u{201A}X\u{2018} fehlt."
        );
        assert_eq!(
            nachweis_not_reviewed("X"),
            "Der Nachweis \u{201A}X\u{2018} ist noch nicht geprüft."
        );
        assert_eq!(
            nachweis_not_yet_valid("X", Date::parse("2027-02-01").unwrap()),
            "Der Nachweis \u{201A}X\u{2018} gilt erst ab 01.02.2027."
        );
        assert_eq!(
            nachweis_out_of_scope("X", "elektrotechniker"),
            "Der Nachweis \u{201A}X\u{2018} deckt \u{201A}elektrotechniker\u{2018} nicht ab."
        );
        assert_eq!(missing("S", "Z", None), "S: \u{201A}Z\u{2018} fehlt.");
        assert_eq!(
            missing("S", "Z", Some("1.8.2")),
            "S: \u{201A}Z\u{2018} fehlt für Zählwerk 1.8.2."
        );
        assert_eq!(
            mismatch("S"),
            "S: Die gescannte Zählernummer passt nicht zum Auftrag."
        );
        assert_eq!(
            not_a_number("S", "Z", "1.8.2"),
            "S: \u{201A}Z\u{2018} für Zählwerk 1.8.2 ist keine Zahl."
        );
        assert_eq!(
            unknown_register("S", "Z", "2.8.0"),
            "S: \u{201A}Z\u{2018} für Zählwerk 2.8.0 gehört nicht zu diesem Auftrag."
        );
        assert_eq!(check_failed("S", "F"), "S: \u{201A}F\u{2018} ist unscharf.");
        assert_eq!(
            not_an_option("S", "P"),
            "S: Die Auswahl bei \u{201A}P\u{2018} ist nicht vorgesehen."
        );
        assert_eq!(
            unknown_capture("extra"),
            "\u{201A}extra\u{2018} gehört nicht zu diesem Auftragstyp."
        );
        assert_eq!(
            photo_kept("S", "F", "Zählerraum zu dunkel"),
            "S: \u{201A}F\u{2018} wurde trotz Prüfhinweis verwendet (Zählerraum zu dunkel)."
        );
    }

    #[test]
    fn faults_reasons_and_labels_are_the_contract_s_words() {
        assert_eq!(invalid_postcode(), "Die Postleitzahl hat fünf Ziffern.");
        assert_eq!(field_missing("/reference"), "Die Auftragsnummer fehlt.");
        assert_eq!(
            field_missing("/assets/3"),
            "Die Kennung der Mess- oder Marktlokation fehlt."
        );
        assert_eq!(
            field_missing("/colour/1"),
            "Das Feld \u{201A}/colour/1\u{2018} fehlt."
        );
        assert_eq!(
            invalid_date("/due"),
            "Das Fälligkeitsdatum ist kein Kalendertag."
        );
        assert_eq!(
            too_long("/site/town", 120),
            "Der Ort hat höchstens 120 Zeichen."
        );
        assert_eq!(
            row_fault(12, Some("PLZ"), &invalid_postcode(), Some("4814")),
            "Zeile 12, Spalte \u{201E}PLZ\u{201C}: Die Postleitzahl hat fünf Ziffern. (4814)"
        );
        assert_eq!(
            row_fault(31, None, &field_missing("/type"), None),
            "Zeile 31: Der Auftragstyp fehlt."
        );
        assert_eq!(
            unmapped_required_column("Fällig bis"),
            "Für \u{201A}Fällig bis\u{2018} fehlt noch eine Spalte."
        );
        assert_eq!(uncovered("48231"), "Kein Rahmenvertrag deckt 48231 ab.");
        let labels: Vec<&str> = DeclineReason::ALL.into_iter().map(decline_reason).collect();
        assert_eq!(
            labels,
            [
                "Keine Kapazität",
                "Außerhalb unseres Gebiets",
                "Der Preis passt nicht",
                "Anderes"
            ]
        );
        assert_eq!(
            declined(DeclineReason::NoCapacity),
            "Die Firma schafft es nicht: Keine Kapazität."
        );
        assert_eq!(
            no_answer(Date::parse("2026-11-26").unwrap()),
            "Keine Antwort bis 26.11.2026"
        );
        assert_eq!(mail_not_sent(), "E-Mail nicht zustellbar");
        assert_eq!(price_label("done"), "je erledigtem Auftrag");
        assert_eq!(price_label("wasted-trip"), "je Fehlfahrt");
        assert_eq!(price_label("extra"), "je \u{201A}extra\u{2018}");
        assert_eq!(package_state(PackageState::Unplaced), "Offen");
        assert_eq!(job_state(JobState::Placed), "Vergeben");
        assert_eq!(job_state(JobState::Submitted), "Eingereicht");
        assert_eq!(job_state(JobState::Failed), "Gescheitert");
    }

    #[test]
    fn readings_and_states_read_as_german_text() {
        assert_eq!(reading_german("45210.5", "kWh"), "45.210,5 kWh");
        assert_eq!(reading_german("0", "kWh"), "0 kWh");
        assert_eq!(reading_german("1200", "m3"), "1.200 m3");
        assert_eq!(
            reading_german("999999999999.999", "kWh"),
            "999.999.999.999,999 kWh"
        );
        assert_eq!(reading_german("12x", "kWh"), "12x kWh");
        assert_eq!(attempt_of(1, 2), "1 von 2");
        let states: Vec<&str> = ["open", "assigned", "started", "done", "failed"]
            .into_iter()
            .map(firm_job_state)
            .collect();
        assert_eq!(
            states,
            ["offen", "zugeteilt", "begonnen", "erledigt", "gescheitert"]
        );
        assert_eq!(
            person_not_eligible("Lea Brandt", "Zählerwechsel Strom", day()),
            "Lea Brandt darf Zählerwechsel Strom am 31.12.2026 nicht ausführen."
        );
        assert_eq!(
            assignment_before(day()),
            "Der Auftrag darf erst ab 31.12.2026 ausgeführt werden."
        );
        assert_eq!(
            no_result_yet(),
            "Für diesen Auftrag gibt es noch kein Ergebnis."
        );
        assert_eq!(
            visit_conflict(),
            "Diesen Auftrag hat gerade jemand anderes begonnen."
        );
        assert_eq!(summary_done(), "Erledigt.");
        assert_eq!(summary_ended(), "Besuch beendet.");
    }

    #[test]
    fn the_visit_s_sentences_are_the_screens_words() {
        assert_eq!(photo_verdict(412, 100), "Scharf (412).");
        assert_eq!(photo_verdict(100, 100), "Scharf (100).");
        assert_eq!(photo_verdict(31, 100), "Unscharf (31 von mindestens 100).");
        assert_eq!(
            limit(Limit::PhotoBytes),
            "Das Foto ist zu groß (höchstens 6 MB)."
        );
        assert_eq!(Refusal::not_a_jpeg().sentence, "Das ist kein JPEG-Foto.");
        assert_eq!(
            Refusal::photo_too_small().sentence,
            "Das Foto ist zu klein."
        );
        assert_eq!(
            inbox_photo_kept("Zu dunkel im Raum"),
            "Foto mit Begründung behalten: Zu dunkel im Raum."
        );
        assert_eq!(
            flag_photo_kept("Anzeige spiegelt"),
            "Ein Foto wurde mit Begründung behalten: Anzeige spiegelt."
        );
        assert_eq!(
            flag_job_failed(Outcome::Finding),
            "Der Auftrag ist gescheitert: Befund vor Ort."
        );
        assert_eq!(
            inbox_job_failed(2, Outcome::NoAccess, Party::Customer),
            "Gescheitert nach 2 Besuchen: Kein Zugang. Verantwortlich: Kunde."
        );
        assert_eq!(
            inbox_job_failed(1, Outcome::Finding, Party::Nobody),
            "Gescheitert nach 1 Besuch: Befund vor Ort. Verantwortlich: niemand."
        );
        assert_eq!(
            inbox_subscription_title("Abrechnung"),
            "Abo \u{201A}Abrechnung\u{2018} angehalten"
        );
        assert_eq!(
            inbox_subscription_paused(PauseReason::Exhausted, day()),
            "Zustellung seit 31.12.2026 fehlgeschlagen."
        );
        assert_eq!(
            inbox_subscription_paused(PauseReason::Gone, day()),
            "Der Empfänger meldet: Adresse gibt es nicht mehr."
        );
        assert_eq!(
            inbox_firm_link_title("Elektro Meier GmbH"),
            "Link an Elektro Meier GmbH nicht zugestellt"
        );
        assert_eq!(
            invalid_value("attempts", 1, 9),
            "Der Wert von \u{201A}attempts\u{2018} liegt nicht zwischen 1 und 9."
        );
        assert_eq!(
            invalid_value("threshold", 1, 100_000),
            "Der Wert von \u{201A}threshold\u{2018} liegt nicht zwischen 1 und 100.000."
        );
    }

    #[test]
    fn counts_are_grouped_and_limits_are_named() {
        assert_eq!(thousands(0), "0");
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(5_400), "5.400");
        assert_eq!(thousands(1_234_567), "1.234.567");
        assert!(too_many_rows().contains("20.000"));
        assert!(too_many_columns().contains("60"));
        assert!(cell_too_long(7).contains("500") && cell_too_long(7).contains("Zeile 7"));
        assert!(too_many_documents().contains("1.000"));
        assert!(upload_too_large().contains("20 MB"));
        assert!(decompressed_too_large().contains("200 MB"));
        assert!(json_too_large().contains("5 MB"));
        assert!(page_too_large().contains("500"));
        assert_eq!(uncovered_title(1), "1 Auftrag ohne Rahmenvertrag");
        assert_eq!(uncovered_title(3), "3 Aufträge ohne Rahmenvertrag");
        assert_eq!(
            package_title(36, "Zählerwechsel Strom", "Elektro Meier GmbH"),
            "36 Zählerwechsel Strom · Elektro Meier GmbH"
        );
        assert_eq!(offer_unknown(), "Diesen Link gibt es nicht (mehr).");
    }

    #[test]
    fn a_kind_required_of_the_other_subject_reads_naturally_both_ways() {
        assert_eq!(
            wrong_subject_required("elektrofachkraft", Subject::Firm),
            "\u{201A}elektrofachkraft\u{2018} ist ein Nachweis für Personen und kann nicht \
             von der Firma verlangt werden."
        );
        assert_eq!(
            wrong_subject_required("handwerksrolle", Subject::Person),
            "\u{201A}handwerksrolle\u{2018} ist ein Nachweis für Firmen und kann nicht \
             von der Person verlangt werden."
        );
    }

    #[test]
    fn all_lists_every_code_a_refusal_can_carry() {
        // No wildcard: a new code or limit does not compile until it is placed here.
        let carried = |code: RefusalCode| match code {
            RefusalCode::InvalidInput
            | RefusalCode::UnknownJob
            | RefusalCode::UnknownNachweis
            | RefusalCode::WrongSubject
            | RefusalCode::InconsistentFacts
            | RefusalCode::Unreadable
            | RefusalCode::UnsupportedFile => true,
            RefusalCode::Limit(limit) => match limit {
                Limit::FileSize
                | Limit::Records
                | Limit::Registers
                | Limit::Evidence
                | Limit::Text
                | Limit::PhotoSide => true,
                // A catalogue's limits are compile errors, a service's its refusals.
                Limit::Files
                | Limit::Steps
                | Limit::Captures
                | Limit::Options
                | Limit::Label
                | Limit::PhotoBytes
                | Limit::PhotosPerVisit
                | Limit::Note
                | Limit::KeepNote
                | Limit::AssignJobs
                | Limit::Subscriptions
                | Limit::Filters
                | Limit::FilterBytes
                | Limit::Url
                | Limit::Name
                | Limit::ReplayEvents
                | Limit::DayRequests => false,
            },
        };
        let every = [
            RefusalCode::InvalidInput,
            RefusalCode::UnknownJob,
            RefusalCode::UnknownNachweis,
            RefusalCode::WrongSubject,
            RefusalCode::InconsistentFacts,
            RefusalCode::Unreadable,
            RefusalCode::UnsupportedFile,
        ]
        .into_iter()
        .chain(Limit::ALL.map(RefusalCode::Limit));
        let expected: Vec<RefusalCode> = every.filter(|code| carried(*code)).collect();
        assert_eq!(RefusalCode::ALL.as_slice(), expected);
    }

    #[test]
    fn a_refusal_and_a_compile_error_are_errors_that_print_their_sentence() {
        let refusal: Box<dyn std::error::Error> = Box::new(Refusal::unknown_job("heizung"));
        assert_eq!(
            refusal.to_string(),
            "Den Auftragstyp \u{201A}heizung\u{2018} gibt es nicht."
        );
        let error: Box<dyn std::error::Error> = Box::new(crate::CompileError {
            file: "jobs/a.toml".to_owned(),
            line: 2,
            column: 1,
            code: CompileCode::MissingKey,
            sentence: compile_error(CompileCode::MissingKey, "name"),
        });
        assert_eq!(
            error.to_string(),
            "jobs/a.toml:2:1: Der Schlüssel \u{201A}name\u{2018} fehlt."
        );
    }
}
