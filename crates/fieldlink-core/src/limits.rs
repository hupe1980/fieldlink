//! The stated limits on input. Exceeding one is an error that names it.

/// Most bytes in one file.
pub const MAX_FILE_BYTES: usize = 256 * 1024;
/// Most files in a catalogue.
pub const MAX_FILES: usize = 200;
/// Most steps in a job type.
pub const MAX_STEPS: usize = 50;
/// Most captures in a step.
pub const MAX_CAPTURES: usize = 20;
/// Most options in a choice.
pub const MAX_OPTIONS: usize = 20;
/// Most characters in a label or name of a catalogue.
pub const MAX_LABEL_CHARS: usize = 200;
/// Most Nachweis records of one holder.
pub const MAX_RECORDS: usize = 1_000;
/// Most registers of one job.
pub const MAX_REGISTERS: usize = 16;
/// Most captures in a visit's evidence.
pub const MAX_EVIDENCE: usize = 1_000;
/// Most characters in a string of a record, including a kept photo's reason.
pub const MAX_TEXT_CHARS: usize = 500;
/// A scan may hold a statement a device signed, so it is longer than other text and
/// counted in bytes.
pub const MAX_SCAN_BYTES: usize = 4096;
/// Most digits of a reading before the dot.
pub const MAX_READING_INTEGER_DIGITS: usize = 12;
/// Most digits of a reading after the dot.
pub const MAX_READING_FRACTION_DIGITS: usize = 3;
/// Most characters in a register's name.
pub const MAX_REGISTER_CHARS: usize = 20;

/// Most characters in a job's reference, an asset identifier or a customer's name.
pub const MAX_REFERENCE_CHARS: usize = 200;
/// Most asset identifiers of one job.
pub const MAX_ASSETS: usize = 20;
/// Most characters in a street or a town.
pub const MAX_STREET_CHARS: usize = 120;
/// Most characters in a house number or its addition.
pub const MAX_HOUSE_NUMBER_CHARS: usize = 20;
/// Most faults reported for one document or one row; the rest is not listed.
pub const MAX_FAULTS: usize = 50;
/// Most characters of a cell's value shown with a fault.
pub const MAX_FAULT_VALUE_CHARS: usize = 60;
/// Most rows of a spreadsheet, the header included.
pub const MAX_SHEET_ROWS: usize = 20_000;
/// Most columns of a spreadsheet.
pub const MAX_SHEET_COLUMNS: usize = 60;
/// Most characters in a cell of a spreadsheet.
pub const MAX_CELL_CHARS: usize = 500;
/// Most bytes of an uploaded spreadsheet.
pub const MAX_UPLOAD_BYTES: usize = 20 * 1024 * 1024;
/// Most bytes a compressed spreadsheet may expand to.
pub const MAX_DECOMPRESSED_BYTES: u64 = 200 * 1024 * 1024;
/// Most bytes of a request that carries job documents.
pub const MAX_REQUEST_BYTES: usize = 5 * 1024 * 1024;
/// Most job documents in one request.
pub const MAX_DOCUMENTS: usize = 1_000;
/// The entries of a page when none is asked for.
pub const PAGE_DEFAULT: usize = 100;
/// Most entries of a page.
pub const PAGE_MAX: usize = 500;
/// Most rows listed in the result of an arrival; the rest is counted only.
pub const MAX_RESULT_ROWS: usize = 500;
/// Most working days a framework gives a firm to answer.
pub const MAX_ANSWER_WORKING_DAYS: u8 = 30;

/// Most bytes of an uploaded photo.
pub const MAX_PHOTO_BYTES: usize = 6 * 1024 * 1024;
/// Most photo uploads of one visit, retakes included.
pub const MAX_PHOTOS_PER_VISIT: usize = 40;
/// Most characters in the note of a visit's outcome.
pub const MAX_NOTE_CHARS: usize = 500;
/// Most characters in the note of a kept photo.
pub const MAX_KEEP_NOTE_CHARS: usize = 200;
/// Most jobs in one assignment.
pub const MAX_ASSIGN_JOBS: usize = 500;
/// Most subscriptions.
pub const MAX_SUBSCRIPTIONS: usize = 20;
/// Most filters of one subscription.
pub const MAX_FILTERS: usize = 10;
/// Most bytes of one subscription's filters, written as JSON.
pub const MAX_FILTER_BYTES: usize = 4096;
/// Most characters in a subscription's address.
pub const MAX_URL_CHARS: usize = 2000;
/// Most characters in a subscription's name.
pub const MAX_NAME_CHARS: usize = 100;
/// Most events one replay enqueues.
pub const MAX_REPLAY_EVENTS: usize = 10_000;
/// Most requests for another day one job's household may make in a Berlin day.
pub const MAX_DAY_REQUESTS: usize = 5;
/// Most days one request for another day names.
pub const MAX_REQUESTED_DAYS: usize = 3;
/// Most characters in the id of a firm's person.
pub const MAX_PERSON_ID_CHARS: usize = 40;

/// Most characters in the note of an objection, a line objection or an answer.
pub const MAX_OBJECTION_NOTE_CHARS: usize = 500;

/// Most jobs accepted in one request.
pub const MAX_ACCEPT_JOBS: usize = 500;
/// Most characters in the coordinator's answer to a line objection.
pub const MAX_ANSWER_CHARS: usize = 500;
/// Most line objections of one firm on one statement.
pub const MAX_LINE_OBJECTIONS: usize = 20;
/// Most bundle exports at a time of one credential, and of one credential kind.
pub const MAX_EXPORTS_PER_CREDENTIAL: usize = 2;
/// Most bundle exports at a time overall: two per credential kind that exports.
pub const MAX_EXPORTS: usize = 4;

/// A limit that has a code of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Limit {
    /// [`MAX_FILE_BYTES`].
    FileSize,
    /// [`MAX_FILES`].
    Files,
    /// [`MAX_STEPS`].
    Steps,
    /// [`MAX_CAPTURES`].
    Captures,
    /// [`MAX_OPTIONS`].
    Options,
    /// [`MAX_LABEL_CHARS`].
    Label,
    /// [`MAX_RECORDS`].
    Records,
    /// [`MAX_REGISTERS`].
    Registers,
    /// [`MAX_EVIDENCE`].
    Evidence,
    /// [`MAX_TEXT_CHARS`].
    Text,
    /// [`MAX_PHOTO_BYTES`].
    PhotoBytes,
    /// [`MAX_EDGE`](crate::photo::MAX_EDGE).
    PhotoSide,
    /// [`MAX_PHOTOS_PER_VISIT`].
    PhotosPerVisit,
    /// [`MAX_NOTE_CHARS`].
    Note,
    /// [`MAX_KEEP_NOTE_CHARS`].
    KeepNote,
    /// [`MAX_ASSIGN_JOBS`].
    AssignJobs,
    /// [`MAX_SUBSCRIPTIONS`].
    Subscriptions,
    /// [`MAX_FILTERS`].
    Filters,
    /// [`MAX_FILTER_BYTES`].
    FilterBytes,
    /// [`MAX_URL_CHARS`].
    Url,
    /// [`MAX_NAME_CHARS`].
    Name,
    /// [`MAX_REPLAY_EVENTS`].
    ReplayEvents,
    /// [`MAX_DAY_REQUESTS`].
    DayRequests,
}

impl Limit {
    /// Every limit, in the order of the documentation.
    pub const ALL: [Self; 23] = [
        Self::FileSize,
        Self::Files,
        Self::Steps,
        Self::Captures,
        Self::Options,
        Self::Label,
        Self::Records,
        Self::Registers,
        Self::Evidence,
        Self::Text,
        Self::PhotoBytes,
        Self::PhotoSide,
        Self::PhotosPerVisit,
        Self::Note,
        Self::KeepNote,
        Self::AssignJobs,
        Self::Subscriptions,
        Self::Filters,
        Self::FilterBytes,
        Self::Url,
        Self::Name,
        Self::ReplayEvents,
        Self::DayRequests,
    ];

    /// The stable code.
    pub const fn code(self) -> &'static str {
        match self {
            Self::FileSize => "limit-file-size",
            Self::Files => "limit-files",
            Self::Steps => "limit-steps",
            Self::Captures => "limit-captures",
            Self::Options => "limit-options",
            Self::Label => "limit-label",
            Self::Records => "limit-records",
            Self::Registers => "limit-registers",
            Self::Evidence => "limit-evidence",
            Self::Text => "limit-text",
            Self::PhotoBytes => "limit-photo-bytes",
            Self::PhotoSide => "limit-photo-side",
            Self::PhotosPerVisit => "limit-photos-per-visit",
            Self::Note => "limit-note",
            Self::KeepNote => "limit-keep-note",
            Self::AssignJobs => "limit-assign-jobs",
            Self::Subscriptions => "limit-subscriptions",
            Self::Filters => "limit-filters",
            Self::FilterBytes => "limit-filter-bytes",
            Self::Url => "limit-url",
            Self::Name => "limit-name",
            Self::ReplayEvents => "limit-replay-events",
            Self::DayRequests => "limit-day-requests",
        }
    }

    /// The largest value still accepted.
    pub const fn max(self) -> usize {
        match self {
            Self::FileSize => MAX_FILE_BYTES,
            Self::Files => MAX_FILES,
            Self::Steps => MAX_STEPS,
            Self::Captures => MAX_CAPTURES,
            Self::Options => MAX_OPTIONS,
            Self::Label => MAX_LABEL_CHARS,
            Self::Records => MAX_RECORDS,
            Self::Registers => MAX_REGISTERS,
            Self::Evidence => MAX_EVIDENCE,
            Self::Text => MAX_TEXT_CHARS,
            Self::PhotoBytes => MAX_PHOTO_BYTES,
            Self::PhotoSide => crate::photo::MAX_EDGE as usize,
            Self::PhotosPerVisit => MAX_PHOTOS_PER_VISIT,
            Self::Note => MAX_NOTE_CHARS,
            Self::KeepNote => MAX_KEEP_NOTE_CHARS,
            Self::AssignJobs => MAX_ASSIGN_JOBS,
            Self::Subscriptions => MAX_SUBSCRIPTIONS,
            Self::Filters => MAX_FILTERS,
            Self::FilterBytes => MAX_FILTER_BYTES,
            Self::Url => MAX_URL_CHARS,
            Self::Name => MAX_NAME_CHARS,
            Self::ReplayEvents => MAX_REPLAY_EVENTS,
            Self::DayRequests => MAX_DAY_REQUESTS,
        }
    }
}

/// Whether `s` has more than `max` characters, without counting past the limit.
pub(crate) fn exceeds_chars(s: &str, max: usize) -> bool {
    s.len() > max && s.chars().nth(max).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_unique_and_values_are_the_stated_ones() {
        let mut codes: Vec<&str> = Limit::ALL.iter().map(|l| l.code()).collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), Limit::ALL.len());
        assert_eq!(Limit::FileSize.max(), 262_144);
        assert_eq!(Limit::Files.max(), 200);
        assert_eq!(Limit::Steps.max(), 50);
        assert_eq!(Limit::Captures.max(), 20);
        assert_eq!(Limit::Options.max(), 20);
        assert_eq!(Limit::Label.max(), 200);
        assert_eq!(Limit::Records.max(), 1_000);
        assert_eq!(Limit::Registers.max(), 16);
        assert_eq!(Limit::Evidence.max(), 1_000);
        assert_eq!(Limit::Text.max(), 500);
        assert_eq!(Limit::PhotoBytes.max(), 6_291_456);
        assert_eq!(Limit::PhotoSide.max(), 4_096);
        assert_eq!(Limit::PhotosPerVisit.max(), 40);
        assert_eq!(Limit::Note.max(), 500);
        assert_eq!(Limit::KeepNote.max(), 200);
        assert_eq!(Limit::AssignJobs.max(), 500);
        assert_eq!(Limit::Subscriptions.max(), 20);
        assert_eq!(Limit::Filters.max(), 10);
        assert_eq!(Limit::Url.max(), 2_000);
        assert_eq!(Limit::Name.max(), 100);
        assert_eq!(Limit::ReplayEvents.max(), 10_000);
        assert_eq!(Limit::DayRequests.max(), 5);
    }

    #[test]
    fn characters_are_counted_not_bytes() {
        assert!(!exceeds_chars(&"ä".repeat(200), 200));
        assert!(exceeds_chars(&"ä".repeat(201), 200));
        assert!(!exceeds_chars("", 0));
    }
}
