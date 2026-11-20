-- A view by person is what the guard is for.
CREATE TABLE visit (
    id     uuid PRIMARY KEY,
    person text NOT NULL
);
CREATE TABLE visit_count (
    person text PRIMARY KEY,
    visits integer NOT NULL
);
CREATE VIEW visits_by_person AS SELECT person, COUNT(*) FROM visit GROUP BY person;
CREATE MATERIALIZED VIEW monteur_days AS SELECT 1;
