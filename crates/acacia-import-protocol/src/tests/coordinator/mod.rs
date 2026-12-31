use super::*;
use crate::ImporterInvocationError;

fn source_key() -> AssetKey {
    AssetKey::project("assets/source.txt").unwrap()
}

fn asset_ids(other: &str) -> Arc<BTreeMap<AssetKey, AssetId>> {
    let ids = [source_key(), AssetKey::project(other).unwrap()].map(|key| {
        let id = key.deterministic_id();
        (key, id)
    });
    Arc::new(BTreeMap::from(ids))
}

fn analyze(request_id: u64, asset_ids_by_key: &Arc<BTreeMap<AssetKey, AssetId>>) -> CoordinatorFrame {
    let request = ImportAnalyzeRequest::new(
        source_key().deterministic_id(),
        source_key(),
        "/project/assets/source.txt",
        "/project/assets",
        ImporterSettings::empty(),
        ImportTarget::default(),
        Arc::clone(asset_ids_by_key),
    )
    .unwrap();
    invoke(request_id, ImporterRequest::Analyze(request))
}

fn validate_settings(request_id: u64) -> CoordinatorFrame {
    invoke(
        request_id,
        ImporterRequest::ValidateSettings(ImportValidateSettingsRequest {
            settings: ImporterSettings::empty(),
        }),
    )
}

fn invoke(request_id: u64, request: ImporterRequest) -> CoordinatorFrame {
    CoordinatorFrame::Invoke(Box::new(ImporterInvocation::new(request_id, "text", request).unwrap()))
}

fn write(frames: &[CoordinatorFrame]) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut writer = CoordinatorFrameWriter::new(&mut bytes);
    for frame in frames {
        writer.write_frame(frame).unwrap();
    }
    bytes
}

/// The one key of each message in `bytes`, in order.
fn message_names(mut bytes: &[u8]) -> Vec<String> {
    let mut names = Vec::new();
    while !bytes.is_empty() {
        let message: BTreeMap<String, serde_json::Value> = read_json_frame(&mut bytes).unwrap();
        names.extend(message.into_keys());
    }
    names
}

fn message(json: serde_json::Value) -> Vec<u8> {
    let mut bytes = Vec::new();
    write_json_frame(&mut bytes, &json).unwrap();
    bytes
}

fn analyze_message() -> serde_json::Value {
    let bytes = write(&[analyze(1, &asset_ids("assets/other.txt"))]);
    let mut reader = bytes.as_slice();
    let _asset_ids: serde_json::Value = read_json_frame(&mut reader).unwrap();
    read_json_frame(&mut reader).unwrap()
}

fn decode_error(bytes: &[u8]) -> String {
    match CoordinatorFrameReader::new(bytes).read_frame() {
        Err(FrameError::Decode(error)) => error.to_string(),
        other => panic!("expected a decode error, got {other:?}"),
    }
}

#[test]
fn the_asset_ids_precede_the_first_request_that_carries_them() {
    let first = asset_ids("assets/first.txt");
    let equal = asset_ids("assets/first.txt");
    let second = asset_ids("assets/second.txt");
    let frames = [
        validate_settings(1),
        analyze(2, &first),
        validate_settings(3),
        analyze(4, &first),
        analyze(5, &equal),
        analyze(6, &second),
        analyze(7, &first),
    ];

    assert_eq!(
        message_names(&write(&frames)),
        [
            "invoke",
            "asset_ids_by_key",
            "invoke",
            "invoke",
            "invoke",
            "invoke",
            "asset_ids_by_key",
            "invoke",
            "asset_ids_by_key",
            "invoke",
        ]
    );
}

#[test]
fn every_request_is_read_with_the_asset_ids_it_was_written_with() {
    let first = asset_ids("assets/first.txt");
    let second = asset_ids("assets/second.txt");
    let frames = [
        analyze(1, &first),
        analyze(2, &first),
        CoordinatorFrame::Cancel { request_id: 2 },
        analyze(3, &second),
        analyze(4, &first),
        CoordinatorFrame::Shutdown,
    ];
    let bytes = write(&frames);

    let mut reader = CoordinatorFrameReader::new(bytes.as_slice());
    let read: Vec<_> = frames.iter().map(|_| reader.read_frame().unwrap()).collect();

    assert_eq!(read, frames);
    assert!(matches!(reader.read_frame(), Err(FrameError::IO(_))));
}

#[test]
fn an_initialization_roundtrips() {
    let initialization =
        WorkerInitialization::new("test-engine", ImportTarget::default(), vec!["acacia-core".to_owned()]).unwrap();
    let frame = CoordinatorFrame::Initialize(Box::new(initialization));

    let bytes = write(std::slice::from_ref(&frame));

    assert_eq!(
        CoordinatorFrameReader::new(bytes.as_slice()).read_frame().unwrap(),
        frame
    );
}

#[test]
fn an_analysis_request_without_asset_ids_is_rejected() {
    assert_eq!(
        decode_error(&message(analyze_message())),
        "an analysis request arrived before the asset ids by key"
    );
}

#[test]
fn a_request_is_validated_against_the_asset_ids_sent_last() {
    let other = AssetKey::project("assets/other.txt").unwrap();
    let mut bytes = message(serde_json::json!({
        "asset_ids_by_key": { other.as_str(): other.deterministic_id() }
    }));
    bytes.extend(message(analyze_message()));

    assert_eq!(
        decode_error(&bytes),
        "import analysis asset map is missing source identity `project://assets/source.txt`"
    );
}

#[test]
fn an_analysis_request_that_brings_its_own_asset_ids_is_rejected() {
    let mut request = analyze_message();
    request["invoke"]["request"]["request"]["asset_ids_by_key"] = serde_json::json!({});

    let error = decode_error(&message(request));

    assert!(error.contains("unknown field `asset_ids_by_key`"), "{error}");
}

#[test]
fn an_invocation_is_read_through_its_constructor() {
    let mut request = analyze_message();
    request["invoke"]["request"] = serde_json::json!({
        "action": "validate_settings",
        "request": { "settings": {} }
    });
    request["invoke"]["request_id"] = 0.into();

    assert_eq!(
        decode_error(&message(request)),
        ImporterInvocationError::ZeroRequestId.to_string()
    );
}

#[test]
fn unknown_request_fields_are_rejected() {
    let mut request = analyze_message();
    request["invoke"]["request"] = serde_json::json!({
        "action": "validate_settings",
        "request": { "settings": {}, "unexpected": true }
    });

    let error = decode_error(&message(request));

    assert!(error.contains("unknown field `unexpected`"), "{error}");
}
