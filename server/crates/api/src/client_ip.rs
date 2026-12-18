//! Who is knocking: the address a request really comes from (issue #97, ADR-0052 decision 1).
//!
//! The socket's peer address is the only thing a client cannot forge. Behind a reverse proxy it is
//! the proxy's address for everyone, so the real one is read from `X-Forwarded-For`, but only when
//! the peer is a proxy the operator listed in `SYNAPSE_LAB_TRUSTED_PROXIES` (default: loopback).
//! Inside the header the entries are read from the right, skipping trusted proxies, and the first
//! address that is not a trusted proxy wins: everything left of it was written by the client.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;

use axum::async_trait;
use axum::extract::{ConnectInfo, FromRequestParts};
use axum::http::request::Parts;

use crate::error::ApiError;
use crate::state::AppState;

/// Address used when a request carries no peer address (only in-process test calls).
const UNKNOWN: IpAddr = IpAddr::V4(Ipv4Addr::UNSPECIFIED);

/// One network or address in the trusted proxy list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Cidr {
    net: IpAddr,
    prefix: u8,
}

impl Cidr {
    fn parse(raw: &str) -> Result<Self, String> {
        let (addr, prefix) = match raw.split_once('/') {
            Some((a, p)) => (a, Some(p)),
            None => (raw, None),
        };
        let ip: IpAddr = addr
            .trim()
            .parse()
            .map_err(|_| format!("`{raw}` is not an IP address or network"))?;
        let ip = canonical(ip);
        let max = if ip.is_ipv4() { 32 } else { 128 };
        let prefix = match prefix {
            None => max,
            Some(p) => p
                .trim()
                .parse::<u8>()
                .ok()
                .filter(|p| *p <= max)
                .ok_or_else(|| format!("`{raw}` has an invalid prefix length"))?,
        };
        Ok(Self { net: ip, prefix })
    }

    fn contains(&self, ip: IpAddr) -> bool {
        let ip = canonical(ip);
        match (self.net, ip) {
            (IpAddr::V4(a), IpAddr::V4(b)) => prefix_matches(&a.octets(), &b.octets(), self.prefix),
            (IpAddr::V6(a), IpAddr::V6(b)) => prefix_matches(&a.octets(), &b.octets(), self.prefix),
            _ => false,
        }
    }

    fn describe(&self) -> String {
        let max = if self.net.is_ipv4() { 32 } else { 128 };
        if self.prefix == max {
            self.net.to_string()
        } else {
            format!("{}/{}", self.net, self.prefix)
        }
    }
}

fn prefix_matches(a: &[u8], b: &[u8], prefix: u8) -> bool {
    let full = usize::from(prefix / 8);
    if a[..full] != b[..full] {
        return false;
    }
    let rest = prefix % 8;
    if rest == 0 {
        return true;
    }
    let mask = 0xFFu8 << (8 - rest);
    a[full] & mask == b[full] & mask
}

/// An IPv4 address written in IPv6 form (`::ffff:1.2.3.4`) is the IPv4 address.
fn canonical(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(IpAddr::V6(v6), IpAddr::V4),
        v4 => v4,
    }
}

/// The proxies whose `X-Forwarded-For` is believed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustedProxies {
    nets: Vec<Cidr>,
}

impl TrustedProxies {
    /// Loopback only: the usual case of a proxy on the same host.
    pub fn loopback() -> Self {
        Self {
            nets: vec![
                Cidr::parse("127.0.0.0/8").expect("constant"),
                Cidr::parse("::1").expect("constant"),
            ],
        }
    }

    /// Trusts no one: the header is never read.
    pub fn none() -> Self {
        Self { nets: Vec::new() }
    }

    /// Parses a comma or space separated list of addresses and networks (`10.0.0.0/8, ::1`).
    /// An empty list trusts no one.
    pub fn parse(list: &str) -> Result<Self, String> {
        let nets = list
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter(|s| !s.is_empty())
            .map(Cidr::parse)
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self { nets })
    }

    pub fn contains(&self, ip: IpAddr) -> bool {
        self.nets.iter().any(|n| n.contains(ip))
    }

    /// The list as shown in `설정 > 서버 정보`.
    pub fn describe(&self) -> Vec<String> {
        self.nets.iter().map(Cidr::describe).collect()
    }
}

/// How the address of a request was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddressSource {
    /// The socket's peer address.
    Peer,
    /// An entry of `X-Forwarded-For` written by a trusted proxy.
    ForwardedHeader,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Resolved {
    pub ip: IpAddr,
    pub source: AddressSource,
    /// The header was present but its sender is not a trusted proxy, so it was not read.
    pub ignored_header: bool,
}

/// Finds the client address. `forwarded` holds the values of every `X-Forwarded-For` header.
pub fn resolve(peer: Option<IpAddr>, forwarded: &[&str], trusted: &TrustedProxies) -> Resolved {
    let Some(peer) = peer.map(canonical) else {
        return Resolved {
            ip: UNKNOWN,
            source: AddressSource::Peer,
            ignored_header: false,
        };
    };
    let has_header = forwarded.iter().any(|v| !v.trim().is_empty());
    if !trusted.contains(peer) {
        return Resolved {
            ip: peer,
            source: AddressSource::Peer,
            ignored_header: has_header,
        };
    }
    let entries: Vec<&str> = forwarded
        .iter()
        .flat_map(|v| v.split(','))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    for entry in entries.iter().rev() {
        let Some(ip) = parse_forwarded_entry(entry) else {
            // A chain that cannot be read cannot be believed: keep the proxy's own address.
            break;
        };
        if trusted.contains(ip) {
            continue;
        }
        return Resolved {
            ip: canonical(ip),
            source: AddressSource::ForwardedHeader,
            ignored_header: false,
        };
    }
    Resolved {
        ip: peer,
        source: AddressSource::Peer,
        ignored_header: false,
    }
}

fn parse_forwarded_entry(entry: &str) -> Option<IpAddr> {
    entry
        .parse::<IpAddr>()
        .ok()
        .or_else(|| entry.parse::<SocketAddr>().ok().map(|s| s.ip()))
        .or_else(|| {
            entry
                .strip_prefix('[')
                .and_then(|s| s.strip_suffix(']'))
                .and_then(|s| s.parse::<Ipv6Addr>().ok())
                .map(IpAddr::V6)
        })
}

/// The key a limiter counts under: an IPv6 address stands for its whole /64, since one subscriber
/// usually holds that many and could otherwise change address at will.
pub fn limiter_key(ip: IpAddr) -> String {
    match canonical(ip) {
        IpAddr::V4(v4) => v4.to_string(),
        IpAddr::V6(v6) => {
            let mut octets = v6.octets();
            octets[8..].fill(0);
            format!("{}/64", Ipv6Addr::from(octets))
        }
    }
}

/// The address of the caller of an open endpoint, found as described at the top of this module.
#[derive(Debug, Clone, Copy)]
pub struct ClientIp(pub IpAddr);

impl ClientIp {
    pub fn key(&self) -> String {
        limiter_key(self.0)
    }
}

#[async_trait]
impl FromRequestParts<Arc<AppState>> for ClientIp {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &Arc<AppState>,
    ) -> Result<Self, Self::Rejection> {
        let peer = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|c| c.0.ip());
        let forwarded: Vec<&str> = parts
            .headers
            .get_all("x-forwarded-for")
            .iter()
            .filter_map(|v| v.to_str().ok())
            .collect();
        let resolved = state.resolve_client(peer, &forwarded);
        Ok(Self(resolved.ip))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn a_direct_peer_is_taken_as_it_is_and_a_header_from_it_is_not_read() {
        let r = resolve(
            Some(ip("203.0.113.9")),
            &["198.51.100.1"],
            &TrustedProxies::loopback(),
        );
        assert_eq!(r.ip, ip("203.0.113.9"));
        assert!(r.ignored_header);
        assert_eq!(r.source, AddressSource::Peer);
    }

    #[test]
    fn a_trusted_proxy_hands_over_the_address_it_saw() {
        let r = resolve(
            Some(ip("127.0.0.1")),
            &["198.51.100.1"],
            &TrustedProxies::loopback(),
        );
        assert_eq!(r.ip, ip("198.51.100.1"));
        assert_eq!(r.source, AddressSource::ForwardedHeader);
        assert!(!r.ignored_header);
    }

    #[test]
    fn what_the_client_wrote_left_of_the_proxy_chain_is_ignored() {
        // The client claimed 1.1.1.1; the first proxy saw 198.51.100.7; our proxy is 10.0.0.2.
        let trusted = TrustedProxies::parse("10.0.0.0/8").unwrap();
        let r = resolve(
            Some(ip("10.0.0.1")),
            &["1.1.1.1, 198.51.100.7, 10.0.0.2"],
            &trusted,
        );
        assert_eq!(r.ip, ip("198.51.100.7"));
    }

    #[test]
    fn several_headers_read_as_one_list() {
        let trusted = TrustedProxies::parse("10.0.0.0/8").unwrap();
        let r = resolve(
            Some(ip("10.0.0.1")),
            &["1.1.1.1", "198.51.100.7, 10.0.0.2"],
            &trusted,
        );
        assert_eq!(r.ip, ip("198.51.100.7"));
    }

    #[test]
    fn an_unreadable_chain_falls_back_to_the_proxy() {
        let r = resolve(
            Some(ip("127.0.0.1")),
            &["198.51.100.1, not-an-address"],
            &TrustedProxies::loopback(),
        );
        assert_eq!(r.ip, ip("127.0.0.1"));
    }

    #[test]
    fn a_chain_of_only_trusted_proxies_keeps_the_peer() {
        let r = resolve(
            Some(ip("127.0.0.1")),
            &["127.0.0.1"],
            &TrustedProxies::loopback(),
        );
        assert_eq!(r.ip, ip("127.0.0.1"));
    }

    #[test]
    fn an_empty_list_trusts_no_one() {
        let none = TrustedProxies::parse("  ").unwrap();
        let r = resolve(Some(ip("127.0.0.1")), &["198.51.100.1"], &none);
        assert_eq!(r.ip, ip("127.0.0.1"));
        assert!(r.ignored_header);
    }

    #[test]
    fn networks_match_by_prefix_and_families_do_not_mix() {
        let t = TrustedProxies::parse("10.1.0.0/16, fd00::/8, 192.0.2.5").unwrap();
        assert!(t.contains(ip("10.1.200.3")));
        assert!(!t.contains(ip("10.2.0.1")));
        assert!(t.contains(ip("fd12::1")));
        assert!(!t.contains(ip("fe80::1")));
        assert!(t.contains(ip("192.0.2.5")));
        assert!(!t.contains(ip("192.0.2.6")));
        assert!(t.contains(ip("::ffff:10.1.0.9")));
    }

    #[test]
    fn a_bad_list_is_refused_with_the_offending_entry() {
        assert!(TrustedProxies::parse("10.0.0.0/33").is_err());
        assert!(TrustedProxies::parse("proxy.example")
            .unwrap_err()
            .contains("proxy.example"));
    }

    #[test]
    fn ipv6_counts_by_its_64_bit_prefix_and_mapped_ipv4_as_ipv4() {
        assert_eq!(
            limiter_key(ip("2001:db8::1:2:3:4")),
            limiter_key(ip("2001:db8::9:8:7:6"))
        );
        assert_ne!(
            limiter_key(ip("2001:db8:0:1::1")),
            limiter_key(ip("2001:db8:0:2::1"))
        );
        assert_eq!(limiter_key(ip("::ffff:192.0.2.1")), "192.0.2.1");
    }

    #[test]
    fn a_request_without_a_peer_lands_in_one_shared_bucket() {
        let r = resolve(None, &["198.51.100.1"], &TrustedProxies::loopback());
        assert_eq!(r.ip, UNKNOWN);
    }
}
