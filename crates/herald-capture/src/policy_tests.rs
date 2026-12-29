//! Faixas dos registros IANA "Special-Purpose Address" (IPv4 e IPv6), lidos em 2026-12-27.

use std::net::IpAddr;

use crate::policy::{classify, decide, Class, Refusal, Target, TargetError};

fn ip(text: &str) -> IpAddr {
    text.parse().expect("test address")
}

fn check(expected: Class, addresses: &[&str]) {
    let wrong: Vec<String> = addresses
        .iter()
        .filter(|a| classify(ip(a)) != expected)
        .map(|a| format!("{a}: {:?}, expected {expected:?}", classify(ip(a))))
        .collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn the_host_port_is_the_destination_without_path_or_query() {
    for (url, expected) in [
        ("http://exemplo.com/loja?token=x", "exemplo.com:80"),
        ("https://exemplo.com/", "exemplo.com:443"),
        ("http://127.0.0.1:3000/a", "127.0.0.1:3000"),
        ("http://[::1]:8080/", "[::1]:8080"),
        ("https://[2001:db8::1]/", "[2001:db8::1]:443"),
    ] {
        assert_eq!(
            Target::public(url).expect("alvo").host_port(),
            expected,
            "{url}"
        );
        assert_eq!(
            Target::local_app(url).expect("alvo local").host_port(),
            expected,
            "{url}"
        );
    }
}

#[test]
fn ipv4_public_neighbours_of_each_special_block() {
    check(
        Class::Public,
        &[
            "1.0.0.0",
            "8.8.8.8",
            "9.255.255.255",
            "11.0.0.0",
            "93.184.216.34",
            "100.63.255.255",
            "100.128.0.0",
            "126.255.255.255",
            "128.0.0.0",
            "168.63.129.15",
            "168.63.129.17",
            "169.253.255.255",
            "169.255.0.0",
            "172.15.255.255",
            "172.32.0.0",
            "191.255.255.255",
            "192.0.1.0",
            "192.0.3.0",
            "192.88.98.255",
            "192.88.100.0",
            "192.167.255.255",
            "192.169.0.0",
            "198.17.255.255",
            "198.20.0.0",
            "198.51.99.255",
            "198.51.101.0",
            "203.0.112.255",
            "203.0.114.0",
            "223.255.255.255",
        ],
    );
}

#[test]
fn ipv4_local_ranges_first_and_last() {
    check(
        Class::Local,
        &[
            "10.0.0.0",
            "10.255.255.255",
            "127.0.0.0",
            "127.255.255.255",
            "172.16.0.0",
            "172.31.255.255",
            "192.168.0.0",
            "192.168.255.255",
        ],
    );
}

#[test]
fn ipv4_forbidden_ranges_first_and_last() {
    check(
        Class::Forbidden,
        &[
            "0.0.0.0",
            "0.255.255.255",
            "100.64.0.0",
            "100.100.100.200",
            "100.127.255.255",
            "168.63.129.16",
            "169.254.0.0",
            "169.254.169.254",
            "169.254.255.255",
            "192.0.0.0",
            "192.0.0.255",
            "192.0.2.0",
            "192.0.2.255",
            "192.88.99.0",
            "192.88.99.255",
            "198.18.0.0",
            "198.19.255.255",
            "198.51.100.0",
            "198.51.100.255",
            "203.0.113.0",
            "203.0.113.255",
            "224.0.0.0",
            "239.255.255.255",
            "240.0.0.0",
            "255.255.255.255",
        ],
    );
}

#[test]
fn ipv6_public_only_inside_global_unicast() {
    check(
        Class::Public,
        &[
            "2000::",
            "2001:200::",
            "2001:db7:ffff::",
            "2001:db9::",
            "2001:ffff::",
            "2003::",
            "2606:2800:220:1:248:1893:25c8:1946",
            "3ffe:ffff::",
            "3fff:1000::",
            "3fff:ffff::",
        ],
    );
}

#[test]
fn ipv6_local_ranges() {
    check(
        Class::Local,
        &["::1", "fc00::", "fd00:ec2::253", "fdff:ffff::ffff"],
    );
}

#[test]
fn ipv6_forbidden() {
    check(
        Class::Forbidden,
        &[
            "::",
            "::2",
            "64:ff9b::1",
            "64:ff9b:1::1",
            "100::1",
            "1fff:ffff:ffff:ffff:ffff:ffff:ffff:ffff",
            "2001::",
            "2001:1ff:ffff:ffff:ffff:ffff:ffff:ffff",
            "2001:db8::",
            "2001:db8:ffff:ffff:ffff:ffff:ffff:ffff",
            "2002::",
            "2002:ffff:ffff:ffff:ffff:ffff:ffff:ffff",
            "3fff::",
            "3fff:fff:ffff::",
            "4000::",
            "5f00::1",
            "fbff::",
            "fd00:ec2::254",
            "fd20:ce::254",
            "fe00::",
            "fe80::1",
            "febf:ffff::",
            "fec0::1",
            "ff00::1",
            "ff02::1",
        ],
    );
}

#[test]
fn ipv4_mapped_is_judged_as_ipv4() {
    check(Class::Public, &["::ffff:93.184.216.34"]);
    check(Class::Local, &["::ffff:127.0.0.1", "::ffff:10.0.0.1"]);
    check(
        Class::Forbidden,
        &["::ffff:169.254.169.254", "::ffff:0.0.0.0"],
    );
}

#[test]
fn decide_refuses_the_whole_answer() {
    let public = ip("93.184.216.34");
    assert_eq!(decide(&[public], 80, 40000, false), Ok(()));
    let cases = [
        (vec![public, ip("127.0.0.1")], Refusal::LocalAddress),
        (vec![ip("127.0.0.1"), public], Refusal::LocalAddress),
        (vec![public, ip("fe80::1")], Refusal::ForbiddenAddress),
        (
            vec![ip("127.0.0.1"), ip("fe80::1")],
            Refusal::ForbiddenAddress,
        ),
    ];
    let wrong: Vec<_> = cases
        .iter()
        .filter(|(c, why)| decide(c, 80, 40000, false) != Err(*why))
        .collect();
    assert!(wrong.is_empty(), "{wrong:?}");
}

#[test]
fn decide_local_app_allows_local_but_never_forbidden() {
    let local = [ip("127.0.0.1"), ip("192.168.1.10"), ip("fc00::1")];
    assert_eq!(decide(&local, 80, 40000, true), Ok(()));
    assert_eq!(decide(&local, 80, 40000, false), Err(Refusal::LocalAddress));
    let forbidden = ["0.0.0.0", "169.254.1.1", "fe80::1", "fd00:ec2::254", "::"];
    let wrong: Vec<_> = forbidden
        .iter()
        .filter(|a| decide(&[ip(a)], 80, 40000, true) != Err(Refusal::ForbiddenAddress))
        .collect();
    assert!(wrong.is_empty(), "{wrong:?}");
}

#[test]
fn a_local_app_never_mixes_public_and_local_addresses() {
    let (public, local) = (ip("93.184.216.34"), ip("192.168.1.10"));
    for answer in [[public, local], [local, public]] {
        assert_eq!(
            decide(&answer, 80, 40000, true),
            Err(Refusal::ForbiddenAddress),
            "{answer:?}"
        );
    }
    assert_eq!(decide(&[public], 80, 40000, true), Ok(()));
}

#[test]
fn decide_refuses_the_proxy_port_on_local_addresses() {
    assert_eq!(
        decide(&[ip("127.0.0.1")], 40000, 40000, true),
        Err(Refusal::OwnProxy)
    );
    assert_eq!(decide(&[ip("127.0.0.1")], 40001, 40000, true), Ok(()));
    assert_eq!(decide(&[ip("93.184.216.34")], 40000, 40000, false), Ok(()));
}

#[test]
fn target_accepts_only_http_and_https_urls() {
    assert!(Target::public("https://example.com/a?b").is_ok());
    assert!(Target::local_app("http://localhost:5173").is_ok());
    assert_eq!(
        Target::public("ftp://example.com"),
        Err(TargetError::Scheme)
    );
    assert_eq!(
        Target::local_app("file:///etc/passwd"),
        Err(TargetError::Scheme)
    );
    assert_eq!(Target::public("example"), Err(TargetError::Url));
    assert_eq!(
        Target::local_app("http://user@localhost:5173"),
        Err(TargetError::Url)
    );
}
