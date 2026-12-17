//! Declaration macros for the two compound ABI shapes: closed tagged unions
//! and the named `UIOption<T>` specializations. Both emit the wire record, an
//! ergonomic Rust view, the codec, and the layout description together.

/// Payload record name of one union variant, or `None` for an empty variant.
#[macro_export]
#[doc(hidden)]
macro_rules! abi_variant_payload_name {
    () => {
        ::core::option::Option::None
    };
    ($ty:ty) => {
        ::core::option::Option::Some(<$ty as $crate::abi::AbiType>::ABI_NAME)
    };
}

/// Element type of one union variant payload, when the payload is a list
/// reference.
#[macro_export]
#[doc(hidden)]
macro_rules! abi_variant_payload_element {
    () => {
        ::core::option::Option::None
    };
    ($ty:ty) => {
        <$ty as $crate::abi::AbiType>::ABI_ELEMENT
    };
}

/// Payload size of one union variant, in bytes.
#[macro_export]
#[doc(hidden)]
macro_rules! abi_variant_size {
    () => {
        0u32
    };
    ($ty:ty) => {
        <$ty as $crate::abi::AbiType>::ABI_SIZE
    };
}

/// Payload alignment of one union variant, in bytes.
#[macro_export]
#[doc(hidden)]
macro_rules! abi_variant_align {
    () => {
        1u32
    };
    ($ty:ty) => {
        <$ty as $crate::abi::AbiType>::ABI_ALIGN
    };
}

/// Encode one union variant payload into the zeroed payload block.
#[macro_export]
#[doc(hidden)]
macro_rules! abi_variant_write {
    ($out:expr) => {{
        let _ = $out;
    }};
    ($out:expr, $value:expr, $ty:ty) => {{
        <$ty as $crate::abi::AbiType>::abi_write(&$value, $out);
    }};
}

/// Declare a closed tagged union: an explicit discriminant enum, a Rust view
/// enum carrying the payloads, and a `#[repr(C)]` wire record holding the
/// discriminant beside a fixed payload block.
///
/// The declared payload block must be exactly large enough for the widest
/// variant and carry the widest variant's alignment; both are checked at
/// compile time.
#[macro_export]
macro_rules! abi_union {
    (
        $(#[$meta:meta])*
        pub struct $name:ident {
            $(#[$kind_meta:meta])*
            kind: $kind:ident,
            $(#[$data_meta:meta])*
            data: $data:ident,
            payload: $storage:ty,
            variants {
                $(
                    $(#[$variant_meta:meta])*
                    $variant:ident = $value:literal
                    $( ( $binder:ident : $payload:ty ) )?
                ),+ $(,)?
            }
        }
    ) => {
        $crate::abi_enum! {
            $(#[$kind_meta])*
            pub enum $kind {
                $( $(#[$variant_meta])* $variant = $value, )+
            }
        }

        $(#[$data_meta])*
        #[derive(Clone, Copy, Debug, PartialEq)]
        pub enum $data {
            $( $(#[$variant_meta])* $variant $( ( $payload ) )?, )+
        }

        impl $data {
            /// Discriminant this payload belongs to.
            pub const fn kind(&self) -> $kind {
                match self {
                    $( Self::$variant $( ( $binder ) )? => {
                        $( let _ = $binder; )?
                        $kind::$variant
                    } )+
                }
            }
        }

        $(#[$meta])*
        #[repr(C)]
        #[derive(Clone, Copy, Debug, PartialEq)]
        pub struct $name {
            kind: $kind,
            payload: $storage,
        }

        const _: () = {
            const MAX_SIZE: u32 =
                $crate::abi::abi_max(&[ $( $crate::abi_variant_size!($( $payload )?) ),+ ]);
            const MAX_ALIGN: u32 =
                $crate::abi::abi_max_align(&[ $( $crate::abi_variant_align!($( $payload )?) ),+ ]);
            assert!(
                ::core::mem::size_of::<$storage>() as u32 == $crate::abi::abi_align_up(MAX_SIZE, MAX_ALIGN),
                "union payload block is not sized for its widest variant",
            );
            assert!(
                ::core::mem::align_of::<$storage>() as u32 == MAX_ALIGN,
                "union payload block does not carry its widest variant's alignment",
            );
        };

        impl $name {
            /// Byte length of the payload block.
            #[doc(hidden)]
            pub const PAYLOAD_LEN: usize = ::core::mem::size_of::<$storage>();

            /// Encode one payload into the wire record.
            pub fn new(data: $data) -> Self {
                let mut payload = <$storage as $crate::abi::AbiPayloadBytes>::zeroed();
                let kind = data.kind();
                match data {
                    $( $data::$variant $( ( $binder ) )? => {
                        $crate::abi_variant_write!(
                            $crate::abi::AbiPayloadBytes::bytes_mut(&mut payload)
                            $( , $binder, $payload )?
                        );
                    } )+
                }
                Self { kind, payload }
            }

            /// Active discriminant.
            pub const fn kind(&self) -> $kind {
                self.kind
            }

            /// Raw payload bytes, including the zeroed tail.
            #[doc(hidden)]
            pub fn payload_bytes(&self) -> &[u8] {
                $crate::abi::AbiPayloadBytes::bytes(&self.payload)
            }

            /// Payload byte length the active discriminant actually uses.
            #[doc(hidden)]
            pub const fn active_payload_len(&self) -> usize {
                match self.kind {
                    $( $kind::$variant => $crate::abi_variant_size!($( $payload )?) as usize, )+
                }
            }

            /// Decode the payload behind the active discriminant.
            pub fn data(&self) -> ::core::result::Result<$data, $crate::abi::AbiDecodeError> {
                let bytes = self.payload_bytes();
                ::core::result::Result::Ok(match self.kind {
                    $( $kind::$variant => $data::$variant $((
                        <$payload as $crate::abi::AbiType>::abi_read(bytes)?
                    ))?, )+
                })
            }
        }

        impl $crate::abi::AbiType for $name {
            const ABI_NAME: &'static str = ::core::stringify!($name);
            const ABI_SIZE: u32 = ::core::mem::size_of::<Self>() as u32;
            const ABI_ALIGN: u32 = ::core::mem::align_of::<Self>() as u32;

            fn abi_write(&self, out: &mut [u8]) {
                out[..<Self as $crate::abi::AbiType>::ABI_SIZE as usize].fill(0);
                let kind_offset = ::core::mem::offset_of!($name, kind);
                $crate::abi::AbiType::abi_write(&self.kind, &mut out[kind_offset..kind_offset + 4]);
                let payload_offset = ::core::mem::offset_of!($name, payload);
                out[payload_offset..payload_offset + Self::PAYLOAD_LEN]
                    .copy_from_slice(self.payload_bytes());
            }

            fn abi_read(input: &[u8]) -> ::core::result::Result<Self, $crate::abi::AbiDecodeError> {
                $crate::abi::abi_require_len(
                    <Self as $crate::abi::AbiType>::ABI_NAME,
                    input,
                    <Self as $crate::abi::AbiType>::ABI_SIZE,
                )?;
                let kind_offset = ::core::mem::offset_of!($name, kind);
                let kind = <$kind as $crate::abi::AbiType>::abi_read(&input[kind_offset..])?;
                let payload_offset = ::core::mem::offset_of!($name, payload);
                let mut payload = <$storage as $crate::abi::AbiPayloadBytes>::zeroed();
                $crate::abi::AbiPayloadBytes::bytes_mut(&mut payload)
                    .copy_from_slice(&input[payload_offset..payload_offset + Self::PAYLOAD_LEN]);
                let value = Self { kind, payload };
                let used = value.active_payload_len();
                if value.payload_bytes()[used..].iter().any(|byte| *byte != 0) {
                    return ::core::result::Result::Err($crate::abi::AbiDecodeError::ReservedNotZero {
                        record: <Self as $crate::abi::AbiType>::ABI_NAME,
                        field: "payload",
                    });
                }
                value.data()?;
                ::core::result::Result::Ok(value)
            }
        }

        impl $crate::abi::AbiUnion for $name {
            const ABI_DISCRIMINANT: &'static str = <$kind as $crate::abi::AbiType>::ABI_NAME;
            const ABI_PAYLOAD_OFFSET: u32 = ::core::mem::offset_of!($name, payload) as u32;
            const ABI_PAYLOAD_SIZE: u32 = ::core::mem::size_of::<$storage>() as u32;
            const ABI_VARIANTS: &'static [$crate::abi::AbiVariantDesc] = &[
                $($crate::abi::AbiVariantDesc {
                    name: ::core::stringify!($variant),
                    discriminant: $value,
                    payload: $crate::abi_variant_payload_name!($( $payload )?),
                    element: $crate::abi_variant_payload_element!($( $payload )?),
                },)+
            ];
        }
    };
}

/// Declare one named `UIOption<T>` specialization. An absent option carries a
/// zero `present` flag and zeroed value bytes, and decoding rejects anything
/// else.
#[macro_export]
macro_rules! abi_option {
    (
        $(#[$meta:meta])*
        pub struct $name:ident ( $ty:ty );
    ) => {
        $crate::abi_record! {
            $(#[$meta])*
            pub struct $name {
                /// One when a value is present, zero otherwise.
                pub present: $crate::abi::UIBool,
                /// Reserved; always zero.
                pub reserved: $crate::abi::UIReserved32,
                /// The value. Every byte is zero when the option is absent.
                pub value: $ty,
            }
            validate(this) {
                if !this.present.get() && !$crate::abi::abi_is_zeroed(&this.value) {
                    return ::core::result::Result::Err(
                        $crate::abi::AbiDecodeError::ReservedNotZero {
                            record: <$name as $crate::abi::AbiType>::ABI_NAME,
                            field: "value",
                        },
                    );
                }
            }
        }

        const _: () = {
            assert!(
                <$ty as $crate::abi::AbiType>::ABI_SIZE as usize
                    <= $crate::abi::ABI_OPTION_VALUE_LIMIT,
                "option value is wider than the shared zero-check buffer",
            );
        };

        impl $name {
            /// A present option carrying `value`.
            pub fn some(value: $ty) -> Self {
                Self {
                    present: $crate::abi::UIBool::TRUE,
                    reserved: $crate::abi::UIReserved32::ZERO,
                    value,
                }
            }

            /// The absent option, whose value bytes are all zero.
            pub fn none() -> Self {
                let zeroed = [0u8; $crate::abi::ABI_OPTION_RECORD_LIMIT];
                let size = <Self as $crate::abi::AbiType>::ABI_SIZE as usize;
                <Self as $crate::abi::AbiType>::abi_read(&zeroed[..size])
                    .expect("an absent option decodes from zeroed bytes")
            }

            /// Whether a value is present.
            pub const fn is_present(self) -> bool {
                self.present.get()
            }

            /// The value, when present.
            pub fn get(self) -> ::core::option::Option<$ty> {
                if self.present.get() {
                    ::core::option::Option::Some(self.value)
                } else {
                    ::core::option::Option::None
                }
            }
        }

        impl ::core::convert::From<::core::option::Option<$ty>> for $name {
            fn from(value: ::core::option::Option<$ty>) -> Self {
                match value {
                    ::core::option::Option::Some(value) => Self::some(value),
                    ::core::option::Option::None => Self::none(),
                }
            }
        }
    };
}
