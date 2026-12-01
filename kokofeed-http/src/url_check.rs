use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use url::{Host, Url};

use crate::error::NetError;

/// Parse a server address and refuse anything that is not a public https host.
/// Used for the instance domain, PDS host, handle and DID lookups. Transports also
/// check the addresses a name resolves to, which this function cannot see.
pub fn parse_public_https(input: &str) -> Result<Url, NetError> {
    let url = Url::parse(input).map_err(|_| NetError::InvalidUrl)?;
    if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() {
        return Err(NetError::InvalidUrl);
    }
    match url.host() {
        Some(Host::Ipv4(ip)) if !is_public_v4(ip) => Err(NetError::BlockedAddress),
        Some(Host::Ipv6(ip)) if !is_public_v6(ip) => Err(NetError::BlockedAddress),
        Some(Host::Ipv4(_) | Host::Ipv6(_)) => Ok(url),
        Some(Host::Domain(name)) if is_local_name(name) => Err(NetError::BlockedAddress),
        Some(Host::Domain(_)) => Ok(url),
        None => Err(NetError::InvalidUrl),
    }
}

/// Turn what a person typed (`mastodon.social`, `@alice@mastodon.social`'s domain part,
/// `https://bsky.social/`) into an `https://host` origin.
pub fn origin_from_input(input: &str) -> Result<Url, NetError> {
    let trimmed = input.trim().trim_end_matches('/');
    let candidate = if trimmed.contains("://") {
        trimmed.to_owned()
    } else {
        format!("https://{trimmed}")
    };
    let url = parse_public_https(&candidate)?;
    let mut origin = url;
    origin.set_path("");
    origin.set_query(None);
    origin.set_fragment(None);
    Ok(origin)
}

fn is_local_name(name: &str) -> bool {
    let n = name.trim_end_matches('.').to_ascii_lowercase();
    !n.contains('.')
        || [".local", ".localhost", ".internal", ".lan", ".home.arpa"]
            .iter()
            .any(|s| n.ends_with(s))
}

/// True when an address a name resolved to may be connected to.
pub fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_v4(v4),
        IpAddr::V6(v6) => is_public_v6(v6),
    }
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    !(ip.is_unspecified()
        || ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_multicast()
        || ip.is_documentation()
        || a == 0
        || (a == 100 && (64..128).contains(&b))
        || (a == 192 && b == 0)
        || (a == 198 && (18..20).contains(&b))
        || a >= 240)
}

fn is_public_v6(ip: Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_public_v4(v4);
    }
    let first = ip.segments()[0];
    !(ip.is_unspecified()
        || ip.is_loopback()
        || ip.is_multicast()
        || (first & 0xfe00) == 0xfc00
        || (first & 0xffc0) == 0xfe80
        || (first == 0x2001 && ip.segments()[1] == 0x0db8))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_public_hosts() {
        for ok in [
            "https://mastodon.social",
            "https://bsky.social/x",
            "https://8.8.8.8/",
            "https://[2606:4700::1111]/",
            "https://a.b.example:8443/",
        ] {
            assert!(parse_public_https(ok).is_ok(), "{ok}");
        }
    }

    #[test]
    fn rejects_private_local_and_odd_urls() {
        let blocked = [
            "https://127.0.0.1",
            "https://10.0.0.5",
            "https://192.168.1.1",
            "https://172.16.0.1",
            "https://169.254.169.254",
            "https://100.64.0.1",
            "https://0.0.0.0",
            "https://[::1]",
            "https://[fd00::1]",
            "https://[fe80::1]",
            "https://[::ffff:10.0.0.1]",
            "https://localhost",
            "https://intranet",
            "https://printer.local",
            "https://x.internal",
            "https://2130706433",
            "https://0x7f.1",
            "https://127.1",
        ];
        for url in blocked {
            assert_eq!(
                parse_public_https(url),
                Err(NetError::BlockedAddress),
                "{url}"
            );
        }
        for bad in [
            "http://mastodon.social",
            "https://user:pw@mastodon.social",
            "ftp://x.example",
            "not a url",
            "https://",
            "",
        ] {
            assert_eq!(parse_public_https(bad), Err(NetError::InvalidUrl), "{bad}");
        }
    }

    #[test]
    fn typed_input_becomes_an_origin() {
        for (input, want) in [
            ("mastodon.social", "https://mastodon.social/"),
            ("  bsky.social/ ", "https://bsky.social/"),
            ("https://x.example/@a?b#c", "https://x.example/"),
        ] {
            assert_eq!(origin_from_input(input).unwrap().as_str(), want);
        }
        assert!(origin_from_input("localhost").is_err());
        assert!(origin_from_input("http://mastodon.social").is_err());
    }

    #[test]
    fn resolved_addresses_are_checked_too() {
        assert!(is_public_ip("1.1.1.1".parse().unwrap()));
        assert!(!is_public_ip("192.0.0.1".parse().unwrap()));
        assert!(!is_public_ip("198.18.0.1".parse().unwrap()));
        assert!(!is_public_ip("::ffff:127.0.0.1".parse().unwrap()));
    }
}
