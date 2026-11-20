-- The runtime role fieldlinkd connects as: it may log in and read and write the rows
-- the schema grants it, and owns nothing, so it can never alter a table, a trigger
-- or a grant. The password is for development; a deployment sets its own.
CREATE ROLE fieldlink_app LOGIN PASSWORD 'fieldlink_app' NOSUPERUSER NOCREATEDB NOCREATEROLE;
