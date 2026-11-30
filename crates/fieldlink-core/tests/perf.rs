//! The performance budgets of the domain crate, in release mode (`just perf`).
#![allow(
    clippy::disallowed_methods,
    reason = "a budget is measured in wall time"
)]

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use fieldlink_core::date::Date;
use fieldlink_core::framework::{FrameworkTerms, Price};
use fieldlink_core::ids::Id;
use fieldlink_core::keys::{Keys, Signing};
use fieldlink_core::owed::{Cause, OwedItem};
use fieldlink_core::settle::{SettleInput, settle};
use fieldlink_core::visit::Party;
use fieldlink_core::week::Week;

fn id(text: &str) -> Id {
    Id::parse(text).unwrap()
}

#[test]
#[cfg_attr(debug_assertions, ignore = "the budget holds for a release build")]
fn settle_prices_50000_items_within_a_second() {
    let mut prices = BTreeMap::new();
    let mut items = BTreeMap::new();
    items.insert(id("done"), Price::parse("38.50").unwrap());
    items.insert(id("wasted-trip"), Price::parse("12.00").unwrap());
    prices.insert(id("zaehlerwechsel"), items);
    let terms = FrameworkTerms {
        version: "sha256:f".to_owned(),
        firm: id("elektro-meier"),
        prices,
        paid_failed_visits: vec![Party::Customer],
        acceptance_working_days: 10,
        review_working_days: 4,
        payment_days: 14,
        sample_percent: 0,
    };
    let day = Date::parse("2026-12-08").unwrap();
    let input = SettleInput {
        firm: id("elektro-meier"),
        week: Week::of(day),
        items: (0..50_000)
            .map(|n| {
                let item = OwedItem {
                    key: format!("job:{n:08}:accepted"),
                    job_id: format!("{n:08}"),
                    visit_id: None,
                    reference: format!("PM-{n:06}"),
                    job_type: id("zaehlerwechsel"),
                    job_type_label: "Zählerwechsel Strom".to_owned(),
                    item: id(if n % 10 == 0 { "wasted-trip" } else { "done" }),
                    cause: Cause::Accepted { on: day },
                    framework_version: "sha256:f".to_owned(),
                    catalog_version: "sha256:c".to_owned(),
                };
                (item, None)
            })
            .collect(),
        terms: [("sha256:f".to_owned(), terms)].into_iter().collect(),
    };
    let started = Instant::now();
    let statement = settle(&input).unwrap();
    let took = started.elapsed();
    println!("settle of 50,000 items: {took:?} (budget 1 s)");
    assert_eq!(statement.count, 50_000);
    assert!(took <= Duration::from_secs(1), "{took:?}");
}

#[test]
#[cfg_attr(debug_assertions, ignore = "the budget holds for a release build")]
fn a_bundle_of_20_mb_verifies_within_300_ms() {
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    let photos: Vec<Vec<u8>> = (0..10)
        .map(|_| {
            (0..2 * 1024 * 1024)
                .map(|_| {
                    state ^= state << 13;
                    state ^= state >> 7;
                    state ^= state << 17;
                    state.to_le_bytes()[0]
                })
                .collect()
        })
        .collect();
    let bundle = fieldlink_core::demo::bundle(&photos, &Signing::development(), false);
    let started = Instant::now();
    let verdict = fieldlink_core::bundle::verify(&bundle, &Keys::none());
    let took = started.elapsed();
    println!(
        "verify of {} kB: {took:?} (budget 300 ms)",
        bundle.len() / 1024
    );
    assert!(verdict.valid);
    assert!(took <= Duration::from_millis(300), "{took:?}");
}
