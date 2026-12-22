# fieldlink — task runner (https://just.systems)
#
# `just` with no arguments lists every recipe.

set shell := ["bash", "-uc"]

# MSRV — keep in sync with `rust-version` in Cargo.toml and rust-toolchain.toml.
msrv := "1.94"

wasm_out := "site/static/playground/fieldlink.wasm"
# The same module where the screens load it from.
wasm_web := "web/public/fieldlink.wasm"

# The development database of compose.yaml: the owner applies the schema, the
# service runs as the role that owns nothing.
postgres_port := env("FIELDLINK_POSTGRES_PORT", "55433")
owner_url := "postgres://fieldlink_owner:fieldlink_owner@127.0.0.1:" + postgres_port + "/fieldlink"
app_url   := "postgres://fieldlink_app:fieldlink_app@127.0.0.1:" + postgres_port + "/fieldlink"

# 📋 List all recipes
default:
    @just --list

# 🩺 Name each missing tool with its fix, and whether the database is up
doctor:
    #!/usr/bin/env bash
    set -uo pipefail
    missing=0
    need() {
        if command -v "$1" >/dev/null 2>&1; then echo "✓ $1"; else echo "✗ $1: $2"; missing=1; fi
    }
    need cargo "install Rust from https://rustup.rs"
    need just "cargo install just"
    need node "install Node.js 22 or later from https://nodejs.org"
    need npm "comes with Node.js"
    need docker "install Docker from https://docs.docker.com/get-docker/"
    need zola "install zola 0.23 (https://www.getzola.org), for the docs site only"
    if command -v rustup >/dev/null 2>&1 && ! rustup target list --installed | grep -q wasm32-unknown-unknown; then
        echo "✗ wasm32-unknown-unknown: rustup target add wasm32-unknown-unknown"; missing=1
    fi
    if command -v docker >/dev/null 2>&1 && ! docker compose version >/dev/null 2>&1; then
        echo "✗ docker compose: install the Compose plugin"; missing=1
    fi
    if [ ! -d web/node_modules ]; then echo "✗ web/node_modules: just web-install"; missing=1; fi
    if docker compose exec -T postgres pg_isready -q -U fieldlink_owner -d fieldlink >/dev/null 2>&1; then
        echo "✓ database on 127.0.0.1:{{postgres_port}}"
    else
        echo "✗ database: just db-up"; missing=1
    fi
    exit $missing

# 🎪 Build the image and run it in development mode with the sample estate
demo:
    docker compose --profile app up -d --build --wait
    @echo "🎪 http://127.0.0.1:8080/dev · stop with: just demo-down"

# 🎪 Stop the demo and forget its data, the development database included
demo-down:
    docker compose --profile app down --volumes

# ✅ Everything CI runs, in CI order
ci: fmt-check lint purity test test-db doc wasm catalog guards receiver-check contracts design parity site-check site-e2e web-check deny
    @echo "✅ all checks passed"

# 🎨 Format the workspace
fmt:
    cargo fmt --all

# 🎨 Check formatting
fmt-check:
    cargo fmt --all -- --check

# 📎 Clippy, pedantic, warnings are errors
lint:
    cargo clippy --workspace --all-targets -- -D warnings

# 🧊 The domain crate reads no clock, file, environment or network, has no hash
#    order, no unsafe and no float (the guard has a must-fail fixture in xtask)
purity:
    cargo run -q -p xtask -- check-purity

# 🧪 Tests, doctests and properties
test:
    cargo test --workspace

# 🧪 Release-mode properties and the performance budgets (the import of 5,400 rows
#    needs the database: `just db-up`)
test-release: db-up
    FIELDLINK_TEST_DATABASE_URL={{owner_url}} cargo test --workspace --release -- --include-ignored

# 🐘 Start PostgreSQL for development and the database tests (Docker, port 55433)
db-up:
    docker compose up -d --wait postgres

# 🐘 Stop PostgreSQL
db-down:
    docker compose down

# 🐘 Throw the database away and start an empty one: the schema has no migrations
db-reset:
    docker compose down --volumes
    docker compose up -d --wait postgres

# Only `fieldlink_t_` and 32 hex digits, only on the compose server, and only one no
# session uses: a test that runs keeps its database.
# 🐘 Drop the databases interrupted test runs left behind
db-clean:
    #!/usr/bin/env bash
    set -euo pipefail
    psql() { docker compose exec -T postgres psql -U fieldlink_owner -d postgres -qAtX "$@"; }
    names=$(psql -c "SELECT d.datname FROM pg_database d WHERE d.datname ~ '^fieldlink_t_[0-9a-f]{32}$' AND NOT EXISTS (SELECT 1 FROM pg_stat_activity a WHERE a.datname = d.datname)")
    count=0
    for name in $names; do
        if psql -c "DROP DATABASE IF EXISTS \"$name\"" 2>/dev/null; then count=$((count + 1)); fi
    done
    echo "🐘 dropped $count test database(s)"

# 🧪 The service and CLI tests against PostgreSQL (one fresh database per test;
#    without the variable these tests say that they were skipped)
test-db: db-up
    FIELDLINK_TEST_DATABASE_URL={{owner_url}} cargo test -p fieldlinkd -p fieldlink

# 🚀 Run fieldlinkd in development mode on http://127.0.0.1:8080/dev: the sample
#    Stadtwerk, a simulated clock, no mail server
dev: db-up wasm web
    FIELDLINK_ENVIRONMENT=development \
    FIELDLINK_DATABASE_URL={{app_url}} \
    FIELDLINK_MIGRATION_URL={{owner_url}} \
    FIELDLINK_DATA_DIR=examples/field-work \
    FIELDLINK_CATALOG_DIR=catalog/example-field-work \
    FIELDLINK_CLOCK=simulated:2026-11-19T08:00:00+01:00 \
    FIELDLINK_BLOB_DIR=.blobs \
    LOG_FORMAT=text \
    cargo run -p fieldlinkd

# 🖥️ Build the screens into web/dist, which fieldlinkd serves
web:
    npm --prefix web run build

# Packages come exactly from web/package-lock.json and run no install script
# (web/.npmrc): a script in a dependency would run with the developer's rights.
# 📦 Install the screens' packages
web-install:
    npm --prefix web ci

# 🖥️ The screens' checks: no known advisory, types, lint, tests, guards, the
#    generated client, the build
web-check:
    npm --prefix web audit --audit-level=high
    npm --prefix web run check

# Not part of `ci`: needs a browser. Drives the road against a service in development mode.
# 🎭 The road end to end in a browser
e2e:
    npm --prefix web run e2e

# 📜 Regenerate the service contract and the standalone job input schema
openapi:
    cargo run -q -p xtask -- openapi
    cargo run -q -p xtask -- job-schema

# 📚 Rustdoc, warnings are errors
doc:
    RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps

# 🕸️ Build the WebAssembly module (640 KiB raw, 160 KiB Brotli) for the playground and the screens
wasm:
    cargo build -q -p fieldlink-wasm --profile wasm --target wasm32-unknown-unknown
    mkdir -p site/static/playground web/public
    cp target/wasm32-unknown-unknown/wasm/fieldlink_wasm.wasm {{wasm_out}}
    cp {{wasm_out}} {{wasm_web}}
    @# 640 kB raw: Ed25519 and the bundle reader for the Akte verifier took the module
    @# from 407 kB to about 520 kB; what travels is the brotli size, held to 160 kB.
    @size=$(wc -c < {{wasm_out}}); echo "🕸️ wasm: $size bytes"; test "$size" -le 655360
    @br=$(node -e 'const z=require("node:zlib");const b=require("node:fs").readFileSync(process.argv[1]);process.stdout.write(String(z.brotliCompressSync(b,{params:{[z.constants.BROTLI_PARAM_QUALITY]:11,[z.constants.BROTLI_PARAM_SIZE_HINT]:b.length}}).length))' {{wasm_out}}); echo "🕸️ wasm brotli: $br bytes"; test "$br" -le 163840

# 📒 Check the sample catalogue with the CLI
catalog:
    cargo run -q -p fieldlink -- catalog check catalog/example-msb
    cargo run -q -p fieldlink -- catalog check catalog/example-field-work

# Rehearse the receiving systems against the bundled field-work cases
receiver-check:
    cargo run -q -p fieldlink -- posting check examples/field-work/receiver-conformance --expect

# 🎨 The copies of the stack's design are its generated files, byte for byte;
#    skipped without a sibling checkout
design umbrella="../open-utility-stack":
    #!/usr/bin/env bash
    set -euo pipefail
    if [ ! -f "{{umbrella}}/design/stack.css" ]; then echo "🎨 design: no {{umbrella}}, skipped"; exit 0; fi
    for file in stack.css Icon.tsx; do
        cmp -s "web/src/ui/$file" "{{umbrella}}/design/$file" \
            || { echo "🎨 web/src/ui/$file differs from the stack's design/$file: copy it again"; exit 1; }
    done

# 📜 The appointment@1, erasure@1 and work-request@1 samples pass the stack's
#    checker, and the vendored profiles are the stack's; skipped without a sibling checkout
contracts umbrella="../open-utility-stack":
    #!/usr/bin/env bash
    set -euo pipefail
    if [ ! -f "{{umbrella}}/contracts/check.py" ]; then echo "📜 contracts: no {{umbrella}}, skipped"; exit 0; fi
    for file in profiles/appointment@1.schema.json profiles/erasure@1.schema.json profiles/work-request@1.schema.json common/time.schema.json common/reference.schema.json; do
        cmp -s "schemas/contracts/$file" "{{umbrella}}/contracts/$file" \
            || { echo "📜 schemas/contracts/$file differs from the stack's copy"; exit 1; }
    done
    for sample in tests/contracts/appointment@1.*.json; do
        uv run -q "{{umbrella}}/contracts/check.py" appointment@1 "$sample"
    done
    for sample in tests/contracts/work-request@1.*.json; do
        uv run -q "{{umbrella}}/contracts/check.py" work-request@1 "$sample"
    done
    uv run -q "{{umbrella}}/contracts/check.py" urn:open-utility-stack:work-request:1:request examples/field-work/work-request.json
    uv run -q "{{umbrella}}/contracts/check.py" urn:open-utility-stack:erasure:1:confirmation tests/contracts/erasure@1.confirmation.json

# 🛡️ Repository guards (pointers, citations, the service's SQL, event types, what
#    an event may carry, the form of address, the published crates' boundary, pinned
#    actions, the committed OpenAPI document) with their must-fail fixtures
guards:
    cargo run -q -p xtask -- check-pointers
    cargo run -q -p xtask -- check-citations
    cargo run -q -p xtask -- check-queries
    cargo run -q -p xtask -- check-event-literals
    cargo run -q -p xtask -- check-event-data
    cargo run -q -p xtask -- check-anrede
    cargo run -q -p xtask -- check-person-view
    cargo run -q -p xtask -- check-boundary
    cargo run -q -p xtask -- check-actions
    cargo run -q -p xtask -- openapi --check
    cargo run -q -p xtask -- job-schema --check
    cargo test -q -p xtask

# ⚖️ Native and WebAssembly answers are the same bytes
parity: wasm
    node scripts/wasm-parity.mjs

# Not part of `ci`: a CI machine may have no browser. Needs Playwright with its
# Chromium on NODE_PATH; `--screenshots <dir>` keeps pictures at 390 px and 1280 px.
# 🎭 Drive the playground in a headless browser against the real module
playground-e2e *args: wasm
    node scripts/playground-e2e.mjs {{args}}

# 📣 Publish the input, result and event schemas on the docs site
schemas:
    rm -rf site/static/schemas
    mkdir -p site/static/schemas/events/v1 site/static/schemas/results site/static/schemas/jobs
    cp schemas/jobs/*.json site/static/schemas/jobs/
    cp schemas/events/v1/*.json site/static/schemas/events/v1/
    cp schemas/results/*.json site/static/schemas/results/

# 🔎 Write the verifier page as one file with its module (needs `just wasm`)
verifier-file: wasm
    cargo run -q -p xtask -- verifier-file

# 🗂️ Write the docs site's sample Akte and its changed copy
sample-record:
    cargo run -q -p xtask -- sample-record

# 🌐 Build the docs site
site: wasm verifier-file sample-record schemas
    zola --root site build

# 🌐 Check the docs site (links, templates), the single file's module digest and the
#    policies of the pages that must run no foreign script
site-check: wasm verifier-file sample-record schemas
    zola --root site check --skip-external-links
    cargo run -q -p xtask -- verifier-file --check
    cargo run -q -p xtask -- check-pages

# 🌐 Serve the docs site locally
site-serve: wasm verifier-file sample-record schemas
    zola --root site serve

# 🔎 Drive the verifier page and its single file in a headless Chromium (needs
#    Playwright with its Chromium on NODE_PATH, and zola)
site-e2e: site
    NODE_PATH="${NODE_PATH:-web/node_modules}" node scripts/verifier-e2e.mjs

# ⏱️ The release-mode performance budgets of the domain crate and the service
perf: db-up
    FIELDLINK_TEST_DATABASE_URL={{owner_url}} cargo test --release -p fieldlink-core -p fieldlinkd --test perf -- --include-ignored --nocapture

# ⏱️ The road from the sample list to a verified bundle through the interface, timed
first-job *args: db-up
    cargo run -q -p xtask -- first-job {{args}}

# 🛡️ Licences, sources, bans and known vulnerabilities
deny:
    cargo deny check

# 🦀 Build on the MSRV
msrv:
    cargo +{{msrv}} check --workspace --all-targets
