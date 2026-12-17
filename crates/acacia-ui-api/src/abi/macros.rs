//! Declaration macros for flat ABI shapes: records, fieldless enums, stable
//! IDs, and bit masks. Each macro emits the Rust declaration, its codec, and
//! the layout description the ABI manifest is generated from, so there is one
//! source for all three.

/// Declare a `#[repr(C)]` ABI record with ordered, concretely typed fields.
///
/// An optional `validate(this) { ... }` block runs after every field decodes
/// and may `return Err(..)` to reject a cross-field invariant.
#[macro_export]
macro_rules! abi_record {
    (
        $(#[$meta:meta])*
        pub struct $name:ident {
            $( $(#[$field_meta:meta])* pub $field:ident : $ty:ty ),+ $(,)?
        }
        $( validate($this:ident) $body:block )?
    ) => {
        $(#[$meta])*
        #[repr(C)]
        #[derive(Clone, Copy, Debug, PartialEq)]
        pub struct $name {
            $( $(#[$field_meta])* pub $field : $ty, )+
        }

        impl $crate::abi::AbiType for $name {
            const ABI_NAME: &'static str = ::core::stringify!($name);
            const ABI_SIZE: u32 = ::core::mem::size_of::<Self>() as u32;
            const ABI_ALIGN: u32 = ::core::mem::align_of::<Self>() as u32;

            fn abi_write(&self, out: &mut [u8]) {
                out[..<Self as $crate::abi::AbiType>::ABI_SIZE as usize].fill(0);
                $({
                    let offset = ::core::mem::offset_of!($name, $field);
                    let len = <$ty as $crate::abi::AbiType>::ABI_SIZE as usize;
                    $crate::abi::AbiType::abi_write(&self.$field, &mut out[offset..offset + len]);
                })+
            }

            fn abi_read(input: &[u8]) -> ::core::result::Result<Self, $crate::abi::AbiDecodeError> {
                $crate::abi::abi_require_len(
                    <Self as $crate::abi::AbiType>::ABI_NAME,
                    input,
                    <Self as $crate::abi::AbiType>::ABI_SIZE,
                )?;
                let value = Self {
                    $($field: {
                        let offset = ::core::mem::offset_of!($name, $field);
                        let len = <$ty as $crate::abi::AbiType>::ABI_SIZE as usize;
                        <$ty as $crate::abi::AbiType>::abi_read(&input[offset..offset + len])?
                    },)+
                };
                $({
                    let $this = &value;
                    $body
                })?
                ::core::result::Result::Ok(value)
            }
        }

        impl $crate::abi::AbiRecord for $name {
            const ABI_FIELDS: &'static [$crate::abi::AbiFieldDesc] = &[
                $($crate::abi::AbiFieldDesc {
                    name: ::core::stringify!($field),
                    ty: <$ty as $crate::abi::AbiType>::ABI_NAME,
                    element: <$ty as $crate::abi::AbiType>::ABI_ELEMENT,
                    constraint: <$ty as $crate::abi::AbiType>::ABI_CONSTRAINT,
                    offset: ::core::mem::offset_of!($name, $field) as u32,
                    size: <$ty as $crate::abi::AbiType>::ABI_SIZE,
                    align: <$ty as $crate::abi::AbiType>::ABI_ALIGN,
                },)+
            ];
        }
    };
}

/// Declare a fieldless ABI enum with explicit zero-based discriminants.
#[macro_export]
macro_rules! abi_enum {
    (
        $(#[$meta:meta])*
        pub enum $name:ident {
            $( $(#[$variant_meta:meta])* $variant:ident = $value:literal ),+ $(,)?
        }
    ) => {
        $(#[$meta])*
        #[repr(u32)]
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum $name {
            $( $(#[$variant_meta])* $variant = $value, )+
        }

        impl $name {
            /// Every variant, in schema order.
            pub const ALL: &'static [Self] = &[ $( Self::$variant, )+ ];

            #[doc(hidden)]
            pub const fn to_u32(self) -> u32 {
                self as u32
            }

            #[doc(hidden)]
            pub const fn from_u32(value: u32) -> ::core::option::Option<Self> {
                match value {
                    $( $value => ::core::option::Option::Some(Self::$variant), )+
                    _ => ::core::option::Option::None,
                }
            }
        }

        impl $crate::abi::AbiType for $name {
            const ABI_NAME: &'static str = ::core::stringify!($name);
            const ABI_SIZE: u32 = 4;
            const ABI_ALIGN: u32 = 4;

            fn abi_write(&self, out: &mut [u8]) {
                $crate::abi::AbiType::abi_write(&self.to_u32(), out);
            }

            fn abi_read(input: &[u8]) -> ::core::result::Result<Self, $crate::abi::AbiDecodeError> {
                let value = <u32 as $crate::abi::AbiType>::abi_read(input)?;
                Self::from_u32(value).ok_or($crate::abi::AbiDecodeError::UnknownDiscriminant {
                    enumeration: <Self as $crate::abi::AbiType>::ABI_NAME,
                    value,
                })
            }
        }

        impl $crate::abi::AbiEnum for $name {
            const ABI_REPR: &'static str = "u32";
            const ABI_VARIANTS: &'static [$crate::abi::AbiVariantDesc] = &[
                $($crate::abi::AbiVariantDesc {
                    name: ::core::stringify!($variant),
                    discriminant: $value,
                    payload: ::core::option::Option::None,
                    element: ::core::option::Option::None,
                },)+
            ];
        }
    };
}

/// Declare a stable identifier: a transparent newtype over one explicit
/// integer width.
#[macro_export]
macro_rules! abi_id {
    (
        $(#[$meta:meta])*
        pub struct $name:ident ( $repr:ty );
    ) => {
        $(#[$meta])*
        #[repr(transparent)]
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
        #[derive(::serde::Serialize, ::serde::Deserialize)]
        #[serde(transparent)]
        pub struct $name($repr);

        impl $name {
            /// The reserved empty identifier.
            pub const NONE: Self = Self(0);

            pub const fn new(value: $repr) -> Self {
                Self(value)
            }

            pub const fn value(self) -> $repr {
                self.0
            }

            pub const fn is_none(self) -> bool {
                self.0 == 0
            }
        }

        impl $crate::abi::AbiType for $name {
            const ABI_NAME: &'static str = ::core::stringify!($name);
            const ABI_SIZE: u32 = <$repr as $crate::abi::AbiType>::ABI_SIZE;
            const ABI_ALIGN: u32 = <$repr as $crate::abi::AbiType>::ABI_ALIGN;

            fn abi_write(&self, out: &mut [u8]) {
                $crate::abi::AbiType::abi_write(&self.0, out);
            }

            fn abi_read(input: &[u8]) -> ::core::result::Result<Self, $crate::abi::AbiDecodeError> {
                ::core::result::Result::Ok(Self(<$repr as $crate::abi::AbiType>::abi_read(input)?))
            }
        }

        impl $crate::abi::AbiId for $name {
            const ABI_REPR: &'static str = <$repr as $crate::abi::AbiType>::ABI_NAME;
        }
    };
}

/// Declare a bit mask over one explicit integer width. Unknown bits are
/// rejected on decode.
#[macro_export]
macro_rules! abi_mask {
    (
        $(#[$meta:meta])*
        pub struct $name:ident (u32) {
            $( $bit:ident = $value:literal ),+ $(,)?
        }
    ) => {
        $(#[$meta])*
        #[repr(transparent)]
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(u32);

        impl $name {
            pub const EMPTY: Self = Self(0);
            $( pub const $bit: Self = Self($value); )+

            /// Union of every defined bit.
            pub const ALL_BITS: u32 = 0 $( | $value )+;

            pub const fn from_bits(bits: u32) -> ::core::option::Option<Self> {
                if bits & !Self::ALL_BITS == 0 {
                    ::core::option::Option::Some(Self(bits))
                } else {
                    ::core::option::Option::None
                }
            }

            pub const fn bits(self) -> u32 {
                self.0
            }

            pub const fn contains(self, other: Self) -> bool {
                self.0 & other.0 == other.0
            }

            pub const fn with(self, other: Self) -> Self {
                Self(self.0 | other.0)
            }
        }

        impl $crate::abi::AbiType for $name {
            const ABI_NAME: &'static str = ::core::stringify!($name);
            const ABI_SIZE: u32 = 4;
            const ABI_ALIGN: u32 = 4;

            fn abi_write(&self, out: &mut [u8]) {
                $crate::abi::AbiType::abi_write(&self.0, out);
            }

            fn abi_read(input: &[u8]) -> ::core::result::Result<Self, $crate::abi::AbiDecodeError> {
                let bits = <u32 as $crate::abi::AbiType>::abi_read(input)?;
                Self::from_bits(bits).ok_or($crate::abi::AbiDecodeError::OutOfRange {
                    record: <Self as $crate::abi::AbiType>::ABI_NAME,
                    field: "bits",
                })
            }
        }

        impl $crate::abi::AbiMask for $name {
            const ABI_REPR: &'static str = "u32";
            const ABI_BITS: &'static [(&'static str, u32)] = &[
                $((::core::stringify!($bit), $value),)+
            ];
        }
    };
}
