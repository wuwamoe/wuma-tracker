//! Contract pins (spec 0015, S3). These are exact JSON strings that other
//! programs read or write: wuwa-maps and wuma-concourse on the wire, the
//! frontend over Tauri IPC, and config.json on disk.
//!
//! A failure here means a contract changed. Do not edit a literal to make a
//! test pass; that needs the owner. Later restructure steps may only change
//! the `use` lines of this file.

use serde_json::{Value, json};

use crate::app_state::GlobalState;
use crate::collector::offsets::TrackerConfig;
use crate::config::LocalStorageConfig;
use crate::protocol::{PlayerInfo, RtcSignal, SERVER_ID, SignalPacket};

fn player(world: Option<&str>) -> PlayerInfo {
    PlayerInfo {
        x: 1.5,
        y: -2.0,
        z: 3.25,
        pitch: 0.5,
        yaw: 90.0,
        roll: 0.0,
        world: world.map(str::to_string),
    }
}

fn to_json<T: serde::Serialize>(v: &T) -> String {
    serde_json::to_string(v).unwrap()
}

// --- RtcSignal: the local WebSocket frame and the `msg` of a SignalPacket ---

#[test]
fn rtc_signal_unit_variants() {
    assert_eq!(to_json(&RtcSignal::LocalOffer), r#"{"type":"local-offer"}"#);
    assert_eq!(to_json(&RtcSignal::NewPeer), r#"{"type":"new-peer"}"#);
    assert_eq!(to_json(&RtcSignal::PeerLeft), r#"{"type":"peer-left"}"#);
    assert_eq!(
        to_json(&RtcSignal::NewLocalPeer),
        r#"{"type":"new-local-peer"}"#
    );
    assert_eq!(
        to_json(&RtcSignal::CheckNearest),
        r#"{"type":"check-nearest"}"#
    );
    assert_eq!(
        to_json(&RtcSignal::ViewNearest),
        r#"{"type":"view-nearest"}"#
    );
}

#[test]
fn rtc_signal_data_without_world() {
    assert_eq!(
        to_json(&RtcSignal::Data(player(None))),
        r#"{"type":"data","data":{"x":1.5,"y":-2.0,"z":3.25,"pitch":0.5,"yaw":90.0,"roll":0.0}}"#
    );
}

#[test]
fn rtc_signal_data_with_world() {
    assert_eq!(
        to_json(&RtcSignal::Data(player(Some("AkiWorld_WP")))),
        r#"{"type":"data","data":{"x":1.5,"y":-2.0,"z":3.25,"pitch":0.5,"yaw":90.0,"roll":0.0,"world":"AkiWorld_WP"}}"#
    );
}

#[test]
fn rtc_signal_unit_variants_parse() {
    let parse = |s: &str| serde_json::from_str::<RtcSignal>(s).unwrap();
    assert!(matches!(
        parse(r#"{"type":"new-peer"}"#),
        RtcSignal::NewPeer
    ));
    assert!(matches!(
        parse(r#"{"type":"peer-left"}"#),
        RtcSignal::PeerLeft
    ));
    assert!(matches!(
        parse(r#"{"type":"local-offer"}"#),
        RtcSignal::LocalOffer
    ));
}

// Envelopes as wuwa-maps sends them. Only the envelope is pinned; the SDP and
// candidate bodies belong to the webrtc crate.

#[test]
fn offer_envelope_parses() {
    let s = r#"{"type":"offer","data":{"type":"offer","sdp":"v=0\r\n"}}"#;
    assert!(matches!(
        serde_json::from_str::<RtcSignal>(s).unwrap(),
        RtcSignal::Offer(_)
    ));
}

#[test]
fn answer_envelope_parses() {
    let s = r#"{"type":"answer","data":{"type":"answer","sdp":"v=0\r\n"}}"#;
    assert!(matches!(
        serde_json::from_str::<RtcSignal>(s).unwrap(),
        RtcSignal::Answer(_)
    ));
}

#[test]
fn ice_candidate_envelope_parses() {
    let s = r#"{"type":"ice-candidate","data":{"candidate":"candidate:1 1 udp 2122260223 192.0.2.1 54400 typ host","sdpMid":"0","sdpMLineIndex":0}}"#;
    match serde_json::from_str::<RtcSignal>(s).unwrap() {
        RtcSignal::IceCandidate(c) => {
            assert!(c.candidate.starts_with("candidate:1"));
            assert_eq!(c.sdp_mid.as_deref(), Some("0"));
            assert_eq!(c.sdp_mline_index, Some(0));
        }
        other => panic!("parsed as {other:?}"),
    }
}

#[test]
fn ice_candidate_envelope_serializes_camel_case() {
    let s = r#"{"type":"ice-candidate","data":{"candidate":"c","sdpMid":"0","sdpMLineIndex":0}}"#;
    let v: Value = serde_json::to_value(serde_json::from_str::<RtcSignal>(s).unwrap()).unwrap();
    assert_eq!(v["type"], "ice-candidate");
    assert_eq!(v["data"]["candidate"], "c");
    assert_eq!(v["data"]["sdpMid"], "0");
    assert_eq!(v["data"]["sdpMLineIndex"], 0);
}

// --- SignalPacket: the concourse frame ---

#[test]
fn signal_packet_shape() {
    let p = SignalPacket {
        from: SERVER_ID.to_string(),
        to: "client-1".to_string(),
        msg: RtcSignal::LocalOffer,
    };
    assert_eq!(
        to_json(&p),
        r#"{"from":"SERVER","to":"client-1","msg":{"type":"local-offer"}}"#
    );
}

#[test]
fn signal_packet_parses() {
    let p: SignalPacket =
        serde_json::from_str(r#"{"from":"abc","to":"SERVER","msg":{"type":"new-peer"}}"#).unwrap();
    assert_eq!(p.from, "abc");
    assert_eq!(p.to, "SERVER");
    assert!(matches!(p.msg, RtcSignal::NewPeer));
}

#[test]
fn server_id() {
    assert_eq!(SERVER_ID, "SERVER");
}

// --- PlayerInfo alone: the data-channel payload and the location event ---

#[test]
fn player_info_bare() {
    assert_eq!(
        to_json(&player(None)),
        r#"{"x":1.5,"y":-2.0,"z":3.25,"pitch":0.5,"yaw":90.0,"roll":0.0}"#
    );
    assert_eq!(
        to_json(&player(Some("WP_HHA_Underground"))),
        r#"{"x":1.5,"y":-2.0,"z":3.25,"pitch":0.5,"yaw":90.0,"roll":0.0,"world":"WP_HHA_Underground"}"#
    );
}

// --- LocalStorageConfig: config.json and the write_config / get_config IPC ---

#[test]
fn config_serializes_all_keys_in_order() {
    let c = LocalStorageConfig {
        ip: Some("127.0.0.1".into()),
        port: Some(46821),
        use_secure_connection: None,
        auto_attach_enabled: Some(true),
        start_in_tray: Some(false),
        game_path: Some(r"C:\Games\Client-Win64-Shipping.exe".into()),
        launch_args: None,
        graphics_preset: Some("hd".into()),
        exit_with_game: Some(true),
        check_nearest_key: Some("F9".into()),
        view_nearest_key: Some("F10".into()),
    };
    assert_eq!(
        to_json(&c),
        r#"{"ip":"127.0.0.1","port":46821,"useSecureConnection":null,"autoAttachEnabled":true,"startInTray":false,"gamePath":"C:\\Games\\Client-Win64-Shipping.exe","launchArgs":null,"graphicsPreset":"hd","exitWithGame":true,"checkNearestKey":"F9","viewNearestKey":"F10"}"#
    );
}

#[test]
fn config_missing_and_unknown_keys() {
    let c: LocalStorageConfig = serde_json::from_str(r#"{"port":1234,"somethingNew":1}"#).unwrap();
    assert_eq!(c.port, Some(1234));
    assert!(c.ip.is_none());
    assert!(c.exit_with_game.is_none());
    assert!(c.graphics_preset.is_none());
    assert!(c.check_nearest_key.is_none());
    assert!(c.view_nearest_key.is_none());
}

#[test]
fn config_default_is_all_null() {
    assert_eq!(
        to_json(&LocalStorageConfig::default()),
        r#"{"ip":null,"port":null,"useSecureConnection":null,"autoAttachEnabled":null,"startInTray":null,"gamePath":null,"launchArgs":null,"graphicsPreset":null,"exitWithGame":null,"checkNearestKey":null,"viewNearestKey":null}"#
    );
}

// --- GlobalState: the handle-global-state-change event payload ---

#[test]
fn global_state_default() {
    assert_eq!(
        to_json(&GlobalState::default()),
        r#"{"procState":0,"serverState":0,"connectionUrl":null,"externalConnectionCode":null,"activeOffsetName":null}"#
    );
}

#[test]
fn global_state_parses_from_frontend() {
    let v = json!({"procState":1,"serverState":1,"connectionUrl":"ws://127.0.0.1:46821","externalConnectionCode":"ABCD1234","activeOffsetName":"v3.4.0+"});
    let g: GlobalState = serde_json::from_value(v).unwrap();
    assert_eq!(g.proc_state, 1);
    assert_eq!(g.server_state, 1);
    assert_eq!(g.external_connection_code.as_deref(), Some("ABCD1234"));
}

// --- Offsets file (remote and static/tracker-offsets-v2.json) ---

#[test]
fn tracker_offsets_file_round_trips() {
    let raw = include_str!("../../static/tracker-offsets-v2.json");
    let cfg: TrackerConfig = serde_json::from_str(raw).unwrap();
    assert!(!cfg.offsets.is_empty());
    let v = serde_json::to_value(&cfg).unwrap();
    for key in ["last_updated", "gworld_scan", "offsets"] {
        assert!(v.get(key).is_some(), "missing {key}");
    }
    for key in ["enabled", "prefix", "suffix"] {
        assert!(
            v["gworld_scan"].get(key).is_some(),
            "missing gworld_scan.{key}"
        );
    }
}

// --- Doctor report: the run_driver_doctor IPC result ---

#[cfg(windows)]
#[test]
fn doctor_report_keys() {
    use crate::platform::windows::doctor::{DoctorReport, DoctorStep};
    let r = DoctorReport {
        ok: false,
        verdict: "v".into(),
        steps: vec![DoctorStep {
            name: "n".into(),
            ok: true,
            detail: "d".into(),
        }],
        fixed: vec!["f".into()],
        report_text: "t".into(),
    };
    assert_eq!(
        to_json(&r),
        r#"{"ok":false,"verdict":"v","steps":[{"name":"n","ok":true,"detail":"d"}],"fixed":["f"],"reportText":"t"}"#
    );
}
