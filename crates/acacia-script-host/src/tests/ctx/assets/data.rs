//! Reading a data asset from a script: the host hands over the stored bytes and
//! the plugin decodes them with the type's value-tree codec, as a managed data
//! class decodes the same file.

use acacia_binary::binary_value::encode_table;
use acacia_binary::{Table, Value};
use acacia_core::{Asset, AssetId, AssetRef, Resource};
use acacia_ecs::World;
use acacia_loader::{AssetServer, MemoryProvider, Text};

use super::with_the_asset_stack::{TestCatalog, exclusive_ctx, seams};
use crate::ctx::{AssetError, DataError};
use acacia_tree::{TreeError, TreeObject, TreeReader, TreeWriter};

/// A data type named after the managed class `Game.Items.Weapon`, so its files
/// carry the header `Weapon`.
#[derive(Debug, PartialEq)]
struct Weapon {
    damage: i64,
    title: String,
}

impl Default for Weapon {
    fn default() -> Self {
        Self {
            damage: 5,
            title: "stick".to_owned(),
        }
    }
}

impl Resource for Weapon {}

impl Asset for Weapon {
    const TYPE_NAME: &'static str = <Self as TreeObject>::SIMPLE_NAME;
}

acacia_tree::object_codec!(Weapon);

impl TreeObject for Weapon {
    const NAME: &'static str = "Game.Items.Weapon";
    const KEYS: &'static [&'static str] = &["damage", "title"];

    fn write_fields(&mut self, writer: &mut TreeWriter) -> Result<Table, TreeError> {
        let mut table = Table::new();
        writer.enter()?;
        writer.field(&mut table, "damage", &mut self.damage)?;
        writer.field(&mut table, "title", &mut self.title)?;
        writer.exit();
        Ok(table)
    }

    fn read_fields<'a>(
        &mut self,
        reader: &mut TreeReader<'a>,
        table: &'a Table,
        reserved: usize,
    ) -> Result<(), TreeError> {
        let Some(_) = reader.version(table, Self::VERSION)? else {
            return Ok(());
        };
        let mut found = reserved;
        reader.field(table, &mut found, "damage", &[], &mut self.damage)?;
        reader.field(table, &mut found, "title", &[], &mut self.title)?;
        reader.end_table(table, found, Self::KEYS, reserved != 0)
    }
}

/// The bytes the importer bakes a `.acaciadata` file into: the whole document,
/// header included.
fn baked(entries: &[(&str, Value)]) -> Vec<u8> {
    let table: Table = entries
        .iter()
        .map(|(key, value)| ((*key).to_owned(), value.clone()))
        .collect();
    encode_table(&table).unwrap()
}

struct Fixture {
    world: World,
    sword: AssetId,
    partial: AssetId,
    broken: AssetId,
    text: AssetId,
}

fn fixture() -> Fixture {
    let fixture_ids = [AssetId::new(), AssetId::new(), AssetId::new()];
    let [sword, partial, broken] = fixture_ids;
    let text = AssetId::new();

    let mut provider = MemoryProvider::new();
    provider.insert(
        sword,
        baked(&[
            ("type", Value::String("Weapon".to_owned())),
            ("damage", Value::Integer(30)),
            ("title", Value::String("blade".to_owned())),
        ]),
    );
    provider.insert(
        partial,
        baked(&[
            ("type", Value::String("Weapon".to_owned())),
            ("damage", Value::Integer(8)),
        ]),
    );
    provider.insert(
        broken,
        baked(&[
            ("type", Value::String("Weapon".to_owned())),
            ("bogus", Value::Integer(1)),
        ]),
    );

    let mut server = AssetServer::new();
    server.add_provider(provider);
    server.add_catalog(
        TestCatalog::new()
            .with_entry(sword, "project://data/sword.acaciadata", "Weapon")
            .with_entry(partial, "project://data/partial.acaciadata", "Weapon")
            .with_entry(broken, "project://data/broken.acaciadata", "Weapon")
            .with_entry(text, "project://data/notes.txt", Text::TYPE_NAME),
    );
    let mut world = World::new();
    world.insert_resource(server);
    Fixture {
        world,
        sword,
        partial,
        broken,
        text,
    }
}

#[test]
fn a_data_asset_reads_through_the_host_bytes() {
    let mut fixture = fixture();
    let seams = seams();
    let ctx = exclusive_ctx(&mut fixture.world, &seams);

    assert_eq!(
        ctx.load_data(AssetRef::<Weapon>::new(fixture.sword)),
        Ok(Weapon {
            damage: 30,
            title: "blade".to_owned(),
        })
    );
    assert_eq!(
        ctx.load_data(AssetRef::<Weapon>::new(fixture.partial)),
        Ok(Weapon {
            damage: 8,
            title: "stick".to_owned(),
        })
    );
}

#[test]
fn a_data_asset_reads_strict() {
    let mut fixture = fixture();
    let seams = seams();
    let ctx = exclusive_ctx(&mut fixture.world, &seams);

    let Err(DataError::Tree(error)) = ctx.load_data(AssetRef::<Weapon>::new(fixture.broken)) else {
        panic!("an unknown key must fail the read");
    };
    assert_eq!(error, acacia_tree::TreeError::at_path("bogus", "unknown key."));
}

#[test]
fn an_asset_of_another_type_is_refused_before_any_bytes_move() {
    let mut fixture = fixture();
    let seams = seams();
    let ctx = exclusive_ctx(&mut fixture.world, &seams);

    assert_eq!(
        ctx.load_data(AssetRef::<Weapon>::new(fixture.text)),
        Err(DataError::Asset(AssetError::WrongType))
    );
    assert_eq!(
        ctx.load_data(AssetRef::<Weapon>::new(AssetId::new())),
        Err(DataError::Asset(AssetError::AssetIdNotFound))
    );
}

#[test]
fn a_data_error_reads_as_its_cause() {
    let tree = acacia_tree::TreeError::at_path("bogus", "unknown key.");

    assert_eq!(
        alloc::format!("{}", DataError::Asset(AssetError::NotLoaded)),
        "data asset unavailable: the asset is not loaded, or is not of the type asked for"
    );
    assert_eq!(
        alloc::format!("{}", DataError::Tree(tree.clone())),
        alloc::format!("{tree}")
    );
}
