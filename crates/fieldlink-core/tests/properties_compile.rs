//! Properties of the compiler: any text ends in a catalogue or in errors, never a panic.

mod common;

use common::{CATALOG, COMPLETENESS, ELIGIBILITY, JOB, JOB_PATH, files};
use fieldlink_core::{Catalog, CompileError, compile, golden};
use proptest::prelude::*;

/// Whatever the outcome, it is well-formed.
fn check(result: &Result<Catalog, Vec<CompileError>>) -> Result<(), TestCaseError> {
    match result {
        Ok(catalog) => {
            prop_assert!(catalog.version().as_str().starts_with("sha256:"));
            // Running the tests of a mutated catalogue must end as well.
            let _ = golden::run(catalog);
        }
        Err(errors) => {
            prop_assert!(!errors.is_empty());
            for e in errors {
                prop_assert!(e.line >= 1 && e.column >= 1);
                prop_assert!(!e.sentence.is_empty() && !e.code.as_str().is_empty());
            }
            let places: Vec<_> = errors.iter().map(|e| (&e.file, e.line, e.column)).collect();
            let mut sorted = places.clone();
            sorted.sort();
            prop_assert_eq!(places, sorted);
        }
    }
    Ok(())
}

/// Fragments that keep a mutation close to the format, where the compiler has most
/// to decide.
fn fragment() -> impl Strategy<Value = String> {
    prop_oneof![
        "(?s).{0,24}",
        Just("[[step]]\n".to_owned()),
        Just("[[step.capture]]\n".to_owned()),
        Just("[[requires.firm]]\n".to_owned()),
        Just("[test.x]\n".to_owned()),
        Just("kind = \"photo\"\n".to_owned()),
        Just("id = \"old-serial\"\n".to_owned()),
        Just("checks = [\"sharp\", \"sharp\"]\n".to_owned()),
        Just("fills = \"old.serial\"\n".to_owned()),
        Just("attempts = 0\n".to_owned()),
        Just("[check.sharp]\nthreshold = 0\n".to_owned()),
        Just("options = []\n".to_owned()),
        Just("on = 2027-02-30\n".to_owned()),
        Just("\"".to_owned()),
        Just("= ".to_owned()),
        Just("\n".to_owned()),
        Just("[".to_owned()),
        Just("{".to_owned()),
        Just("#".to_owned()),
    ]
}

/// `text` with `remove` characters at a random place replaced by `insert`.
fn mutate(text: &str, at: prop::sample::Index, remove: usize, insert: &str) -> String {
    let boundaries: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
    let start = at.index(boundaries.len());
    let from = boundaries[start];
    let to = boundaries
        .get(start + remove)
        .copied()
        .unwrap_or(text.len());
    format!("{}{insert}{}", &text[..from], &text[to..])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(common::cases()))]

    #[test]
    fn attempts_and_threshold_are_read_back_or_refused_by_their_range(
        attempts in 0_u32..40,
        threshold in prop_oneof![0_u32..300, 99_900_u32..100_200, any::<u32>()],
    ) {
        let job = JOB.replace("attempts  = 2", &format!("attempts  = {attempts}"));
        let catalog = CATALOG.replace("threshold = 100", &format!("threshold = {threshold}"));
        prop_assert!(job != JOB || attempts == 2);
        let result = compile(&files(&[("catalog.toml", &catalog), (JOB_PATH, &job)]));
        let attempts_ok = (1..=9).contains(&attempts);
        let threshold_ok = (1..=100_000).contains(&threshold);
        match result {
            Ok(compiled) => {
                prop_assert!(attempts_ok && threshold_ok);
                prop_assert_eq!(compiled.sharp_threshold(), threshold);
                let job = compiled.jobs().values().next().unwrap();
                prop_assert_eq!(u32::from(job.attempts), attempts);
            }
            Err(errors) => {
                let wrong = usize::from(!attempts_ok) + usize::from(!threshold_ok);
                prop_assert_eq!(errors.len(), wrong);
                prop_assert!(errors.iter().all(|e| e.code.as_str() == "invalid-value"));
            }
        }
    }

    #[test]
    fn arbitrary_text_ends_in_a_catalogue_or_in_errors(
        catalog in "(?s).{0,200}",
        job in "(?s).{0,200}",
        tests in "(?s).{0,200}",
        path in "[a-z./]{0,12}",
    ) {
        check(&compile(&files(&[
            ("catalog.toml", &catalog),
            ("jobs/j.toml", &job),
            ("tests/t.toml", &tests),
            (&path, &job),
        ])))?;
    }

    #[test]
    fn a_mutated_sample_ends_in_a_catalogue_or_in_errors(
        which in 0_usize..4,
        at in any::<prop::sample::Index>(),
        remove in 0_usize..40,
        insert in fragment(),
    ) {
        let mut texts = [CATALOG, JOB, ELIGIBILITY, COMPLETENESS].map(str::to_owned);
        texts[which] = mutate(&texts[which], at, remove, &insert);
        check(&compile(&files(&[
            ("catalog.toml", &texts[0]),
            (JOB_PATH, &texts[1]),
            ("tests/eligibility.toml", &texts[2]),
            ("tests/completeness.toml", &texts[3]),
        ])))?;
    }

    #[test]
    fn compiling_twice_gives_the_same_outcome(
        at in any::<prop::sample::Index>(),
        remove in 0_usize..10,
        insert in fragment(),
    ) {
        let job = mutate(JOB, at, remove, &insert);
        let list = files(&[("catalog.toml", CATALOG), (JOB_PATH, &job)]);
        prop_assert_eq!(compile(&list), compile(&list));
    }
}
