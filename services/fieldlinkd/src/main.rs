//! `fieldlinkd`: the daemon, and two helpers that need no database.

use std::path::PathBuf;
use std::process::ExitCode;

use fieldlink_service::auth::{digest, hex};
use fieldlink_service::{Config, shutdown, telemetry};

const USAGE: &str = "\
usage: fieldlinkd [--config <file>]   run the service (default file: fieldlinkd.toml, if present;
                                      every key can also be set as FIELDLINK_<KEY>)
       fieldlinkd token               print a new random token and its SHA-256 digest
       fieldlinkd openapi             print the OpenAPI document";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["token"] => token(),
        ["openapi"] => {
            print!("{}", fieldlinkd::openapi_json());
            ExitCode::SUCCESS
        }
        [] => serve(None),
        ["--config", path] => serve(Some(PathBuf::from(path))),
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

/// A token of 43 characters from 32 random bytes; the configuration takes the digest.
fn token() -> ExitCode {
    let Ok(token) = fieldlinkd::offers::new_key() else {
        eprintln!("no random source");
        return ExitCode::FAILURE;
    };
    println!("token:  {token}");
    println!("digest: {}", hex(&digest(&token)));
    println!(
        "The token goes to its user once; the digest goes into `tokens.coordinator` or `tokens.system`."
    );
    ExitCode::SUCCESS
}

fn serve(config: Option<PathBuf>) -> ExitCode {
    let default = PathBuf::from("fieldlinkd.toml");
    let path = config.or_else(|| default.exists().then_some(default));
    let config = match Config::load(path.as_deref()) {
        Ok(config) => config,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::FAILURE;
        }
    };
    telemetry::init("info");
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("runtime: {error}");
            return ExitCode::FAILURE;
        }
    };
    match runtime.block_on(run(config)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

async fn run(config: Config) -> Result<(), String> {
    // A tool without a declared level is a fault of the build, never left out quietly.
    let faults = fieldlinkd::mcp::faults(&fieldlinkd::openapi());
    if !faults.is_empty() {
        return Err(format!("the agent surface: {}", faults.join("; ")));
    }
    let listen = config.listen;
    let state = fieldlinkd::start(config)
        .await
        .map_err(|error| error.to_string())?;
    let listener = tokio::net::TcpListener::bind(listen)
        .await
        .map_err(|error| format!("listen {listen}: {error}"))?;
    let passes = fieldlinkd::passes::spawn(state.clone());
    let deliveries = fieldlinkd::delivery::spawn(state.clone());
    tracing::info!(
        %listen,
        development = state.config.is_development(),
        simulated_clock = state.clock.is_simulated(),
        "fieldlinkd listening"
    );
    let served = axum::serve(listener, fieldlinkd::router(state))
        .with_graceful_shutdown(shutdown::drained())
        .await;
    passes.abort();
    deliveries.abort();
    served.map_err(|error| format!("serve: {error}"))
}
