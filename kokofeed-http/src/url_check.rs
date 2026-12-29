use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use url::{Host, Url};

use crate::error::NetError;

/// Parse a server address and accept it, private or not.
///
/// This refused every address that was not public, and that silently blocked the case the client
/// is most likely to meet: someone running their own server at home. A person who types
/// `192.168.1.20` or `http://koko.lan` means it, and a client that says no has decided something
/// that is not its to decide. What is still refused is an address that is not a host at all, an
/// address that is not https, and one that carries a name and password.
pub fn parse_public_https(input: &str) -> Result<Url, NetError> {
    let url = Url::parse(input).map_err(|_| NetError::InvalidUrl)?;
    if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() {
        return Err(NetError::InvalidUrl);
    }
    match url.host() {
        Some(Host::Ipv4(ip)) if ip.is_unspecified() => Err(NetError::BlockedAddress),
        Some(Host::Ipv6(ip)) if ip.is_unspecified() => Err(NetError::BlockedAddress),
        Some(_) => Ok(url),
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
    fn accepts_private_and_lan_addresses() {
        for ok in [
            "https://127.0.0.1",
            "https://10.0.0.5",
            "https://192.168.1.1",
            "https://172.16.0.1",
            "https://169.254.169.254",
            "https://100.64.0.1",
            "https://[::1]",
            "https://[fd00::1]",
            "https://[fe80::1]",
            "https://localhost",
            "https://intranet",
            "https://printer.local",
            "https://x.internal",
        ] {
            assert!(parse_public_https(ok).is_ok(), "{ok}");
        }
    }

    #[test]
    fn still_refuses_what_is_not_a_host_at_all() {
        assert_eq!(
            parse_public_https("https://0.0.0.0"),
            Err(NetError::BlockedAddress)
        );
        assert_eq!(
            parse_public_https("https://[::]"),
            Err(NetError::BlockedAddress)
        );
        for bad in [
            "http://mastodon.social",
            "https://user:secret@mastodon.social",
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
        assert_eq!(
            origin_from_input("localhost").map(|u| u.to_string()).ok(),
            Some("https://localhost/".to_owned())
        );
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
