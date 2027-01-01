//! The stored form every vector, quaternion and matrix shares: its
//! components in memory order, as one tuple.

/// Implements `Serialize` and `Deserialize` for a type with `from_array` and
/// `to_array` over `$count` components of `$component`.
macro_rules! tuple_serde {
    ($ty:ident, $component:ty, $count:literal) => {
        impl serde::Serialize for $ty {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                use serde::ser::SerializeTupleStruct;

                let mut tuple = serializer.serialize_tuple_struct(stringify!($ty), $count)?;
                for component in &self.to_array() {
                    tuple.serialize_field(component)?;
                }
                tuple.end()
            }
        }

        impl<'de> serde::Deserialize<'de> for $ty {
            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                struct Components;

                impl<'de> serde::de::Visitor<'de> for Components {
                    type Value = $ty;

                    fn expecting(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
                        formatter.write_str(concat!(
                            "a sequence of ",
                            $count,
                            " ",
                            stringify!($component),
                            " values"
                        ))
                    }

                    fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut items: A) -> Result<$ty, A::Error> {
                        let mut components = [<$component>::default(); $count];
                        for (index, component) in components.iter_mut().enumerate() {
                            *component = items
                                .next_element()?
                                .ok_or_else(|| serde::de::Error::invalid_length(index, &self))?;
                        }
                        Ok($ty::from_array(components))
                    }
                }

                deserializer.deserialize_tuple_struct(stringify!($ty), $count, Components)
            }
        }
    };
}

pub(crate) use tuple_serde;
