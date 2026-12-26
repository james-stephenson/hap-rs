use ed25519_dalek::{SecretKey, SigningKey as Ed25519Keypair};
//use eui48::MacAddress;
use crate::{BonjourFeatureFlag, BonjourStatusFlag, Pin, accessory::AccessoryCategory};
use base64::prelude::{BASE64_STANDARD, Engine};
use macaddr::MacAddr6 as MacAddress;
use rand::{rand_core, random, rngs::OsRng};
use rand_core::TryRngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha512};
use std::net::{IpAddr, Ipv4Addr};

/// The `Config` struct is used to store configuration options for the HomeKit Accessory Server.
///
/// # Examples
///
/// ```
/// use hap::{Config, MacAddress, Pin, accessory::AccessoryCategory};
///
/// let config = Config {
///     pin: Pin::new([1, 1, 1, 2, 2, 3, 3, 3]).unwrap(),
///     name: "Acme Lightbulb".into(),
///     device_id: MacAddress::from([10, 20, 30, 40, 50, 60]),
///     category: AccessoryCategory::Lightbulb,
///     ..Default::default()
/// };
/// ```
#[derive(Debug, Serialize, Deserialize)]
pub struct Config {
    /// Socket IP address to serve on. Defaults to the IP of the system's first non-loopback network interface.
    pub host: IpAddr,
    /// Port to serve on. Defaults to `32000`.
    pub port: u16,
    /// 8 digit pin used for pairing. Defaults to `11122333`.
    ///
    /// The following pins are considered too easy and are therefore not allowed:
    /// - `12345678`
    /// - `87654321`
    /// - `00000000`
    /// - `11111111`
    /// - `22222222`
    /// - `33333333`
    /// - `44444444`
    /// - `55555555`
    /// - `66666666`
    /// - `77777777`
    /// - `88888888`
    /// - `99999999`
    pub pin: Pin,
    /// Model name of the accessory. E.g. "Acme Lightbulb".
    pub name: String,
    /// Device ID of the accessory. Generated randomly if not specified. This value is also used as the accessory's
    /// Pairing Identifier. Must be a unique random number generated at every factory reset and must persist across
    /// reboots.
    pub device_id: MacAddress, // Bonjour: id
    pub device_ed25519_keypair: Ed25519Keypair,
    /// Current configuration number. Is updated when an accessory, service, or characteristic is added or removed on
    /// the accessory server. Accessories must increment the config number after a firmware update.
    pub configuration_number: u64, // Bonjour: c#
    /// Current state number. This must have a value of `1`.
    pub state_number: u8, // Bonjour: s#
    /// Accessory category. Indicates the category that best describes the primary function of the accessory.
    pub category: AccessoryCategory, // Bonjour: ci
    /// Protocol version string `<major>.<minor>` (e.g. `"1.0"`). Defaults to `"1.0"` Required if value is not `"1.0"`.
    pub protocol_version: String, // Bonjour: pv
    /// Bonjour Status Flag. Defaults to `StatusFlag::NotPaired` and is changed to `StatusFlag::Zero` after a
    /// successful pairing.
    pub status_flag: BonjourStatusFlag, // Bonjour: sf
    /// Bonjour Feature Flag. Currently only used to indicate MFi compliance.
    pub feature_flag: BonjourFeatureFlag, // Bonjour: ff
    /// Optional maximum number of paired controllers.
    pub max_peers: Option<usize>,
    /// Four characters from `0-9A-Z` that tie a setup code, such as a QR code, to this accessory. Generated randomly if
    /// not specified, also for a configuration saved without one.
    #[serde(default = "generate_setup_id")]
    pub setup_id: String, // Bonjour: sh, as a hash with the device ID
}

impl Config {
    /// Redetermines the `host` field to the IP of the system's first non-loopback network interface.
    pub fn redetermine_local_ip(&mut self) {
        self.host = get_local_ip();
    }

    /// The setup payload, `X-HM://...`. Shown as a QR code, the Home app's camera reads it and pairs without the code
    /// being typed. It holds the pin, so treat it as a secret.
    pub fn setup_uri(&self) -> String {
        /// The accessory is reached over IP.
        const IP_FLAG: u64 = 2;
        let payload = (self.category as u64) << 31 | IP_FLAG << 27 | u64::from(self.pin.number());

        format!("X-HM://{:0>9}{}", base36(payload), self.setup_id)
    }

    /// Lets the Home app find the accessory that a setup payload belongs to.
    fn setup_hash(&self) -> String {
        let hash = Sha512::digest(format!("{}{}", self.setup_id, self.device_id));

        BASE64_STANDARD.encode(&hash[..4])
    }

    /// Derives mDNS TXT records from the `Config`.
    pub(crate) fn txt_records(&self) -> [String; 9] {
        [
            format!("c#={}", self.configuration_number),
            format!("ff={}", self.feature_flag as u8),
            format!("id={}", self.device_id),
            format!("md={}", self.name),
            format!("pv={}", self.protocol_version),
            format!("s#={}", self.state_number),
            format!("sf={}", self.status_flag as u8),
            format!("ci={}", self.category as u8),
            format!("sh={}", self.setup_hash()),
        ]
    }
}

impl Default for Config {
    fn default() -> Config {
        Config {
            host: get_local_ip(),
            port: 32000,
            pin: Pin::new([1, 1, 1, 2, 2, 3, 3, 3]).unwrap(),
            name: "Accessory".into(),
            device_id: generate_random_mac_address(),
            device_ed25519_keypair: generate_ed25519_keypair(),
            configuration_number: 1,
            state_number: 1,
            category: AccessoryCategory::Other,
            protocol_version: "1.0".into(),
            status_flag: BonjourStatusFlag::NotPaired,
            feature_flag: BonjourFeatureFlag::Zero,
            max_peers: None,
            setup_id: generate_setup_id(),
        }
    }
}

const BASE36: &[u8; 36] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ";

fn base36(mut number: u64) -> String {
    let mut digits = Vec::new();
    while number > 0 {
        digits.push(char::from(BASE36[(number % 36) as usize]));
        number /= 36;
    }
    digits.iter().rev().collect()
}

fn generate_setup_id() -> String {
    (0..4)
        .map(|_| char::from(BASE36[random::<u32>() as usize % BASE36.len()]))
        .collect()
}

/// Generates a random MAC address.
fn generate_random_mac_address() -> MacAddress {
    let eui: [u8; 6] = random::<[u8; 6]>();
    MacAddress::from(eui)
}

/// Generates an Ed25519 keypair.
fn generate_ed25519_keypair() -> Ed25519Keypair {
    let mut secret = SecretKey::default();
    OsRng.try_fill_bytes(&mut secret).expect("");
    Ed25519Keypair::from_bytes(&secret)

    // Ed25519Keypair::generate(&mut csprng)
}

/// Returns the IP of the system's first non-loopback network interface or defaults to `127.0.0.1`.
fn get_local_ip() -> IpAddr {
    default_host(&interfaces())
}

/// The name and address of every network interface.
fn interfaces() -> Vec<(String, IpAddr)> {
    if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .map(|interface| {
            let ip = interface.ip();
            (interface.name, ip)
        })
        .collect()
}

/// Whether other machines on the local network can be expected to reach an interface's address: not this machine
/// only, not one link only, and not a VPN or other tunnel.
fn on_local_network(name: &str, ip: IpAddr) -> bool {
    const TUNNELS: [&str; 6] = ["utun", "tun", "tap", "wg", "tailscale", "ppp"];
    if ip.is_loopback() || TUNNELS.iter().any(|tunnel| name.starts_with(tunnel)) {
        return false;
    }
    match ip {
        IpAddr::V4(ip) => {
            // 100.64.0.0/10 is shared address space, which VPNs such as Tailscale use.
            let shared = ip.octets()[0] == 100 && (64..128).contains(&ip.octets()[1]);
            !ip.is_link_local() && !shared
        }
        IpAddr::V6(ip) => {
            let link_local = ip.segments()[0] & 0xffc0 == 0xfe80;
            let tailscale = ip.segments()[..3] == [0xfd7a, 0x115c, 0xa1e0];
            !link_local && !tailscale
        }
    }
}

/// The address to listen on by default: on the local network if there is one, IPv4 before IPv6.
fn default_host(interfaces: &[(String, IpAddr)]) -> IpAddr {
    let local = || {
        interfaces
            .iter()
            .filter(|(name, ip)| on_local_network(name, *ip))
            .map(|(_, ip)| *ip)
    };
    local()
        .find(|ip| matches!(ip, IpAddr::V4(ip) if ip.is_private()))
        .or_else(|| local().find(IpAddr::is_ipv4))
        .or_else(|| local().next())
        .or_else(|| {
            let mut all = interfaces.iter().map(|(_, ip)| *ip);
            all.find(|ip| !ip.is_loopback())
        })
        .unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST))
}

/// The addresses to announce for a server listening on `host`.
pub(crate) fn announced_addresses(host: IpAddr) -> Vec<IpAddr> {
    addresses_to_announce(host, &interfaces())
}

fn addresses_to_announce(host: IpAddr, interfaces: &[(String, IpAddr)]) -> Vec<IpAddr> {
    if !host.is_unspecified() {
        return vec![host];
    }
    interfaces
        .iter()
        .filter(|(name, ip)| on_local_network(name, *ip) && (host.is_ipv6() || ip.is_ipv4()))
        .map(|(_, ip)| *ip)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn interfaces(list: &[(&str, &str)]) -> Vec<(String, IpAddr)> {
        list.iter()
            .map(|(name, ip)| (name.to_string(), ip.parse().unwrap()))
            .collect()
    }

    fn ip(address: &str) -> IpAddr {
        address.parse().unwrap()
    }

    fn config(pin: [u8; 8], category: AccessoryCategory, setup_id: &str) -> Config {
        Config {
            pin: Pin::new(pin).unwrap(),
            category,
            setup_id: setup_id.into(),
            device_id: MacAddress::from([10, 20, 30, 40, 50, 60]),
            ..Default::default()
        }
    }

    /// The expected values come from HAP-NodeJS: `Accessory.setupURI` and `CiaoAdvertiser.computeSetupHash`.
    #[test]
    fn the_setup_payload_and_hash_match_hap_nodejs() {
        use AccessoryCategory::{Bridge, Lightbulb, Other};
        for (pin, category, setup_id, uri, hash) in [
            (
                [1, 1, 1, 2, 2, 3, 3, 3],
                Lightbulb,
                "7OSX",
                "X-HM://00527813X7OSX",
                "daf1KA==",
            ),
            (
                [1, 0, 1, 4, 8, 0, 0, 5],
                Bridge,
                "A0B1",
                "X-HM://0023MZ2CLA0B1",
                "KF2NFw==",
            ),
            (
                [0, 0, 0, 0, 0, 0, 0, 1],
                Other,
                "ZZZZ",
                "X-HM://0013YDJ41ZZZZ",
                "21B7pg==",
            ),
        ] {
            let config = config(pin, category, setup_id);
            assert_eq!(config.setup_uri(), uri);
            assert!(config.txt_records().contains(&format!("sh={hash}")));
        }
    }

    #[test]
    fn a_configuration_saved_without_a_setup_id_gets_one() {
        let saved = config([1, 1, 1, 2, 2, 3, 3, 3], AccessoryCategory::Switch, "A0B1");
        let mut json = serde_json::to_value(&saved).unwrap();
        json.as_object_mut().unwrap().remove("setup_id");

        let loaded: Config = serde_json::from_value(json).unwrap();

        assert_eq!(loaded.device_id, saved.device_id);
        assert_eq!(loaded.setup_id.len(), 4);
        assert!(loaded.setup_id.bytes().all(|c| BASE36.contains(&c)));
    }

    /// Loopback, a VPN, link-local addresses and several interfaces (#29).
    #[test]
    fn a_local_network_address_is_preferred() {
        let all = interfaces(&[
            ("lo0", "127.0.0.1"),
            ("utun4", "10.8.0.2"),
            ("tailscale0", "100.64.0.1"),
            ("en0", "fe80::1"),
            ("en0", "fd00::10"),
            ("en0", "192.168.1.10"),
            ("en1", "192.168.2.10"),
        ]);

        assert_eq!(default_host(&all), ip("192.168.1.10"));
        assert_eq!(
            addresses_to_announce(ip("0.0.0.0"), &all),
            [ip("192.168.1.10"), ip("192.168.2.10")]
        );
        assert_eq!(
            addresses_to_announce(ip("::"), &all),
            [ip("fd00::10"), ip("192.168.1.10"), ip("192.168.2.10")]
        );
    }

    #[test]
    fn one_host_is_the_only_address_announced() {
        let all = interfaces(&[("en0", "192.168.1.10"), ("en1", "192.168.2.10")]);

        assert_eq!(
            addresses_to_announce(ip("192.168.2.10"), &all),
            [ip("192.168.2.10")]
        );
    }

    #[test]
    fn what_there_is_is_used_without_a_local_ipv4_address() {
        let ipv6_only = interfaces(&[("lo0", "127.0.0.1"), ("en0", "fd00::10")]);
        let vpn_only = interfaces(&[("lo0", "127.0.0.1"), ("utun4", "10.8.0.2")]);

        assert_eq!(default_host(&ipv6_only), ip("fd00::10"));
        assert_eq!(default_host(&vpn_only), ip("10.8.0.2"));
        assert_eq!(default_host(&[]), ip("127.0.0.1"));
    }
}
