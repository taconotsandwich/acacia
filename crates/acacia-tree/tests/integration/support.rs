use std::path::Path;

/// The bytes of a C#-written fixture under `aval/tree/`.
pub fn fixture(name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata/serialization/aval/tree")
        .join(name);
    std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// A `TreeObject` whose fields are all read and written under their own names, in the
/// order given, which is the UTF-8 key order the generated managed codec uses. The managed
/// generator's shape: before-save hook, `$version`, fields; then on read the version check,
/// the fields, the unknown-key check or the upgrade, and the after-load hook. `upgrade` and
/// `callbacks` say the type implements `Upgradable` and `SerializationCallbacks`.
#[macro_export]
macro_rules! tree_object {
    ($type:ty, $name:literal, [$($field:ident),* $(,)?]) => {
        $crate::tree_object!(
            $type, $name, version = acacia_tree::DEFAULT_TREE_VERSION,
            upgrade = false, callbacks = false, [$($field),*]
        );
    };
    (
        $type:ty, $name:literal, version = $version:expr, upgrade = $upgrade:tt,
        callbacks = $callbacks:tt, [$($field:ident),* $(,)?]
    ) => {
        acacia_tree::object_codec!($type);

        impl acacia_tree::TreeObject for $type {
            const NAME: &'static str = $name;
            const VERSION: i32 = $version;

            fn write_fields(
                &mut self,
                writer: &mut acacia_tree::TreeWriter,
            ) -> Result<acacia_tree::Table, acacia_tree::TreeError> {
                $crate::tree_object!(@before_save $callbacks, self);
                let mut table = acacia_tree::Table::new();
                acacia_tree::version(&mut table, Self::VERSION);
                writer.enter()?;
                $(writer.field(&mut table, stringify!($field), &mut self.$field)?;)*
                writer.exit();
                Ok(table)
            }

            fn read_fields<'a>(
                &mut self,
                reader: &mut acacia_tree::TreeReader<'a>,
                table: &'a acacia_tree::Table,
                reserved: usize,
            ) -> Result<(), acacia_tree::TreeError> {
                let Some(stored) = reader.version(table, Self::VERSION)? else {
                    return Ok(());
                };
                let mut found = reserved;
                $($crate::tree_object!(@field $upgrade, reader, table, found, $field, self);)*
                $crate::tree_object!(
                    @end $upgrade, reader, table, found, stored, reserved, self, [$($field),*]
                );
                $crate::tree_object!(@after_load $callbacks, self);
                Ok(())
            }
        }
    };
    (@before_save true, $value:ident) => {
        acacia_tree::SerializationCallbacks::on_before_save($value);
    };
    (@before_save false, $value:ident) => {};
    (@after_load true, $value:ident) => {
        acacia_tree::SerializationCallbacks::on_after_load($value);
    };
    (@after_load false, $value:ident) => {};
    (@field true, $reader:ident, $table:ident, $found:ident, $field:ident, $value:ident) => {
        $reader.upgradable_field($table, &mut $found, stringify!($field), &[], &mut $value.$field)?;
    };
    (@field false, $reader:ident, $table:ident, $found:ident, $field:ident, $value:ident) => {
        $reader.field($table, &mut $found, stringify!($field), &[], &mut $value.$field)?;
    };
    (
        @end true, $reader:ident, $table:ident, $found:ident, $stored:ident, $reserved:ident,
        $value:ident, [$($field:ident),*]
    ) => {
        let _ = $found;
        $reader.upgrade($value, $stored, $table, $reserved != 0);
    };
    (
        @end false, $reader:ident, $table:ident, $found:ident, $stored:ident, $reserved:ident,
        $value:ident, [$($field:ident),*]
    ) => {
        let _ = $stored;
        $reader.end_table($table, $found, &[$(stringify!($field)),*], $reserved != 0)?;
    };
}

/// A `TreeObject` whose fields all go through the serde bridge, in the order given: the
/// shape the derive gives `#[via_serde]` fields.
#[macro_export]
macro_rules! bridged_object {
    ($type:ty, $name:literal, [$($field:ident),* $(,)?]) => {
        acacia_tree::object_codec!($type);

        impl acacia_tree::TreeObject for $type {
            const NAME: &'static str = $name;

            fn write_fields(
                &mut self,
                writer: &mut acacia_tree::TreeWriter,
            ) -> Result<acacia_tree::Table, acacia_tree::TreeError> {
                let mut table = acacia_tree::Table::new();
                writer.enter()?;
                $(acacia_tree::via_serde::write_field(
                    writer, &mut table, stringify!($field), &self.$field,
                )?;)*
                writer.exit();
                Ok(table)
            }

            fn read_fields<'a>(
                &mut self,
                reader: &mut acacia_tree::TreeReader<'a>,
                table: &'a acacia_tree::Table,
                reserved: usize,
            ) -> Result<(), acacia_tree::TreeError> {
                let mut found = reserved;
                $(acacia_tree::via_serde::read_field(
                    reader, table, &mut found, stringify!($field), &[], &mut self.$field,
                )?;)*
                reader.end_table(table, found, &[$(stringify!($field)),*], reserved != 0)
            }
        }
    };
}
