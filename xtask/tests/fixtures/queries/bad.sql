-- A default like this defeats a simulated clock: now() in a comment is no harm.
CREATE TABLE mail (
    id         uuid PRIMARY KEY,
    created_at timestamptz NOT NULL DEFAULT CURRENT_TIMESTAMP,
    sent_on    date DEFAULT current_date
);
CREATE FUNCTION touch() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN NEW.created_at := clock_timestamp(); RETURN NEW; END $$;
