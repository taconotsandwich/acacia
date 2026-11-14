//! A C# `EntityRef` names a local entity and travels as the network id of
//! that entity; [`EntityRef`] does the same. Serde has no room for the
//! replication mappings that turn one into the other, so RPC arguments are
//! encoded or decoded in two passes inside a scope on this thread: the first
//! meets the entities or ids the arguments hold, the caller maps them, and
//! the second hands the mapped values back in the order they were met.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::thread::LocalKey;

use acacia_core::Entity;
use acacia_script_rs::rpc::ScriptRpcInvocationError;
use serde::de::{self, DeserializeOwned};
use serde::{Deserialize, Deserializer, Serialize, Serializer, ser};

use super::{NetWire, OptionElement, VecElement, WireShape, text_types};
use crate::core::codec::{encode_bounded_into_str, take_bounded_str};
use crate::replication::NetworkEntityId;
use crate::rpc::ScriptRpcError;

/// A C# `EntityRef`: a local entity, or none. It is sent as the network id
/// the sender's mappings give the entity and received as the entity the
/// receiver's mappings give that id, so it encodes only as an RPC argument.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EntityRef(pub Option<Entity>);

text_types! { EntityRef = "entityref"; }

const OUTSIDE: &str = "an EntityRef is encoded and decoded only as an RPC argument";

impl EntityRef {
    /// The network id the entity travels as in the encode pass running on
    /// this thread.
    pub(crate) fn send(self) -> Result<Option<NetworkEntityId>, &'static str> {
        match self.0 {
            None => Ok(None),
            Some(entity) => meet(&SENDING, entity).ok_or(OUTSIDE),
        }
    }

    /// The entity a received network id names in the decode pass running on
    /// this thread.
    pub(crate) fn receive(id: Option<NetworkEntityId>) -> Result<Self, &'static str> {
        match id {
            None => Ok(Self(None)),
            Some(id) => meet(&RECEIVING, id).map(Self).ok_or(OUTSIDE),
        }
    }
}

impl Serialize for EntityRef {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let id = self.send().map_err(<S::Error as ser::Error>::custom)?;
        id.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for EntityRef {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let id = Option::<NetworkEntityId>::deserialize(deserializer)?;
        Self::receive(id).map_err(<D::Error as de::Error>::custom)
    }
}

/// Encodes RPC `arguments`, sending each entity an [`EntityRef`] names as
/// the network id `send` gives it.
pub fn encode_with_entities<T: Serialize>(
    arguments: &T,
    output: &mut Vec<u8>,
    send: impl FnMut(Entity) -> Result<Option<NetworkEntityId>, ScriptRpcError>,
) -> Result<(), ScriptRpcError> {
    let start = output.len();
    let encode = || {
        output.truncate(start);
        encode_bounded_into_str(arguments, output).map_err(|_| ScriptRpcError::Capacity)
    };
    twice(&SENDING, encode, send)?
}

/// Decodes RPC `arguments`, which must be read whole, receiving each network
/// id an [`EntityRef`] carries as the local entity `receive` gives it.
pub fn decode_with_entities<T: DeserializeOwned>(
    arguments: &[u8],
    receive: impl FnMut(NetworkEntityId) -> Result<Option<Entity>, ScriptRpcInvocationError>,
) -> Result<T, ScriptRpcInvocationError> {
    let decode = || {
        let mut cursor = arguments;
        take_bounded_str(&mut cursor)
            .ok()
            .filter(|_| cursor.is_empty())
            .ok_or(ScriptRpcInvocationError::InvalidArguments)
    };
    twice(&RECEIVING, decode, receive)?
}

/// One pass over RPC arguments.
struct Pass<K, V> {
    /// What the first pass meets, in order.
    met: Vec<K>,
    /// What the second pass hands back for each, in the same order.
    mapped: Option<VecDeque<V>>,
}

type Slot<K, V> = LocalKey<RefCell<Option<Pass<K, V>>>>;

thread_local! {
    static SENDING: RefCell<Option<Pass<Entity, Option<NetworkEntityId>>>> =
        const { RefCell::new(None) };
    static RECEIVING: RefCell<Option<Pass<NetworkEntityId, Option<Entity>>>> =
        const { RefCell::new(None) };
}

/// What `key` stands for in the current pass: none yet on the first, which
/// only records it; nothing at all outside a pass.
fn meet<K, V: Default>(slot: &'static Slot<K, V>, key: K) -> Option<V> {
    slot.with(|slot| {
        let mut slot = slot.borrow_mut();
        let pass = slot.as_mut()?;
        match &mut pass.mapped {
            None => {
                pass.met.push(key);
                Some(V::default())
            }
            Some(mapped) => mapped.pop_front(),
        }
    })
}

/// Runs `pass`, and when it met any keys, maps them and runs it again with
/// the mapped values; a value that names no entity needs one pass.
fn twice<K, V, R, E>(
    slot: &'static Slot<K, V>,
    mut pass: impl FnMut() -> R,
    map: impl FnMut(K) -> Result<V, E>,
) -> Result<R, E> {
    let (first, met) = within(slot, None, &mut pass);
    if met.is_empty() {
        return Ok(first);
    }
    let mapped = met.into_iter().map(map).collect::<Result<_, _>>()?;
    Ok(within(slot, Some(mapped), pass).0)
}

fn within<K, V, R>(
    slot: &'static Slot<K, V>,
    mapped: Option<VecDeque<V>>,
    pass: impl FnOnce() -> R,
) -> (R, Vec<K>) {
    /// Ends the pass even if it unwinds.
    struct End<K: 'static, V: 'static>(&'static Slot<K, V>);
    impl<K, V> Drop for End<K, V> {
        fn drop(&mut self) {
            self.0.with(|slot| slot.borrow_mut().take());
        }
    }
    slot.with(|slot| {
        *slot.borrow_mut() = Some(Pass {
            met: Vec::new(),
            mapped,
        })
    });
    let end = End(slot);
    let result = pass();
    let met = slot.with(|slot| slot.borrow_mut().take().map(|pass| pass.met));
    drop(end);
    (result, met.unwrap_or_default())
}
