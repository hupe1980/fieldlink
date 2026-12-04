//! `fieldlink`: check a catalogue and ask its two questions from the terminal.

mod posting;
mod read;
mod record;
mod server;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use fieldlink_core::explain::{self, Input};
use fieldlink_core::golden::{self, Ask, GoldenFailure, Outcome};
use fieldlink_core::{
    Catalog, CompileCode, CompileError, Date, Evidence, Id, JobFacts, Limit, Parties, Refusal,
    RefusalCode, Requirement, compile, complete, eligible,
};
use serde::Serialize;

use read::ReadError;

/// What a command's help says after its options. The status is part of the answer,
/// so a script need not read the output.
const EXIT_CHECK: &str = "Exit status:
  0  the catalogue compiles and every golden test passes
  1  the catalogue has errors, or a golden test fails; each is printed
  2  the directory could not be read, or the command was used wrongly";

const EXIT_SHOW: &str = "Exit status:
  0  the job type was printed
  1  the catalogue has errors; each is printed
  2  the job type does not exist, the directory could not be read, or the command was used wrongly";

const EXIT_ELIGIBLE: &str = "Exit status:
  0  yes
  1  no; the reasons are printed
  2  no answer: the catalogue has errors, an input was refused or could not be read, or the command was used wrongly";

const EXIT_COMPLETE: &str = "Exit status:
  0  complete
  1  not complete; the unmet items are printed
  2  no answer: the catalogue has errors, an input was refused or could not be read, or the command was used wrongly";

const EXIT_IMPORT: &str = "Exit status:
  0  every row is ready, or was imported
  1  a row needs attention, or the service refused the list; each reason is printed
  2  the file or the service could not be read, or the command was used wrongly";

const EXIT_WHY: &str = "Exit status:
  0  a firm has the job and may do it on its due day
  1  no firm has it, or the firm may not; the reasons are printed
  2  no answer: the job does not exist, the service could not be reached, or the command was used wrongly";

const EXIT_RESULT: &str = "Exit status:
  0  the result document is printed
  1  the job has no result yet, or the service refused; the reason is printed
  2  no answer: the job does not exist, the service could not be reached, or the command was used wrongly";

const EXIT_VERIFY: &str = "Exit status:
  0  the bundle is valid (with --require-published: and signed by a published key)
  1  the bundle is invalid, too large or unreadable";

const EXIT_EXPORT: &str = "Exit status:
  0  the bundle was written
  1  the job has no record, the service refused, or the file exists";

const EXIT_KEYGEN: &str = "Exit status:
  0  the key file was written
  1  the file exists or cannot be written";

const EXIT_PLAY: &str = "Exit status:
  0  the state is reached
  1  the service refused a step
  2  the service is not in development mode";

const EXIT_ANY: &str = "Exit status:
  0  yes, or the command succeeded
  1  no, or the catalogue has errors or a failing golden test
  2  no answer: an input was refused or could not be read, or the command was used wrongly";

#[derive(Parser)]
#[command(
    name = "fieldlink",
    version,
    about = "Field service: a tested catalogue of job types and two decisions that say why",
    after_help = EXIT_ANY
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Einen Empfängerabgleich mit lokalen Beispieldaten ausführen.
    Posting {
        #[command(subcommand)]
        command: posting::PostingCommand,
    },
    /// Work with a catalogue directory.
    #[command(after_help = EXIT_ANY)]
    Catalog {
        #[command(subcommand)]
        command: CatalogCommand,
    },
    /// Work with the jobs of a running service.
    #[command(after_help = EXIT_ANY)]
    Job {
        #[command(subcommand)]
        command: JobCommand,
    },
    /// Verify, export and sign records.
    Record {
        #[command(subcommand)]
        command: RecordCommand,
    },
    /// Play the road of a service in development mode until a state.
    #[command(after_help = EXIT_PLAY)]
    Play {
        /// taken, submitted, accepted or sealed.
        #[arg(long, value_parser = ["taken", "submitted", "accepted", "sealed"])]
        until: String,
        /// The service's address with scheme and port, as `just dev` prints it.
        #[arg(long)]
        server: String,
        /// Print the report as one JSON document.
        #[arg(long)]
        json: bool,
    },
    /// Ask whether a firm, and optionally a person, may do a job on a day.
    #[command(after_help = EXIT_ELIGIBLE)]
    Eligible {
        /// The catalogue directory (contains catalog.toml).
        dir: PathBuf,
        /// The job type's id.
        #[arg(long)]
        job: String,
        /// A JSON file with the firm, optionally a person, and their Nachweise.
        #[arg(long)]
        parties: PathBuf,
        /// The day asked about, YYYY-MM-DD.
        #[arg(long)]
        on: String,
        /// Ask about the person in the parties file as well.
        #[arg(long)]
        person: bool,
        /// Print the answer as one JSON document.
        #[arg(long)]
        json: bool,
    },
    /// Ask whether a visit's evidence is complete.
    #[command(after_help = EXIT_COMPLETE)]
    Complete {
        /// The catalogue directory (contains catalog.toml).
        dir: PathBuf,
        /// The job type's id.
        #[arg(long)]
        job: String,
        /// A JSON file with the job's facts.
        #[arg(long)]
        facts: PathBuf,
        /// A JSON file with the visit's evidence.
        #[arg(long)]
        evidence: PathBuf,
        /// Print the answer as one JSON document.
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
enum RecordCommand {
    /// Verify a bundle offline: archive, digests, signature and key.
    #[command(after_help = EXIT_VERIFY)]
    Verify {
        /// The bundle, a ZIP of at most 64 MB.
        file: PathBuf,
        /// The published keys: a file, or the keys document, fingerprint or public key
        /// itself.
        #[arg(long)]
        keys: Option<String>,
        /// Print the verdict as one JSON document.
        #[arg(long)]
        json: bool,
        /// Exit 1 unless the key is one of the published keys given.
        #[arg(long)]
        require_published: bool,
    },
    /// Download a job's bundle from a running service.
    #[command(after_help = EXIT_EXPORT)]
    Export {
        /// The job's reference, as the client states it.
        reference: Option<String>,
        /// The most recently submitted job instead.
        #[arg(long)]
        last: bool,
        /// The service's address with scheme and port.
        #[arg(long)]
        server: String,
        /// The environment variable that holds a coordinator's or system's token.
        #[arg(long, default_value = "FIELDLINK_TOKEN")]
        token_env: String,
        /// The file to write; an existing file is never overwritten.
        #[arg(long)]
        out: PathBuf,
    },
    /// Make a new signing key file with mode 0600.
    #[command(after_help = EXIT_KEYGEN)]
    Keygen {
        /// The file to write; an existing file is never overwritten.
        #[arg(long)]
        out: PathBuf,
    },
}

#[derive(Subcommand)]
enum CatalogCommand {
    /// Compile a catalogue and run its golden tests.
    #[command(after_help = EXIT_CHECK)]
    Check {
        /// The catalogue directory (contains catalog.toml).
        dir: PathBuf,
    },
    /// Print a job type as its requirements and steps.
    #[command(after_help = EXIT_SHOW)]
    Show {
        /// The catalogue directory (contains catalog.toml).
        dir: PathBuf,
        /// The job type's id.
        job: String,
    },
}

#[derive(Subcommand)]
enum JobCommand {
    /// Send a spreadsheet to a running service: check it, or import it.
    #[command(after_help = EXIT_IMPORT)]
    Import {
        /// The list: CSV as Excel writes it, or XLSX.
        file: PathBuf,
        /// The service's address with scheme and port, as `just dev` prints it.
        #[arg(long)]
        server: String,
        /// The environment variable that holds the coordinator's token; without it
        /// a service in development mode is asked for one.
        #[arg(long)]
        token_env: Option<String>,
        /// Check only; nothing is stored.
        #[arg(long)]
        dry_run: bool,
    },
    /// Ask a running service which firm has a job and whether it may do it.
    #[command(after_help = EXIT_WHY)]
    Why {
        /// The job's reference, as the client states it.
        reference: String,
        /// The service's address with scheme and port, as `just dev` prints it.
        #[arg(long)]
        server: String,
        /// The environment variable that holds a token; without it a service in
        /// development mode is asked for one.
        #[arg(long)]
        token_env: Option<String>,
    },
    /// Print the result document of a submitted or failed job, as the service stored it.
    #[command(after_help = EXIT_RESULT)]
    Result {
        /// Fetch the immutable result of this visit, including after rework.
        #[arg(long)]
        visit: Option<String>,
        /// The job's reference, as the client states it.
        reference: String,
        /// The service's address with scheme and port, as `just dev` prints it.
        #[arg(long)]
        server: String,
        /// The environment variable that holds the coordinator's or the system's
        /// token; without it a service in development mode is asked for one.
        #[arg(long)]
        token_env: Option<String>,
    },
}

/// Why a command has no answer.
enum Stop {
    Errors(Vec<CompileError>),
    Refused(Refusal),
    Golden(Vec<GoldenFailure>),
}

impl From<Refusal> for Stop {
    fn from(refusal: Refusal) -> Self {
        Self::Refused(refusal)
    }
}

/// The exit status of a question: 0 yes, 1 no, 2 no answer.
fn verdict(result: Result<bool, Stop>, json: bool) -> ExitCode {
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(stop) => {
            report(&stop, json);
            ExitCode::from(2)
        }
    }
}

fn main() -> ExitCode {
    // ureq is built without a provider: one, aws-lc-rs, for the process.
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    match Cli::parse().command {
        Command::Posting { command } => command.run(),
        Command::Catalog { command } => {
            let result = match command {
                CatalogCommand::Check { dir } => check(&dir),
                CatalogCommand::Show { dir, job } => show(&dir, &job),
            };
            match result {
                Ok(()) => ExitCode::SUCCESS,
                Err(stop) => {
                    report(&stop, false);
                    // The catalogue's own faults are 1; a command that could not run is 2.
                    ExitCode::from(if matches!(stop, Stop::Refused(_)) {
                        2
                    } else {
                        1
                    })
                }
            }
        }
        Command::Record { command } => match command {
            RecordCommand::Verify {
                file,
                keys,
                json,
                require_published,
            } => record::verify(&file, keys.as_deref(), json, require_published),
            RecordCommand::Export {
                reference,
                last,
                server,
                token_env,
                out,
            } => record::export(reference.as_deref(), last, &server, &token_env, &out),
            RecordCommand::Keygen { out } => record::keygen(&out),
        },
        Command::Play {
            until,
            server,
            json,
        } => record::play(&until, &server, json),
        Command::Job { command } => match command {
            JobCommand::Import {
                file,
                server,
                token_env,
                dry_run,
            } => server::import(&file, &server, token_env.as_deref(), dry_run),
            JobCommand::Why {
                reference,
                server,
                token_env,
            } => server::why(&reference, &server, token_env.as_deref()),
            JobCommand::Result {
                reference,
                visit,
                server,
                token_env,
            } => server::result(&reference, visit.as_deref(), &server, token_env.as_deref()),
        },
        Command::Eligible {
            dir,
            job,
            parties,
            on,
            person,
            json,
        } => verdict(ask_eligible(&dir, &job, &parties, &on, person, json), json),
        Command::Complete {
            dir,
            job,
            facts,
            evidence,
            json,
        } => verdict(ask_complete(&dir, &job, &facts, &evidence, json), json),
    }
}

fn quoted(text: &str) -> String {
    format!("\u{201A}{text}\u{2018}")
}

fn print_json(value: &impl Serialize) {
    // Serialising these types cannot fail: every map key is a string.
    println!("{}", serde_json::to_string(value).unwrap_or_default());
}

/// Prints why a command stopped: as the JSON of the answers' contract when JSON was
/// asked for and the stop has that form, as sentences on standard error otherwise.
fn report(stop: &Stop, json: bool) {
    #[derive(Serialize)]
    struct Errors<'a> {
        errors: &'a [CompileError],
    }
    #[derive(Serialize)]
    struct Refused<'a> {
        refused: &'a Refusal,
    }
    match stop {
        Stop::Errors(errors) if json => print_json(&Errors { errors }),
        Stop::Refused(refused) if json => print_json(&Refused { refused }),
        Stop::Errors(errors) => {
            for e in errors {
                eprintln!(
                    "{}:{}:{}: {} [{}]",
                    e.file,
                    e.line,
                    e.column,
                    e.sentence,
                    e.code.as_str()
                );
            }
        }
        Stop::Refused(refusal) => eprintln!("{} [{}]", refusal.sentence, refusal.code.as_str()),
        Stop::Golden(failures) => {
            for failure in failures {
                eprintln!("Test {} weicht ab.", quoted(&failure.name));
                match &failure.expected {
                    Ok(expected) => eprintln!("erwartet: {}", outcome(failure.ask, expected)),
                    Err(code) => eprintln!("erwartet: abgelehnt [{}]", code.as_str()),
                }
                match &failure.actual {
                    Ok(actual) => eprintln!("tatsächlich: {}", outcome(failure.ask, actual)),
                    Err(refusal) => eprintln!(
                        "tatsächlich: abgelehnt\n  {} [{}]",
                        refusal.sentence,
                        refusal.code.as_str()
                    ),
                }
            }
        }
    }
}

/// What could not be read, as a refusal that names the path.
fn unreadable(error: ReadError) -> Refusal {
    let (path, code, sentence) = match error {
        ReadError::NotADirectory(path) => (
            path,
            RefusalCode::Unreadable,
            "Das ist kein lesbares Verzeichnis.".to_owned(),
        ),
        ReadError::LinkLeavesDirectory(path) => (
            path,
            RefusalCode::Unreadable,
            "Die Verknüpfung führt aus dem Katalogverzeichnis hinaus oder ins Leere.".to_owned(),
        ),
        ReadError::TooLarge(path) => (
            path,
            RefusalCode::Limit(Limit::FileSize),
            explain::limit(Limit::FileSize),
        ),
        ReadError::NotText(path) => (
            path,
            RefusalCode::Unreadable,
            "Die Datei ist kein UTF-8-Text.".to_owned(),
        ),
        ReadError::Unreadable(path) => (
            path,
            RefusalCode::Unreadable,
            "Die Datei ist nicht lesbar.".to_owned(),
        ),
    };
    Refusal {
        code,
        sentence: format!("{path}: {sentence}"),
    }
}

/// An expected or actual answer of a golden test: the verdict, then its lists.
fn outcome(ask: Ask, outcome: &Outcome) -> String {
    let mut out = match (ask, outcome.positive) {
        (Ask::Eligible, true) => "ja",
        (Ask::Eligible, false) => "nein",
        (Ask::Complete, true) => "fertig",
        (Ask::Complete, false) => "nicht fertig",
    }
    .to_owned();
    for line in &outcome.because {
        out.push_str("\n  ");
        out.push_str(line);
    }
    for mark in &outcome.marks {
        out.push_str("\n  Hinweis: ");
        out.push_str(mark);
    }
    if let Some(from) = outcome.from {
        out.push_str("\n  frühestens ab ");
        out.push_str(&from.german());
    }
    out
}

fn load(dir: &Path) -> Result<Catalog, Stop> {
    let files = read::catalogue(dir).map_err(|error| match error {
        // An oversized file of the catalogue is the compile error it would be if read.
        ReadError::TooLarge(file) => Stop::Errors(vec![CompileError {
            file,
            line: 1,
            column: 1,
            code: CompileCode::Limit(Limit::FileSize),
            sentence: explain::limit(Limit::FileSize),
        }]),
        other => Stop::Refused(unreadable(other)),
    })?;
    compile(&files).map_err(Stop::Errors)
}

fn record(path: &Path) -> Result<String, Refusal> {
    read::record(path).map_err(unreadable)
}

fn job_id(job: &str) -> Result<Id, Refusal> {
    Id::parse(job).map_err(|_| Refusal::unknown_job(job))
}

fn plural<'a>(n: usize, one: &'a str, many: &'a str) -> &'a str {
    if n == 1 { one } else { many }
}

fn check(dir: &Path) -> Result<(), Stop> {
    let catalog = load(dir)?;
    let passed = golden::run(&catalog).map_err(Stop::Golden)?;
    let jobs = catalog.jobs().len();
    println!(
        "Katalog {} {}: {jobs} {}, {passed} {} bestanden.",
        quoted(catalog.name()),
        catalog.version().short(),
        plural(jobs, "Auftragstyp", "Auftragstypen"),
        plural(passed, "Test", "Tests"),
    );
    Ok(())
}

fn show(dir: &Path, job: &str) -> Result<(), Stop> {
    let catalog = load(dir)?;
    let id = job_id(job)?;
    let job_type = catalog.job(&id).ok_or_else(|| Refusal::unknown_job(job))?;
    let requirements = |heading: &str, list: &[Requirement]| {
        println!("{heading}");
        if list.is_empty() {
            println!("  - nichts");
        }
        for requirement in list {
            let label = catalog
                .nachweis_kinds()
                .get(&requirement.nachweis)
                .map_or(requirement.nachweis.as_str(), |kind| kind.label.as_str());
            match &requirement.scope {
                Some(scope) => println!("  - {label} · {scope}"),
                None => println!("  - {label}"),
            }
        }
    };
    println!("{}", job_type.name);
    requirements("Die Firma braucht:", &job_type.requires_firm);
    requirements("Der Monteur braucht:", &job_type.requires_person);
    for (number, step) in job_type.steps.iter().enumerate() {
        println!("{}. {}", number + 1, step.label);
        for capture in &step.captures {
            println!("   - {}", capture.label);
        }
    }
    Ok(())
}

fn ask_eligible(
    dir: &Path,
    job: &str,
    parties: &Path,
    on: &str,
    person: bool,
    json: bool,
) -> Result<bool, Stop> {
    let catalog = load(dir)?;
    let job = job_id(job)?;
    let on = Date::parse(on).map_err(|_| Refusal::unreadable(Input::Date))?;
    let parties = Parties::from_json(&record(parties)?)?;
    let answer = eligible(
        &catalog,
        &job,
        &parties.firm,
        parties.person_if(person)?,
        on,
    )?;
    if json {
        print_json(&answer);
    } else if answer.eligible {
        println!("Ja.");
    } else {
        println!("Nein:");
        for reason in &answer.reasons {
            println!("{}", reason.sentence);
        }
        if let Some(from) = answer.from {
            println!("Frühestens ab {}.", from.german());
        }
    }
    Ok(answer.eligible)
}

fn ask_complete(
    dir: &Path,
    job: &str,
    facts: &Path,
    evidence: &Path,
    json: bool,
) -> Result<bool, Stop> {
    let catalog = load(dir)?;
    let job = job_id(job)?;
    let facts = JobFacts::from_json(&record(facts)?)?;
    let evidence = Evidence::from_json(&record(evidence)?)?;
    let answer = complete(&catalog, &job, &facts, &evidence)?;
    if json {
        print_json(&answer);
    } else {
        println!(
            "{}",
            if answer.complete {
                "Fertig."
            } else {
                "Noch nicht fertig:"
            }
        );
        let marks = answer.marks.iter().map(|mark| &mark.sentence);
        for sentence in answer.items.iter().map(|item| &item.sentence).chain(marks) {
            println!("{sentence}");
        }
    }
    Ok(answer.complete)
}
