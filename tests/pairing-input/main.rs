//! Pairing endpoints against a real server on 127.0.0.1, driven with raw HTTP over TCP.

mod server;

use server::{Conn, start, tlv, tlv_error};

const UNKNOWN: u8 = 0x01;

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
