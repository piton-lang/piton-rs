//! The network guard of public retrieval.
//!
//! A public retrieval connects only to public addresses. The resolver of
//! the client refuses each name that resolves to another address, at the
//! time of each connection. Thus a redirect or a changed DNS answer gets
//! the same check. A URL with a literal address does not go through the
//! resolver, so [`check_url`] examines it before the request and at each
//! redirect.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use reqwest::dns::{Addrs, Name, Resolve, Resolving};

/// True for an address on the public internet.
pub fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_v4(v4),
        IpAddr::V6(v6) => is_public_v6(v6),
    }
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(ip.is_unspecified()
        || ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_documentation()
        || ip.is_multicast()
        || a == 0
        // Shared address space (carrier-grade NAT).
        || (a == 100 && (64..128).contains(&b))
        // IETF protocol assignments.
        || (a == 192 && b == 0 && c == 0)
        // Benchmark networks.
        || (a == 198 && (b == 18 || b == 19))
        // Reserved, and the old class E.
        || a >= 240)
}

fn is_public_v6(ip: Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_public_v4(v4);
    }
    let segments = ip.segments();
    // NAT64 and 6to4 addresses hold an IPv4 address.
    if segments[0] == 0x0064 && segments[1] == 0xff9b {
        let octets = ip.octets();
        return is_public_v4(Ipv4Addr::new(octets[12], octets[13], octets[14], octets[15]));
    }
    if segments[0] == 0x2002 {
        let octets = ip.octets();
        return is_public_v4(Ipv4Addr::new(octets[2], octets[3], octets[4], octets[5]));
    }
    !(ip.is_unspecified()
        || ip.is_loopback()
        || ip.is_multicast()
        // Unique local addresses.
        || (segments[0] & 0xfe00) == 0xfc00
        // Link-local and the old site-local addresses.
        || (segments[0] & 0xffc0) == 0xfe80
        || (segments[0] & 0xffc0) == 0xfec0
        // Documentation.
        || (segments[0] == 0x2001 && segments[1] == 0x0db8)
        // IPv4-compatible addresses, which are obsolete.
        || (segments[..6] == [0, 0, 0, 0, 0, 0]))
}

/// Host names that always mean a local or internal machine.
fn is_local_name(host: &str) -> bool {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    host == "localhost" || [".localhost", ".local", ".internal", ".home.arpa", ".lan"].iter().any(|suffix| host.ends_with(suffix))
}

/// Checks the form and the destination of a URL for public retrieval.
pub fn check_url(url: &url::Url) -> Result<(), String> {
    if !matches!(url.scheme(), "http" | "https") {
        return Err(format!("only http and https URLs can be retrieved, not {}:", url.scheme()));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("a URL with a user name or password is refused".into());
    }
    match url.host() {
        None => Err("the URL has no host".into()),
        Some(url::Host::Ipv4(ip)) if !is_public(IpAddr::V4(ip)) => Err(format!("{ip} is not a public address")),
        Some(url::Host::Ipv6(ip)) if !is_public(IpAddr::V6(ip)) => Err(format!("{ip} is not a public address")),
        Some(url::Host::Domain(name)) if is_local_name(name) => Err(format!("{name} is a local name, not a public host")),
        Some(_) => Ok(()),
    }
}

/// A resolver that gives only public addresses. A name without one is an
/// error, so the connection never starts.
pub struct PublicResolver;

impl Resolve for PublicResolver {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let host = name.as_str().to_string();
            if is_local_name(&host) {
                return Err(format!("{host} is a local name, not a public host").into());
            }
            let found: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), 0)).await?.collect();
            let public: Vec<SocketAddr> = found.iter().copied().filter(|addr| is_public(addr.ip())).collect();
            if public.is_empty() {
                let shown = found.first().map(|addr| addr.ip().to_string()).unwrap_or_else(|| "no address".into());
                return Err(format!("{host} resolves to {shown}, which is not a public address").into());
            }
            let addrs: Addrs = Box::new(public.into_iter());
            Ok(addrs)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_and_special_addresses_are_not_public() {
        for text in [
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "255.255.255.255",
            "::1",
            "::",
            "fc00::1",
            "fd12::1",
            "fe80::1",
            "::ffff:127.0.0.1",
            "::ffff:169.254.169.254",
            "64:ff9b::a00:1",
            "2002:a00:1::",
        ] {
            assert!(!is_public(text.parse().unwrap()), "{text} must not be public");
        }
        for text in ["93.184.216.34", "1.1.1.1", "2606:4700:4700::1111"] {
            assert!(is_public(text.parse().unwrap()), "{text} is public");
        }
    }

    #[test]
    fn urls_are_checked_before_the_request() {
        let check = |text: &str| check_url(&url::Url::parse(text).unwrap());
        assert!(check("https://docs.rs/egui").is_ok());
        assert!(check("file:///etc/passwd").is_err());
        assert!(check("http://localhost:8080/").is_err());
        assert!(check("http://app.localhost/").is_err());
        assert!(check("http://127.0.0.1/").is_err());
        assert!(check("http://[::1]/").is_err());
        assert!(check("http://169.254.169.254/latest/meta-data/").is_err());
        assert!(check("http://metadata.google.internal/").is_err());
        assert!(check("https://user:pass@example.com/").is_err());
        // A decimal form of an address is still the address.
        assert!(check("http://2130706433/").is_err());
    }
}
