//! The e-mails to a firm, stored in the outbox: the offer, written from a
//! [`PackageSummary`], which has no place for a house number, a name, a serial or a
//! reference, and the link to its workspace.

use std::fmt::Write as _;

use fieldlink_core::package::MAIL_NOT_SENT;
use fieldlink_core::{Date, FlagKind, HistoryCause, PackageSummary, explain};
use fieldlink_service::events::Command;
use fieldlink_service::{Problem, ProblemCode, tx};
use lettre::message::{Mailbox, MultiPart};
use lettre::{AsyncSmtpTransport, AsyncTransport, Tokio1Executor};
use sqlx::{PgConnection, Row as _};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::state::{ApiResult, AppState, weekday_date};
use crate::{api, packages};

/// An e-mail to write to the outbox.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    /// The recipient's address.
    pub to: String,
    /// The subject.
    pub subject: String,
    /// The plain text.
    pub text: String,
    /// The HTML part: the same text, the link as a button.
    pub html: String,
}

/// A value for a mail header. One with a line break could add a header of its own,
/// so it is refused rather than repaired.
pub fn header(value: &str) -> ApiResult<&str> {
    if value.chars().any(char::is_control) {
        tracing::error!("a mail header value holds a control character; the mail is not written");
        return Err(Problem::new(
            ProblemCode::Conflict,
            "Ein Text für die E-Mail enthält einen Zeilenumbruch. Bitte Katalog und \
             Datenverzeichnis prüfen.",
        ));
    }
    Ok(value)
}

/// `&`, `<`, `>` and quotes as HTML writes them.
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// `48143–48151`, or the one postcode.
pub fn postcode_span(postcodes: &[String]) -> String {
    match (postcodes.first(), postcodes.last()) {
        (Some(first), Some(last)) if first != last => format!("{first}–{last}"),
        (Some(only), _) => only.clone(),
        _ => String::new(),
    }
}

fn street_line(street: &fieldlink_core::package::StreetCount) -> String {
    let jobs = if street.count == 1 {
        "Auftrag"
    } else {
        "Aufträge"
    };
    format!(
        "{}  {}: {} {jobs}",
        street.postcode, street.street, street.count
    )
}

/// The offer of a package to its firm, addressed as „ihr".
pub fn offer(
    summary: &PackageSummary,
    job_type: &fieldlink_core::JobType,
    auftraggeber: &str,
    to: &str,
    answer_day: Date,
    link: &str,
) -> ApiResult<Message> {
    let count = explain::thousands(summary.count);
    let span = postcode_span(&summary.postcodes);
    let job_type_name = &job_type.name;
    let area = if span.is_empty() {
        String::new()
    } else {
        format!(" in {span}")
    };
    let subject = format!(
        "{count} {job_type_name}{area} – Antwort bis {}",
        answer_day.german()
    );
    header(&subject)?;
    header(to)?;

    let mut window = if span.is_empty() {
        format!("Bis {}", summary.last_due.german())
    } else {
        format!("{span} · bis {}", summary.last_due.german())
    };
    if let Some(not_before) = summary.not_before {
        let _ = write!(window, " · frühestens ab {}", not_before.german());
    }
    let prices: Vec<String> = summary
        .prices
        .iter()
        .map(|price| format!("{}  {}", price.amount.german(), price.label))
        .collect();
    let streets: Vec<String> = summary.streets.iter().map(street_line).collect();
    let deadline = format!("Antwort bis {}", weekday_date(answer_day));
    let closing = if job_type.profile().customer_required {
        "Über den Link könnt ihr das Paket annehmen oder absagen. Adressen und Namen \
         zeigt die Seite, sobald ihr angenommen habt."
    } else {
        "Über den Link könnt ihr das Paket annehmen oder absagen. Den Standort seht ihr nach der Annahme."
    };

    let mut text = format!("{auftraggeber}\n\n{count} {job_type_name}\n{window}\n\n");
    for price in &prices {
        let _ = writeln!(text, "{price}");
    }
    let _ = writeln!(text, "{}", summary.payment_term);
    if !streets.is_empty() {
        text.push_str("\nWo\n");
    }
    for street in &streets {
        let _ = writeln!(text, "  {street}");
    }
    let _ = write!(
        text,
        "\n{deadline}\n\nPaket ansehen und antworten:\n{link}\n\n{closing}\n"
    );

    let paragraph = |text: &str| format!("<p style=\"margin:0 0 4px\">{}</p>\n", escape(text));
    let mut html = String::from(
        "<!doctype html>\n<html lang=\"de\"><body style=\"margin:0;padding:16px;font-family:system-ui,sans-serif;font-size:16px;line-height:1.5;color:#1c1e21\">\n<div style=\"max-width:600px;margin:0 auto\">\n",
    );
    html.push_str(&paragraph(auftraggeber));
    let _ = writeln!(
        html,
        "<h1 style=\"font-size:22px;margin:16px 0 4px\">{}</h1>",
        escape(&format!("{count} {job_type_name}"))
    );
    html.push_str(&paragraph(&window));
    html.push_str("<p style=\"margin:16px 0 0\"></p>\n");
    for price in &prices {
        html.push_str(&paragraph(price));
    }
    html.push_str(&paragraph(&summary.payment_term));
    if !streets.is_empty() {
        html.push_str("<h2 style=\"font-size:16px;margin:16px 0 4px\">Wo</h2>\n");
    }
    for street in &streets {
        html.push_str(&paragraph(street));
    }
    let _ = writeln!(
        html,
        "<p style=\"margin:16px 0\"><strong>{}</strong></p>",
        escape(&deadline)
    );
    let _ = writeln!(
        html,
        "<p style=\"margin:16px 0\"><a href=\"{}\" style=\"display:inline-block;padding:12px 20px;background:#3b4cca;color:#ffffff;text-decoration:none;border-radius:6px\">Paket ansehen und antworten</a></p>",
        escape(link)
    );
    html.push_str(&paragraph(closing));
    html.push_str("</div>\n</body></html>\n");

    Ok(Message {
        to: to.to_owned(),
        subject,
        text,
        html,
    })
}

/// What the e-mail with a firm's workspace link says.
#[derive(Debug, Clone, Copy)]
pub struct Workspace<'a> {
    /// The Auftraggeber's name.
    pub auftraggeber: &'a str,
    /// Who signs.
    pub sender: &'a str,
    /// The firm's address.
    pub to: &'a str,
    /// The package the firm took: count, job type and postcodes, and nothing of a job.
    pub package: &'a str,
    /// The link, with its key.
    pub link: &'a str,
    /// The last day the link opens the workspace.
    pub until: Date,
}

/// The link to a firm's workspace, addressed as „ihr".
pub fn workspace(w: &Workspace<'_>) -> ApiResult<Message> {
    let subject = format!("Euer Arbeitsbereich bei {}", w.auftraggeber);
    header(&subject)?;
    header(w.to)?;
    let taken = format!("ihr habt das Paket „{}“ angenommen.", w.package);
    let what = "In eurem Arbeitsbereich seht ihr die Aufträge nach Straßen, gebt euren Monteuren \
                einen Link und teilt ihnen Aufträge zu:";
    let life = format!(
        "Der Link gilt bis {} und ist nur für euer Büro. Wer ihn hat, sieht die Adressen.",
        w.until.german()
    );
    let text = format!(
        "Hallo,\n\n{taken}\n{what}\n\n{}\n\n{life}\n\n{}\n",
        w.link, w.sender
    );
    let paragraph = |text: &str| format!("<p style=\"margin:0 0 16px\">{}</p>\n", escape(text));
    let mut html = String::from(
        "<!doctype html>\n<html lang=\"de\"><body style=\"margin:0;padding:16px;font-family:system-ui,sans-serif;font-size:16px;line-height:1.5;color:#1c1e21\">\n<div style=\"max-width:600px;margin:0 auto\">\n",
    );
    html.push_str(&paragraph("Hallo,"));
    html.push_str(&paragraph(&format!("{taken} {what}")));
    let _ = writeln!(
        html,
        "<p style=\"margin:16px 0\"><a href=\"{}\" style=\"display:inline-block;padding:12px 20px;background:#3b4cca;color:#ffffff;text-decoration:none;border-radius:6px\">Arbeitsbereich öffnen</a></p>",
        escape(w.link)
    );
    html.push_str(&paragraph(&life));
    html.push_str(&paragraph(w.sender));
    html.push_str("</div>\n</body></html>\n");
    Ok(Message {
        to: w.to.to_owned(),
        subject,
        text,
        html,
    })
}

/// The message that a job needs rework, addressed to the firm as „ihr": no link, no
/// address, no customer, no note; the workspace says what to do.
pub fn rework(
    auftraggeber: &str,
    sender: &str,
    to: &str,
    reference: &str,
    defects: &[&str],
) -> ApiResult<Message> {
    let subject = format!("Nacharbeit für {auftraggeber}: {reference}");
    header(&subject)?;
    header(to)?;
    let first = format!("der Auftrag {reference} wurde nicht abgenommen.");
    let named = format!("Mängel: {}.", defects.join(", "));
    let where_ = "In eurem Arbeitsbereich steht, was zu tun ist. Öffnet ihn mit eurem Link.";
    let text = format!("Hallo,\n\n{first}\n{named}\n\n{where_}\n\n{sender}\n");
    let paragraph = |text: &str| format!("<p style=\"margin:0 0 16px\">{}</p>\n", escape(text));
    let mut html = String::from(
        "<!doctype html>\n<html lang=\"de\"><body style=\"margin:0;padding:16px;font-family:system-ui,sans-serif;font-size:16px;line-height:1.5;color:#1c1e21\">\n<div style=\"max-width:600px;margin:0 auto\">\n",
    );
    html.push_str(&paragraph("Hallo,"));
    html.push_str(&paragraph(&format!("{first} {named}")));
    html.push_str(&paragraph(where_));
    html.push_str(&paragraph(sender));
    html.push_str("</div>\n</body></html>\n");
    Ok(Message {
        to: to.to_owned(),
        subject,
        text,
        html,
    })
}

/// Writes a message to the outbox, in the caller's transaction; `package` is the
/// package it offers, `firm_link` the workspace link it carries.
pub async fn store(
    conn: &mut PgConnection,
    now: OffsetDateTime,
    message: &Message,
    package: Option<Uuid>,
    firm_link: Option<Uuid>,
) -> ApiResult<Uuid> {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO mail (id, to_address, subject, text, html, created_at, package_id, firm_link_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(id)
    .bind(&message.to)
    .bind(&message.subject)
    .bind(&message.text)
    .bind(&message.html)
    .bind(now)
    .bind(package)
    .bind(firm_link)
    .execute(conn)
    .await?;
    Ok(id)
}

/// The most messages one pass tries.
const BATCH: usize = 50;
/// After this many failed sends a message is given up.
const MAX_ATTEMPTS: i32 = 10;

/// The answer deadline of a package that is still offered, with the package locked.
async fn waiting(conn: &mut PgConnection, package: Uuid) -> ApiResult<Option<OffsetDateTime>> {
    let row = sqlx::query("SELECT state, answer_due FROM package WHERE id = $1 FOR UPDATE")
        .bind(package)
        .fetch_one(conn)
        .await?;
    if row.try_get::<String, _>("state")? == "offered" {
        Ok(row.try_get("answer_due")?)
    } else {
        Ok(None)
    }
}

/// Hands the outbox to a mail server.
#[derive(Debug, Clone)]
pub struct Sender {
    transport: AsyncSmtpTransport<Tokio1Executor>,
    from: Mailbox,
}

impl Sender {
    /// A sender through the server at `url`, as `name <email>`.
    pub fn new(url: &str, name: &str, email: &str) -> Result<Self, String> {
        let transport = AsyncSmtpTransport::<Tokio1Executor>::from_url(url)
            .map_err(|_| {
                "`smtp.url` is an address like smtps://user:password@mail.example".to_owned()
            })?
            .build();
        let address = email
            .parse()
            .map_err(|_| "the sender address is not valid".to_owned())?;
        Ok(Self {
            transport,
            from: Mailbox::new(Some(name.to_owned()), address),
        })
    }

    /// Sends what the outbox holds unsent, each message in a transaction of its own
    /// that holds its row, so that several processes never send one twice. A send
    /// that fails for now is tried again by the next pass; one that fails for good,
    /// for the tenth time or after its package stopped waiting is given up, and a package
    /// still offered becomes unplaced: its firm never heard of it. A workspace link
    /// that reached nobody is ended and flagged for the coordinator. The body is
    /// erased on success and on giving up: it carries the link's key, which the
    /// database otherwise holds only as a digest.
    #[expect(
        clippy::too_many_lines,
        reason = "one pass over the outbox, case by case"
    )]
    pub async fn send_pending(&self, state: &AppState) -> ApiResult<usize> {
        let mut after: Option<Uuid> = None;
        let mut tried = 0;
        while tried < BATCH {
            let mut tx = tx::begin(&state.pool).await?;
            let row = sqlx::query(
                "SELECT id, to_address, subject, text, html, attempts, package_id, firm_link_id FROM mail
                 WHERE sent_at IS NULL AND error IS NULL AND ($1::uuid IS NULL OR id > $1)
                 ORDER BY id LIMIT 1 FOR UPDATE SKIP LOCKED",
            )
            .bind(after)
            .fetch_optional(&mut *tx)
            .await?;
            let Some(row) = row else { break };
            let id: Uuid = row.try_get("id")?;
            after = Some(id);
            tried += 1;
            let failure = match self.message(&row) {
                Ok(message) => match self.transport.send(message).await {
                    Ok(_) => None,
                    Err(error) => Some(("smtp", error.is_permanent())),
                },
                Err(kind) => Some((kind, true)),
            };
            let now = state.clock.now();
            let Some((kind, for_good)) = failure else {
                sqlx::query("UPDATE mail SET sent_at = $2, text = '', html = '' WHERE id = $1")
                    .bind(id)
                    .bind(now)
                    .execute(&mut *tx)
                    .await?;
                tx.commit().await?;
                continue;
            };
            let attempts = row.try_get::<i32, _>("attempts")?.saturating_add(1);
            let package: Option<Uuid> = row.try_get("package_id")?;
            let offered = match package {
                Some(package) => waiting(&mut tx, package).await?,
                None => None,
            };
            let in_time = offered.is_none_or(|answer_due| now < answer_due);
            let waits = package.is_none() || offered.is_some();
            if !for_good && attempts < MAX_ATTEMPTS && waits && in_time {
                tracing::warn!(mail_id = %id, kind, attempts, "mail not sent; trying again");
                sqlx::query("UPDATE mail SET attempts = $2 WHERE id = $1")
                    .bind(id)
                    .bind(attempts)
                    .execute(&mut *tx)
                    .await?;
                tx.commit().await?;
                continue;
            }
            tracing::error!(mail_id = %id, kind, attempts, "mail not sent");
            sqlx::query(
                "UPDATE mail SET attempts = $2, error = $3, text = '', html = '' WHERE id = $1",
            )
            .bind(id)
            .bind(attempts)
            .bind(kind)
            .execute(&mut *tx)
            .await?;
            if let (Some(package), Some(_)) = (package, offered) {
                // The link reached nobody.
                sqlx::query("DELETE FROM offer_link WHERE package_id = $1")
                    .bind(package)
                    .execute(&mut *tx)
                    .await?;
                let reason = api::Reason {
                    code: MAIL_NOT_SENT.to_owned(),
                    label: explain::mail_not_sent().to_owned(),
                };
                let cause = HistoryCause::MailNotSent;
                packages::unplace(
                    &mut tx,
                    state,
                    now,
                    package,
                    &reason,
                    None,
                    cause,
                    &Command::pass(),
                )
                .await?;
            }
            if let Some(link) = row.try_get::<Option<Uuid>, _>("firm_link_id")? {
                let firm: Option<String> = sqlx::query_scalar(
                    "UPDATE firm_link SET ended_at = $2 WHERE id = $1 AND ended_at IS NULL
                     RETURNING firm",
                )
                .bind(link)
                .bind(now)
                .fetch_optional(&mut *tx)
                .await?;
                if let Some(firm) = firm {
                    let detail = serde_json::json!({ "firm": firm });
                    let kind = FlagKind::FirmLinkNotSent;
                    crate::visits::flag(&mut tx, None, kind, &detail, now).await?;
                }
            }
            tx.commit().await?;
        }
        Ok(tried)
    }

    fn message(&self, row: &sqlx::postgres::PgRow) -> Result<lettre::Message, &'static str> {
        let text = |column: &str| row.try_get::<String, _>(column).map_err(|_| "row");
        let to: Mailbox = text("to_address")?.parse().map_err(|_| "address")?;
        lettre::Message::builder()
            .from(self.from.clone())
            .to(to)
            .subject(text("subject")?)
            .multipart(MultiPart::alternative_plain_html(
                text("text")?,
                text("html")?,
            ))
            .map_err(|_| "message")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_header_value_with_a_line_break_is_refused() {
        assert!(header("36 Zählerwechsel in 48143–48151").is_ok());
        for bad in ["a\nBcc: x@y.example", "a\r\nSubject: b", "a\rb", "a\u{0}b"] {
            assert!(header(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn values_are_escaped_in_html() {
        assert_eq!(
            escape("<script>alert('x')</script> & \"co\""),
            "&lt;script&gt;alert(&#39;x&#39;)&lt;/script&gt; &amp; &quot;co&quot;"
        );
        assert_eq!(
            postcode_span(&["48143".to_owned(), "48151".to_owned()]),
            "48143–48151"
        );
        assert_eq!(postcode_span(&["48143".to_owned()]), "48143");
    }
}
