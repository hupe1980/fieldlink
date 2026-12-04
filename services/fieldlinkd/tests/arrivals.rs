//! Importing a spreadsheet: mapping, a check that stores nothing, the commit.
#![allow(
    clippy::too_many_lines,
    reason = "a test walks its road from start to end"
)]

mod common;

use std::fmt::Write as _;

use axum::body::Body;
use axum::http::Request;
use axum::http::StatusCode;
use common::{COORDINATOR, ctx, sample};
use serde_json::{Value, json};

fn rows(result: &Value) -> Vec<(u64, String, String, String)> {
    result["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            let fault = &row["faults"][0];
            (
                row["row"].as_u64().unwrap(),
                fault["header"].as_str().unwrap_or("").to_owned(),
                fault["value"].as_str().unwrap_or("").to_owned(),
                fault["sentence"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

#[tokio::test]
async fn the_sample_list_checks_the_same_as_csv_and_as_xlsx_and_stores_nothing() {
    let Some(ctx) = ctx().await else { return };
    let mut results = Vec::new();
    for file in ["liste.csv", "liste.xlsx"] {
        let upload = ctx.upload(file, &sample(file)).await;
        assert_eq!(upload.status, StatusCode::OK, "{}", upload.text());
        let view = upload.json();
        assert_eq!(view["rows"], 40);
        assert_eq!(view["file_name"], file);
        assert_eq!(view["job_type"], "zaehlerwechsel");
        assert_eq!(view["missing_required"], json!([]));
        assert_eq!(view["mapping_remembered"], false);
        // Every column is recognised without help.
        let mapping: Vec<&str> = (0..9)
            .map(|i| view["mapping"][i.to_string()].as_str().unwrap())
            .collect();
        assert_eq!(
            mapping,
            [
                "reference",
                "street",
                "house_number",
                "postcode",
                "town",
                "customer",
                "serial",
                "registers",
                "due"
            ]
        );
        assert_eq!(view["headers"][3]["header"], "PLZ");
        assert_eq!(
            view["headers"][1]["sample"],
            json!(["Hauptstraße", "Hauptstraße", "Hauptstraße"])
        );

        let id = view["id"].as_str().unwrap();
        let result = ctx
            .post(&format!("/api/v1/arrivals/{id}/check"), json!({}))
            .await;
        assert_eq!(result["dry_run"], true);
        assert_eq!(
            result["summary"],
            json!({ "ready": 37, "created": 0, "existing": 0, "conflict": 0, "refused": 3, "uncovered": 1 })
        );
        assert_eq!(
            rows(&result),
            [
                (
                    12,
                    "PLZ".to_owned(),
                    "4814".to_owned(),
                    "Die Postleitzahl hat fünf Ziffern.".to_owned()
                ),
                (
                    23,
                    "Fällig bis".to_owned(),
                    "31.02.2027".to_owned(),
                    "Das Fälligkeitsdatum ist kein Kalendertag.".to_owned()
                ),
                (
                    31,
                    "Auftragsnr.".to_owned(),
                    String::new(),
                    "Die Auftragsnummer fehlt.".to_owned()
                ),
            ],
            "{file}"
        );
        assert_eq!(result["rows"][0]["faults"][0]["column"], 3);
        assert_eq!(result["rows"][0]["faults"][0]["code"], "invalid-postcode");
        assert_eq!(
            result["uncovered"],
            json!([{ "postcode": "48231", "count": 1, "sentence": "Kein Rahmenvertrag deckt 48231 ab." }])
        );
        results.push(result["rows"].clone());
    }
    assert_eq!(results[0], results[1]);
    for table in ["job", "package", "event", "job_history", "mail"] {
        assert_eq!(ctx.count(table).await, 0, "{table}");
    }
    ctx.close().await;
}

fn summary(result: &Value) -> (u64, u64, u64, u64, u64, u64) {
    let n = |key: &str| result["summary"][key].as_u64().unwrap();
    (
        n("ready"),
        n("created"),
        n("existing"),
        n("conflict"),
        n("refused"),
        n("uncovered"),
    )
}

#[tokio::test]
async fn a_commit_creates_the_jobs_once_however_often_and_however_simultaneously() {
    let Some(ctx) = ctx().await else { return };
    let upload = ctx.upload("liste.csv", &sample("liste.csv")).await.json();
    let id = upload["id"].as_str().unwrap();
    let path = format!("/api/v1/arrivals/{id}/commit");
    // Two people press the button at once.
    let (a, b) = tokio::join!(ctx.post(&path, json!({})), ctx.post(&path, json!({})));
    for result in [&a, &b] {
        assert_eq!(summary(result), (0, 37, 0, 0, 3, 1));
        assert_eq!(result["dry_run"], false);
        assert_eq!(result["packages"].as_array().unwrap().len(), 1);
    }
    assert_eq!(ctx.count("job").await, 37);
    assert_eq!(ctx.count("package").await, 1);
    assert_eq!(ctx.count("event").await, 37);
    assert_eq!(ctx.count("job_history").await, 37);
    let covered: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM job WHERE firm = 'elektro-meier' AND package_id IS NOT NULL",
    )
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    assert_eq!(covered, 36);

    let package = &a["packages"][0];
    assert_eq!(
        (package["state"].as_str(), package["count"].as_u64()),
        (Some("proposed"), Some(36))
    );
    assert_eq!(package["firm_name"], "Elektro Meier GmbH");
    assert_eq!(
        package["postcodes"],
        json!(["48143", "48145", "48147", "48149", "48151"])
    );
    assert_eq!(package["streets"].as_array().unwrap().len(), 14);
    assert_eq!(
        package["streets"][0],
        json!({ "postcode": "48143", "street": "Am Markt", "count": 3 })
    );
    assert_eq!(
        (
            package["last_due"].as_str(),
            package["not_before"].is_null()
        ),
        (Some("2027-01-31"), true)
    );
    assert_eq!(
        package["prices"],
        json!([
            { "item": "done", "label": "je erledigtem Auftrag", "amount": "38.50" },
            { "item": "wasted-trip", "label": "je Fehlfahrt", "amount": "12.00" }
        ])
    );

    // The rows are gone; the arrival still says what it became.
    let stored: Option<Value> = sqlx::query_scalar("SELECT rows FROM arrival")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert!(stored.is_none());
    let view = ctx.get(&format!("/api/v1/arrivals/{id}")).await;
    assert_eq!(view["state"], "committed");
    assert_eq!(view["summary"]["created"], 37);
    assert_eq!(view["packages"][0]["id"], package["id"]);
    for action in ["check", "errors.csv"] {
        let method = if action == "check" { "POST" } else { "GET" };
        let (status, problem) = ctx
            .call(method, &format!("/api/v1/arrivals/{id}/{action}"), None)
            .await;
        assert_eq!(
            (status, problem["code"].as_str()),
            (StatusCode::CONFLICT, Some("wrong-state")),
            "{action}"
        );
    }

    // The same file again: everything is there already, nothing new.
    let again = ctx.upload("liste.csv", &sample("liste.csv")).await.json();
    let again_id = again["id"].as_str().unwrap();
    let check = ctx
        .post(&format!("/api/v1/arrivals/{again_id}/check"), json!({}))
        .await;
    assert_eq!(summary(&check), (0, 0, 37, 0, 3, 0));
    let commit = ctx
        .post(&format!("/api/v1/arrivals/{again_id}/commit"), json!({}))
        .await;
    assert_eq!(summary(&commit), (0, 0, 37, 0, 3, 0));
    assert_eq!(commit["packages"], json!([]));
    assert_eq!(ctx.count("job").await, 37);
    assert_eq!(ctx.count("package").await, 1);
    assert_eq!(ctx.count("event").await, 37);
    // And as a workbook it is still the same 37.
    let xlsx = ctx.import("liste.xlsx", &sample("liste.xlsx")).await;
    assert_eq!(summary(&xlsx), (0, 0, 37, 0, 3, 0));
    ctx.close().await;
}

const HEAD: &str = "Auftragsnr.;Straße;Hausnr.;PLZ;Ort;Kunde;Zählernummer;Fällig bis\r\n";

fn line(reference: &str, house: &str) -> String {
    format!(
        "{reference};Hauptstraße;{house};48143;Musterstadt;E. Beispiel;1ESY1160123456;31.01.2027\r\n"
    )
}

#[tokio::test]
async fn a_changed_address_is_a_conflict_and_one_number_in_two_rows_a_fault() {
    let Some(ctx) = ctx().await else { return };
    let first = format!("{HEAD}{}{}", line("PM-1", "12"), line("PM-2", "14"));
    assert_eq!(
        summary(&ctx.import("a.csv", first.as_bytes()).await),
        (0, 2, 0, 0, 0, 0)
    );

    // PM-1 moved, PM-3 twice, an empty row in between, empty rows at the end.
    let second = format!(
        "{HEAD}{}{};;;;;;;\r\n{}{};;;;;;;\r\n;;;;;;;\r\n",
        line("PM-1", "99"),
        line("PM-3", "1"),
        line("PM-3", "2"),
        line("PM-2", "14"),
    );
    let upload = ctx.upload("b.csv", second.as_bytes()).await.json();
    assert_eq!(upload["rows"], 5);
    let id = upload["id"].as_str().unwrap();
    let check = ctx
        .post(&format!("/api/v1/arrivals/{id}/check"), json!({}))
        .await;
    assert_eq!(summary(&check), (1, 0, 1, 1, 2, 0));
    let by_row: Vec<(u64, &str, &str)> = check["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            (
                r["row"].as_u64().unwrap(),
                r["outcome"].as_str().unwrap(),
                r["faults"][0]["code"].as_str().unwrap_or(""),
            )
        })
        .collect();
    assert_eq!(
        by_row,
        [
            (2, "conflict", "conflict"),
            (4, "refused", "missing"),
            (5, "refused", "duplicate-reference-in-file"),
            (6, "existing", ""),
        ]
    );
    let duplicate = &check["rows"][2]["faults"][0];
    assert_eq!(
        (
            duplicate["header"].as_str(),
            duplicate["value"].as_str(),
            duplicate["sentence"].as_str()
        ),
        (
            Some("Auftragsnr."),
            Some("PM-3"),
            Some("Die Auftragsnummer kommt in dieser Datei mehrfach vor.")
        )
    );
    // The empty row says what it lacks, each with its column.
    assert!(check["rows"][1]["faults"].as_array().unwrap().len() >= 6);

    let commit = ctx
        .post(&format!("/api/v1/arrivals/{id}/commit"), json!({}))
        .await;
    assert_eq!(summary(&commit), (0, 1, 1, 1, 2, 0));
    let house: String = sqlx::query_scalar("SELECT house_number FROM job WHERE reference = 'PM-1'")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(house, "12");
    assert_eq!(ctx.count("job").await, 3);
    ctx.close().await;
}

#[tokio::test]
async fn a_confirmed_mapping_is_remembered_for_the_same_headers() {
    let Some(ctx) = ctx().await else { return };
    let file = "Auftrag;Wo;PLZ;Ort;Kunde;Zählpunkt alt;Bemerkung;Fällig\r\n\
                PM-1;Hauptstraße 12 a;48143;Musterstadt;E. Beispiel;1ESY1160123456;=1+1;31.01.2027\r\n"
        .to_owned();
    let view = ctx.upload("eigene.csv", file.as_bytes()).await.json();
    let id = view["id"].as_str().unwrap();
    assert_eq!(view["mapping"]["0"], "reference");
    assert!(
        view["mapping"]["1"].is_null()
            && view["mapping"]["5"].is_null()
            && view["mapping"]["6"].is_null()
    );
    assert_eq!(
        view["missing_required"],
        json!(["street", "house_number", "serial"])
    );
    // A check before the mapping is complete names what is missing.
    let (status, problem) = ctx
        .call("POST", &format!("/api/v1/arrivals/{id}/check"), None)
        .await;
    assert_eq!(
        (status, problem["code"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("invalid-input"))
    );
    assert_eq!(
        problem["faults"][0]["sentence"],
        "Für ‚Straße‘ fehlt noch eine Spalte."
    );
    assert_eq!(problem["faults"][2]["field"], "serial");

    let mapping = json!({ "0": "reference", "1": "street_and_number", "2": "postcode", "3": "town",
                          "4": "customer", "5": "serial", "6": "ignore", "7": "due" });
    let twice = json!({ "mapping": { "0": "reference", "1": "reference" } });
    let (status, problem) = ctx
        .call(
            "PUT",
            &format!("/api/v1/arrivals/{id}/mapping"),
            Some(twice),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(problem["faults"][0]["code"], "field-mapped-twice");
    for bad in [
        json!({ "mapping": { "0": "colour" } }),
        json!({ "mapping": { "99": "due" } }),
        json!({ "mapping": {}, "job_type": "malen" }),
    ] {
        assert_eq!(
            ctx.call("PUT", &format!("/api/v1/arrivals/{id}/mapping"), Some(bad))
                .await
                .0,
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }
    let (status, view) = ctx
        .call(
            "PUT",
            &format!("/api/v1/arrivals/{id}/mapping"),
            Some(json!({ "mapping": mapping, "job_type": "zaehlerwechsel" })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{view}");
    assert_eq!(view["missing_required"], json!([]));
    assert_eq!(view["mapping"]["6"], "ignore");
    let check = ctx
        .post(&format!("/api/v1/arrivals/{id}/check"), json!({}))
        .await;
    assert_eq!(summary(&check), (1, 0, 0, 0, 0, 0));

    // The next file with these headers is mapped that way without asking.
    let next = ctx
        .upload("naechste.csv", file.replace("PM-1", "PM-2").as_bytes())
        .await
        .json();
    assert_eq!(next["mapping_remembered"], true);
    assert_eq!(next["mapping"], view["mapping"]);
    assert_eq!(next["missing_required"], json!([]));
    let result = ctx
        .post(
            &format!("/api/v1/arrivals/{}/commit", next["id"].as_str().unwrap()),
            json!({}),
        )
        .await;
    assert_eq!(summary(&result), (0, 1, 0, 0, 0, 0));
    let stored: (String, String) = sqlx::query_as("SELECT street, house_number FROM job")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(stored, ("Hauptstraße".to_owned(), "12 a".to_owned()));
    // Other headers are a file of their own.
    let other = ctx
        .upload("andere.csv", file.replace("Bemerkung", "Notiz").as_bytes())
        .await
        .json();
    assert_eq!(other["mapping_remembered"], false);
    ctx.close().await;
}

#[tokio::test]
async fn what_cannot_be_imported_is_refused_naming_the_reason_or_the_limit() {
    let Some(ctx) = ctx().await else { return };
    let mut too_many = String::from(HEAD);
    for n in 0..20_000 {
        too_many.push_str(&line(&format!("PM-{n}"), "1"));
    }
    let cases: Vec<(&str, Vec<u8>, StatusCode, &str, &str)> = vec![
        (
            "bild.png",
            b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR".to_vec(),
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "unsupported-file",
            "CSV aus Excel und XLSX",
        ),
        (
            "brief.txt",
            b"Sehr geehrte Damen und Herren".to_vec(),
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "unsupported-file",
            "keine Tabelle",
        ),
        (
            "gross.csv",
            vec![b';'; 20 * 1024 * 1024 + 1],
            StatusCode::PAYLOAD_TOO_LARGE,
            "limit",
            "20 MB",
        ),
        (
            "lang.csv",
            too_many.into_bytes(),
            StatusCode::PAYLOAD_TOO_LARGE,
            "limit",
            "20.000 Zeilen",
        ),
        (
            "leer.csv",
            b"\r\n;;\r\n".to_vec(),
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid-input",
            "keine Kopfzeile",
        ),
        (
            "doppelt.csv",
            b"PLZ;Ort;P.L.Z.\r\n1;2;3\r\n".to_vec(),
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid-input",
            "kommt zweimal vor",
        ),
    ];
    for (name, bytes, status, code, words) in cases {
        let answer = ctx.upload(name, &bytes).await;
        let problem = answer.json();
        assert_eq!(
            (answer.status, problem["code"].as_str()),
            (status, Some(code)),
            "{name}: {problem}"
        );
        assert!(
            problem["detail"].as_str().unwrap().contains(words),
            "{name}: {problem}"
        );
        assert_eq!(answer.headers["content-type"], "application/problem+json");
    }
    // A request without the file says so.
    let (status, problem) = ctx.call("POST", "/api/v1/arrivals", Some(json!({}))).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(problem["detail"].as_str().unwrap().contains("`file`"));
    assert_eq!(ctx.count("arrival").await, 0);
    ctx.close().await;
}

#[tokio::test]
async fn the_error_file_opens_safely_in_a_spreadsheet() {
    let Some(ctx) = ctx().await else { return };
    let head = "Auftragsnr.;Straße;Hausnr.;PLZ;Ort;Kunde;Zählernummer;Fällig bis;Notiz\r\n";
    let row = |reference: &str, customer: &str, note: &str| {
        format!(
            "{reference};Hauptstraße;1;4814;Musterstadt;{customer};1ESY1160123456;31.01.2027;{note}\r\n"
        )
    };
    let file = format!(
        "{head}{}{}{}{}{}{}",
        row("PM-1", "=HYPERLINK(\"http://evil.example\")", "+49 251"),
        row("PM-2", "@SUM(A1)", "-1"),
        row("PM-3", "\"\tTab\"", "\"ok; \"\"so\"\"\""),
        row("PM-4", "E. Beispiel", "Hauptstraße 12-14"),
        "PM-5;Hauptstraße;1;48143;Musterstadt;Gut;1ESY1160123456;31.01.2027;=nicht in der Datei\r\n",
        row("-6", "E. Beispiel", ""),
    );
    let id = ctx.upload("f.csv", file.as_bytes()).await.json()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let answer = ctx
        .request(
            "GET",
            &format!("/api/v1/arrivals/{id}/errors.csv"),
            &[common::bearer(common::COORDINATOR)],
            None,
        )
        .await;
    assert_eq!(answer.status, StatusCode::OK);
    assert_eq!(answer.headers["content-type"], "text/csv; charset=utf-8");
    assert!(
        answer.headers["content-disposition"]
            .to_str()
            .unwrap()
            .contains("fehlerliste.csv")
    );
    assert!(answer.bytes.starts_with(b"\xEF\xBB\xBF"));
    let text = String::from_utf8(answer.bytes[3..].to_vec()).unwrap();
    let lines: Vec<&str> = text.split("\r\n").collect();
    assert_eq!(
        lines[0],
        "Auftragsnr.;Straße;Hausnr.;PLZ;Ort;Kunde;Zählernummer;Fällig bis;Notiz;Zeile;Fehler"
    );
    assert_eq!(
        lines[1],
        "PM-1;Hauptstraße;1;4814;Musterstadt;\"'=HYPERLINK(\"\"http://evil.example\"\")\";1ESY1160123456;31.01.2027;'+49 251;2;PLZ: Die Postleitzahl hat fünf Ziffern."
    );
    assert!(lines[2].contains(";'@SUM(A1);") && lines[2].contains(";'-1;3;"));
    assert!(lines[3].contains(";'\tTab;") && lines[3].contains(";\"ok; \"\"so\"\"\";4;"));
    assert!(lines[4].contains(";Hauptstraße 12-14;5;"));
    // The row that is ready is not in the file.
    assert!(lines[5].starts_with("'-6;") && !text.contains("PM-5"));
    assert_eq!(lines.len(), 7);
    // No cell of the file begins like a formula.
    for cell in text.split([';', '\n']) {
        let cell = cell.trim_start_matches('"');
        assert!(!cell.starts_with(['=', '+', '-', '@', '\t']), "{cell:?}");
    }
    ctx.close().await;
}

#[tokio::test]
async fn the_error_file_of_a_second_import_lists_what_needs_a_person_and_no_row_that_exists() {
    let Some(ctx) = ctx().await else { return };
    let head = "Auftragsnr.;Straße;Hausnr.;PLZ;Ort;Kunde;Zählernummer;Fällig bis\r\n";
    let row = |reference: &str, number: &str, postcode: &str| {
        format!(
            "{reference};Hauptstraße;{number};{postcode};Musterstadt;E. Beispiel;1ESY1160123456;31.01.2027\r\n"
        )
    };
    let first = format!(
        "{head}{}{}{}",
        row("PM-1", "1", "48143"),
        row("PM-2", "2", "48143"),
        row("PM-3", "3", "48143")
    );
    let imported = ctx.import("erste.csv", first.as_bytes()).await;
    assert_eq!(imported["summary"]["created"], 3);

    // The same list again: one row as it was, one changed, one faulty, one new.
    let second = format!(
        "{head}{}{}{}{}",
        row("PM-1", "1", "48143"),
        row("PM-2", "22", "48143"),
        row("PM-3", "3", "4814"),
        row("PM-4", "4", "48143")
    );
    let upload = ctx.upload("zweite.csv", second.as_bytes()).await.json();
    let id = upload["id"].as_str().unwrap();
    let check = ctx
        .post(&format!("/api/v1/arrivals/{id}/check"), json!({}))
        .await;
    assert_eq!(
        check["summary"],
        json!({ "ready": 1, "created": 0, "existing": 1, "conflict": 1, "refused": 1,
                "uncovered": 0 })
    );
    let errors = ctx
        .request(
            "GET",
            &format!("/api/v1/arrivals/{id}/errors.csv"),
            &[common::bearer(common::COORDINATOR)],
            None,
        )
        .await;
    assert_eq!(errors.status, StatusCode::OK);
    let text = String::from_utf8(errors.bytes[3..].to_vec()).unwrap();
    let lines: Vec<&str> = text.split("\r\n").filter(|line| !line.is_empty()).collect();
    assert_eq!(lines.len(), 3, "{text}");
    // The changed row, as a conflict with what is stored; the faulty row, with its fault.
    assert!(
        lines[1].starts_with("PM-2;Hauptstraße;22;") && lines[1].contains(";3;"),
        "{text}"
    );
    assert!(
        lines[2].starts_with("PM-3;") && lines[2].contains(";4;PLZ: "),
        "{text}"
    );
    // The row that merely exists and the row that is ready need nobody.
    assert!(!text.contains("PM-1;") && !text.contains("PM-4;"), "{text}");
    ctx.close().await;
}

#[tokio::test]
async fn an_upload_nobody_committed_is_forgotten_after_seven_days() {
    let Some(ctx) = ctx().await else { return };
    let id = ctx.upload("liste.csv", &sample("liste.csv")).await.json()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    ctx.state
        .clock
        .advance(&ctx.pool, time::Duration::days(6))
        .await
        .unwrap();
    fieldlinkd::passes::run(&ctx.state).await;
    assert_eq!(ctx.count("arrival").await, 1);
    ctx.state
        .clock
        .advance(&ctx.pool, time::Duration::days(2))
        .await
        .unwrap();
    fieldlinkd::passes::run(&ctx.state).await;
    assert_eq!(ctx.count("arrival").await, 0);
    assert_eq!(
        ctx.call("GET", &format!("/api/v1/arrivals/{id}"), None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    ctx.close().await;
}

/// The budget of a list as large as a Turnuswechsel of a year: checked in under ten
/// seconds, imported in under thirty. Run in release mode: `just test-release`.
#[tokio::test]
#[ignore = "a performance budget; run in release mode"]
async fn a_list_of_5400_rows_is_checked_and_imported_within_its_budget() {
    let Some(ctx) = ctx().await else { return };
    let mut file = String::from(
        "Auftragsnr.;Straße;Hausnr.;PLZ;Ort;Kunde;Zählernummer;Zählwerke;Fällig bis\r\n",
    );
    for n in 0..5_400 {
        let _ = write!(
            file,
            "PM-{n};Straße {};{};{};Musterstadt;Kunde {n};1ESY1160{n:06};{};31.01.2027\r\n",
            n % 300,
            n % 90 + 1,
            48143 + n % 7,
            if n % 3 == 0 { "1.8.1, 1.8.2" } else { "" },
        );
    }
    let started = std::time::Instant::now();
    let id = ctx.upload("gross.csv", file.as_bytes()).await.json()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let check = ctx
        .post(&format!("/api/v1/arrivals/{id}/check"), json!({}))
        .await;
    let checked = started.elapsed();
    assert_eq!(check["summary"]["ready"], 5_400);
    let started = std::time::Instant::now();
    let commit = ctx
        .post(&format!("/api/v1/arrivals/{id}/commit"), json!({}))
        .await;
    let committed = started.elapsed();
    assert_eq!(commit["summary"]["created"], 5_400);
    assert_eq!(ctx.count("job").await, 5_400);
    assert_eq!(ctx.count("event").await, 5_400);
    println!("5,400 rows: upload and check {checked:?}, commit {committed:?}");
    assert!(checked.as_secs_f64() < 10.0, "check took {checked:?}");
    assert!(committed.as_secs_f64() < 30.0, "commit took {committed:?}");

    // At this size a search is still quick.
    let started = std::time::Instant::now();
    assert_eq!(
        ctx.get("/api/v1/jobs?q=pm-53").await["items"]
            .as_array()
            .unwrap()
            .len(),
        100
    );
    assert!(
        started.elapsed().as_millis() < 300,
        "search took {:?}",
        started.elapsed()
    );
    ctx.close().await;
}

#[tokio::test]
async fn the_upload_limit_holds_for_the_whole_request_whatever_its_parts_are_called() {
    let Some(ctx) = ctx().await else { return };
    let upload = |filler: usize| {
        let boundary = "fieldlink-test-boundary";
        let mut body =
            format!("--{boundary}\r\nContent-Disposition: form-data; name=\"other\"\r\n\r\n")
                .into_bytes();
        body.resize(body.len() + filler, b'x');
        body.extend_from_slice(
            format!(
                "\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; \
                 filename=\"liste.csv\"\r\n\r\n"
            )
            .as_bytes(),
        );
        body.extend_from_slice(&sample("liste.csv"));
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        Request::builder()
            .method("POST")
            .uri("/api/v1/arrivals")
            .header("authorization", format!("Bearer {COORDINATOR}"))
            .header(
                "content-type",
                format!("multipart/form-data; boundary={boundary}"),
            )
            .body(Body::from(body))
            .unwrap()
    };
    assert_eq!(ctx.send(upload(1024)).await.status, StatusCode::OK);
    // Past the limit in a part of another name, and past what the route reads at all.
    for filler in [20 * 1024 * 1024 + 1, 30 * 1024 * 1024] {
        let answer = ctx.send(upload(filler)).await;
        assert_eq!(answer.status, StatusCode::PAYLOAD_TOO_LARGE, "{filler}");
        assert_eq!(answer.json()["code"], "limit");
        assert!(answer.json()["detail"].as_str().unwrap().contains("20 MB"));
    }
    assert_eq!(ctx.count("arrival").await, 1);
    ctx.close().await;
}
