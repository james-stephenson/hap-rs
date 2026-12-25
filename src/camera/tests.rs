//! The captured bytes are from an Apple controller, as published in pull request 93 of the upstream project.

use super::*;

const SELECTED_1: &[u8] = &[
    1, 21, 2, 1, 1, 1, 16, 159, 74, 88, 188, 175, 8, 79, 248, 128, 222, 231, 61, 225, 39, 125, 40,
    2, 52, 1, 1, 0, 2, 9, 1, 1, 0, 2, 1, 0, 3, 1, 0, 3, 11, 1, 2, 128, 2, 2, 2, 104, 1, 3, 1, 30,
    4, 23, 1, 1, 99, 2, 4, 210, 68, 127, 99, 3, 2, 132, 0, 4, 4, 0, 0, 0, 63, 5, 2, 98, 5, 3, 44,
    1, 1, 2, 2, 12, 1, 1, 1, 2, 1, 0, 3, 1, 1, 4, 1, 30, 3, 22, 1, 1, 110, 2, 4, 82, 196, 23, 55,
    3, 2, 24, 0, 4, 4, 0, 0, 160, 64, 6, 1, 13, 4, 1, 0,
];
const SELECTED_2: &[u8] = &[
    1, 21, 2, 1, 1, 1, 16, 214, 2, 171, 255, 102, 170, 79, 250, 140, 43, 43, 150, 155, 231, 114, 3,
    2, 52, 1, 1, 0, 2, 9, 1, 1, 0, 2, 1, 0, 3, 1, 0, 3, 11, 1, 2, 128, 2, 2, 2, 104, 1, 3, 1, 30,
    4, 23, 1, 1, 99, 2, 4, 186, 145, 247, 16, 3, 2, 132, 0, 4, 4, 0, 0, 0, 63, 5, 2, 98, 5, 3, 44,
    1, 1, 2, 2, 12, 1, 1, 1, 2, 1, 0, 3, 1, 1, 4, 1, 30, 3, 22, 1, 1, 110, 2, 4, 115, 17, 212, 19,
    3, 2, 24, 0, 4, 4, 0, 0, 160, 64, 6, 1, 13, 4, 1, 0,
];
const SETUP: &[u8] = &[
    1, 16, 97, 204, 48, 49, 240, 116, 75, 2, 150, 143, 224, 143, 38, 45, 40, 65, 3, 25, 1, 1, 0, 2,
    12, 49, 57, 50, 46, 49, 54, 56, 46, 50, 46, 53, 50, 3, 2, 149, 192, 4, 2, 80, 238, 4, 37, 2,
    16, 8, 255, 34, 115, 19, 121, 118, 140, 129, 31, 225, 7, 8, 113, 47, 183, 3, 14, 224, 107, 26,
    188, 12, 133, 251, 85, 169, 57, 32, 164, 163, 101, 1, 1, 0, 5, 37, 2, 16, 143, 234, 217, 0, 38,
    98, 183, 222, 143, 69, 27, 46, 24, 58, 169, 193, 3, 14, 210, 110, 127, 168, 239, 73, 194, 105,
    156, 195, 164, 211, 59, 231, 1, 1, 0,
];
const SUPPORTED_VIDEO: &[u8] = b"\x01\xc5\x01\x01\x00\x02\x1d\x01\x01\x00\x00\x00\x01\x01\x01\x00\x00\
            \x01\x01\x02\x02\x01\x00\x00\x00\x02\x01\x01\x00\x00\x02\x01\x02\x03\x01\x00\x03\x0b\x01\x02\
            \x40\x01\x02\x02\xb4\x00\x03\x01\x1e\x00\x00\x03\x0b\x01\x02\x40\x01\x02\x02\xf0\x00\x03\x01\
            \x0f\x00\x00\x03\x0b\x01\x02\x40\x01\x02\x02\xf0\x00\x03\x01\x1e\x00\x00\x03\x0b\x01\x02\xe0\
            \x01\x02\x02\x0e\x01\x03\x01\x1e\x00\x00\x03\x0b\x01\x02\xe0\x01\x02\x02\x68\x01\x03\x01\x1e\
            \x00\x00\x03\x0b\x01\x02\x80\x02\x02\x02\x68\x01\x03\x01\x1e\x00\x00\x03\x0b\x01\x02\x80\x02\
            \x02\x02\xe0\x01\x03\x01\x1e\x00\x00\x03\x0b\x01\x02\x00\x05\x02\x02\xd0\x02\x03\x01\x1e\x00\
            \x00\x03\x0b\x01\x02\x00\x05\x02\x02\xc0\x03\x03\x01\x1e\x00\x00\x03\x0b\x01\x02\x80\x07\x02\
            \x02\x38\x04\x03\x01\x1e\x00\x00\x03\x0b\x01\x02\x40\x06\x02\x02\xb0\x04\x03\x01\x1e";

#[test]
fn supported_configurations_encode_to_the_known_bytes() {
    let resolution = |width, height, frames_per_second| Resolution {
        width,
        height,
        frames_per_second,
    };
    let video = SupportedVideoStreamConfiguration {
        profiles: vec![
            VideoProfile::Baseline,
            VideoProfile::Main,
            VideoProfile::High,
        ],
        levels: vec![
            VideoLevel::Level3_1,
            VideoLevel::Level3_2,
            VideoLevel::Level4_0,
        ],
        resolutions: vec![
            resolution(320, 180, 30),
            resolution(320, 240, 15),
            resolution(320, 240, 30),
            resolution(480, 270, 30),
            resolution(480, 360, 30),
            resolution(640, 360, 30),
            resolution(640, 480, 30),
            resolution(1280, 720, 30),
            resolution(1280, 960, 30),
            resolution(1920, 1080, 30),
            resolution(1600, 1200, 30),
        ],
    };
    assert_eq!(video.encode(), SUPPORTED_VIDEO);

    let audio = SupportedAudioStreamConfiguration {
        codecs: vec![(AudioCodec::AacEld, SampleRate::Khz16)],
        comfort_noise: false,
    };
    assert_eq!(
        audio.encode(),
        [1, 14, 1, 1, 2, 2, 9, 1, 1, 1, 2, 1, 0, 3, 1, 1, 2, 1, 0]
    );
    assert_eq!(
        supported_rtp_configuration(&[CryptoSuite::AesCm128HmacSha1_80]),
        [2, 1, 0]
    );
    assert_eq!(StreamingStatus::InUse.encode(), [1, 1, 1]);
}

#[test]
fn a_captured_setup_request_decodes() {
    let request = SetupEndpointsRequest::decode(SETUP).unwrap();

    assert_eq!(request.session_id[..4], [0x61, 0xcc, 0x30, 0x31]);
    assert_eq!(
        request.controller.address,
        "192.168.2.52".parse::<IpAddr>().unwrap()
    );
    assert_eq!(
        (request.controller.video_port, request.controller.audio_port),
        (49301, 61008)
    );
    for srtp in [&request.video, &request.audio] {
        assert_eq!(srtp.suite, CryptoSuite::AesCm128HmacSha1_80);
        assert_eq!((srtp.master_key.len(), srtp.master_salt.len()), (16, 14));
    }
}

#[test]
fn captured_stream_selections_decode() {
    for data in [SELECTED_1, SELECTED_2] {
        let selected = SelectedStreamConfiguration::decode(data).unwrap();

        assert_eq!(selected.command, StreamCommand::Start);
        let video = selected.video.unwrap();
        assert_eq!(video.profile, Some(VideoProfile::Baseline));
        assert_eq!(video.level, Some(VideoLevel::Level3_1));
        assert_eq!(
            video.resolution,
            Some(Resolution {
                width: 640,
                height: 360,
                frames_per_second: 30
            })
        );
        assert_eq!(
            (
                video.rtp.payload_type,
                video.rtp.max_bitrate,
                video.rtp.max_mtu
            ),
            (Some(99), Some(132), Some(1378))
        );
        assert_eq!(video.rtp.min_rtcp_interval, Some(0.5));
        let audio = selected.audio.unwrap();
        assert_eq!(audio.codec, Some(AudioCodec::AacEld));
        assert_eq!(
            (
                audio.channels,
                audio.variable_bitrate,
                audio.sample_rate,
                audio.packet_time
            ),
            (Some(1), Some(true), Some(SampleRate::Khz16), Some(30))
        );
        assert_eq!(
            (audio.rtp.payload_type, audio.rtp.comfort_noise_payload_type),
            (Some(110), Some(13))
        );
        assert!(!audio.comfort_noise);
    }
}

#[test]
fn truncated_or_incomplete_data_is_an_error() {
    // Every shortened form of the captured data fails or decodes, and none panics.
    for end in 0..SETUP.len() {
        assert!(
            SetupEndpointsRequest::decode(&SETUP[..end]).is_err(),
            "{end}"
        );
    }
    for end in 0..SELECTED_1.len() {
        let _ = SelectedStreamConfiguration::decode(&SELECTED_1[..end]);
    }
    assert_eq!(SetupEndpointsRequest::decode(&[1]), Err(Error::Truncated));
    assert_eq!(SetupEndpointsRequest::decode(&[]), Err(Error::Missing(1)));
    assert_eq!(
        SetupEndpointsRequest::decode(&[1, 1, 0]),
        Err(Error::Invalid(1))
    );
}

#[test]
fn keys_do_not_show_in_debug_output() {
    let request = SetupEndpointsRequest::decode(SETUP).unwrap();
    let response = SetupEndpointsResponse {
        session_id: request.session_id,
        status: SetupStatus::Success,
        accessory: request.controller,
        video: request.video.clone(),
        audio: request.audio.clone(),
        video_ssrc: 1,
        audio_ssrc: 2,
    };

    for output in [format!("{request:?}"), format!("{response:?}")] {
        assert!(
            !output.contains("master_key") && !output.contains("master_salt"),
            "{output}"
        );
    }
    // What is encoded for the controller still carries them.
    let encoded = Items::decode(&response.encode()).unwrap();
    assert_eq!(
        SrtpParameters::decode(&encoded.nested(4).unwrap()).unwrap(),
        request.video
    );
}

#[test]
fn long_values_are_fragmented_and_joined_again() {
    let value = vec![7; 600];
    let data = Writer::default().list(3, [&value, &value]).finish();

    let items = Items::decode(&data).unwrap();

    assert_eq!(items.get(3), Some(value.as_slice()));
}
