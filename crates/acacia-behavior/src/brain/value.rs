//! The types a configuration field of a Rust task can have.

use acacia_core::{Asset, AssetRef};
use acacia_tree::TreeEnum;

use super::target::TaskTarget;
use crate::typed_task::{BehaviorTaskConfigReader, BehaviorTaskField};

/// A type `#[field]` can mark in a `#[behavior_task_type]` struct.
pub trait BehaviorTaskValue: Sized {
    /// Declares the field `name`, which reads as `self` when a node leaves it
    /// unset.
    fn field(&self, name: &str, required: bool) -> BehaviorTaskField;

    /// The value a node gives the field `name`, or its default.
    fn read(reader: &BehaviorTaskConfigReader<'_>, name: &str) -> Self;
}

macro_rules! task_value {
    ($($ty:ty, $kind:ident, $default:expr, $read:expr;)+) => {$(
        impl BehaviorTaskValue for $ty {
            fn field(&self, name: &str, required: bool) -> BehaviorTaskField {
                let default: fn(&$ty) -> _ = $default;
                BehaviorTaskField::$kind(name, required, default(self))
            }

            fn read(reader: &BehaviorTaskConfigReader<'_>, name: &str) -> Self {
                let read: fn(_) -> $ty = $read;
                read(reader.$kind(name))
            }
        }
    )+};
}

task_value! {
    bool, bool, |value| *value, |value| value;
    i32, int, |value| *value, |value| value;
    f32, float, |value| *value, |value| value;
    u32, identifier, |value| *value, |value| value;
    TaskTarget, identifier, |target| target.value(), TaskTarget::new;
}

impl BehaviorTaskValue for String {
    fn field(&self, name: &str, required: bool) -> BehaviorTaskField {
        BehaviorTaskField::string(name, required, Some(self))
    }

    fn read(reader: &BehaviorTaskConfigReader<'_>, name: &str) -> Self {
        reader.string(name).unwrap_or_default()
    }
}

impl BehaviorTaskValue for Option<String> {
    fn field(&self, name: &str, required: bool) -> BehaviorTaskField {
        BehaviorTaskField::string(name, required, self.as_deref())
    }

    fn read(reader: &BehaviorTaskConfigReader<'_>, name: &str) -> Self {
        reader.string(name)
    }
}

impl<T: Asset> BehaviorTaskValue for AssetRef<T> {
    fn field(&self, name: &str, required: bool) -> BehaviorTaskField {
        BehaviorTaskField::asset_ref::<T>(name, required)
    }

    fn read(reader: &BehaviorTaskConfigReader<'_>, name: &str) -> Self {
        reader.asset_ref(name)
    }
}

/// Declares the field `name`, which holds a member of the enum `T`.
pub fn choice_field<T: TreeEnum>(default: &T, name: &str, required: bool) -> BehaviorTaskField {
    let members: Vec<&str> = T::MEMBERS.iter().map(|(member, ..)| *member).collect();
    BehaviorTaskField::choice(name, required, &members, Some(default.name()))
}

/// The member of `T` a node gives the field `name`, or its default.
pub fn read_choice<T: TreeEnum>(reader: &BehaviorTaskConfigReader<'_>, name: &str) -> T {
    let chosen = reader.enum_name(name);
    T::MEMBERS
        .iter()
        .find_map(|(member, _, value)| (*member == chosen).then_some(*value))
        .expect("the binding checked the member against the field")
}
