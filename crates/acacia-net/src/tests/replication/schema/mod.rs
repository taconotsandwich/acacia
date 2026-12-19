use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Peer(u16);

fn rows() -> Vec<ScriptSchemaRow> {
    vec![
        ScriptSchemaRow::new(10, 100, 1_000),
        ScriptSchemaRow::new(20, 200, 2_000),
    ]
}

fn reference_digest() -> ReferenceSchemaDigest {
    ReferenceSchemaDigest::new(0x1234_5678_9abc_def0_1020_3040_5060_7080)
}

fn try_schema(rows: Vec<ScriptSchemaRow>) -> Result<ScriptReplicationSchema, SchemaHandshakeError> {
    ScriptReplicationSchema::try_new(rows, reference_digest())
}

#[test]
fn canonical_digest_is_stable_and_covers_every_identity() {
    let schema = try_schema(rows()).unwrap();
    assert_eq!(schema.digest(), try_schema(rows()).unwrap().digest());

    let mut changed = rows();
    changed[1].layout_id += 1;
    assert_ne!(schema.digest(), try_schema(changed).unwrap().digest());

    assert_ne!(
        schema.digest(),
        ScriptReplicationSchema::try_new(rows(), ReferenceSchemaDigest::new(17))
            .unwrap()
            .digest()
    );
}

#[test]
fn rows_must_be_strictly_sorted_unique_and_nonzero() {
    let mut unsorted = rows();
    unsorted.swap(0, 1);
    assert!(matches!(
        try_schema(unsorted),
        Err(SchemaHandshakeError::UnsortedRows { .. })
    ));

    let duplicate = vec![
        ScriptSchemaRow::new(10, 100, 1_000),
        ScriptSchemaRow::new(10, 200, 2_000),
    ];
    assert!(matches!(
        try_schema(duplicate),
        Err(SchemaHandshakeError::DuplicateScriptType { .. })
    ));

    assert!(matches!(
        try_schema(vec![ScriptSchemaRow::new(10, 0, 1_000)]),
        Err(SchemaHandshakeError::ZeroIdentity { field: "layout_id", .. })
    ));
}

#[test]
fn wire_rows_reject_an_over_limit_length_before_allocation() {
    let bytes = postcard::to_allocvec(&(MAX_SCRIPT_SCHEMA_ROWS + 1)).expect("encode oversized row count");
    assert_eq!(bytes, [0x81, 0x80, 0x01]);
    let error = crate::core::wire::decode::<ScriptSchemaRows>(&bytes).unwrap_err();
    assert_eq!(
        error.to_string(),
        format!("script schema row count exceeds {MAX_SCRIPT_SCHEMA_ROWS}")
    );
}

#[test]
fn the_maximum_schema_round_trips_in_its_original_wire_order() {
    let rows = (1..=MAX_SCRIPT_SCHEMA_ROWS)
        .map(|id| ScriptSchemaRow::new(id as u64, 1, 2))
        .collect();
    let schema = try_schema(rows).unwrap();
    let offer = ScriptSchemaOffer::new(SchemaGeneration::INITIAL, &schema);
    let bytes = postcard::to_allocvec(&(
        offer.generation,
        offer.digest,
        offer.reference_schema_digest,
        offer.rpc_schema_digest,
        &offer.rows,
    ))
    .unwrap();
    assert_eq!(crate::core::wire::encode(&offer).unwrap(), bytes);
    assert_eq!(crate::core::wire::decode::<ScriptSchemaOffer>(&bytes).unwrap(), offer);
}

#[test]
fn offer_deserialization_rejects_a_tampered_digest() {
    let schema = try_schema(rows()).unwrap();
    let offer = ScriptSchemaOffer::new(SchemaGeneration::INITIAL, &schema);
    let digest_offset = postcard::to_allocvec(&offer.generation()).unwrap().len();
    let mut bytes = crate::core::wire::encode(&offer).unwrap();
    bytes[digest_offset] ^= 1;
    assert!(crate::core::wire::decode::<ScriptSchemaOffer>(&bytes).is_err());
}

#[test]
fn offer_deserialization_rejects_a_tampered_reference_schema_digest() {
    let schema = try_schema(rows()).unwrap();
    let offer = ScriptSchemaOffer::new(SchemaGeneration::INITIAL, &schema);
    let reference_digest_offset = postcard::to_allocvec(&offer.generation()).unwrap().len()
        + postcard::to_allocvec(&offer.digest()).unwrap().len();
    let mut bytes = crate::core::wire::encode(&offer).unwrap();
    bytes[reference_digest_offset] ^= 1;
    assert!(crate::core::wire::decode::<ScriptSchemaOffer>(&bytes).is_err());
}

#[test]
fn peers_become_ready_only_after_an_exact_offer_accept_exchange() {
    let schema = try_schema(rows()).unwrap();
    let mut server = ScriptSchemaHandshake::new(schema.clone());
    let mut client = ScriptSchemaHandshake::new(schema);

    let offer = server.offer_for_peer(Peer(7)).unwrap();
    assert_eq!(server.readiness(Peer(7)), Some(PeerSchemaReadiness::AwaitingAcceptance));
    let acceptance = client.accept_offer(Peer(1), &offer).unwrap();
    server.complete_acceptance(Peer(7), acceptance).unwrap();

    assert!(server.is_ready(Peer(7)));
    assert!(client.is_ready(Peer(1)));
}

#[test]
fn mismatch_is_rejected_without_changing_peer_readiness() {
    let server_schema = try_schema(rows()).unwrap();
    let mut changed = rows();
    changed[1].network_schema_id += 1;
    let client_schema = try_schema(changed).unwrap();
    let mut server = ScriptSchemaHandshake::new(server_schema);
    let mut client = ScriptSchemaHandshake::new(client_schema);

    let offer = server.offer_for_peer(Peer(7)).unwrap();
    assert!(matches!(
        client.accept_offer(Peer(1), &offer),
        Err(SchemaHandshakeError::SchemaMismatch { .. })
    ));
    assert_eq!(client.readiness(Peer(1)), None);
}

#[test]
fn reference_schema_mismatch_is_rejected_with_identical_script_rows() {
    let server_schema = try_schema(rows()).unwrap();
    let client_schema = ScriptReplicationSchema::try_new(rows(), ReferenceSchemaDigest::new(91)).unwrap();
    let mut server = ScriptSchemaHandshake::new(server_schema);
    let mut client = ScriptSchemaHandshake::new(client_schema);

    let offer = server.offer_for_peer(Peer(7)).unwrap();
    assert!(matches!(
        client.accept_offer(Peer(1), &offer),
        Err(SchemaHandshakeError::SchemaMismatch { .. })
    ));
    assert_eq!(client.readiness(Peer(1)), None);
}

#[test]
fn reset_advances_generation_and_revokes_all_readiness() {
    let schema = try_schema(rows()).unwrap();
    let mut server = ScriptSchemaHandshake::new(schema.clone());
    let mut client = ScriptSchemaHandshake::new(schema.clone());
    let offer = server.offer_for_peer(Peer(7)).unwrap();
    let acceptance = client.accept_offer(Peer(1), &offer).unwrap();
    server.complete_acceptance(Peer(7), acceptance).unwrap();

    let generation = server.reset(schema).unwrap();
    assert_eq!(generation.value(), 2);
    assert_eq!(server.peer_count(), 0);
    assert!(!server.is_ready(Peer(7)));
}

#[test]
fn accept_rejects_stale_peer_generation() {
    let schema = try_schema(rows()).unwrap();
    let mut remote = ScriptSchemaHandshake::with_generation(schema.clone(), SchemaGeneration::new(5).unwrap());
    let mut local = ScriptSchemaHandshake::new(schema.clone());
    let current = remote.offer_for_peer(Peer(1)).unwrap();
    local.accept_offer(Peer(7), &current).unwrap();

    let stale = ScriptSchemaOffer::new(SchemaGeneration::new(4).unwrap(), &schema);
    assert!(matches!(
        local.accept_offer(Peer(7), &stale),
        Err(SchemaHandshakeError::StaleGeneration { .. })
    ));
    assert!(local.is_ready(Peer(7)));
}

#[test]
fn peer_tracking_is_bounded() {
    let schema = try_schema(Vec::new()).unwrap();
    let mut handshake = ScriptSchemaHandshake::new(schema);
    for peer in 0..MAX_SCHEMA_HANDSHAKE_PEERS {
        handshake.offer_for_peer(peer).unwrap();
    }

    assert_eq!(handshake.peer_count(), MAX_SCHEMA_HANDSHAKE_PEERS);
    assert_eq!(
        handshake.offer_for_peer(MAX_SCHEMA_HANDSHAKE_PEERS),
        Err(SchemaHandshakeError::PeerLimit)
    );
}
