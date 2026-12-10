//! How a row becomes a descriptor.
//!
//! A row states each fact about a longhand once, in the shortest form that
//! says it, and these macros are what turn that shorthand into the fields of
//! a [`super::UiPropertyDescriptor`]. They are here rather than beside the
//! table so the table file holds rows and nothing else, and they are declared
//! before it so every group can use them.

/// A grammar that accepts a closed keyword set, listed once: the same list is
/// what the parser matches, what the editor offers, and what the manifest
/// publishes.
macro_rules! keywords {
    ($wrap:path { $($css:literal => $value:expr),+ $(,)? }) => {
        $crate::property::registry::UiGrammar {
            parse: |input| {
                let ident = input.expect_ident().map_err(|_| ())?;
                $(
                    if ident.eq_ignore_ascii_case($css) {
                        return Ok($wrap($value));
                    }
                )+
                Err(())
            },
            keywords: &[$($css),+],
            from_value: |value| {
                $(
                    if value.is_keyword($css) {
                        return Some($wrap($value));
                    }
                )+
                None
            },
            to_value: |declaration| {
                $(
                    if *declaration == $wrap($value) {
                        return Some($crate::property::to_value::keyword($css));
                    }
                )+
                None
            },
            write_value: |_, _| $crate::property::from_value::WrittenInPlace::Rebuild,
        }
    };
    ({ $($css:literal => $value:expr),+ $(,)? }) => {
        $crate::property::registry::UiGrammar {
            parse: |input| {
                let ident = input.expect_ident().map_err(|_| ())?;
                $(
                    if ident.eq_ignore_ascii_case($css) {
                        return Ok($value);
                    }
                )+
                Err(())
            },
            keywords: &[$($css),+],
            from_value: |value| {
                $(
                    if value.is_keyword($css) {
                        return Some($value);
                    }
                )+
                None
            },
            to_value: |declaration| {
                $(
                    if *declaration == $value {
                        return Some($crate::property::to_value::keyword($css));
                    }
                )+
                None
            },
            write_value: |_, _| $crate::property::from_value::WrittenInPlace::Rebuild,
        }
    };
}

/// A grammar parsed by `$parse`, whose result becomes `$wrap`'s declaration.
///
/// The `values` form states the closed set of authored spellings the grammar
/// accepts where that set is not one identifier per value (`row dense`). The
/// list is published exactly like a [`keywords!`] one, so such a property still
/// edits as a choice instead of free text.
macro_rules! grammar {
    ($parse:path => $wrap:path) => {
        $crate::property::registry::UiGrammar {
            parse: |input| $parse(input).map($wrap),
            keywords: &[],
            from_value: |value| {
                Some($wrap(
                    $crate::property::from_value::FromStyleValue::from_typed_value(value)?,
                ))
            },
            to_value: |declaration| match declaration {
                $wrap(value) => $crate::property::to_value::ToStyleValue::to_typed_value(value),
                _ => None,
            },
            write_value: |declaration, value| match declaration {
                $wrap(payload) => $crate::property::from_value::FromStyleValue::write_typed_value(payload, value),
                _ => $crate::property::from_value::WrittenInPlace::Rebuild,
            },
        }
    };
    ($parse:path => $wrap:path, values [$($css:literal),+ $(,)?]) => {
        $crate::property::registry::UiGrammar {
            parse: |input| $parse(input).map($wrap),
            keywords: &[$($css),+],
            from_value: |value| {
                Some($wrap(
                    $crate::property::from_value::FromStyleValue::from_typed_value(value)?,
                ))
            },
            to_value: |declaration| match declaration {
                $wrap(value) => $crate::property::to_value::ToStyleValue::to_typed_value(value),
                _ => None,
            },
            write_value: |declaration, value| match declaration {
                $wrap(payload) => $crate::property::from_value::FromStyleValue::write_typed_value(payload, value),
                _ => $crate::property::from_value::WrittenInPlace::Rebuild,
            },
        }
    };
}

/// A grammar whose declaration stores a pixel count rather than a length.
///
/// The row still takes a length, because that is what an author writes; this
/// states that only `px` is one the declaration can hold, and the least value
/// the row's own parser accepts, so a typed write is refused exactly where the
/// authored one is.
macro_rules! pixels {
    ($parse:path => $wrap:path, at least $least:expr) => {
        $crate::property::registry::UiGrammar {
            parse: |input| $parse(input).map($wrap),
            keywords: &[],
            from_value: |value| value.pixels().filter(|px| *px >= $least).map($wrap),
            to_value: |declaration| match declaration {
                $wrap(px) => Some($crate::property::from_value::TypedValue::Length(
                    ::acacia_ui_api::UiLengthPercentage::px(*px),
                )),
                _ => None,
            },
            write_value: |_, _| $crate::property::from_value::WrittenInPlace::Rebuild,
        }
    };
}

/// A grammar whose declaration stores a finite non-negative gain number.
macro_rules! non_negative_number {
    ($parse:path => $wrap:path) => {
        $crate::property::registry::UiGrammar {
            parse: |input| $parse(input).map($wrap),
            keywords: &[],
            from_value: |value| {
                <f32 as $crate::property::from_value::FromStyleValue>::from_typed_value(value)
                    .filter(|number| number.is_finite() && *number >= 0.0)
                    .map($wrap)
            },
            to_value: |declaration| match declaration {
                $wrap(number) => Some($crate::property::from_value::TypedValue::Number(f64::from(*number))),
                _ => None,
            },
            write_value: |_, _| $crate::property::from_value::WrittenInPlace::Rebuild,
        }
    };
}

/// The write half of a row: assign the declaration's payload to its field,
/// unless the row states how to write it.
macro_rules! apply_fn {
    ([$variant:ident, $($field:ident).+]) => {
        |style, declaration| {
            if let $crate::property::CssProperty::$variant(value) = declaration {
                ::core::clone::Clone::clone_from(&mut style.$($field).+, value);
            }
        }
    };
    ([$variant:ident, $($field:ident).+] $custom:expr) => {
        $custom
    };
}

/// The assigning half of a row: write the declaration's payload over the
/// field's own storage and say whether the field changed. A row that states
/// how it is written has none, and is compared through its read instead.
macro_rules! assign_fn {
    ([$variant:ident, $($field:ident).+]) => {
        Some(
            (|style: &mut $crate::computed::ComputedStyle, declaration: &$crate::property::CssProperty| {
                match declaration {
                    $crate::property::CssProperty::$variant(value) if style.$($field).+ != *value => {
                        ::core::clone::Clone::clone_from(&mut style.$($field).+, value);
                        true
                    }
                    _ => false,
                }
            }) as fn(&mut $crate::computed::ComputedStyle, &$crate::property::CssProperty) -> bool,
        )
    };
    ([$variant:ident, $($field:ident).+] $custom:expr) => {
        None
    };
}

/// The change half of a row: compare the field the row names, unless the row
/// states how to compare it.
macro_rules! changed_fn {
    ([$($field:ident).+]) => {
        |old: &$crate::computed::ComputedStyle, new: &$crate::computed::ComputedStyle| {
            old.$($field).+ != new.$($field).+
        }
    };
    ([$($field:ident).+] $custom:expr) => {
        $custom
    };
}

/// The read half of a row: the declaration that would write the field's
/// current value. A row that states how it is written has to state how it is
/// read too, or it is not read at all.
macro_rules! read_fn {
    ([$variant:ident, $($field:ident).+] [$($apply:expr)?] $read:expr) => {
        Some($read as fn(&$crate::computed::ComputedStyle) -> $crate::property::CssProperty)
    };
    ([$variant:ident, $($field:ident).+] []) => {
        Some(
            (|style: &$crate::computed::ComputedStyle| {
                $crate::property::CssProperty::$variant(::core::clone::Clone::clone(
                    &style.$($field).+,
                ))
            }) as fn(&$crate::computed::ComputedStyle) -> $crate::property::CssProperty,
        )
    };
    ([$variant:ident, $($field:ident).+] [$apply:expr]) => {
        None
    };
}

/// The inheritance half of a row: absent unless the row says `inherit yes`.
macro_rules! inherit_fn {
    ([$($field:ident).+]) => {
        None
    };
    ([$($field:ident).+] yes) => {
        Some(
            (|child: &mut $crate::computed::ComputedStyle,
              parent: &$crate::computed::ComputedStyle| {
                child.$($field).+ = ::core::clone::Clone::clone(&parent.$($field).+);
            }) as fn(&mut $crate::computed::ComputedStyle, &$crate::computed::ComputedStyle),
        )
    };
}

/// The interpolation half of a row: absent unless the row names an
/// interpolation kind, in which case the row's own field is what moves.
macro_rules! animation_fn {
    ([$($field:ident).+]) => {
        None
    };
    ([$($field:ident).+] $kind:ident $custom:expr) => {
        Some({
            let (read, write): (
                fn(&$crate::computed::ComputedStyle) -> Option<::acacia_value::Value>,
                fn(&mut $crate::computed::ComputedStyle, &::acacia_value::Value),
            ) = $custom;
            $crate::property::registry::UiAnimation {
                kind: $crate::property::registry::UiInterpolation::$kind,
                read,
                write,
            }
        })
    };
    ([$($field:ident).+] $kind:ident) => {
        Some($crate::property::registry::UiAnimation {
            kind: $crate::property::registry::UiInterpolation::$kind,
            read: |style: &$crate::computed::ComputedStyle| {
                $crate::animation::Animatable::to_animatable(&style.$($field).+)
            },
            write: |style: &mut $crate::computed::ComputedStyle, value| {
                style.$($field).+ =
                    $crate::animation::Animatable::with_animatable(&style.$($field).+, value);
            },
        })
    };
}

/// The canonical longhand table.
///
/// One row per longhand, one longhand per row: the row is the only place its
/// identifier, grammar, initial value, inheritance, damage, interpolation, and
/// editor control are written down. A row reads
///
/// ```text
/// <id>, "<css name>", <CssProperty variant> -> <ComputedStyle field>,
///     grammar <grammar>,
///     initial "<initial value>",
///     [inherit yes,] [animate <kind>,] [apply <fn>,] [changed <fn>,] [read <fn>,]
///     kinds [<UiPropertyValueKind>...], editor <control>, damage <flags>;
/// ```
///
/// The field the row names is what inheritance copies, what interpolation
/// moves, what a declaration writes, what a restyle compares, and what a read
/// answers; a row states `apply`, `changed` or `read` only where the value is
/// not one plain field.
///
/// The rows themselves live one module per reserved identifier range, so this
/// is invoked with the list of those groups rather than with the rows:
///
/// ```text
/// properties! { [rows_flex, rows_grid, ...] }
/// ```
///
/// Each group is a macro of the shape
///
/// ```text
/// macro_rules! rows_flex {
///     ($cb:ident [$($rest:ident),*] $($rows:tt)*) => {
///         $cb! { [$($rest),*] $($rows)* <its own rows> }
///     };
/// }
/// ```
///
/// so the groups are asked for their rows one after another, each appending to
/// what the ones before it gathered. Only when the list runs out are the rows
/// expanded, as one array and one match: splitting the rows across files
/// therefore costs neither the identifier order nor the compile-time
/// exhaustiveness of `CssProperty::id`.
macro_rules! properties {
    // Hand the rows gathered so far to the next group, which appends its own.
    ([$head:ident $(, $tail:ident)* $(,)?] $($rows:tt)*) => {
        $head! { properties [$($tail),*] $($rows)* }
    };

    // Every group has spoken: expand what they gathered.
    ([] $($rows:tt)*) => {
        properties! { @table $($rows)* }
    };

    (@table $(
        $id:literal, $css:literal, $variant:ident -> $($field:ident).+,
            grammar $grammar:expr,
            initial $initial:literal,
            $(inherit $inherit:tt,)?
            $(animate $animate:ident $(with $anim_custom:expr)?,)?
            $(apply $apply:expr,)?
            $(changed $changed:expr,)?
            $(read $read:expr,)?
            kinds [ $($kind:ident),* ],
            editor $editor:expr,
            damage $($damage:ident)|+ ;
    )*) => {
        /// Every canonical longhand, ordered by identifier.
        pub(crate) static DESCRIPTORS: &[UiPropertyDescriptor] = &[
            $(UiPropertyDescriptor {
                id: ::acacia_ui_api::UiPropertyId::new($id),
                name: $css,
                grammar: $grammar,
                initial: $initial,
                kinds: &[$(::acacia_ui_api::UiPropertyValueKind::$kind),*],
                editor: $editor,
                damage: $crate::property::registry::UiDamage::from_bits_truncate(
                    $($crate::property::registry::UiDamage::$damage.bits())|+
                ),
                inherit: inherit_fn!([$($field).+] $($inherit)?),
                animation: animation_fn!([$($field).+] $($animate $($anim_custom)?)?),
                apply: apply_fn!([$variant, $($field).+] $($apply)?),
                assign: assign_fn!([$variant, $($field).+] $($apply)?),
                changed: changed_fn!([$($field).+] $($changed)?),
                read: read_fn!([$variant, $($field).+] [$($apply)?] $($read)?),
            },)*
        ];

        impl $crate::property::CssProperty {
            /// The stable identifier of this longhand.
            ///
            /// Every parsed declaration is a longhand, so every declaration
            /// has an identifier.
            pub fn id(&self) -> ::acacia_ui_api::UiPropertyId {
                match self {
                    $(Self::$variant { .. } => ::acacia_ui_api::UiPropertyId::new($id),)*
                }
            }
        }

        // A stored declaration is its property identifier followed by that
        // property's payload. The identifier is the row's own number, so the
        // bytes of a declaration do not move when a longhand is added, and
        // bytes naming an identifier no row carries are refused.
        impl ::serde::Serialize for $crate::property::CssProperty {
            fn serialize<S: ::serde::Serializer>(
                &self,
                serializer: S,
            ) -> ::core::result::Result<S::Ok, S::Error> {
                use ::serde::ser::SerializeTuple;
                let mut pair = serializer.serialize_tuple(2)?;
                pair.serialize_element(&self.id().get())?;
                match self {
                    $(Self::$variant(value) => pair.serialize_element(value)?,)*
                }
                pair.end()
            }
        }

        impl<'de> ::serde::Deserialize<'de> for $crate::property::CssProperty {
            fn deserialize<D: ::serde::Deserializer<'de>>(
                deserializer: D,
            ) -> ::core::result::Result<Self, D::Error> {
                struct Pair;

                impl<'de> ::serde::de::Visitor<'de> for Pair {
                    type Value = $crate::property::CssProperty;

                    fn expecting(
                        &self,
                        formatter: &mut ::core::fmt::Formatter<'_>,
                    ) -> ::core::fmt::Result {
                        formatter.write_str("a property identifier and that property's value")
                    }

                    fn visit_seq<A: ::serde::de::SeqAccess<'de>>(
                        self,
                        mut pair: A,
                    ) -> ::core::result::Result<Self::Value, A::Error> {
                        use ::serde::de::Error;
                        let id: u32 = pair
                            .next_element()?
                            .ok_or_else(|| A::Error::invalid_length(0, &self))?;
                        match id {
                            $($id => pair
                                .next_element()?
                                .map($crate::property::CssProperty::$variant)
                                .ok_or_else(|| A::Error::invalid_length(1, &self)),)*
                            unknown => Err(A::Error::custom(format_args!(
                                "no longhand carries property identifier {unknown}"
                            ))),
                        }
                    }
                }

                deserializer.deserialize_tuple(2, Pair)
            }
        }
    };
}
