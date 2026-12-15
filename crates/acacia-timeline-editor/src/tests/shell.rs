use super::*;
use acacia_editor::state::{EditorState, TimelineClipView, TimelineTrackView};
use acacia_editor_ui::elements::Elements;
use acacia_ui_api::{
    AbiType, UICollectionFieldId, UICollectionFieldValue, UICollectionId, UICollectionRecord, UIDocumentInstanceId,
    UIPresentationCommandData, UIValueData,
};
use acacia_ui_script::{UICollectionRows, UIPresentationCommands};

#[test]
fn publish_clamps_extreme_negative_clip_start_to_finite_pixels() {
    let mut timeline = Timeline::default();
    let mut commands = UIPresentationCommands::default();
    let mut collections = UICollectionRows::default();
    let elements = Elements::default();
    let document = UIDocumentInstanceId::new(1);

    let mut snapshot = EditorState::default().snapshot();
    snapshot.timeline_panel = Some(TimelinePanelView {
        asset_id: "timeline-1".into(),
        asset_name: "Shot".into(),
        revision: "rev-1".into(),
        duration: 8.0,
        editable: true,
        playback_enabled: true,
        is_tween: false,
        status_label: String::new(),
        context_label: String::new(),
        track_types: Vec::new(),
        tracks: vec![TimelineTrackView {
            id: "t0".into(),
            name: "Track".into(),
            type_name: "Transform3DPosition".into(),
            binding: "Cube".into(),
            binding_label: "Cube".into(),
            muted: false,
            locked: false,
            clip_count: 1,
            fields: Vec::new(),
        }],
        clips: vec![TimelineClipView {
            id: "c0".into(),
            track_id: "t0".into(),
            start: -1.0e39,
            duration: 1.0,
            speed: 1.0,
            curve: false,
            discrete: false,
            keys: Vec::new(),
            fields: Vec::new(),
            payload: Vec::new(),
        }],
        markers: Vec::new(),
    });

    timeline.publish(&mut commands, document, 1, &snapshot, &elements, &mut collections);

    let clips_collection = UICollectionId::from_name("timeline-clips");
    let records_ref = commands
        .commands()
        .iter()
        .find_map(|command| match command.data().ok()? {
            UIPresentationCommandData::ReplaceCollection(args) if args.collection == clips_collection => {
                Some(args.records)
            }
            _ => None,
        })
        .expect("timeline-clips ReplaceCollection command");

    let arena = commands.arena();
    let record_start = records_ref.offset() as usize;
    let record_size = <UICollectionRecord as AbiType>::ABI_SIZE as usize;
    let record = UICollectionRecord::abi_read(&arena[record_start..record_start + record_size]).unwrap();

    let field_start = record.fields.offset() as usize;
    let field_size = <UICollectionFieldValue as AbiType>::ABI_SIZE as usize;
    let left_id = UICollectionFieldId::from_name("left");
    let left_field = (0..record.fields.count() as usize)
        .map(|i| {
            UICollectionFieldValue::abi_read(&arena[field_start + i * field_size..field_start + (i + 1) * field_size])
                .unwrap()
        })
        .find(|field| field.field == left_id)
        .expect("left field on published clip");

    let UIValueData::Number(left) = left_field.value.data().unwrap() else {
        panic!("expected numeric left value");
    };
    let expected = f64::from(GUTTER + (-f64::from(f32::MAX) / 4.0) as f32);
    assert!(left.is_finite(), "clamped left pixel must stay finite, got {left}");
    assert_eq!(left, expected);
}
