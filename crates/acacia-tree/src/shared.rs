//! [`Shared`], the value a reference field holds: one object that many fields, elements and
//! entries point at, which a tree writes once and a read builds once.

use crate::codec::TreeCodec;
use crate::collections::TreeSetElement;
use crate::error::TreeError;
use crate::reader::{TreeReader, table_of};
use crate::references::{Resolution, TreeReference, implementation_of};
use crate::writer::{TreeWriter, identify, is_null, reference};
use acacia_binary::Value;
use core::cmp::Ordering;
use core::fmt;
use core::hash::{Hash, Hasher};
use std::sync::{Arc, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};

/// A shared reference object. A clone points at the same object; two values are equal when
/// they point at the same object. A cycle of `Shared` values is never freed.
pub struct Shared<T>(Arc<RwLock<T>>);

impl<T> Shared<T> {
    pub fn new(value: T) -> Self {
        Self(Arc::new(RwLock::new(value)))
    }

    /// Reads the object, waiting while it is being changed.
    pub fn borrow(&self) -> RwLockReadGuard<'_, T> {
        self.0.read().unwrap_or_else(PoisonError::into_inner)
    }

    /// Changes the object, waiting while it is being read or changed.
    pub fn borrow_mut(&self) -> RwLockWriteGuard<'_, T> {
        self.0.write().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether `self` and `other` point at the same object.
    pub fn ptr_eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    fn address(&self) -> usize {
        Arc::as_ptr(&self.0).addr()
    }
}

impl<T> Clone for Shared<T> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

impl<T: Default> Default for Shared<T> {
    fn default() -> Self {
        Self::new(T::default())
    }
}

impl<T> PartialEq for Shared<T> {
    fn eq(&self, other: &Self) -> bool {
        self.ptr_eq(other)
    }
}

impl<T> Eq for Shared<T> {}

impl<T> Hash for Shared<T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.address().hash(state);
    }
}

impl<T> PartialOrd for Shared<T> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// By address, which is stable while the object lives; a tree writes a set of references in
/// its own order.
impl<T> Ord for Shared<T> {
    fn cmp(&self, other: &Self) -> Ordering {
        self.address().cmp(&other.address())
    }
}

/// The address only: the object may be locked, or refer back to itself.
impl<T> fmt::Debug for Shared<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "Shared({:#x})", self.address())
    }
}

impl<T: TreeReference> TreeCodec for Shared<T> {
    const IS_REFERENCE: bool = true;

    /// The object's fields with `$id` and `$type` the first time this write meets it, and
    /// `{"$ref": id}` every later time.
    fn write(&mut self, writer: &mut TreeWriter) -> Result<Value, TreeError> {
        let address = self.address();
        if let Some(id) = writer.id_of(address) {
            return Ok(reference(id));
        }
        let id = writer.add_id(address);
        let mut value = self.borrow_mut();
        let type_name = T::IMPLEMENTATIONS
            .get(value.implementation())
            .map_or("", |implementation| implementation.name);
        let fields = value.write_fields(writer)?;
        Ok(identify(fields, id, type_name))
    }

    fn read_into<'a>(
        &mut self,
        reader: &mut TreeReader<'a>,
        value: &'a Value,
    ) -> Result<(), TreeError> {
        *self = Self::read_new(reader, value)?;
        Ok(())
    }

    fn read_new<'a>(reader: &mut TreeReader<'a>, value: &'a Value) -> Result<Self, TreeError> {
        read_shared(reader, value)?.ok_or_else(|| {
            TreeError::new("Expected an object, found none: only an Option reference may be empty.")
        })
    }

    fn read_nullable<'a>(
        reader: &mut TreeReader<'a>,
        value: &'a Value,
    ) -> Result<Option<Self>, TreeError> {
        if is_null(value) {
            Ok(None)
        } else {
            read_shared(reader, value)
        }
    }

    fn identity(&self) -> Option<usize> {
        Some(self.address())
    }
}

impl<T: TreeReference> TreeSetElement for Shared<T> {}

/// The object a reference table names, read the first time and shared after. `None` where a
/// Lenient read finds no object it can build.
fn read_shared<'a, T: TreeReference>(
    reader: &mut TreeReader<'a>,
    value: &'a Value,
) -> Result<Option<Shared<T>>, TreeError> {
    let mut table = table_of(value)?;
    if let Resolution::Resolved(found) = reader.try_resolve::<Shared<T>>(&mut table, T::CONTRACT)? {
        return Ok(found);
    }
    let name = reader.reference_type(table, T::IMPLEMENTATIONS)?;
    let Some((index, canonical)) = implementation_of(T::IMPLEMENTATIONS, name) else {
        return reader.unknown_type(name, T::CONTRACT);
    };
    let shared = Shared::new(T::create(index));
    let reserved = reader.register(table, shared.clone(), canonical)?;
    shared.borrow_mut().read_fields(reader, table, reserved)?;
    Ok(Some(shared))
}
