use super::super::super::ecs_ir_wire::{EcsIrInputAck, EcsIrScriptKey, EcsIrSnapshotBatch, EcsIrWireError};
use super::references::{reference_catalog, reference_snapshot};
use super::*;
use crate::core::net::ConnectionId;
use crate::core::net_serializable::NetWriter;
use crate::prediction::InputSeq;
use acacia_script_fields::field_map::DYNAMIC_TAG_U8;
use acacia_scripting_core::script_packet::MAX_DYNAMIC_FIELD_BYTES;

/// Where the parts of [`known_script`] start.
const TYPE: usize = 1;
const MASK: usize = 2;
const HEALTH: usize = 3;
const NAME_LENGTH: usize = 7;
const NAME: usize = 8;

/// A script of two fields and the bytes it takes.
fn known_script() -> (ScriptReplicationCatalog, ScriptSnapshot, Vec<u8>) {
    let (catalog, snapshot) = extracted_snapshot();
    let mut bytes = vec![7, 0, 0b11];
    bytes.extend_from_slice(&120i32.to_le_bytes());
    bytes.push(10);
    bytes.extend_from_slice(&6i32.to_le_bytes());
    bytes.extend_from_slice(b"Acacia");
    (catalog, snapshot, bytes)
}

fn varint(value: usize) -> Vec<u8> {
    let mut bytes = Vec::new();
    NetWriter::new(&mut bytes).write_seq_len(value);
    bytes
}

fn field_id(id: u32) -> NonZeroU32 {
    NonZeroU32::new(id).unwrap()
}

fn catalog_of(entry: FieldBlobEntry) -> ScriptReplicationCatalog {
    let entry = sealed(entry);
    let types = type_map(std::slice::from_ref(&entry));
    discover_script_replication_catalog(&FieldMapResource::from_entries(vec![entry]), &types).unwrap()
}

fn sealed(mut entry: FieldBlobEntry) -> FieldBlobEntry {
    entry.layout_fingerprint = canonical_script_layout_fingerprint(&entry).unwrap();
    entry.network_schema_id = canonical_network_schema_id(&entry).unwrap();
    entry
}

fn fixed_field(name: &str, type_tag: u8, ecs_offset: u16) -> FieldEntry {
    FieldEntry {
        former_names: Vec::new(),
        type_tag,
        replication: ReplicationPolicy::replicated(false, false),
        ecs_offset,
        name: name.to_owned(),
    }
}

/// A script whose only fields are `fields`, in a blob of `blob_size` bytes.
fn fixed_entry(fields: Vec<FieldEntry>, blob_size: u32) -> FieldBlobEntry {
    let mut entry = script_entry(SCRIPT_TYPE_ID, true);
    entry.fields = fields;
    entry.dynamic_fields.clear();
    entry.blob_size = blob_size;
    entry.default_blob = vec![0; blob_size as usize];
    entry
}

fn extract(catalog: &ScriptReplicationCatalog, fixed: &[u8]) -> ScriptSnapshot {
    let entity = NetworkEntityId::new(7).unwrap();
    extract_script_snapshot(catalog, entity, SCRIPT_TYPE_ID, Some(fixed), None, None).unwrap()
}

/// `snapshot` with `fields` in place of its own.
fn with_fields(snapshot: &ScriptSnapshot, fields: Vec<ScriptFieldRecord>) -> ScriptSnapshot {
    ScriptSnapshot::try_new(
        snapshot.entity(),
        snapshot.script_type_id(),
        snapshot.layout_id(),
        snapshot.network_schema_id(),
        fields,
        snapshot.reference_attachment().cloned(),
    )
    .unwrap()
}

#[test]
fn a_script_takes_its_key_a_mask_and_the_bytes_of_its_fields() {
    let (catalog, snapshot, bytes) = known_script();
    assert_eq!(bytes.len(), 18);
    assert_eq!(encode_script_snapshot(&catalog, &snapshot), Ok(bytes.clone()));
    assert_eq!(decode_script_snapshot(&catalog, &bytes), Ok(snapshot));
}

#[test]
fn every_kind_of_dynamic_field_round_trips() {
    let kinds = [
        ("Array", DynamicFieldKind::Array),
        ("Dictionary", DynamicFieldKind::Dictionary),
        ("List", DynamicFieldKind::List),
        ("Scalar", DynamicFieldKind::Scalar),
        ("Set", DynamicFieldKind::Set),
    ];
    let mut entry = script_entry(SCRIPT_TYPE_ID, true);
    let scalar = entry.dynamic_fields.remove(0);
    let mut dynamic = DynamicScriptFields::default();
    for (name, kind) in kinds {
        let mut field = DynamicFieldEntry {
            kind,
            name: name.to_owned(),
            ..scalar.clone()
        };
        let numbers = [2i32, 40, 50].map(i32::to_le_bytes).concat();
        let payload = match kind {
            DynamicFieldKind::Scalar => string_payload(""),
            DynamicFieldKind::Dictionary => {
                field.key_tag = DYNAMIC_TAG_STRING;
                field.value_tag = DYNAMIC_TAG_I32;
                [&1i32.to_le_bytes()[..], &string_payload("key"), &9i32.to_le_bytes()].concat()
            }
            DynamicFieldKind::Array | DynamicFieldKind::List | DynamicFieldKind::Set => {
                field.element_tag = DYNAMIC_TAG_I32;
                field.value_tag = 0;
                numbers
            }
        };
        entry.dynamic_fields.push(field);
        dynamic.set(SCRIPT_TYPE_ID, name.to_owned(), DynamicFieldValue::binary(payload));
    }
    let catalog = catalog_of(entry);
    let snapshot = extract_script_snapshot(
        &catalog,
        NetworkEntityId::new(u64::MAX).unwrap(),
        SCRIPT_TYPE_ID,
        Some(&[1, 2, 3, 4, 5, 6, 7, 8]),
        Some(&dynamic),
        None,
    )
    .unwrap();
    assert_eq!(snapshot.fields().len(), kinds.len() + 1);

    let encoded = encode_script_snapshot(&catalog, &snapshot).unwrap();
    let decoded = decode_script_snapshot(&catalog, &encoded).unwrap();
    assert_eq!(decoded, snapshot);
    prepare_script_snapshot(&catalog, decoded).unwrap();
}

#[test]
fn a_reference_script_carries_its_attachment_behind_its_fields() {
    let catalog = reference_catalog();
    let snapshot = reference_snapshot();
    let encoded = encode_script_snapshot(&catalog, &snapshot).unwrap();
    assert_eq!(encoded, [9, 0, 1, 1, 0, 0, 0, 0, 0, 0, 0, 3, 1, 2, 3]);
    assert_eq!(decode_script_snapshot(&catalog, &encoded), Ok(snapshot));
}

#[test]
fn a_type_without_replicated_fields_takes_only_its_key() {
    let mut catalog = reference_catalog();
    catalog.records.get_mut(&SCRIPT_TYPE_ID).unwrap().fields.clear();
    catalog.wire.records.get_mut(&SCRIPT_TYPE_ID).unwrap().fields.clear();
    let snapshot =
        ScriptSnapshot::try_new(NetworkEntityId::new(300).unwrap(), SCRIPT_TYPE_ID, 22, 33, vec![], None).unwrap();
    let encoded = encode_script_snapshot(&catalog, &snapshot).unwrap();
    assert_eq!(encoded, [0xac, 0x02, 0]);
    assert_eq!(decode_script_snapshot(&catalog, &encoded), Ok(snapshot));
}

#[test]
fn fields_travel_in_the_order_of_the_agreed_row_and_return_to_the_local_one() {
    let catalog = catalog_of(fixed_entry(
        vec![
            fixed_field("Zeta", DYNAMIC_TAG_I32, 0),
            fixed_field("Alpha", DYNAMIC_TAG_I32, 4),
        ],
        8,
    ));
    let snapshot = extract(&catalog, &[1, 1, 1, 1, 2, 2, 2, 2]);
    assert_eq!(snapshot.fields()[0].bytes(), [1; 4]);
    let encoded = encode_script_snapshot(&catalog, &snapshot).unwrap();
    assert_eq!(encoded, [7, 0, 0b11, 2, 2, 2, 2, 1, 1, 1, 1]);
    assert_eq!(decode_script_snapshot(&catalog, &encoded), Ok(snapshot));
}

#[test]
fn the_mask_grows_by_a_byte_for_every_eight_fields() {
    for (count, mask) in [(7, vec![0x7f]), (8, vec![0xff]), (9, vec![0xff, 0x01])] {
        let fields = (0..count)
            .map(|index| fixed_field(&format!("Field{index}"), DYNAMIC_TAG_U8, index))
            .collect();
        let catalog = catalog_of(fixed_entry(fields, 12));
        let snapshot = extract(&catalog, &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]);
        let encoded = encode_script_snapshot(&catalog, &snapshot).unwrap();
        assert_eq!(encoded[MASK..MASK + mask.len()], mask);
        assert_eq!(encoded.len(), MASK + mask.len() + usize::from(count));
        assert_eq!(decode_script_snapshot(&catalog, &encoded), Ok(snapshot));

        if count == 9 {
            let mut past_the_last = encoded;
            past_the_last[MASK + 1] |= 0x80;
            assert_eq!(
                decode_script_snapshot(&catalog, &past_the_last),
                Err(ScriptReplicationError::UnknownFieldPosition { position: 15 })
            );
        }
    }
}

#[test]
fn a_type_past_the_agreed_schema_is_refused() {
    let (catalog, _, mut bytes) = known_script();
    bytes[TYPE] = 1;
    assert_eq!(
        decode_script_snapshot(&catalog, &bytes),
        Err(ScriptReplicationError::UnknownScriptPosition { position: 1 })
    );
}

#[test]
fn a_set_bit_past_the_last_field_is_refused() {
    let (catalog, _, mut bytes) = known_script();
    bytes[MASK] = 0b111;
    assert_eq!(
        decode_script_snapshot(&catalog, &bytes),
        Err(ScriptReplicationError::UnknownFieldPosition { position: 2 })
    );
}

#[test]
fn a_script_without_one_of_its_fields_is_refused() {
    let (catalog, snapshot, _) = known_script();
    for (kept, missing) in [(0, 3), (1, 1)] {
        let partial = with_fields(&snapshot, vec![snapshot.fields()[kept].clone()]);
        let encoded = encode_script_snapshot(&catalog, &partial).unwrap();
        assert_eq!(encoded[MASK], 1 << kept);
        let refusal = ScriptReplicationError::MissingField {
            field_id: field_id(missing),
        };
        assert_eq!(decode_script_snapshot(&catalog, &encoded).unwrap_err(), refusal);
        assert_eq!(prepare_script_snapshot(&catalog, partial).unwrap_err(), refusal);
    }
}

#[test]
fn a_script_of_no_entity_is_refused() {
    let (catalog, _, mut bytes) = known_script();
    bytes[0] = 0;
    assert_eq!(
        decode_script_snapshot(&catalog, &bytes),
        Err(ScriptReplicationError::ZeroIdentity {
            field: "network entity ID"
        })
    );
}

#[test]
fn a_script_cut_anywhere_names_the_bytes_it_lacks() {
    let (catalog, _, bytes) = known_script();
    for length in 0..bytes.len() {
        let (offset, needed) = match length {
            0 | TYPE | MASK => (length, 1),
            HEALTH..NAME_LENGTH => (HEALTH, 4),
            NAME_LENGTH => (NAME_LENGTH, 1),
            _ => (NAME, 10),
        };
        assert_eq!(
            decode_script_snapshot(&catalog, &bytes[..length]),
            Err(ScriptReplicationError::TruncatedSnapshot { offset, needed }),
            "cut at {length}"
        );
    }
}

#[test]
fn bytes_behind_the_last_field_are_refused() {
    let (catalog, _, mut bytes) = known_script();
    bytes.extend_from_slice(&[0, 0]);
    assert_eq!(
        decode_script_snapshot(&catalog, &bytes),
        Err(ScriptReplicationError::TrailingSnapshotBytes { count: 2 })
    );
}

#[test]
fn a_varint_that_overflows_is_refused_where_it_starts() {
    let (catalog, _, bytes) = known_script();
    for offset in [0, TYPE, NAME_LENGTH] {
        let mut malformed = bytes[..offset].to_vec();
        malformed.extend_from_slice(&[0xff; 11]);
        assert_eq!(
            decode_script_snapshot(&catalog, &malformed),
            Err(ScriptReplicationError::InvalidSnapshotVarint { offset })
        );
    }
}

#[test]
fn a_dynamic_field_past_its_limit_is_refused_before_its_bytes() {
    let (catalog, _, bytes) = known_script();
    let claim = |length: usize| {
        let mut claimed = bytes[..NAME_LENGTH].to_vec();
        claimed.extend_from_slice(&varint(length));
        decode_script_snapshot(&catalog, &claimed)
    };
    for actual in [MAX_DYNAMIC_FIELD_BYTES + 1, usize::MAX] {
        assert_eq!(
            claim(actual),
            Err(ScriptReplicationError::FieldBytesLimit {
                field_id: field_id(3),
                actual,
                maximum: MAX_DYNAMIC_FIELD_BYTES
            })
        );
    }
    assert!(matches!(
        claim(MAX_DYNAMIC_FIELD_BYTES),
        Err(ScriptReplicationError::TruncatedSnapshot {
            needed: MAX_DYNAMIC_FIELD_BYTES,
            ..
        })
    ));
}

#[test]
fn an_attachment_that_is_empty_or_past_its_limit_is_refused_before_its_bytes() {
    let catalog = reference_catalog();
    let claim = |length: usize| {
        let mut claimed = vec![9, 0, 1, 1, 0, 0, 0, 0, 0, 0, 0];
        claimed.extend_from_slice(&varint(length));
        decode_script_snapshot(&catalog, &claimed)
    };
    assert_eq!(claim(0), Err(ScriptReplicationError::EmptyReferenceAttachment));
    let actual = MAX_SCRIPT_REFERENCE_ATTACHMENT_BYTES + 1;
    assert_eq!(
        claim(actual),
        Err(ScriptReplicationError::ReferenceAttachmentLimit { actual })
    );
    assert!(matches!(
        claim(MAX_SCRIPT_REFERENCE_ATTACHMENT_BYTES),
        Err(ScriptReplicationError::TruncatedSnapshot {
            needed: MAX_SCRIPT_REFERENCE_ATTACHMENT_BYTES,
            ..
        })
    ));
}

#[test]
fn a_script_takes_its_byte_limit_and_not_one_more() {
    const KEY_MASK_AND_LENGTHS: usize = 11;
    let mut catalog = reference_catalog();
    let field = &mut catalog.records.get_mut(&SCRIPT_TYPE_ID).unwrap().fields[0];
    field.storage = ScriptFieldStorage::Dynamic;
    field.fixed_offset = None;
    field.fixed_size = None;
    let policy = field.policy;
    let snapshot = |payload: usize| {
        let bytes = vec![0; MAX_DYNAMIC_FIELD_BYTES];
        ScriptSnapshot::try_new(
            NetworkEntityId::new(9).unwrap(),
            SCRIPT_TYPE_ID,
            22,
            33,
            vec![ScriptFieldRecord::try_new(1, ScriptFieldStorage::Dynamic, policy, bytes).unwrap()],
            Some(ScriptReferenceAttachment::try_new(vec![0; payload - MAX_DYNAMIC_FIELD_BYTES]).unwrap()),
        )
    };

    let largest = snapshot(MAX_SCRIPT_SNAPSHOT_BYTES - KEY_MASK_AND_LENGTHS).unwrap();
    let mut encoded = encode_script_snapshot(&catalog, &largest).unwrap();
    assert_eq!(encoded.len(), MAX_SCRIPT_SNAPSHOT_BYTES);
    assert!(decode_script_snapshot(&catalog, &encoded) == Ok(largest));

    let actual = MAX_SCRIPT_SNAPSHOT_BYTES + 1;
    let limit = ScriptReplicationError::SnapshotBytesLimit { actual };
    encoded.push(0);
    assert_eq!(decode_script_snapshot(&catalog, &encoded).unwrap_err(), limit);
    let too_long = snapshot(actual - KEY_MASK_AND_LENGTHS).unwrap();
    assert_eq!(encode_script_snapshot(&catalog, &too_long).unwrap_err(), limit);
    assert!(snapshot(MAX_SCRIPT_SNAPSHOT_BYTES).is_ok());
    assert_eq!(snapshot(actual).unwrap_err(), limit);
}

#[test]
fn encoding_refuses_a_snapshot_the_schema_does_not_describe() {
    let (catalog, snapshot, _) = known_script();
    let encode = |script_type_id, layout_id, fields: Vec<ScriptFieldRecord>, attachment| {
        let entity = snapshot.entity();
        let schema_id = snapshot.network_schema_id();
        let snapshot =
            ScriptSnapshot::try_new(entity, script_type_id, layout_id, schema_id, fields, attachment).unwrap();
        encode_script_snapshot(&catalog, &snapshot).unwrap_err()
    };
    let layout = snapshot.layout_id();
    let fields = snapshot.fields();
    assert_eq!(
        encode(5, layout, fields.to_vec(), None),
        ScriptReplicationError::UnknownScriptSchema { script_type_id: 5 }
    );
    assert!(matches!(
        encode(SCRIPT_TYPE_ID, layout ^ 1, fields.to_vec(), None),
        ScriptReplicationError::SchemaIdentityMismatch { .. }
    ));
    assert_eq!(
        encode(
            SCRIPT_TYPE_ID,
            layout,
            fields.to_vec(),
            Some(ScriptReferenceAttachment::try_new(vec![1]).unwrap())
        ),
        ScriptReplicationError::ReferenceAttachmentWithoutFields
    );

    let health = &fields[0];
    let field = |id, storage, policy, bytes: &[u8]| {
        let field = ScriptFieldRecord::try_new(id, storage, policy, bytes.to_vec()).unwrap();
        encode(SCRIPT_TYPE_ID, layout, vec![field], None)
    };
    assert_eq!(
        field(2, health.storage(), health.policy(), health.bytes()),
        ScriptReplicationError::UnexpectedField { field_id: field_id(2) }
    );
    assert!(matches!(
        field(1, ScriptFieldStorage::Dynamic, health.policy(), health.bytes()),
        ScriptReplicationError::FieldStorageMismatch { .. }
    ));
    assert!(matches!(
        field(
            1,
            health.storage(),
            ReplicationPolicy::replicated(false, false),
            health.bytes()
        ),
        ScriptReplicationError::FieldPolicyMismatch { .. }
    ));
    assert_eq!(
        field(1, health.storage(), health.policy(), &[1]),
        ScriptReplicationError::FixedFieldSizeMismatch {
            field_id: field_id(1),
            expected: 4,
            actual: 1
        }
    );
}

#[test]
fn encoding_refuses_reference_fields_without_their_attachment() {
    let snapshot = reference_snapshot();
    let detached = ScriptSnapshot::try_new(
        snapshot.entity(),
        SCRIPT_TYPE_ID,
        22,
        33,
        snapshot.fields().to_vec(),
        None,
    )
    .unwrap();
    assert_eq!(
        encode_script_snapshot(&reference_catalog(), &detached),
        Err(ScriptReplicationError::MissingReferenceAttachment)
    );
}

const FIRST: u64 = 100;
const SECOND: u64 = 200;
const FIRST_ON_THE_WIRE: u64 = 9;
const SECOND_ON_THE_WIRE: u64 = 4;

/// Two types whose agreed order is the reverse of their local one.
fn crossed_catalog() -> ScriptReplicationCatalog {
    let entries = [FIRST, SECOND].map(|type_id| script_entry(type_id, true));
    let mut types = type_map(&entries);
    for (local, network) in [(FIRST, FIRST_ON_THE_WIRE), (SECOND, SECOND_ON_THE_WIRE)] {
        types
            .register_network_contract(ScriptTypeId::from_raw_unchecked(local), network)
            .unwrap();
    }
    discover_script_replication_catalog(&FieldMapResource::from_entries(entries.to_vec()), &types).unwrap()
}

fn key(entity: u64, script_type_id: u64) -> EcsIrScriptKey {
    EcsIrScriptKey::new(NetworkEntityId::new(entity).unwrap(), script_type_id).unwrap()
}

fn encoded_script(catalog: &ScriptReplicationCatalog, key: EcsIrScriptKey) -> Vec<u8> {
    let mut dynamic = DynamicScriptFields::default();
    let name = DynamicFieldValue::binary(string_payload("Acacia"));
    dynamic.set(key.script_type_id(), "Name".to_owned(), name);
    let snapshot = extract_script_snapshot(
        catalog,
        key.entity(),
        key.script_type_id(),
        Some(&[1, 0, 0, 0, 2, 0, 0, 0]),
        Some(&dynamic),
        None,
    )
    .unwrap();
    encode_script_snapshot(catalog, &snapshot).unwrap()
}

fn batch(removals: Vec<EcsIrScriptKey>, scripts: Vec<Vec<u8>>) -> EcsIrSnapshotBatch {
    EcsIrSnapshotBatch::new(NonZeroU64::MIN, Default::default(), vec![], vec![], removals, scripts).unwrap()
}

fn ack(key: EcsIrScriptKey) -> EcsIrInputAck {
    EcsIrInputAck::new(key, ConnectionId(3), InputSeq(key.script_type_id() as u32)).unwrap()
}

#[test]
fn a_batch_travels_in_the_agreed_order_and_is_read_in_the_local_one() {
    let catalog = crossed_catalog();
    let keys = [key(1, FIRST), key(1, SECOND), key(2, FIRST)];
    let [first, second, other] = keys.map(|key| encoded_script(&catalog, key));
    let local = batch(
        vec![key(5, FIRST), key(5, SECOND)],
        vec![first.clone(), second.clone(), other.clone()],
    )
    .with_input_acks(vec![ack(keys[0]), ack(keys[1])])
    .unwrap();

    let network = catalog.encode_network_batch(&local).unwrap();
    assert_eq!(network.scripts(), [second, first, other]);
    assert_eq!(
        network.removed_scripts(),
        [key(5, SECOND_ON_THE_WIRE), key(5, FIRST_ON_THE_WIRE)]
    );
    let acknowledged = network
        .input_acks()
        .iter()
        .map(|ack| (ack.key(), ack.sequence()))
        .collect::<Vec<_>>();
    assert_eq!(
        acknowledged,
        [
            (key(1, SECOND_ON_THE_WIRE), InputSeq(SECOND as u32)),
            (key(1, FIRST_ON_THE_WIRE), InputSeq(FIRST as u32)),
        ]
    );

    let (read, scripts) = catalog.decode_network_batch(&network).unwrap();
    assert_eq!(read.script_keys(), keys);
    assert_eq!(read.removed_scripts(), local.removed_scripts());
    assert_eq!(read.input_acks(), local.input_acks());
    let script_keys = scripts
        .iter()
        .map(|script| key(script.entity().value(), script.script_type_id()))
        .collect::<Vec<_>>();
    assert_eq!(script_keys, keys);
}

#[test]
fn a_batch_out_of_order_or_with_a_script_twice_is_refused_on_both_sides() {
    let catalog = crossed_catalog();
    let [first, second, other] =
        [key(1, FIRST), key(1, SECOND), key(2, FIRST)].map(|key| encoded_script(&catalog, key));
    let refused = |index| Some(ScriptReplicationError::NonCanonicalSnapshotOrder { index });

    let sent = |scripts: [&Vec<u8>; 3]| {
        let batch = batch(vec![], scripts.map(Clone::clone).to_vec());
        catalog.encode_network_batch(&batch).err()
    };
    assert_eq!(sent([&first, &second, &other]), None);
    assert_eq!(sent([&second, &first, &other]), refused(1));
    assert_eq!(sent([&first, &other, &other]), refused(2));

    let received = |scripts: [&Vec<u8>; 3]| {
        let batch = batch(vec![], scripts.map(Clone::clone).to_vec());
        catalog.decode_network_batch(&batch).err()
    };
    assert_eq!(received([&second, &first, &other]), None);
    assert_eq!(received([&first, &second, &other]), refused(1));
    assert_eq!(received([&second, &second, &other]), refused(1));
}

#[test]
fn an_acknowledgment_without_its_script_is_refused_on_both_sides() {
    let catalog = crossed_catalog();
    let script = encoded_script(&catalog, key(1, FIRST));
    let refused = Some(ScriptReplicationError::InvalidMetadata(
        EcsIrWireError::InvalidInputAck.to_string(),
    ));
    let acknowledged = |key| {
        batch(vec![], vec![script.clone()])
            .with_input_acks(vec![ack(key)])
            .unwrap()
    };
    assert_eq!(
        catalog.encode_network_batch(&acknowledged(key(1, SECOND))).err(),
        refused
    );
    assert_eq!(
        catalog
            .decode_network_batch(&acknowledged(key(2, FIRST_ON_THE_WIRE)))
            .err(),
        refused
    );
}

#[test]
fn a_batch_names_only_types_of_the_catalog() {
    let catalog = crossed_catalog();
    let unknown = Some(ScriptReplicationError::UnknownScriptSchema { script_type_id: 7 });
    let removal = batch(vec![key(1, 7)], vec![]);
    assert_eq!(catalog.encode_network_batch(&removal).err(), unknown);
    assert_eq!(catalog.decode_network_batch(&removal).err(), unknown);

    let past_the_schema = batch(vec![], vec![vec![1, 2]]);
    let refused = Some(ScriptReplicationError::UnknownScriptPosition { position: 2 });
    assert_eq!(catalog.encode_network_batch(&past_the_schema).err(), refused);
    assert_eq!(catalog.decode_network_batch(&past_the_schema).err(), refused);
}
