use std::path::Path;

/// The bytes of a C#-written fixture under `aval/tree/`.
pub fn fixture(name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata/serialization/aval/tree")
        .join(name);
    std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// A `TreeObject` whose fields are all read and written under their own names, in the
/// order given, which is the UTF-8 key order the generated managed codec uses.
#[macro_export]
macro_rules! tree_object {
    ($type:ident, $name:literal, [$($field:ident),* $(,)?]) => {
        acacia_tree::object_codec!($type);

        impl acacia_tree::TreeObject for $type {
            const NAME: &'static str = $name;

            fn write_fields(
                &mut self,
                writer: &mut acacia_tree::TreeWriter,
            ) -> Result<acacia_tree::Table, acacia_tree::TreeError> {
                let mut table = acacia_tree::Table::new();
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
                if reader.version(table, Self::VERSION)?.is_none() {
                    return Ok(());
                }
                let mut found = reserved;
                $(reader.field(table, &mut found, stringify!($field), &[], &mut self.$field)?;)*
                reader.end_table(table, found, &[$(stringify!($field)),*], reserved != 0)
            }
        }
    };
}
