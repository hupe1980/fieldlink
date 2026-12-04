//! Requests that leave the service for an address somebody entered: which addresses
//! may be asked at all, and a client that connects only to an address that was
//! checked for the attempt.

use std::future::Future;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::{Client, Url};

/// The longest address.
pub const MAX_URL_CHARS: usize = 2000;
/// How long a connection may take.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// How long a request may take in all.
pub const TOTAL_TIMEOUT: Duration = Duration::from_secs(15);

/// Why an address is not asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddressFault {
    /// The scheme is not `https`.
    NotHttps,
    /// The address carries a user name or a password.
    Credentials,
    /// The address names no host.
    NoHost,
    /// The host is, or resolves to, an address that is not public.
    NotPublic,
    /// The address is longer than [`MAX_URL_CHARS`].
    TooLong,
}

impl AddressFault {
    /// The stable code.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NotHttps => "not-https",
            Self::Credentials => "credentials",
            Self::NoHost => "no-host",
            Self::NotPublic => "not-public",
            Self::TooLong => "too-long",
        }
    }
}

/// The `host:port` pairs a deployment lists although they are not public. A listed
/// pair may also be asked over `http`. An entry is that host on that port and
/// nothing else: another port of a listed host is held to the guard.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Allow(Vec<String>);

impl Allow {
    /// The pairs as the configuration states them.
    pub fn new(hosts: &[String]) -> Self {
        Self(hosts.iter().map(|host| host.to_ascii_lowercase()).collect())
    }

    /// Whether `host:port` is listed. `host` is without the brackets of an IPv6
    /// literal; the list states one with them.
    pub fn lists(&self, host: &str, port: u16) -> bool {
        let host = host.to_ascii_lowercase();
        let pair = if host.contains(':') {
            format!("[{host}]:{port}")
        } else {
            format!("{host}:{port}")
        };
        self.0.contains(&pair)
    }
}

/// An address that may be asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// The address.
    pub url: Url,
    /// Its host, without the brackets of an IPv6 literal.
    pub host: String,
    /// Its port, stated or the scheme's.
    pub port: u16,
    /// Whether the deployment lists host and port.
    pub listed: bool,
}

fn v4_is_public(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    let not_public = a == 0
        || a == 10
        || (a == 100 && (64..128).contains(&b))
        || a == 127
        || (a == 169 && b == 254)
        || (a == 172 && (16..32).contains(&b))
        || (a == 192 && b == 0 && c == 0)
        || (a == 192 && b == 0 && c == 2)
        || (a == 192 && b == 88 && c == 99)
        || (a == 192 && b == 168)
        || (a == 198 && (18..20).contains(&b))
        || (a == 198 && b == 51 && c == 100)
        || (a == 203 && b == 0 && c == 113)
        || a >= 224;
    !not_public
}

fn v6_is_public(ip: Ipv6Addr) -> bool {
    let s = ip.segments();
    let not_public = s[..6] == [0; 6]
        || (s[0] & 0xfe00) == 0xfc00
        || (s[0] & 0xffc0) == 0xfe80
        || (s[0] & 0xffc0) == 0xfec0
        || (s[0] & 0xff00) == 0xff00
        || (s[0] == 0x2001 && s[1] == 0x0db8)
        || (s[0] == 0x3fff && s[1] < 0x1000)
        // Embeddings of an IPv4 address: NAT64, 6to4, Teredo.
        || (s[0] == 0x0064 && s[1] == 0xff9b)
        || s[0] == 0x2002
        || (s[0] == 0x2001 && s[1] == 0)
        || (s[0] == 0x2001 && (s[1] & 0xfff0) == 0x0010)
        || (s[0] == 0x0100 && s[1..4] == [0; 3]);
    !not_public
}

/// Whether an address belongs to the public internet: outside loopback, private,
/// link-local, carrier-grade NAT, unique-local, multicast, unspecified, reserved
/// and documentation ranges, and no embedding of an IPv4 address in IPv6.
pub fn is_public(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(ip) => v4_is_public(ip),
        IpAddr::V6(ip) => v6_is_public(ip),
    }
}

/// Reads an address and says whether it may be asked: `https`, no credentials, a
/// host, at most [`MAX_URL_CHARS`] characters, and a literal address that is
/// public. A name is checked when it is resolved. A listed `host:port` passes
/// whatever it is, over `http` too.
pub fn check_url(text: &str, allow: &Allow) -> Result<Target, AddressFault> {
    if text.chars().count() > MAX_URL_CHARS {
        return Err(AddressFault::TooLong);
    }
    let url = Url::parse(text).map_err(|_| {
        let https = text
            .get(..8)
            .is_some_and(|start| start.eq_ignore_ascii_case("https://"));
        if https {
            AddressFault::NoHost
        } else {
            AddressFault::NotHttps
        }
    })?;
    if !matches!(url.scheme(), "https" | "http") {
        return Err(AddressFault::NotHttps);
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(AddressFault::Credentials);
    }
    let host = url.host_str().filter(|host| !host.is_empty());
    let host = host.ok_or(AddressFault::NoHost)?;
    let host = host
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_owned();
    let port = url.port_or_known_default().ok_or(AddressFault::NoHost)?;
    let listed = allow.lists(&host, port);
    if !listed {
        if url.scheme() != "https" {
            return Err(AddressFault::NotHttps);
        }
        let literal: Option<IpAddr> = host.parse().ok();
        let local = host.eq_ignore_ascii_case("localhost")
            || host.to_ascii_lowercase().ends_with(".localhost");
        if local || literal.is_some_and(|ip| !is_public(ip)) {
            return Err(AddressFault::NotPublic);
        }
    }
    Ok(Target {
        url,
        host,
        port,
        listed,
    })
}

/// The addresses of a name.
pub trait Lookup: Send + Sync + std::fmt::Debug {
    /// Every address `host` resolves to now.
    fn lookup<'a>(
        &'a self,
        host: &'a str,
    ) -> Pin<Box<dyn Future<Output = std::io::Result<Vec<IpAddr>>> + Send + 'a>>;
}

/// The operating system's resolver.
#[derive(Debug, Clone, Copy, Default)]
pub struct System;

impl Lookup for System {
    fn lookup<'a>(
        &'a self,
        host: &'a str,
    ) -> Pin<Box<dyn Future<Output = std::io::Result<Vec<IpAddr>>> + Send + 'a>> {
        Box::pin(async move {
            let found = tokio::net::lookup_host((host, 0)).await?;
            Ok(found.map(|address| address.ip()).collect())
        })
    }
}

/// A name resolved to an address that is not public, or to none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Refused;

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the name resolves to an address that is not public")
    }
}

impl std::error::Error for Refused {}

/// The addresses of `host` if every one of them is public. A name passes only if
/// all its addresses are, so that none of them is a way around.
pub async fn resolve(lookup: &dyn Lookup, host: &str) -> Result<Vec<IpAddr>, Refused> {
    let found = lookup.lookup(host).await.map_err(|_| Refused)?;
    if found.is_empty() || !found.iter().all(|ip| is_public(*ip)) {
        return Err(Refused);
    }
    Ok(found)
}

/// The resolver of a client. `guarded` holds every address to [`resolve`]: what it
/// returns was checked a moment ago, and the connection goes there. The client for
/// listed pairs is not guarded; it is given only targets that [`check_url`] found
/// listed with their port.
#[derive(Debug, Clone)]
struct Resolver {
    guarded: bool,
    lookup: Arc<dyn Lookup>,
}

impl Resolve for Resolver {
    fn resolve(&self, name: Name) -> Resolving {
        let resolver = self.clone();
        Box::pin(async move {
            let found = if resolver.guarded {
                resolve(resolver.lookup.as_ref(), name.as_str()).await?
            } else {
                resolver.lookup.lookup(name.as_str()).await?
            };
            // Port 0: the connector takes the address's port.
            let addresses = found.into_iter().map(|ip| SocketAddr::new(ip, 0));
            Ok(Box::new(addresses.collect::<Vec<_>>().into_iter()) as Addrs)
        })
    }
}

/// Installs the one TLS provider, aws-lc-rs, for the process; `main` calls it first.
/// A second call changes nothing.
pub fn install_tls_provider() {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
}

/// A client for addresses that passed [`check_url`]: no redirect followed, no proxy
/// of the environment, connect within 5 s and done within 15 s. `guarded` is for
/// every address that is not listed: names through the guarded resolver, and
/// `https` only.
pub fn client(lookup: Arc<dyn Lookup>, guarded: bool) -> Result<Client, reqwest::Error> {
    // A test or an embedder builds a client without fieldlinkd's `main`.
    install_tls_provider();
    Client::builder()
        .dns_resolver(Arc::new(Resolver { guarded, lookup }))
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .https_only(guarded)
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(TOTAL_TIMEOUT)
        .user_agent("fieldlink-webhooks/1")
        .build()
}

/// What sends to entered addresses: the list of exceptions, the resolver and the
/// two clients.
#[derive(Debug, Clone)]
pub struct Sender {
    allow: Allow,
    lookup: Arc<dyn Lookup>,
    strict: Client,
    listed: Client,
}

impl Sender {
    /// A sender with the deployment's exceptions.
    pub fn new(allow: Allow, lookup: Arc<dyn Lookup>) -> Result<Self, reqwest::Error> {
        Ok(Self {
            strict: client(lookup.clone(), true)?,
            listed: client(lookup.clone(), false)?,
            allow,
            lookup,
        })
    }

    /// [`check_url`] with the deployment's exceptions.
    pub fn check(&self, url: &str) -> Result<Target, AddressFault> {
        check_url(url, &self.allow)
    }

    /// [`check_url`], and for a name one resolution: every address public.
    pub async fn check_resolved(&self, url: &str) -> Result<Target, AddressFault> {
        let target = self.check(url)?;
        let literal = target.host.parse::<IpAddr>().is_ok();
        if !target.listed && !literal {
            resolve(self.lookup.as_ref(), &target.host)
                .await
                .map_err(|_| AddressFault::NotPublic)?;
        }
        Ok(target)
    }

    /// The client for a target: only a listed one may be asked without TLS.
    pub fn client(&self, target: &Target) -> &Client {
        if target.listed {
            &self.listed
        } else {
            &self.strict
        }
    }
}

/// Whether an error of the client is the guard's refusal of a resolved address.
pub fn is_refused(error: &(dyn std::error::Error + 'static)) -> bool {
    let mut cause = Some(error);
    while let Some(error) = cause {
        if error.is::<Refused>() {
            return true;
        }
        cause = error.source();
    }
    false
}

/// Whether an error of the client came from TLS: a certificate that does not
/// verify, or a peer that speaks no TLS.
pub fn is_tls(error: &(dyn std::error::Error + 'static)) -> bool {
    let mut cause = Some(error);
    while let Some(error) = cause {
        if error.is::<rustls::Error>() {
            return true;
        }
        // The handshake's error travels inside an I/O error, which does not name
        // it as its source.
        let inner = error
            .downcast_ref::<std::io::Error>()
            .and_then(std::io::Error::get_ref);
        if inner.is_some_and(|inner| is_tls(inner)) {
            return true;
        }
        cause = error.source();
    }
    false
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    #[test]
    fn the_provider_offers_the_post_quantum_hybrid_first() {
        install_tls_provider();
        let provider = rustls::crypto::CryptoProvider::get_default().unwrap();
        assert_eq!(
            provider.kx_groups[0].name(),
            rustls::NamedGroup::X25519MLKEM768
        );
    }

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    #[test]
    fn every_range_that_is_not_public_is_refused() {
        let not_public = [
            ("0.0.0.0", "unspecified"),
            ("0.255.255.255", "this network"),
            ("10.0.0.5", "private"),
            ("10.255.255.255", "private"),
            ("100.64.0.1", "carrier-grade NAT"),
            ("100.127.255.254", "carrier-grade NAT"),
            ("127.0.0.1", "loopback"),
            ("127.255.255.254", "loopback"),
            ("169.254.169.254", "link-local, the metadata address"),
            ("169.254.0.1", "link-local"),
            ("172.16.0.1", "private"),
            ("172.31.255.254", "private"),
            ("192.0.0.1", "protocol assignments"),
            ("192.0.2.1", "documentation"),
            ("192.88.99.1", "6to4 relay"),
            ("192.168.1.10", "private"),
            ("198.18.0.1", "benchmarking"),
            ("198.19.255.254", "benchmarking"),
            ("198.51.100.7", "documentation"),
            ("203.0.113.7", "documentation"),
            ("224.0.0.1", "multicast"),
            ("239.255.255.250", "multicast"),
            ("240.0.0.1", "reserved"),
            ("255.255.255.255", "broadcast"),
            ("::", "unspecified"),
            ("::1", "loopback"),
            ("::7f00:1", "IPv4-compatible"),
            ("fc00::1", "unique-local"),
            ("fd00::1", "unique-local"),
            ("fdff:ffff::1", "unique-local"),
            ("fe80::1", "link-local"),
            ("febf::1", "link-local"),
            ("fec0::1", "site-local"),
            ("ff02::1", "multicast"),
            ("2001:db8::1", "documentation"),
            ("3fff::1", "documentation"),
            ("100::1", "discard"),
            ("2001:10::1", "ORCHID"),
            ("::ffff:10.0.0.5", "IPv4-mapped private"),
            ("::ffff:127.0.0.1", "IPv4-mapped loopback"),
            ("::ffff:169.254.169.254", "IPv4-mapped link-local"),
            ("64:ff9b::a00:5", "NAT64 of 10.0.0.5"),
            ("64:ff9b::808:808", "NAT64 of any address"),
            ("64:ff9b:1::1", "local NAT64"),
            ("2002:a00:5::1", "6to4 of 10.0.0.5"),
            ("2002:808:808::1", "6to4 of any address"),
            ("2001:0:4136:e378:8000:63bf:3fff:fdd2", "Teredo"),
        ];
        for (address, range) in not_public {
            assert!(!is_public(ip(address)), "{address} ({range})");
        }
        let public = [
            "1.1.1.1",
            "8.8.8.8",
            "9.255.255.255",
            "11.0.0.1",
            "100.63.255.255",
            "100.128.0.1",
            "126.255.255.255",
            "128.0.0.1",
            "169.253.255.255",
            "169.255.0.1",
            "172.15.255.255",
            "172.32.0.1",
            "192.0.1.1",
            "192.0.3.1",
            "192.167.255.255",
            "192.169.0.1",
            "198.17.255.255",
            "198.20.0.1",
            "203.0.112.255",
            "203.0.114.1",
            "223.255.255.255",
            "::ffff:8.8.8.8",
            "2001:4860:4860::8888",
            "2606:4700:4700::1111",
            "2a00:1450:4001:81b::200e",
            "2003::1",
            "2001:db9::1",
        ];
        for address in public {
            assert!(is_public(ip(address)), "{address}");
        }
    }

    #[test]
    fn an_address_is_https_without_credentials_and_its_literal_host_public() {
        let none = Allow::default();
        let fault = |url: &str| check_url(url, &none).unwrap_err();
        assert_eq!(fault("http://hooks.example.com/in"), AddressFault::NotHttps);
        assert_eq!(fault("ftp://hooks.example.com/in"), AddressFault::NotHttps);
        assert_eq!(fault("hooks.example.com/in"), AddressFault::NotHttps);
        assert_eq!(fault(""), AddressFault::NotHttps);
        assert_eq!(
            fault("https://user:secret@hooks.example.com/"),
            AddressFault::Credentials
        );
        assert_eq!(
            fault("https://user@hooks.example.com/"),
            AddressFault::Credentials
        );
        assert_eq!(fault("https://"), AddressFault::NoHost);
        assert_eq!(fault("https://:8443/path"), AddressFault::NoHost);
        for host in [
            "127.0.0.1",
            "10.0.0.5",
            "169.254.169.254",
            "[::1]",
            "[::ffff:10.0.0.5]",
            "[fd00::1]",
            "[64:ff9b::a00:5]",
            "localhost",
            "api.localhost",
            // Other spellings of 127.0.0.1.
            "2130706433",
            "0x7f.0.0.1",
            "0177.0.0.1",
            "127.1",
        ] {
            let url = format!("https://{host}:8443/in");
            assert_eq!(fault(&url), AddressFault::NotPublic, "{host}");
        }
        let long = format!("https://hooks.example.com/{}", "a".repeat(2000));
        assert_eq!(fault(&long), AddressFault::TooLong);

        let target = check_url("https://hooks.example.com/in?token=abc", &none).unwrap();
        assert_eq!(
            (target.host.as_str(), target.port, target.listed),
            ("hooks.example.com", 443, false)
        );
        let target = check_url("https://[2606:4700:4700::1111]:8443/", &none).unwrap();
        assert_eq!(
            (target.host.as_str(), target.port),
            ("2606:4700:4700::1111", 8443)
        );
        assert_eq!(AddressFault::NotPublic.as_str(), "not-public");
    }

    #[test]
    fn a_listed_host_and_port_passes_and_no_other_port_of_it() {
        let allow = Allow::new(&[
            "127.0.0.1:9000".to_owned(),
            "Adapter.internal:8443".to_owned(),
        ]);
        let target = check_url("http://127.0.0.1:9000/in", &allow).unwrap();
        assert!(target.listed);
        assert!(
            check_url("https://adapter.INTERNAL:8443/in", &allow)
                .unwrap()
                .listed
        );
        assert_eq!(
            check_url("http://127.0.0.1:9001/in", &allow).unwrap_err(),
            AddressFault::NotHttps
        );
        assert_eq!(
            check_url("https://127.0.0.1:9001/in", &allow).unwrap_err(),
            AddressFault::NotPublic
        );
        assert_eq!(
            check_url("https://127.0.0.1/in", &allow).unwrap_err(),
            AddressFault::NotPublic
        );
        // Another port of a listed name is not listed: it is asked over https by the
        // guarded client, which refuses the name's private addresses.
        assert!(
            !check_url("https://adapter.internal/in", &allow)
                .unwrap()
                .listed
        );
        // An IPv6 literal is listed with its brackets.
        let allow = Allow::new(&["[::1]:9000".to_owned()]);
        assert!(check_url("http://[::1]:9000/in", &allow).unwrap().listed);
        assert_eq!(
            check_url("https://[::1]:9001/in", &allow).unwrap_err(),
            AddressFault::NotPublic
        );
        assert_eq!(
            check_url("https://user:pw@127.0.0.1:9000/in", &allow).unwrap_err(),
            AddressFault::Credentials
        );
    }

    /// A resolver that answers from a list, one answer per question.
    #[derive(Debug)]
    struct Stub(Mutex<Vec<Vec<IpAddr>>>);

    impl Lookup for Stub {
        fn lookup<'a>(
            &'a self,
            _host: &'a str,
        ) -> Pin<Box<dyn Future<Output = std::io::Result<Vec<IpAddr>>> + Send + 'a>> {
            let next = self.0.lock().unwrap().remove(0);
            Box::pin(async move { Ok(next) })
        }
    }

    #[tokio::test]
    async fn a_name_passes_only_while_every_address_it_resolves_to_is_public() {
        let stub = Stub(Mutex::new(vec![
            vec![ip("93.184.215.14")],
            vec![ip("192.168.1.10")],
            vec![ip("93.184.215.14"), ip("10.0.0.5")],
            vec![ip("::ffff:127.0.0.1")],
            vec![],
            vec![ip("10.0.0.5")],
        ]));
        let host = "hooks.example.com";
        assert_eq!(resolve(&stub, host).await, Ok(vec![ip("93.184.215.14")]));
        // The same name, now private: rebinding gets no address.
        for _ in 0..5 {
            assert_eq!(resolve(&stub, host).await, Err(Refused));
        }
    }

    #[tokio::test]
    async fn another_port_of_a_listed_name_is_held_to_the_guard() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let private = || vec![ip("127.0.0.1")];
        let stub = Arc::new(Stub(Mutex::new(vec![private(), private(), private()])));
        let allow = Allow::new(&["adapter.internal:8443".to_owned()]);
        let sender = Sender::new(allow, stub).unwrap();
        let url = format!("https://adapter.internal:{port}/in");
        assert_eq!(
            sender.check_resolved(&url).await.unwrap_err(),
            AddressFault::NotPublic
        );
        // A subscription stored before the list changed: no connection is made.
        let target = sender.check(&url).unwrap();
        let error = sender
            .client(&target)
            .post(target.url.clone())
            .send()
            .await
            .unwrap_err();
        assert!(is_refused(&error), "{error:?}");
        let accepted = tokio::time::timeout(Duration::from_millis(200), listener.accept()).await;
        assert!(accepted.is_err(), "a connection reached the listener");
        // The listed port itself is asked without the guard.
        let listed = sender
            .check_resolved("https://adapter.internal:8443/in")
            .await
            .unwrap();
        assert!(listed.listed);
    }

    #[tokio::test]
    async fn the_client_connects_nowhere_when_the_name_turned_private() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let stub = Arc::new(Stub(Mutex::new(vec![
            vec![ip("93.184.215.14")],
            vec![ip("127.0.0.1")],
        ])));
        let sender = Sender::new(Allow::default(), stub).unwrap();
        let url = format!("https://hooks.example.com:{port}/in");
        // At creation the name is public.
        let target = sender.check_resolved(&url).await.unwrap();
        // At delivery it points at the service's own host: no connection is made.
        let error = sender
            .client(&target)
            .post(target.url.clone())
            .send()
            .await
            .unwrap_err();
        assert!(is_refused(&error), "{error:?}");
        let accepted = tokio::time::timeout(Duration::from_millis(200), listener.accept()).await;
        assert!(accepted.is_err(), "a connection reached the listener");
    }
}
