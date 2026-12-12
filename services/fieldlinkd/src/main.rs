//! `fieldlinkd`: the daemon, and four helpers that need no database.

use std::io::{Read as _, Write as _};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use fieldlink_service::auth::{digest, hex};
use fieldlink_service::{Config, outbound, shutdown, telemetry};

const USAGE: &str = "\
usage: fieldlinkd [--config <file>]   run the service (default file: fieldlinkd.toml, if present;
                                      every key can also be set as FIELDLINK_<KEY>)
       fieldlinkd token               print a new random token and its SHA-256 digest
       fieldlinkd openapi             print the OpenAPI document
       fieldlinkd healthcheck         exit 0 when /readyz on the operations listener
                                      (FIELDLINK_OPS_LISTEN, default 127.0.0.1:8081) says ready
       fieldlinkd check [--catalog <dir>] [--data <dir>]
                                      check the catalogue and the data directory as a start
                                      would (default: FIELDLINK_CATALOG_DIR, FIELDLINK_DATA_DIR)
       fieldlinkd check --sites <file>  check one sites.csv
                                      exit 0 when nothing is wrong, 1 with a line per fault";

fn main() -> ExitCode {
    outbound::install_tls_provider();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["token"] => token(),
        ["healthcheck"] => healthcheck(),
        ["check", options @ ..] => check(options),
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

/// The start's own checks of the files, without a database: what a start would refuse,
/// one line per fault.
fn check(options: &[&str]) -> ExitCode {
    let (mut catalog, mut data, mut sites) = (None, None, None);
    let mut options = options.iter();
    while let Some(option) = options.next() {
        let slot = match *option {
            "--catalog" => &mut catalog,
            "--data" => &mut data,
            "--sites" => &mut sites,
            _ => {
                eprintln!("{USAGE}");
                return ExitCode::from(2);
            }
        };
        let Some(value) = options.next() else {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        };
        *slot = Some(PathBuf::from(value));
    }
    let faults = match (sites, catalog, data) {
        (Some(file), None, None) => match fieldlinkd::work_orders::read_sites(&file) {
            Ok(found) => {
                println!("{}: {} Standorte, in Ordnung.", file.display(), found.len());
                return ExitCode::SUCCESS;
            }
            Err(faults) => faults,
        },
        (None, catalog, data) => {
            let from_env = |name: &str| std::env::var_os(name).map(PathBuf::from);
            let catalog = catalog.or_else(|| from_env("FIELDLINK_CATALOG_DIR"));
            let data = data.or_else(|| from_env("FIELDLINK_DATA_DIR"));
            let (Some(catalog), Some(data)) = (catalog, data) else {
                eprintln!("--catalog and --data, or FIELDLINK_CATALOG_DIR and FIELDLINK_DATA_DIR");
                return ExitCode::from(2);
            };
            match fieldlinkd::load::load(&catalog, &data) {
                Ok(_) => {
                    println!("{} und {}: in Ordnung.", catalog.display(), data.display());
                    return ExitCode::SUCCESS;
                }
                Err(error) => error.0,
            }
        }
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    for fault in faults {
        println!("{fault}");
    }
    ExitCode::FAILURE
}

/// The container's probe: the image has no shell and no HTTP client.
fn healthcheck() -> ExitCode {
    let configured = std::env::var("FIELDLINK_OPS_LISTEN").unwrap_or_default();
    let Ok(mut address) = (if configured.is_empty() {
        "127.0.0.1:8081"
    } else {
        configured.as_str()
    })
    .parse::<SocketAddr>() else {
        eprintln!("FIELDLINK_OPS_LISTEN is not an address");
        return ExitCode::FAILURE;
    };
    if address.ip().is_unspecified() {
        address.set_ip(match address.ip() {
            IpAddr::V4(_) => IpAddr::V4(Ipv4Addr::LOCALHOST),
            IpAddr::V6(_) => IpAddr::V6(Ipv6Addr::LOCALHOST),
        });
    }
    let timeout = Duration::from_secs(3);
    let answer = TcpStream::connect_timeout(&address, timeout).and_then(|mut stream| {
        stream.set_read_timeout(Some(timeout))?;
        stream
            .write_all(b"GET /readyz HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")?;
        let mut head = [0; 12];
        stream.read_exact(&mut head)?;
        Ok(head)
    });
    match answer {
        Ok(head) if head.starts_with(b"HTTP/1.1 200") => ExitCode::SUCCESS,
        Ok(_) => {
            eprintln!("not ready");
            ExitCode::FAILURE
        }
        Err(error) => {
            eprintln!("{address}: {error}");
            ExitCode::FAILURE
        }
    }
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
    let telemetry = telemetry::init("info");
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
    let ran = runtime.block_on(run(config));
    telemetry.shutdown();
    match ran {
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
    let (listen, ops_listen) = (config.listen, config.ops_listen);
    let state = fieldlinkd::start(config)
        .await
        .map_err(|error| error.to_string())?;
    let listener = tokio::net::TcpListener::bind(listen)
        .await
        .map_err(|error| format!("listen {listen}: {error}"))?;
    let ops_listener = tokio::net::TcpListener::bind(ops_listen)
        .await
        .map_err(|error| format!("listen {ops_listen}: {error}"))?;
    let ops_router = fieldlinkd::ops_router(&state);
    let ops = tokio::spawn(async move { axum::serve(ops_listener, ops_router).await });
    let passes = fieldlinkd::passes::spawn(state.clone());
    let deliveries = fieldlinkd::delivery::spawn(state.clone());
    tracing::info!(
        %listen,
        %ops_listen,
        development = state.config.is_development(),
        simulated_clock = state.clock.is_simulated(),
        "fieldlinkd listening"
    );
    let served = axum::serve(listener, fieldlinkd::router(state))
        .with_graceful_shutdown(shutdown::drained())
        .await;
    passes.abort();
    deliveries.abort();
    ops.abort();
    served.map_err(|error| format!("serve: {error}"))
}
