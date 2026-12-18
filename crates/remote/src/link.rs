// SPDX-License-Identifier: GPL-3.0-only
//! The pairing link a TV shows as a QR code: `infrasonic://tv?a=…&p=…&id=…&c=…`, its address,
//! port, the id of its key and the code. A phone's camera opens it in the app, which then
//! pairs without anyone typing, and accepts only the TV with that key. A link holds only an
//! address of a home network ([`in_home_network`](crate::relay::in_home_network)): a QR code
//! elsewhere (a poster, a stranger's screen) cannot send the phone to a TV on the internet.

use std::net::{IpAddr, SocketAddr};

use crate::Code;

const PREFIX: &str = "infrasonic://tv?";
/// Longer links are no pairing links (an IPv6 address, a port, 64 hex digits and a code fit).
const MAX_LEN: usize = 256;

/// What a pairing link says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub addr: SocketAddr,
    /// The id of the TV's key.
    pub id: String,
    pub code: Code,
}

impl Link {
    pub fn to_uri(&self) -> String {
        format!(
            "{PREFIX}a={}&p={}&id={}&c={}",
            self.addr.ip(),
            self.addr.port(),
            self.id,
            self.code.as_str()
        )
    }

    /// The link in `s`, if it is a whole and valid one with an address of a home network.
    pub fn parse(s: &str) -> Option<Self> {
        if s.len() > MAX_LEN {
            return None;
        }
        let query = s.strip_prefix(PREFIX)?;
        let (mut ip, mut port, mut id, mut code) = (None, None, None, None);
        for pair in query.split('&') {
            let (key, value) = pair.split_once('=')?;
            match key {
                "a" => {
                    ip = Some(
                        value
                            .parse::<IpAddr>()
                            .ok()
                            .filter(|ip| crate::relay::in_home_network(*ip))?,
                    )
                }
                "p" => port = Some(value.parse::<u16>().ok().filter(|p| *p != 0)?),
                "id" => id = Some(value.to_string()),
                "c" => code = Some(Code::parse(value)?),
                // Something a newer TV adds.
                _ => {}
            }
        }
        let id = id.filter(|id| {
            id.len() == 64 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        })?;
        Some(Self {
            addr: SocketAddr::new(ip?, port?),
            id,
            code: code?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(ip: &str) -> Link {
        Link {
            addr: SocketAddr::new(ip.parse().expect("ip"), 40123),
            id: "ab".repeat(32),
            code: Code::parse("012345").expect("code"),
        }
    }

    #[test]
    fn a_link_reads_back() {
        for ip in [
            "192.168.1.20",
            "172.16.0.9",
            "169.254.3.4",
            "fd00::1",
            "fe80::1",
        ] {
            let l = link(ip);
            assert_eq!(Link::parse(&l.to_uri()), Some(l));
        }
        assert_eq!(
            link("10.0.0.2").to_uri(),
            format!(
                "infrasonic://tv?a=10.0.0.2&p=40123&id={}&c=012345",
                "ab".repeat(32)
            )
        );
    }

    #[test]
    fn broken_links_are_none() {
        let good = link("10.0.0.2").to_uri();
        let id = "ab".repeat(32);
        for bad in [
            "https://example.com".to_string(),
            good.replace("a=10.0.0.2", "a=tv.local"),
            // Not a home network: the internet, a tailnet, the mobile network's carrier NAT.
            good.replace("a=10.0.0.2", "a=203.0.113.7"),
            good.replace("a=10.0.0.2", "a=2001:db8::7"),
            good.replace("a=10.0.0.2", "a=100.101.102.103"),
            good.replace("a=10.0.0.2", "a=fd7a:115c:a1e0::1"),
            good.replace("p=40123", "p=0"),
            good.replace("p=40123", "p=70000"),
            good.replace(&id, &"AB".repeat(32)),
            good.replace(&id, "abc"),
            good.replace("c=012345", "c=12345"),
            good.replace("&c=012345", ""),
            good.replace("&", "&&"),
            format!("{good}&x={}", "y".repeat(MAX_LEN)),
        ] {
            assert_eq!(Link::parse(&bad), None, "{bad}");
        }
        assert!(
            Link::parse(&format!("{good}&n=new")).is_some(),
            "newer keys pass"
        );
    }
}
