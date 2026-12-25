//! Pairing endpoints against a real server on 127.0.0.1, driven with raw HTTP over TCP.

mod server;

use server::{Conn, start, start_paired, tlv, tlv_error};

const UNKNOWN: u8 = 0x01;
const UNAVAILABLE: u8 = 0x06;
const BUSY: u8 = 0x07;
/// Pair setup M1.
const M1: &[u8] = &[0x06, 1, 1, 0x00, 1, 0];

/// Malformed input is answered with a pairing error (#9).
#[test]
fn malformed_input_gets_an_error_response() {
    let port = start("malformed");
    let cases = [
        ("truncated item", "/pair-setup", vec![0x06]),
        ("empty state", "/pair-setup", vec![0x06, 0x00]),
        ("truncated item", "/pair-verify", vec![0x06, 0x05, 0x01]),
        (
            "1-byte public key",
            "/pair-verify",
            tlv(&[(0x06, &[1]), (0x03, &[0xaa])]),
        ),
        (
            "33-byte public key",
            "/pair-verify",
            tlv(&[(0x06, &[1]), (0x03, &[9; 33])]),
        ),
    ];
    for (name, path, body) in cases {
        let (status, response) = Conn::open(port).post(path, &body);
        assert_eq!(
            (status, tlv_error(&response)),
            (200, Some(UNKNOWN)),
            "{name} to {path}"
        );
    }

    // Less than an authentication tag of data, after a valid M1 on the same connection. No setup code is needed.
    let mut conn = Conn::open(port);
    conn.post("/pair-verify", &tlv(&[(0x06, &[1]), (0x03, &[9; 32])]));
    let (status, response) = conn.post("/pair-verify", &tlv(&[(0x06, &[3]), (0x05, &[0; 3])]));
    assert_eq!(
        (status, tlv_error(&response)),
        (200, Some(UNKNOWN)),
        "short encrypted data"
    );
}

/// A paired accessory does not start pair setup again (#10).
#[test]
fn a_paired_accessory_refuses_pair_setup() {
    let port = start_paired("paired");
    let (status, response) = Conn::open(port).post("/pair-setup", M1);
    assert_eq!((status, tlv_error(&response)), (200, Some(UNAVAILABLE)));
}

/// One setup at a time, until the connection that holds it closes (#10).
#[test]
fn a_second_setup_is_busy_until_the_first_connection_closes() {
    let port = start("busy");
    let mut first = Conn::open(port);
    assert_eq!(tlv_error(&first.post("/pair-setup", M1).1), None);
    // The same connection may start again.
    assert_eq!(tlv_error(&first.post("/pair-setup", M1).1), None);

    let mut second = Conn::open(port);
    assert_eq!(tlv_error(&second.post("/pair-setup", M1).1), Some(BUSY));

    drop(first);
    // The server notices the close a moment later.
    let freed = (0..50).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(100));
        tlv_error(&second.post("/pair-setup", M1).1).is_none()
    });
    assert!(freed, "the setup of a closed connection stayed busy");
}
