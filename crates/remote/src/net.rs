// SPDX-License-Identifier: GPL-3.0-only
//! The address rules of phone and TV in one place: which addresses are of a home network, and
//! when two addresses are the same device. The TV's receiver, the phone's relay, pairing links
//! and the app layer all go by these.

use std::net::{IpAddr, Ipv6Addr};

/// Whether `ip` is in a home network: a private or link-local address, or this device. A TV or
/// phone in the WLAN has such an address, while the mobile network's and the tailnet's
/// (100.64.0.0/10, fd7a:115c:a1e0::/48) are none. Pairing links hold only such addresses too
/// ([`Link`](crate::Link)).
pub fn in_home_network(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(ip) => ip.is_private() || ip.is_link_local() || ip.is_loopback(),
        IpAddr::V6(ip) => {
            let tailnet = ip.segments()[..3] == [0xfd7a, 0x115c, 0xa1e0];
            (ip.is_unique_local() && !tailnet) || ip.is_unicast_link_local() || ip.is_loopback()
        }
    }
}

/// The device behind `ip`, as far as an address tells: the address itself for IPv4, the
/// network's /64 for IPv6. A device takes new temporary IPv6 addresses in its network at will,
/// so it counts as one there, both for what it was admitted to and for how many places it may
/// take. Link-local and loopback addresses stay whole: every device on the link has an
/// fe80::/64 address, and they are never temporary.
pub fn device(ip: IpAddr) -> IpAddr {
    match ip.to_canonical() {
        IpAddr::V4(ip) => IpAddr::V4(ip),
        IpAddr::V6(ip) if ip.is_loopback() || ip.is_unicast_link_local() => IpAddr::V6(ip),
        IpAddr::V6(ip) => {
            let s = ip.segments();
            IpAddr::V6(Ipv6Addr::new(s[0], s[1], s[2], s[3], 0, 0, 0, 0))
        }
    }
}

/// Whether `peer` is the device that was seen at `known` ([`device`]); a token still has to
/// match where one is needed.
pub fn same_device(known: IpAddr, peer: IpAddr) -> bool {
    device(known) == device(peer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_home_networks_count() {
        let home = [
            "192.168.1.20",
            "10.0.0.5",
            "172.16.3.4",
            "169.254.1.1",
            "127.0.0.1",
            "::1",
            "fd00::1",
            "fe80::1",
            "::ffff:192.168.1.20",
        ];
        let away = [
            "100.101.102.103",
            "8.8.8.8",
            "2a00:1450::1",
            "fd7a:115c:a1e0::1",
            "::ffff:100.64.0.1",
        ];
        for ip in home {
            assert!(in_home_network(ip.parse().expect("ip")), "{ip}");
        }
        for ip in away {
            assert!(!in_home_network(ip.parse().expect("ip")), "{ip}");
        }
    }

    #[test]
    fn a_tv_is_known_by_its_address_and_its_ipv6_network() {
        let ip = |s: &str| -> std::net::IpAddr { s.parse().expect("ip") };
        let same = [
            ("192.168.1.20", "192.168.1.20"),
            ("192.168.1.20", "::ffff:192.168.1.20"),
            // A temporary address of the same network.
            ("2001:db8:1:2::20", "2001:db8:1:2:a1b2:c3d4:e5f6:1"),
            ("fd00:1:2:3::20", "fd00:1:2:3::99"),
            ("fe80::20", "fe80::20"),
        ];
        let other = [
            ("192.168.1.20", "192.168.1.21"),
            ("2001:db8:1:2::20", "2001:db8:1:3::20"),
            // Every device on the link has an fe80::/64 address.
            ("fe80::20", "fe80::21"),
            ("::1", "::2"),
            ("192.168.1.20", "fe80::20"),
        ];
        for (tv, peer) in same {
            assert!(same_device(ip(tv), ip(peer)), "{tv} {peer}");
        }
        for (tv, peer) in other {
            assert!(!same_device(ip(tv), ip(peer)), "{tv} {peer}");
        }
    }

    #[test]
    fn a_device_is_its_ipv4_address_or_its_ipv6_network() {
        let ip = |s: &str| -> IpAddr { s.parse().expect("ip") };
        assert_eq!(device(ip("::ffff:192.168.1.20")), ip("192.168.1.20"));
        assert_eq!(device(ip("2001:db8:1:2:a1b2::1")), ip("2001:db8:1:2::"));
        assert_eq!(device(ip("fe80::20")), ip("fe80::20"));
    }
}
