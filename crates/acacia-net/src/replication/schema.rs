use std::collections::HashMap;
use std::fmt;
use std::hash::Hash;
use std::num::NonZeroU64;

use acacia_scripting_core::ReferenceSchemaDigest;
use serde::de::{Error as DeError, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use thiserror::Error;

use crate::{MessageTypeId, NetMessage};

pub const MAX_SCRIPT_SCHEMA_ROWS: usize = 16_384;
pub const MAX_SCHEMA_HANDSHAKE_PEERS: usize = 1_024;

const SCHEMA_DIGEST_DOMAIN: &[u8] = b"acacia.script-replication-schema\0v1";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(transparent)]
pub struct ScriptSchemaDigest(u128);

impl ScriptSchemaDigest {
    pub const fn get(self) -> u128 {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(transparent)]
pub struct SchemaGeneration(NonZeroU64);

impl SchemaGeneration {
    pub const INITIAL: Self = Self(NonZeroU64::MIN);

    pub const fn new(value: u64) -> Option<Self> {
        match NonZeroU64::new(value) {
            Some(value) => Some(Self(value)),
            None => None,
        }
    }

    pub const fn get(self) -> u64 {
        self.0.get()
    }

    fn next(self) -> Result<Self, SchemaHandshakeError> {
        self.get()
            .checked_add(1)
            .and_then(Self::new)
            .ok_or(SchemaHandshakeError::GenerationExhausted)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScriptSchemaRow {
    pub script_type_id: u64,
    pub layout_id: u64,
    pub network_schema_id: u64,
}

impl ScriptSchemaRow {
    pub const fn new(script_type_id: u64, layout_id: u64, network_schema_id: u64) -> Self {
        Self {
            script_type_id,
            layout_id,
            network_schema_id,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct ScriptSchemaRows(Vec<ScriptSchemaRow>);

impl ScriptSchemaRows {
    pub fn try_from_rows(rows: Vec<ScriptSchemaRow>) -> Result<Self, SchemaHandshakeError> {
        validate_rows(&rows)?;
        Ok(Self(rows))
    }

    pub fn as_slice(&self) -> &[ScriptSchemaRow] {
        &self.0
    }

    pub fn into_vec(self) -> Vec<ScriptSchemaRow> {
        self.0
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl<'de> Deserialize<'de> for ScriptSchemaRows {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        deserializer.deserialize_seq(ScriptSchemaRowsVisitor)
    }
}

struct ScriptSchemaRowsVisitor;

impl<'de> Visitor<'de> for ScriptSchemaRowsVisitor {
    type Value = ScriptSchemaRows;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "at most {MAX_SCRIPT_SCHEMA_ROWS} strictly sorted script schema rows"
        )
    }

    fn visit_seq<A>(self, mut sequence: A) -> Result<Self::Value, A::Error>
    where
        A: SeqAccess<'de>,
    {
        if sequence
            .size_hint()
            .is_some_and(|size| size > MAX_SCRIPT_SCHEMA_ROWS)
        {
            return Err(A::Error::custom(format_args!(
                "script schema row count exceeds {MAX_SCRIPT_SCHEMA_ROWS}"
            )));
        }

        let capacity = sequence
            .size_hint()
            .unwrap_or(0)
            .min(MAX_SCRIPT_SCHEMA_ROWS);
        let mut rows = Vec::with_capacity(capacity);
        while let Some(row) = sequence.next_element()? {
            if rows.len() == MAX_SCRIPT_SCHEMA_ROWS {
                return Err(A::Error::custom(format_args!(
                    "script schema row count exceeds {MAX_SCRIPT_SCHEMA_ROWS}"
                )));
            }
            rows.push(row);
        }

        ScriptSchemaRows::try_from_rows(rows).map_err(A::Error::custom)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptReplicationSchema {
    rows: ScriptSchemaRows,
    reference_schema_digest: ReferenceSchemaDigest,
    rpc_schema_digest: u128,
    digest: ScriptSchemaDigest,
}

impl ScriptReplicationSchema {
    pub fn try_new(
        rows: Vec<ScriptSchemaRow>,
        reference_schema_digest: ReferenceSchemaDigest,
    ) -> Result<Self, SchemaHandshakeError> {
        let rows = ScriptSchemaRows::try_from_rows(rows)?;
        let digest = digest_schema(reference_schema_digest, 0, rows.as_slice());
        Ok(Self {
            rows,
            reference_schema_digest,
            rpc_schema_digest: 0,
            digest,
        })
    }

    pub fn rows(&self) -> &[ScriptSchemaRow] {
        self.rows.as_slice()
    }

    pub(crate) fn set_rpc_schema_digest(&mut self, digest: u128) {
        self.rpc_schema_digest = digest;
        self.digest = digest_schema(self.reference_schema_digest, digest, self.rows.as_slice());
    }

    pub const fn digest(&self) -> ScriptSchemaDigest {
        self.digest
    }

    pub const fn reference_schema_digest(&self) -> ReferenceSchemaDigest {
        self.reference_schema_digest
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ScriptSchemaOffer {
    generation: SchemaGeneration,
    digest: ScriptSchemaDigest,
    reference_schema_digest: ReferenceSchemaDigest,
    rpc_schema_digest: u128,
    rows: ScriptSchemaRows,
}

impl ScriptSchemaOffer {
    pub fn new(generation: SchemaGeneration, schema: &ScriptReplicationSchema) -> Self {
        Self {
            generation,
            digest: schema.digest,
            reference_schema_digest: schema.reference_schema_digest,
            rpc_schema_digest: schema.rpc_schema_digest,
            rows: schema.rows.clone(),
        }
    }

    pub const fn generation(&self) -> SchemaGeneration {
        self.generation
    }

    pub const fn digest(&self) -> ScriptSchemaDigest {
        self.digest
    }

    pub const fn reference_schema_digest(&self) -> ReferenceSchemaDigest {
        self.reference_schema_digest
    }

    pub fn rows(&self) -> &[ScriptSchemaRow] {
        self.rows.as_slice()
    }
}

impl<'de> Deserialize<'de> for ScriptSchemaOffer {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        struct WireOffer {
            generation: SchemaGeneration,
            digest: ScriptSchemaDigest,
            reference_schema_digest: ReferenceSchemaDigest,
            rpc_schema_digest: u128,
            rows: ScriptSchemaRows,
        }

        let wire = WireOffer::deserialize(deserializer)?;
        let computed = digest_schema(
            wire.reference_schema_digest,
            wire.rpc_schema_digest,
            wire.rows.as_slice(),
        );
        if wire.digest != computed {
            return Err(D::Error::custom("script schema offer digest mismatch"));
        }
        Ok(Self {
            generation: wire.generation,
            digest: wire.digest,
            reference_schema_digest: wire.reference_schema_digest,
            rpc_schema_digest: wire.rpc_schema_digest,
            rows: wire.rows,
        })
    }
}

impl NetMessage for ScriptSchemaOffer {
    const COMPRESS: bool = false;

    fn type_id() -> MessageTypeId {
        MessageTypeId::from_path("acacia_net::replication::schema", "ScriptSchemaOffer")
    }

    fn type_name() -> &'static str {
        "ScriptSchemaOffer"
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScriptSchemaAccept {
    generation: SchemaGeneration,
    digest: ScriptSchemaDigest,
}

impl ScriptSchemaAccept {
    pub const fn new(generation: SchemaGeneration, digest: ScriptSchemaDigest) -> Self {
        Self { generation, digest }
    }

    pub const fn generation(self) -> SchemaGeneration {
        self.generation
    }

    pub const fn digest(self) -> ScriptSchemaDigest {
        self.digest
    }
}

impl NetMessage for ScriptSchemaAccept {
    const COMPRESS: bool = false;

    fn type_id() -> MessageTypeId {
        MessageTypeId::from_path("acacia_net::replication::schema", "ScriptSchemaAccept")
    }

    fn type_name() -> &'static str {
        "ScriptSchemaAccept"
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeerSchemaReadiness {
    AwaitingAcceptance,
    Ready,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PeerSchemaState {
    generation: SchemaGeneration,
    digest: ScriptSchemaDigest,
    readiness: PeerSchemaReadiness,
}

pub struct ScriptSchemaHandshake<Peer> {
    schema: ScriptReplicationSchema,
    generation: SchemaGeneration,
    peers: HashMap<Peer, PeerSchemaState>,
}

impl<Peer> ScriptSchemaHandshake<Peer>
where
    Peer: Copy + Eq + Hash,
{
    pub fn new(schema: ScriptReplicationSchema) -> Self {
        Self::with_generation(schema, SchemaGeneration::INITIAL)
    }

    pub fn with_generation(schema: ScriptReplicationSchema, generation: SchemaGeneration) -> Self {
        Self {
            schema,
            generation,
            peers: HashMap::new(),
        }
    }

    pub const fn generation(&self) -> SchemaGeneration {
        self.generation
    }

    pub const fn schema(&self) -> &ScriptReplicationSchema {
        &self.schema
    }

    pub fn offer_for_peer(
        &mut self,
        peer: Peer,
    ) -> Result<ScriptSchemaOffer, SchemaHandshakeError> {
        self.ensure_peer_capacity(peer)?;
        let state = self.peers.entry(peer).or_insert(PeerSchemaState {
            generation: self.generation,
            digest: self.schema.digest,
            readiness: PeerSchemaReadiness::AwaitingAcceptance,
        });
        if state.generation != self.generation || state.digest != self.schema.digest {
            return Err(SchemaHandshakeError::PeerStateMismatch);
        }
        Ok(ScriptSchemaOffer::new(self.generation, &self.schema))
    }

    pub fn accept_offer(
        &mut self,
        peer: Peer,
        offer: &ScriptSchemaOffer,
    ) -> Result<ScriptSchemaAccept, SchemaHandshakeError> {
        if let Some(previous) = self.peers.get(&peer) {
            if offer.generation.get() < previous.generation.get() {
                return Err(SchemaHandshakeError::StaleGeneration {
                    current: previous.generation,
                    received: offer.generation,
                });
            }
            if offer.generation == previous.generation && offer.digest != previous.digest {
                return Err(SchemaHandshakeError::GenerationReuse {
                    generation: offer.generation,
                });
            }
        }
        if offer.digest != self.schema.digest
            || offer.reference_schema_digest != self.schema.reference_schema_digest
            || offer.rows.as_slice() != self.schema.rows()
        {
            return Err(SchemaHandshakeError::SchemaMismatch {
                local: self.schema.digest,
                remote: offer.digest,
            });
        }

        self.ensure_peer_capacity(peer)?;
        self.peers.insert(
            peer,
            PeerSchemaState {
                generation: offer.generation,
                digest: offer.digest,
                readiness: PeerSchemaReadiness::Ready,
            },
        );
        Ok(ScriptSchemaAccept::new(offer.generation, offer.digest))
    }

    pub fn complete_acceptance(
        &mut self,
        peer: Peer,
        acceptance: ScriptSchemaAccept,
    ) -> Result<(), SchemaHandshakeError> {
        if acceptance.generation != self.generation {
            return Err(SchemaHandshakeError::UnexpectedGeneration {
                expected: self.generation,
                received: acceptance.generation,
            });
        }
        if acceptance.digest != self.schema.digest {
            return Err(SchemaHandshakeError::SchemaMismatch {
                local: self.schema.digest,
                remote: acceptance.digest,
            });
        }

        let state = self
            .peers
            .get_mut(&peer)
            .ok_or(SchemaHandshakeError::OfferRequired)?;
        if state.generation != acceptance.generation || state.digest != acceptance.digest {
            return Err(SchemaHandshakeError::PeerStateMismatch);
        }
        state.readiness = PeerSchemaReadiness::Ready;
        Ok(())
    }

    pub fn readiness(&self, peer: Peer) -> Option<PeerSchemaReadiness> {
        self.peers.get(&peer).map(|state| state.readiness)
    }

    pub fn is_ready(&self, peer: Peer) -> bool {
        self.readiness(peer) == Some(PeerSchemaReadiness::Ready)
    }

    pub fn remove_peer(&mut self, peer: Peer) -> bool {
        self.peers.remove(&peer).is_some()
    }

    pub fn reset(
        &mut self,
        schema: ScriptReplicationSchema,
    ) -> Result<SchemaGeneration, SchemaHandshakeError> {
        let generation = self.generation.next()?;
        self.schema = schema;
        self.generation = generation;
        self.peers.clear();
        Ok(generation)
    }

    pub fn peer_count(&self) -> usize {
        self.peers.len()
    }

    fn ensure_peer_capacity(&self, peer: Peer) -> Result<(), SchemaHandshakeError> {
        if !self.peers.contains_key(&peer) && self.peers.len() >= MAX_SCHEMA_HANDSHAKE_PEERS {
            return Err(SchemaHandshakeError::PeerLimit);
        }
        Ok(())
    }
}

#[derive(Debug, Error, Clone, Copy, PartialEq, Eq)]
pub enum SchemaHandshakeError {
    #[error("script schema row count {actual} exceeds {MAX_SCRIPT_SCHEMA_ROWS}")]
    RowLimit { actual: usize },
    #[error("script schema row {index} has a zero {field}")]
    ZeroIdentity { index: usize, field: &'static str },
    #[error("script schema type {script_type_id:#018x} appears more than once")]
    DuplicateScriptType { script_type_id: u64 },
    #[error("script schema rows are not strictly sorted at index {index}")]
    UnsortedRows { index: usize },
    #[error("script schema generation space is exhausted")]
    GenerationExhausted,
    #[error("script schema peer limit reached ({MAX_SCHEMA_HANDSHAKE_PEERS})")]
    PeerLimit,
    #[error("a schema offer must be issued before its acceptance")]
    OfferRequired,
    #[error("script schema peer state does not match the active offer")]
    PeerStateMismatch,
    #[error("script schema mismatch: local {local:?}, remote {remote:?}")]
    SchemaMismatch {
        local: ScriptSchemaDigest,
        remote: ScriptSchemaDigest,
    },
    #[error("unexpected schema generation: expected {expected:?}, received {received:?}")]
    UnexpectedGeneration {
        expected: SchemaGeneration,
        received: SchemaGeneration,
    },
    #[error("stale schema generation: current {current:?}, received {received:?}")]
    StaleGeneration {
        current: SchemaGeneration,
        received: SchemaGeneration,
    },
    #[error("schema generation {generation:?} was reused for a different digest")]
    GenerationReuse { generation: SchemaGeneration },
}

fn validate_rows(rows: &[ScriptSchemaRow]) -> Result<(), SchemaHandshakeError> {
    if rows.len() > MAX_SCRIPT_SCHEMA_ROWS {
        return Err(SchemaHandshakeError::RowLimit { actual: rows.len() });
    }

    for (index, row) in rows.iter().enumerate() {
        for (field, value) in [
            ("script_type_id", row.script_type_id),
            ("layout_id", row.layout_id),
            ("network_schema_id", row.network_schema_id),
        ] {
            if value == 0 {
                return Err(SchemaHandshakeError::ZeroIdentity { index, field });
            }
        }

        if let Some(previous) = index.checked_sub(1).and_then(|i| rows.get(i)) {
            if row.script_type_id == previous.script_type_id {
                return Err(SchemaHandshakeError::DuplicateScriptType {
                    script_type_id: row.script_type_id,
                });
            }
            if row.script_type_id < previous.script_type_id {
                return Err(SchemaHandshakeError::UnsortedRows { index });
            }
        }
    }
    Ok(())
}

fn digest_schema(
    reference_schema_digest: ReferenceSchemaDigest,
    rpc_schema_digest: u128,
    rows: &[ScriptSchemaRow],
) -> ScriptSchemaDigest {
    let mut hasher = xxhash_rust::xxh3::Xxh3::new();
    hasher.update(SCHEMA_DIGEST_DOMAIN);
    hasher.update(&reference_schema_digest.get().to_le_bytes());
    hasher.update(&rpc_schema_digest.to_le_bytes());
    hasher.update(&(rows.len() as u64).to_le_bytes());
    for row in rows {
        hasher.update(&row.script_type_id.to_le_bytes());
        hasher.update(&row.layout_id.to_le_bytes());
        hasher.update(&row.network_schema_id.to_le_bytes());
    }
    ScriptSchemaDigest(hasher.digest128())
}

#[cfg(test)]
#[path = "../tests/replication/schema/mod.rs"]
mod tests;
