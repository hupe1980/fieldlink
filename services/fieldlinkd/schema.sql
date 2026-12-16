-- The one schema of fieldlinkd, applied by the owner role to an empty database.
-- Unreleased: this file is edited in place; a database made from another version of
-- it is recreated (`just db-reset`).
--
-- No statement, default or trigger here reads the database's clock: every time is
-- bound from the service's clock, so a simulated clock moves all of them.

CREATE TABLE meta (
    id            boolean PRIMARY KEY DEFAULT true CHECK (id),
    schema_digest text        NOT NULL,
    applied_at    timestamptz NOT NULL
);

-- How far a simulated clock is ahead of the system clock; empty with a real clock.
CREATE TABLE clock (
    id             boolean PRIMARY KEY DEFAULT true CHECK (id),
    offset_seconds bigint NOT NULL
);

CREATE TABLE arrival (
    id                 uuid PRIMARY KEY,
    source             text        NOT NULL CHECK (source IN ('rest', 'sheet', 'work-request')),
    file_name          text,
    headers            jsonb,
    -- The rows of an open arrival; removed when it is committed.
    rows               jsonb,
    row_count          integer     NOT NULL,
    mapping            jsonb,
    mapping_remembered boolean     NOT NULL DEFAULT false,
    job_type           text,
    state              text        NOT NULL CHECK (state IN ('open', 'committed')),
    summary            jsonb,
    created_at         timestamptz NOT NULL
);
CREATE INDEX arrival_open ON arrival (created_at) WHERE state = 'open';

-- A confirmed mapping, remembered under the digest of the normalised headers.
CREATE TABLE mapping (
    headers_digest text PRIMARY KEY,
    mapping        jsonb       NOT NULL,
    updated_at     timestamptz NOT NULL
);

-- The sources of every catalogue version the service has run with: a job is decided
-- under the version it was created with, whatever the directory holds today.
CREATE TABLE result_contract (
    shape       text PRIMARY KEY,
    schema_text text NOT NULL
);

CREATE TABLE catalog_version (
    version       text PRIMARY KEY,
    -- `[{ "path": …, "text": … }]`: what the domain crate compiles.
    files         jsonb       NOT NULL,
    first_seen_at timestamptz NOT NULL
);

-- The terms of every framework version the service has run with: a job is priced
-- under the version its Paket was called off with, whatever the file says today.
CREATE TABLE framework_version (
    version       text PRIMARY KEY,
    firm          text        NOT NULL,
    -- `FrameworkTerms`: prices, paid failed visits, the acceptance window, review and
    -- payment days, the sample.
    terms         jsonb       NOT NULL,
    first_seen_at timestamptz NOT NULL
);
CREATE INDEX framework_version_firm ON framework_version (firm, first_seen_at);

CREATE TABLE package (
    id                uuid PRIMARY KEY,
    arrival_id        uuid        NOT NULL REFERENCES arrival (id),
    firm              text        NOT NULL,
    job_type          text        NOT NULL,
    count             integer     NOT NULL CHECK (count >= 0),
    -- What the firm may know before it takes the Paket: no house number, no name.
    summary           jsonb       NOT NULL,
    last_due          date        NOT NULL,
    catalog_version   text        NOT NULL,
    framework_version text        NOT NULL REFERENCES framework_version (version),
    state             text        NOT NULL CHECK (state IN ('proposed', 'offered', 'taken', 'unplaced')),
    offered_at        timestamptz,
    answer_due        timestamptz,
    answered_at       timestamptz,
    reason            text,
    note              text,
    -- For requested work: the register's plan and the month it is due in (`2027-03`).
    plan              text,
    plan_month        text,
    created_at        timestamptz NOT NULL
);
CREATE INDEX package_state ON package (state, answer_due);
CREATE INDEX package_plan  ON package (plan, plan_month) WHERE state = 'proposed' AND plan IS NOT NULL;

-- An Ersatztermin a firm offered with one announcement: shared by the jobs announced
-- together, it holds nothing about a household. Its places taken are counted from the
-- live jobs that took it.
CREATE TABLE alternative (
    id          uuid PRIMARY KEY,
    firm        text        NOT NULL,
    day         date        NOT NULL,
    from_time   time,
    until_time  time,
    half        text CHECK (half IN ('morning', 'afternoon')),
    places      smallint    NOT NULL CHECK (places BETWEEN 1 AND 500),
    created_at  timestamptz NOT NULL,
    CHECK ((from_time IS NULL) = (until_time IS NULL)),
    CHECK (from_time IS NULL OR from_time < until_time),
    CHECK (half IS NULL OR from_time IS NULL)
);

CREATE TABLE job (
    id              uuid PRIMARY KEY,
    -- One Auftraggeber: the client's reference is the job's key.
    reference       text        NOT NULL UNIQUE,
    job_type        text        NOT NULL,
    catalog_version text        NOT NULL REFERENCES catalog_version (version),
    document        jsonb       NOT NULL,
    document_digest text        NOT NULL,
    postcode        text,
    street          text,
    house_number    text,
    addition        text,
    town            text,
    customer_name   text,
    serial          text,
    location_label  text,
    site_authority  text,
    routing_refusal text,
    CHECK (
        (postcode IS NOT NULL AND street IS NOT NULL AND house_number IS NOT NULL
            AND town IS NOT NULL AND NOT (document ? 'site_ref'))
        OR (postcode IS NULL AND street IS NULL AND house_number IS NULL
            AND town IS NULL AND (document ? 'site_ref' OR erased_at IS NOT NULL))
    ),
    CHECK ((location_label IS NULL) = (site_authority IS NULL)),
    CHECK (site_authority IS NULL OR document ? 'site_ref'),
    -- As the document states them: a day or an instant.
    not_before      text,
    due             text        NOT NULL,
    due_day         date        NOT NULL,
    firm            text,
    lot             text,
    package_id        uuid REFERENCES package (id),
    state           text        NOT NULL CHECK (state IN ('created', 'offered', 'placed', 'unplaced', 'cancelled', 'submitted', 'failed', 'accepted', 'settled')),
    -- The visits that ended with an outcome; an abandoned visit counts nothing.
    failed_visits   smallint    NOT NULL DEFAULT 0 CHECK (failed_visits >= 0),
    -- How often an objection returned the job, and the failed visits since the last
    -- return: a rework round counts its attempts afresh.
    returns             smallint NOT NULL DEFAULT 0 CHECK (returns >= 0),
    round_failed_visits smallint NOT NULL DEFAULT 0 CHECK (round_failed_visits >= 0),
    -- When the job was cancelled, submitted or failed: 14 days later a firm's
    -- workspace stops showing it.
    ended_at        timestamptz,
    -- The day a firm agreed with the customer, perhaps with a window, and which firm
    -- link stated it. Removing the assignment keeps it.
    agreed_on       date,
    agreed_from     time,
    agreed_until    time,
    -- A half of the day, where no window was agreed.
    agreed_half     text CHECK (agreed_half IN ('morning', 'afternoon')),
    agreed_at       timestamptz,
    agreed_by       text,
    -- How the day came about: agreed with the household, announced in writing by the
    -- gMSB (MsbG § 38), or stated by the Auftraggeber, who owns it.
    agreed_basis    text CHECK (agreed_basis IN ('agreed', 'notice', 'client')),
    -- The Auftraggeber's own number of its statement: only a higher one replaces it.
    agreed_revision integer CHECK (agreed_revision >= 1),
    -- The Ersatztermin offered with the current announcement, and whether the household
    -- took it; taking it makes it an agreed day.
    alternative_id   uuid REFERENCES alternative (id),
    took_alternative boolean NOT NULL DEFAULT false,
    -- When an `erasure@1` took the household's data: name, address, notes, captures,
    -- result documents and photos are gone; the job and its money stay.
    erased_at       timestamptz,
    CHECK ((agreed_on IS NULL) = (agreed_at IS NULL) AND (agreed_at IS NULL) = (agreed_by IS NULL)
        AND (agreed_at IS NULL) = (agreed_basis IS NULL)),
    CHECK (alternative_id IS NULL OR agreed_on IS NOT NULL),
    CHECK (NOT took_alternative OR (alternative_id IS NOT NULL AND agreed_basis = 'agreed')),
    CHECK (agreed_basis <> 'notice' OR alternative_id IS NOT NULL),
    CHECK ((agreed_basis = 'client') = (agreed_revision IS NOT NULL)),
    CHECK ((agreed_from IS NULL) = (agreed_until IS NULL)),
    CHECK (agreed_from IS NULL OR (agreed_on IS NOT NULL AND agreed_from < agreed_until)),
    CHECK (agreed_half IS NULL OR (agreed_on IS NOT NULL AND agreed_from IS NULL)),
    arrival_id      uuid        NOT NULL REFERENCES arrival (id),
    created_at      timestamptz NOT NULL
);
-- Search is by prefix, without regard to case.
CREATE INDEX job_reference_prefix ON job (lower(reference) text_pattern_ops);
CREATE INDEX job_serial_prefix    ON job (lower(serial) text_pattern_ops);
CREATE INDEX job_street_prefix    ON job (lower(street) text_pattern_ops);
CREATE INDEX job_customer_prefix  ON job (lower(customer_name) text_pattern_ops);
CREATE INDEX job_postcode_prefix  ON job (postcode text_pattern_ops);
CREATE INDEX job_package            ON job (package_id);
CREATE INDEX job_uncovered        ON job (postcode) WHERE firm IS NULL;
CREATE INDEX job_firm             ON job (firm, state, postcode, street);
CREATE INDEX job_firm_site        ON job (firm, state, id) WHERE document ? 'site_ref';
CREATE INDEX job_alternative      ON job (alternative_id) WHERE took_alternative;

-- Work an asset register requested: one row per request, one line per job. The
-- address stays with the jobs.
CREATE TABLE work_order (
    id             uuid PRIMARY KEY,
    reference      text        NOT NULL UNIQUE,
    -- Tells the same request again from another one under its reference.
    request_digest text        NOT NULL,
    site           text        NOT NULL,
    cause          text,
    plan           text,
    lot            text,
    -- `work-request@1` as the newest event carries it.
    document       jsonb       NOT NULL,
    created_at     timestamptz NOT NULL
);
CREATE TABLE work_line (
    work_order_id uuid     NOT NULL REFERENCES work_order (id),
    position      smallint NOT NULL,
    line_id       text     NOT NULL,
    kind          text     NOT NULL,
    medium        text     NOT NULL,
    -- The device as the register named it.
    device        jsonb,
    job_id        uuid     NOT NULL UNIQUE REFERENCES job (id),
    PRIMARY KEY (work_order_id, position),
    UNIQUE (work_order_id, line_id)
);

CREATE TABLE job_history (
    id         uuid PRIMARY KEY,
    job_id     uuid        NOT NULL REFERENCES job (id),
    seq        integer     NOT NULL,
    at         timestamptz NOT NULL,
    from_state text,
    to_state   text        NOT NULL,
    cause      text        NOT NULL,
    detail     jsonb       NOT NULL,
    -- Who: `{ kind, operator_id?, name?, firm? }`, never a credential or a Monteur.
    actor      jsonb       NOT NULL,
    UNIQUE (job_id, seq)
);

CREATE TABLE event (
    id      uuid PRIMARY KEY,
    seq     bigserial   NOT NULL UNIQUE,
    source  text        NOT NULL,
    job_id  uuid,
    job_seq bigint,
    type    text        NOT NULL,
    subject text        NOT NULL,
    at      timestamptz NOT NULL,
    data    jsonb       NOT NULL,
    -- CloudEvents `correlationid`, `causationid`, `authtype`, `authid`.
    correlation_id uuid NOT NULL,
    causation_id   text,
    authtype       text NOT NULL CHECK (authtype IN ('user', 'app_user', 'service_account', 'unauthenticated', 'system')),
    -- A household's link is a capability, not an identity: it acts without an id.
    authid         text CHECK ((authid IS NULL) = (authtype IN ('unauthenticated', 'system'))),
    -- What the event went out with, so a replay repeats it whatever the type says later.
    dataschema     text NOT NULL,
    classification text NOT NULL CHECK (classification IN ('public', 'confidential')),
    datacategory   text CHECK (datacategory IN ('standard')),
    UNIQUE (job_id, job_seq)
);
CREATE INDEX event_subject ON event (subject, seq);

-- Only the digest of an offer key is stored; one live link per Paket.
CREATE TABLE offer_link (
    key_digest text PRIMARY KEY,
    package_id   uuid        NOT NULL UNIQUE REFERENCES package (id),
    created_at timestamptz NOT NULL
);

-- Only the digest of a link key is stored. A link ends; it is never removed.
CREATE TABLE firm_link (
    id          uuid PRIMARY KEY,
    key_digest  text        NOT NULL UNIQUE,
    firm        text        NOT NULL,
    created_at  timestamptz NOT NULL,
    expires_at  timestamptz NOT NULL,
    ended_at    timestamptz,
    -- A key development mode handed out: it lives beside the one that was mailed.
    development boolean     NOT NULL DEFAULT false
);
CREATE UNIQUE INDEX firm_link_live ON firm_link (firm, development) WHERE ended_at IS NULL;

-- The household's appointment page: only the digest of a key is stored. A link
-- ends; it is never removed. One live link per job.
CREATE TABLE household_link (
    id          uuid PRIMARY KEY,
    key_digest  text        NOT NULL UNIQUE,
    job_id      uuid        NOT NULL REFERENCES job (id),
    created_at  timestamptz NOT NULL,
    ended_at    timestamptz
);
CREATE UNIQUE INDEX household_link_live ON household_link (job_id) WHERE ended_at IS NULL;

-- The household's open wish for another day; the history keeps every request. The
-- firm agreeing a day removes it.
CREATE TABLE day_request (
    job_id      uuid        PRIMARY KEY REFERENCES job (id),
    days        date[]      NOT NULL CHECK (cardinality(days) BETWEEN 1 AND 3),
    half_day    text        CHECK (half_day IN ('morning', 'afternoon')),
    created_at  timestamptz NOT NULL
);

CREATE TABLE mail (
    id         uuid PRIMARY KEY,
    -- The Paket an offer is for.
    package_id   uuid REFERENCES package (id),
    -- The link a workspace message carries; its text holds the key until it is sent.
    firm_link_id uuid REFERENCES firm_link (id),
    to_address text        NOT NULL,
    subject    text        NOT NULL,
    text       text        NOT NULL,
    html       text        NOT NULL,
    created_at timestamptz NOT NULL,
    -- The sends that failed and may be tried again.
    attempts   integer     NOT NULL DEFAULT 0,
    sent_at    timestamptz,
    error      text
);
CREATE INDEX mail_unsent ON mail (created_at) WHERE sent_at IS NULL AND error IS NULL;

-- An erasure an Auftraggeber's system sent, by its CloudEvent `source` and `id`: the
-- same pair answers the same Confirmation; from another caller or with another body,
-- a conflict.
CREATE TABLE erasure (
    source       text        NOT NULL,
    event_id     text        NOT NULL,
    credential   text        NOT NULL,
    body_digest  text        NOT NULL,
    jobs         integer     NOT NULL CHECK (jobs >= 0),
    confirmation jsonb       NOT NULL,
    received_at  timestamptz NOT NULL,
    PRIMARY KEY (source, event_id)
);

CREATE TABLE idempotency_key (
    key            text        NOT NULL,
    role           text        NOT NULL,
    request_digest text        NOT NULL,
    -- 0 while the request runs, then the status it was answered with.
    status         smallint    NOT NULL,
    response       jsonb,
    created_at     timestamptz NOT NULL,
    PRIMARY KEY (role, key)
);

-- A person of a firm's data-directory entry who has been given a link.
CREATE TABLE monteur (
    id         uuid PRIMARY KEY,
    firm       text        NOT NULL,
    person     text        NOT NULL,
    name       text        NOT NULL,
    created_at timestamptz NOT NULL,
    UNIQUE (firm, person)
);

CREATE TABLE monteur_link (
    id          uuid PRIMARY KEY,
    key_digest  text        NOT NULL UNIQUE,
    monteur_id  uuid        NOT NULL REFERENCES monteur (id),
    created_at  timestamptz NOT NULL,
    expires_at  timestamptz NOT NULL,
    ended_at    timestamptz,
    -- A key development mode handed out: it lives beside the one the office made.
    development boolean     NOT NULL DEFAULT false
);
CREATE UNIQUE INDEX monteur_link_live ON monteur_link (monteur_id, development)
    WHERE ended_at IS NULL;

-- Who does a placed job and on which day: the firm's own matter. The row is removed
-- when the job leaves `placed`; nothing on the Auftraggeber's side reads it.
CREATE TABLE assignment (
    job_id      uuid PRIMARY KEY REFERENCES job (id),
    monteur_id  uuid        NOT NULL REFERENCES monteur (id),
    day         date        NOT NULL,
    assigned_at timestamptz NOT NULL
);
CREATE INDEX assignment_monteur ON assignment (monteur_id, day);

CREATE TABLE visit (
    id              uuid PRIMARY KEY,
    job_id          uuid        NOT NULL REFERENCES job (id),
    -- Which visit of the job it is: the failed visits before it, plus one.
    attempt         smallint    NOT NULL CHECK (attempt >= 1),
    -- The job's returns when the visit started: 0 before any objection.
    round           smallint    NOT NULL DEFAULT 0 CHECK (round >= 0),
    monteur_id      uuid        NOT NULL REFERENCES monteur (id),
    firm            text        NOT NULL,
    person          text        NOT NULL,
    started_link    uuid        NOT NULL REFERENCES monteur_link (id),
    ended_link      uuid REFERENCES monteur_link (id),
    state           text        NOT NULL CHECK (state IN ('open', 'submitted', 'failed', 'abandoned')),
    started_at      timestamptz NOT NULL,
    -- When the service received the visit's end.
    ended_at        timestamptz,
    -- When the phone says it finished: its clock, checked against the start and ours.
    finished_at     timestamptz CHECK (finished_at IS NULL OR finished_at >= started_at),
    catalog_version text        NOT NULL REFERENCES catalog_version (version),
    -- What was recorded, by capture id, with what the service measured.
    captures        jsonb,
    completeness    jsonb,
    outcome         text,
    reason          text,
    party           text,
    note            text,
    outcome_photo   text,
    -- The digest of the request that ended the visit: the same request again gets
    -- the same answer.
    end_digest      text,
    -- „Darf er?" as decided when the visit closed, with the Nachweis records it was
    -- held against: `{ firm, person, nachweise }`.
    eligibility     jsonb,
    CHECK ((state = 'open') = (ended_at IS NULL)),
    CHECK (state NOT IN ('submitted', 'failed') OR eligibility IS NOT NULL),
    -- A closed visit holds what it closed with.
    CHECK (state <> 'failed' OR (outcome IS NOT NULL AND party IS NOT NULL)),
    CHECK (state <> 'submitted' OR (captures IS NOT NULL AND end_digest IS NOT NULL))
);
CREATE UNIQUE INDEX visit_open    ON visit (job_id) WHERE state = 'open';
CREATE UNIQUE INDEX visit_attempt ON visit (job_id, attempt) WHERE state <> 'abandoned';
CREATE INDEX visit_monteur        ON visit (monteur_id, ended_at);
-- Every visit of a job, whatever its state: the partial indexes serve no such read.
CREATE INDEX visit_job            ON visit (job_id);
-- The failed visits a statement may owe for: before any rework.
CREATE INDEX visit_failed_first   ON visit (party, job_id) WHERE state = 'failed' AND round = 0;

-- A failed visit's dispute: opened when the customer tells it differently, closed by
-- a resolution naming the party. Insert-only; the latest row decides.
CREATE TABLE visit_dispute (
    id            uuid PRIMARY KEY,
    seq           bigint GENERATED ALWAYS AS IDENTITY UNIQUE,
    visit_id      uuid        NOT NULL REFERENCES visit (id),
    job_id        uuid        NOT NULL REFERENCES job (id),
    kind          text        NOT NULL CHECK (kind IN ('opened', 'resolved')),
    at            timestamptz NOT NULL,
    -- Who: as `job_history.actor` keeps it.
    actor         jsonb       NOT NULL,
    note          text CHECK (note IS NULL OR (kind = 'opened' AND char_length(note) BETWEEN 1 AND 500)),
    party         text CHECK (party IN ('customer', 'firm', 'client', 'nobody')),
    CHECK ((kind = 'resolved') = (party IS NOT NULL))
);
CREATE INDEX visit_dispute_visit ON visit_dispute (visit_id, seq);

-- The party a failed visit is settled by: the latest resolution's, else the visit's
-- own; NULL while a dispute is open, which owes nothing.
CREATE FUNCTION settled_party(visit uuid, own text) RETURNS text LANGUAGE sql STABLE AS $$
    SELECT CASE
        WHEN NOT EXISTS (SELECT 1 FROM visit_dispute WHERE visit_id = visit) THEN own
        -- An opened row has no party.
        ELSE (SELECT party FROM visit_dispute WHERE visit_id = visit ORDER BY seq DESC LIMIT 1)
    END
$$;

CREATE TABLE photo (
    id         uuid PRIMARY KEY,
    visit_id   uuid        NOT NULL REFERENCES visit (id),
    -- The capture of the job type, or `outcome`.
    capture    text        NOT NULL,
    -- `sha256:` and 64 hex digits over the stored bytes, which carry no metadata.
    digest     text        NOT NULL,
    bytes      integer     NOT NULL,
    width      integer     NOT NULL,
    height     integer     NOT NULL,
    sharpness  integer     NOT NULL,
    brightness smallint    NOT NULL,
    -- The threshold of the job's catalogue version, which the measure was held to.
    threshold  integer     NOT NULL,
    -- 1 for the first upload of this capture in this visit.
    upload     smallint    NOT NULL CHECK (upload >= 1),
    created_at timestamptz NOT NULL,
    UNIQUE (visit_id, capture, upload)
);
CREATE INDEX photo_digest ON photo (digest);

-- The document a client's system books from: the bytes as they were built, once per
-- closing visit, so a reworked job keeps every result.
CREATE TABLE result (
    visit_id   uuid PRIMARY KEY REFERENCES visit (id),
    job_id     uuid        NOT NULL REFERENCES job (id),
    shape      text        NOT NULL REFERENCES result_contract (shape),
    document   text        NOT NULL,
    digest     text        NOT NULL,
    created_at timestamptz NOT NULL
);
CREATE INDEX result_job ON result (job_id, created_at);

-- The firm's completion notice, issued at each submission: the date by whose end
-- silence accepts the job (§ 640 Abs. 2 BGB), computed once.
CREATE TABLE notice (
    id           uuid PRIMARY KEY,
    job_id       uuid        NOT NULL REFERENCES job (id),
    visit_id     uuid        NOT NULL UNIQUE REFERENCES visit (id),
    firm         text        NOT NULL,
    submitted_at timestamptz NOT NULL,
    accept_by    date        NOT NULL,
    sentence     text        NOT NULL,
    -- Who issued it: the Monteur whose submission it is, by the id of his link.
    actor        text        NOT NULL CHECK (actor = 'monteur'),
    credential   text        NOT NULL,
    created_at   timestamptz NOT NULL
);
CREATE INDEX notice_job       ON notice (job_id, created_at DESC);
CREATE INDEX notice_accept_by ON notice (accept_by);

-- `actor` is `pass`, `coordinator`, `system` or `firm`; `credential` the first 16 hex
-- digits of the static token's digest, the firm link's id, or `pass`.
CREATE TABLE acceptance (
    job_id      uuid PRIMARY KEY REFERENCES job (id),
    notice_id   uuid        NOT NULL UNIQUE REFERENCES notice (id),
    accepted_on date        NOT NULL,
    how         text        NOT NULL CHECK (how IN ('lapsed', 'person', 'system')),
    reserved    text[]      NOT NULL,
    actor       text        NOT NULL CHECK (actor IN ('pass', 'coordinator', 'system')),
    credential  text        NOT NULL,
    -- The person the operator's proxy named, when a coordinator acted.
    operator_id   text,
    operator_name text,
    recorded_at timestamptz NOT NULL
);
CREATE INDEX acceptance_on ON acceptance (accepted_on);

-- One objection ends its notice.
CREATE TABLE objection (
    id         uuid PRIMARY KEY,
    job_id     uuid        NOT NULL REFERENCES job (id),
    notice_id  uuid        NOT NULL UNIQUE REFERENCES notice (id),
    defects    text[]      NOT NULL CHECK (cardinality(defects) >= 1),
    note       text,
    actor      text        NOT NULL CHECK (actor IN ('coordinator', 'system')),
    credential text        NOT NULL,
    -- The person the operator's proxy named, when a coordinator acted.
    operator_id   text,
    operator_name text,
    created_at timestamptz NOT NULL
);
CREATE INDEX objection_job ON objection (job_id, created_at);

-- A firm's sealed weekly statement: written once by the seal pass with its lines,
-- its canonical document, the document's digest and its signature.
CREATE TABLE statement (
    id          text PRIMARY KEY,
    firm        text        NOT NULL,
    week_from   date        NOT NULL,
    week_to     date        NOT NULL,
    line_count  integer     NOT NULL CHECK (line_count >= 0),
    total_cents bigint      NOT NULL,
    sealed_at   timestamptz NOT NULL,
    due_on      date        NOT NULL,
    document    text        NOT NULL,
    digest      text        NOT NULL,
    signature   text        NOT NULL,
    kid         text        NOT NULL,
    development boolean     NOT NULL,
    -- The seal pass writes it, with no credential; `sealed_at` is the instant.
    actor       text        NOT NULL CHECK (actor = 'pass'),
    credential  text CHECK (credential IS NULL),
    UNIQUE (firm, week_from)
);
CREATE INDEX statement_firm ON statement (firm, week_from DESC);

-- The key is the owed item's: an item is on one line ever.
CREATE TABLE statement_line (
    key               text PRIMARY KEY,
    statement_id      text        NOT NULL REFERENCES statement (id),
    job_id            uuid        NOT NULL REFERENCES job (id),
    visit_id          uuid REFERENCES visit (id),
    item              text        NOT NULL,
    on_day            date        NOT NULL,
    unit_cents        bigint      NOT NULL,
    quantity          integer     NOT NULL,
    amount_cents      bigint      NOT NULL,
    cause             jsonb       NOT NULL,
    framework_version text        NOT NULL,
    catalog_version   text        NOT NULL,
    carried_from      text,
    -- Written with its statement by the seal pass.
    actor             text        NOT NULL CHECK (actor = 'pass'),
    credential        text CHECK (credential IS NULL),
    recorded_at       timestamptz NOT NULL
);
CREATE INDEX statement_line_order ON statement_line (statement_id, on_day, key);
CREATE INDEX statement_line_job   ON statement_line (job_id);
CREATE INDEX statement_line_visit ON statement_line (visit_id) WHERE visit_id IS NOT NULL;

CREATE TABLE statement_payment (
    statement_id text PRIMARY KEY REFERENCES statement (id),
    paid_on      date        NOT NULL,
    actor        text        NOT NULL CHECK (actor IN ('coordinator', 'system')),
    credential   text        NOT NULL,
    -- The person the operator's proxy named, when a coordinator acted.
    operator_id   text,
    operator_name text,
    recorded_at  timestamptz NOT NULL
);

-- A firm's objection to a line or, for a missing line, to the statement. It cites a
-- draft or a sealed statement by id and is never part of the signed document.
CREATE TABLE line_objection (
    id           uuid PRIMARY KEY,
    statement_id text        NOT NULL,
    firm         text        NOT NULL,
    line_key     text,
    job_id       uuid REFERENCES job (id),
    reason       text        NOT NULL CHECK (reason IN ('price-wrong', 'party-wrong', 'missing-line', 'other')),
    note         text,
    actor        text        NOT NULL CHECK (actor = 'firm'),
    credential   text        NOT NULL,
    created_at   timestamptz NOT NULL,
    CHECK ((line_key IS NULL) = (reason = 'missing-line'))
);
CREATE INDEX line_objection_statement ON line_objection (statement_id, firm);

CREATE TABLE objection_answer (
    objection_id uuid PRIMARY KEY REFERENCES line_objection (id),
    text         text        NOT NULL,
    actor        text        NOT NULL CHECK (actor = 'coordinator'),
    credential   text        NOT NULL,
    -- The person the operator's proxy named, when a coordinator acted.
    operator_id   text,
    operator_name text,
    created_at   timestamptz NOT NULL
);

-- What a person at the Auftraggeber is asked to look at. A flag about a firm's link
-- has no job and names the firm in `detail`.
CREATE TABLE job_flag (
    id         uuid PRIMARY KEY,
    job_id     uuid REFERENCES job (id),
    kind       text        NOT NULL CHECK (kind IN ('photo-kept', 'job-failed', 'firm-link-not-sent', 'sample', 'returned-again', 'line-objected', 'statement-refused')),
    detail     jsonb       NOT NULL,
    created_at timestamptz NOT NULL,
    seen_at    timestamptz
);
CREATE INDEX job_flag_unseen ON job_flag (created_at) WHERE seen_at IS NULL;
CREATE INDEX job_flag_job    ON job_flag (job_id);
-- A refused statement has one unseen row per reason, found by the seal pass.
CREATE INDEX job_flag_statement_refused ON job_flag ((detail ->> 'statement_id'), (detail ->> 'code'))
    WHERE kind = 'statement-refused' AND seen_at IS NULL;

CREATE TABLE subscription (
    id                    uuid PRIMARY KEY,
    name                  text        NOT NULL,
    url                   text        NOT NULL,
    -- CloudEvents Subscriptions API filters, as cloudevents-kit writes them back.
    filters               jsonb       NOT NULL CHECK (jsonb_typeof(filters) = 'array'),
    -- Readable, because every delivery is signed with it. Returned once, logged never.
    secret                text        NOT NULL,
    previous_secret       text,
    previous_secret_until timestamptz,
    state                 text        NOT NULL CHECK (state IN ('active', 'paused')),
    paused_reason         text CHECK (paused_reason IN ('manual', 'gone', 'exhausted')),
    paused_at             timestamptz,
    -- The last event position looked at; a new subscription starts at the newest.
    cursor                bigint      NOT NULL,
    created_at            timestamptz NOT NULL,
    secret_renewed_at     timestamptz,
    CHECK ((state = 'paused') = (paused_reason IS NOT NULL))
);

CREATE TABLE delivery (
    id              uuid PRIMARY KEY,
    subscription_id uuid        NOT NULL REFERENCES subscription (id) ON DELETE CASCADE,
    kind            text        NOT NULL CHECK (kind IN ('event', 'replay', 'ping')),
    event_id        uuid        NOT NULL,
    -- The event's position in the log; a test event has none.
    position        bigint,
    type            text        NOT NULL,
    subject         text,
    -- The envelope's exact bytes: what is signed and sent on every attempt.
    body            text        NOT NULL,
    state           text        NOT NULL CHECK (state IN ('pending', 'delivered', 'failed')),
    attempts        smallint    NOT NULL DEFAULT 0,
    next_attempt_at timestamptz,
    last_status     smallint,
    last_error      text,
    created_at      timestamptz NOT NULL,
    delivered_at    timestamptz
);
CREATE UNIQUE INDEX delivery_event ON delivery (subscription_id, event_id) WHERE kind = 'event';
-- An event waits while an earlier one of the same subscription and subject is pending.
CREATE INDEX delivery_pending ON delivery (subscription_id, subject, position) WHERE state = 'pending';
CREATE INDEX delivery_due     ON delivery (next_attempt_at) WHERE state = 'pending';
CREATE INDEX delivery_log     ON delivery (subscription_id, id);
-- A subscription's failed deliveries and its last delivery, read with every view of
-- it, without walking its whole log.
CREATE INDEX delivery_failed    ON delivery (subscription_id, id) WHERE state = 'failed';
CREATE INDEX delivery_delivered ON delivery (subscription_id, delivered_at);

CREATE TABLE delivery_attempt (
    id          uuid PRIMARY KEY,
    delivery_id uuid        NOT NULL REFERENCES delivery (id) ON DELETE CASCADE,
    number      smallint    NOT NULL,
    at          timestamptz NOT NULL,
    status      smallint,
    duration_ms integer     NOT NULL,
    error       text,
    UNIQUE (delivery_id, number)
);

-- History, events, results and catalogue versions are append-only for every role:
-- the trigger refuses a change even from the owner, and the runtime role is granted
-- no UPDATE or DELETE on them at all.
CREATE FUNCTION refuse_change() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION '% is append-only', TG_TABLE_NAME USING ERRCODE = 'restrict_violation';
END
$$;
-- Whether this transaction is `erase_job` at work on `target`, an erased job. The
-- runtime role holds no UPDATE on the append-only tables, so only that function can
-- use the exception.
CREATE FUNCTION erasing(target uuid) RETURNS boolean LANGUAGE sql STABLE AS $$
    SELECT target IS NOT NULL
       AND current_setting('fieldlink.erasing', true) = target::text
       AND EXISTS (SELECT 1 FROM job WHERE id = target AND erased_at IS NOT NULL)
$$;
CREATE FUNCTION refuse_change_but_erasure() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    target uuid;
BEGIN
    IF TG_OP = 'UPDATE' THEN
        IF TG_TABLE_NAME = 'event' THEN
            -- Only the data of a work order's event holds what an erasure takes.
            IF to_jsonb(NEW) - 'data' = to_jsonb(OLD) - 'data' THEN
                SELECT l.job_id INTO target
                FROM work_order o JOIN work_line l ON l.work_order_id = o.id
                WHERE OLD.type = 'de.fieldlink.work-order.changed' AND o.reference = OLD.subject
                  AND erasing(l.job_id);
            END IF;
        ELSIF TG_TABLE_NAME = 'objection_answer' THEN
            SELECT job_id INTO target FROM line_objection WHERE id = OLD.objection_id;
        ELSE
            target := OLD.job_id;
        END IF;
        IF erasing(target) THEN
            RETURN NEW;
        END IF;
    END IF;
    RAISE EXCEPTION '% is append-only', TG_TABLE_NAME USING ERRCODE = 'restrict_violation';
END
$$;
CREATE TRIGGER job_history_append_only BEFORE UPDATE OR DELETE ON job_history
    FOR EACH ROW EXECUTE FUNCTION refuse_change_but_erasure();
CREATE TRIGGER event_append_only BEFORE UPDATE OR DELETE ON event
    FOR EACH ROW EXECUTE FUNCTION refuse_change_but_erasure();

CREATE TRIGGER catalog_version_append_only BEFORE UPDATE OR DELETE ON catalog_version
    FOR EACH ROW EXECUTE FUNCTION refuse_change();
CREATE TRIGGER result_contract_append_only BEFORE UPDATE OR DELETE ON result_contract
    FOR EACH ROW EXECUTE FUNCTION refuse_change();
CREATE TRIGGER result_append_only BEFORE UPDATE OR DELETE ON result
    FOR EACH ROW EXECUTE FUNCTION refuse_change_but_erasure();

-- Money and acceptance are insert-only for every role: the runtime role holds no
-- right to change them, and the trigger refuses the owner too. An operator who must
-- change a row disables the trigger first; a changed sealed document then no longer
-- hashes to its digest, which every read path checks.
CREATE TRIGGER framework_version_insert_only BEFORE UPDATE OR DELETE ON framework_version
    FOR EACH ROW EXECUTE FUNCTION refuse_change();
CREATE TRIGGER notice_insert_only BEFORE UPDATE OR DELETE ON notice
    FOR EACH ROW EXECUTE FUNCTION refuse_change();
CREATE TRIGGER acceptance_insert_only BEFORE UPDATE OR DELETE ON acceptance
    FOR EACH ROW EXECUTE FUNCTION refuse_change();
CREATE TRIGGER objection_insert_only BEFORE UPDATE OR DELETE ON objection
    FOR EACH ROW EXECUTE FUNCTION refuse_change_but_erasure();
CREATE TRIGGER statement_insert_only BEFORE UPDATE OR DELETE ON statement
    FOR EACH ROW EXECUTE FUNCTION refuse_change();
CREATE TRIGGER statement_line_insert_only BEFORE UPDATE OR DELETE ON statement_line
    FOR EACH ROW EXECUTE FUNCTION refuse_change();
CREATE TRIGGER statement_payment_insert_only BEFORE UPDATE OR DELETE ON statement_payment
    FOR EACH ROW EXECUTE FUNCTION refuse_change();
CREATE TRIGGER line_objection_insert_only BEFORE UPDATE OR DELETE ON line_objection
    FOR EACH ROW EXECUTE FUNCTION refuse_change_but_erasure();
CREATE TRIGGER objection_answer_insert_only BEFORE UPDATE OR DELETE ON objection_answer
    FOR EACH ROW EXECUTE FUNCTION refuse_change_but_erasure();
CREATE TRIGGER visit_dispute_insert_only BEFORE UPDATE OR DELETE ON visit_dispute
    FOR EACH ROW EXECUTE FUNCTION refuse_change_but_erasure();

-- A visit changes only while it is open, and is never removed.
CREATE FUNCTION visit_closed_is_final() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP = 'UPDATE' AND (OLD.state = 'open' OR erasing(OLD.job_id)) THEN
        RETURN NEW;
    END IF;
    RAISE EXCEPTION 'a closed visit is final' USING ERRCODE = 'restrict_violation';
END
$$;
CREATE TRIGGER visit_final BEFORE UPDATE OR DELETE ON visit
    FOR EACH ROW EXECUTE FUNCTION visit_closed_is_final();

-- A photo never changes. It can be removed while its visit is open, and afterwards
-- only if neither the visit's captures nor its outcome name it: the retakes go, the
-- evidence stays.
CREATE FUNCTION photo_of_closed_visit_is_final() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    v visit%ROWTYPE;
BEGIN
    IF TG_OP = 'UPDATE' THEN
        RAISE EXCEPTION 'a photo never changes' USING ERRCODE = 'restrict_violation';
    END IF;
    SELECT * INTO v FROM visit WHERE id = OLD.visit_id;
    IF v.state <> 'open' AND NOT erasing(v.job_id) AND (
        v.outcome_photo = OLD.digest
        OR EXISTS (
            SELECT 1 FROM jsonb_each(COALESCE(v.captures, '{}'::jsonb)) AS c
            WHERE c.value ->> 'digest' = OLD.digest
        )
    ) THEN
        RAISE EXCEPTION 'a photo of a closed visit is evidence' USING ERRCODE = 'restrict_violation';
    END IF;
    RETURN OLD;
END
$$;
CREATE TRIGGER photo_final BEFORE UPDATE OR DELETE ON photo
    FOR EACH ROW EXECUTE FUNCTION photo_of_closed_visit_is_final();

-- A flag is acknowledged once, and nothing else of it ever changes.
CREATE FUNCTION flag_seen_once() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF OLD.seen_at IS NOT NULL OR NEW.seen_at IS NULL
       OR (NEW.id, NEW.job_id, NEW.kind, NEW.detail, NEW.created_at)
          IS DISTINCT FROM (OLD.id, OLD.job_id, OLD.kind, OLD.detail, OLD.created_at) THEN
        RAISE EXCEPTION 'a flag is acknowledged once' USING ERRCODE = 'restrict_violation';
    END IF;
    RETURN NEW;
END
$$;
CREATE TRIGGER job_flag_seen_once BEFORE UPDATE ON job_flag
    FOR EACH ROW EXECUTE FUNCTION flag_seen_once();

-- A try never changes, and goes only together with its delivery.
CREATE FUNCTION delivery_attempt_with_its_delivery() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP = 'DELETE' AND NOT EXISTS (SELECT 1 FROM delivery WHERE id = OLD.delivery_id) THEN
        RETURN OLD;
    END IF;
    RAISE EXCEPTION 'delivery_attempt is append-only' USING ERRCODE = 'restrict_violation';
END
$$;
CREATE TRIGGER delivery_attempt_append_only BEFORE UPDATE OR DELETE ON delivery_attempt
    FOR EACH ROW EXECUTE FUNCTION delivery_attempt_with_its_delivery();

-- Removes the finished deliveries created before `before`, with their tries. The
-- runtime role may call it and may not delete a delivery itself. Whatever `before`
-- is, nothing is removed that is less than 30 days older than the newest delivery:
-- a wrong argument cannot empty the log.
CREATE FUNCTION purge_deliveries(before timestamptz) RETURNS bigint
    LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
DECLARE
    removed bigint;
BEGIN
    DELETE FROM delivery
    WHERE created_at < before
      AND state <> 'pending'
      AND created_at < (SELECT MAX(created_at) FROM delivery) - INTERVAL '30 days';
    GET DIAGNOSTICS removed = ROW_COUNT;
    RETURN removed;
END
$$;
-- A `work-request@1` document without the readings and photos of one line.
CREATE FUNCTION without_readings(document jsonb, line text) RETURNS jsonb LANGUAGE sql IMMUTABLE AS $$
    SELECT jsonb_set(document, '{lines}', jsonb_agg(
        CASE WHEN l ->> 'id' = line
             THEN (l - 'evidence') #- '{removed,readings}' #- '{installed,readings}'
             ELSE l END
        ORDER BY position))
    FROM jsonb_array_elements(document -> 'lines') WITH ORDINALITY AS u(l, position)
$$;
-- Erases a household's data from a job for `erasure@1`. The name, the address, the
-- notes, the captures, the result documents and the photos go; the job, its history,
-- its digests and its money stay. Answers the digests of the removed photos, whose
-- files the caller removes after its commit.
CREATE FUNCTION erase_job(target uuid, at timestamptz) RETURNS SETOF text
    LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
DECLARE
    gone text[];
BEGIN
    UPDATE job SET erased_at = COALESCE(erased_at, at),
        document = document - 'site' - 'customer',
        postcode = NULL, street = NULL, house_number = NULL, addition = NULL, town = NULL,
        customer_name = NULL
    WHERE id = target;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'no job %', target USING ERRCODE = 'no_data_found';
    END IF;
    PERFORM set_config('fieldlink.erasing', target::text, true);
    UPDATE job_history SET detail = detail - 'reason' - 'note' - 'days'
    WHERE job_id = target AND (detail ? 'reason' OR detail ? 'note' OR detail ? 'days');
    UPDATE household_link SET ended_at = at WHERE job_id = target AND ended_at IS NULL;
    DELETE FROM day_request WHERE job_id = target;
    UPDATE result SET document = '' WHERE job_id = target AND document <> '';
    UPDATE work_order o SET document = without_readings(o.document, l.line_id)
    FROM work_line l WHERE l.work_order_id = o.id AND l.job_id = target;
    UPDATE event e SET data = without_readings(e.data, l.line_id)
    FROM work_line l JOIN work_order o ON o.id = l.work_order_id
    WHERE l.job_id = target AND e.subject = o.reference
      AND e.type = 'de.fieldlink.work-order.changed';
    UPDATE objection SET note = NULL WHERE job_id = target AND note IS NOT NULL;
    UPDATE objection_answer SET text = '' WHERE text <> ''
        AND objection_id IN (SELECT id FROM line_objection WHERE job_id = target);
    UPDATE line_objection SET note = NULL WHERE job_id = target AND note IS NOT NULL;
    UPDATE visit_dispute SET note = NULL WHERE job_id = target AND note IS NOT NULL;
    UPDATE visit SET note = NULL, outcome_photo = NULL,
        captures = CASE WHEN captures IS NULL THEN NULL ELSE '{}'::jsonb END
    WHERE job_id = target;
    WITH removed AS (
        DELETE FROM photo p USING visit v
        WHERE p.visit_id = v.id AND v.job_id = target
        RETURNING p.digest
    )
    SELECT array_agg(DISTINCT digest) INTO gone FROM removed;
    PERFORM set_config('fieldlink.erasing', '', true);
    RETURN QUERY SELECT unnest(COALESCE(gone, '{}'::text[]));
END
$$;
REVOKE ALL ON FUNCTION erase_job(uuid, timestamptz) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION erase_job(uuid, timestamptz) TO fieldlink_app;

REVOKE ALL ON FUNCTION purge_deliveries(timestamptz) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION purge_deliveries(timestamptz) TO fieldlink_app;

GRANT SELECT ON meta TO fieldlink_app;
GRANT SELECT, INSERT, UPDATE ON clock, mapping, package, job, mail, work_order, alternative TO fieldlink_app;
GRANT SELECT, INSERT, UPDATE, DELETE ON arrival, idempotency_key TO fieldlink_app;
GRANT SELECT, INSERT, DELETE ON offer_link TO fieldlink_app;
GRANT SELECT, INSERT ON work_line, erasure, job_history, event, catalog_version, result_contract, result, delivery_attempt TO fieldlink_app;
GRANT SELECT, INSERT ON framework_version, notice, acceptance, objection, statement,
    statement_line, statement_payment, line_objection, objection_answer, visit_dispute
    TO fieldlink_app;
-- A link ends and a visit closes by an update; neither is ever deleted.
GRANT SELECT, INSERT, UPDATE ON firm_link, monteur, monteur_link, visit, job_flag, delivery, household_link TO fieldlink_app;
GRANT SELECT, INSERT, DELETE ON photo TO fieldlink_app;
GRANT SELECT, INSERT, UPDATE, DELETE ON assignment, subscription, day_request TO fieldlink_app;
GRANT USAGE ON SEQUENCE event_seq_seq TO fieldlink_app;
