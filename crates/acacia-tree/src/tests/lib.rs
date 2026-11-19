use super::{
    LoadMode, Table, TreeCodec, TreeError, TreeObject, TreeReader, TreeWriter, Value,
    read_table_into, version, write_table,
};
use alloc::boxed::Box;
use alloc::string::String;

/// A test-only leaf: an integer.
#[derive(Debug, Default, PartialEq)]
struct Count(i64);

impl TreeCodec for Count {
    fn write(&mut self, _: &mut TreeWriter) -> Result<Value, TreeError> {
        Ok(Value::Integer(self.0))
    }

    fn read_into<'a>(&mut self, r: &mut TreeReader<'a>, v: &'a Value) -> Result<(), TreeError> {
        *self = Self::read_new(r, v)?;
        Ok(())
    }

    fn read_new<'a>(_: &mut TreeReader<'a>, v: &'a Value) -> Result<Self, TreeError> {
        match v {
            Value::Integer(number) => Ok(Self(*number)),
            _ => Err(TreeError::new("Expected an integer.")),
        }
    }
}

#[derive(Debug, Default, PartialEq)]
struct Pair {
    first: Count,
    second: Count,
    child: Option<Box<Pair>>,
}

crate::object_codec!(Pair);

impl TreeObject for Pair {
    const NAME: &'static str = "Tests.Pair";
    const VERSION: i32 = 2;

    fn write_fields(&mut self, w: &mut TreeWriter) -> Result<Table, TreeError> {
        let mut table = Table::new();
        version(&mut table, Self::VERSION);
        w.enter()?;
        if let Some(child) = &mut self.child {
            w.field(&mut table, "child", child.as_mut())?;
        }
        w.field(&mut table, "first", &mut self.first)?;
        w.field(&mut table, "second", &mut self.second)?;
        w.exit();
        Ok(table)
    }

    fn read_fields<'a>(
        &mut self,
        r: &mut TreeReader<'a>,
        table: &'a Table,
        reserved: usize,
    ) -> Result<(), TreeError> {
        let Some(_) = r.version(table, Self::VERSION)? else {
            return Ok(());
        };
        let mut found = reserved;
        if let Some(stored) = super::lookup(table, "child", &[]) {
            found += 1;
            let mut child = Pair::default();
            match child.read_into(r, stored) {
                Ok(()) => self.child = Some(Box::new(child)),
                Err(error) => r.field_error(error, "child")?,
            }
        }
        r.field(table, &mut found, "first", &["one"], &mut self.first)?;
        r.field(table, &mut found, "second", &[], &mut self.second)?;
        r.end_table(
            table,
            found,
            &["child", "first", "one", "second"],
            reserved != 0,
        )
    }
}

fn entries(pairs: &[(&str, Value)]) -> Table {
    pairs
        .iter()
        .map(|(key, value)| (String::from(*key), value.clone()))
        .collect()
}

#[test]
fn writes_sorted_fields_and_the_version() {
    let mut pair = Pair {
        first: Count(1),
        second: Count(2),
        child: None,
    };
    let table = write_table(&mut pair).expect("writes");
    assert_eq!(
        table,
        entries(&[
            ("$version", Value::Integer(2)),
            ("first", Value::Integer(1)),
            ("second", Value::Integer(2)),
        ])
    );
}

#[test]
fn a_missing_key_keeps_the_field_and_a_former_name_reads() {
    let mut pair = Pair {
        first: Count(5),
        second: Count(6),
        child: None,
    };
    read_table_into(
        &entries(&[("one", Value::Integer(9))]),
        &mut pair,
        LoadMode::Strict,
    )
    .expect("reads");
    assert_eq!(pair.first, Count(9));
    assert_eq!(pair.second, Count(6));
}

#[test]
fn strict_reads_fail_with_the_path_and_lenient_reads_keep_the_field() {
    let stored = entries(&[(
        "child",
        Value::Table(entries(&[("second", Value::Boolean(true))])),
    )]);
    let mut pair = Pair::default();
    let error = read_table_into(&stored, &mut pair, LoadMode::Strict).expect_err("strict");
    assert_eq!(error.to_string(), "child.second: Expected an integer.");

    let mut lenient = Pair {
        first: Count(3),
        ..Pair::default()
    };
    read_table_into(&stored, &mut lenient, LoadMode::Lenient).expect("lenient");
    assert_eq!(lenient.child.as_deref(), Some(&Pair::default()));
    assert_eq!(lenient.first, Count(3));
}

#[test]
fn object_nesting_stops_at_sixty_four_levels() {
    let mut pair = Pair::default();
    for _ in 0..64 {
        pair = Pair {
            child: Some(Box::new(pair)),
            ..Pair::default()
        };
    }
    let error = write_table(&mut pair).expect_err("too deep");
    assert!(error.path().starts_with("child.child."));
    assert_eq!(
        error.detail(),
        "objects nest deeper than 64 levels; a by-value class may refer back to itself."
    );
}

#[test]
fn a_field_list_writes_a_root_tree_and_reads_against_its_known_keys() {
    let mut first = Count(4);
    let bytes =
        super::write_fields_with(|w, table| w.field(table, "first", &mut first)).expect("writes");
    assert_eq!(
        acacia_binary::binary_value::decode_table(&bytes).expect("decodes"),
        entries(&[("first", Value::Integer(4))])
    );

    let mut read = Count(0);
    super::read_fields_with(&bytes, LoadMode::Strict, &["first"], |r, table, found| {
        r.field(table, found, "first", &[], &mut read)
    })
    .expect("reads");
    assert_eq!(read, Count(4));

    let error = super::read_fields_with(&bytes, LoadMode::Strict, &[], |_, _, _| Ok(()))
        .expect_err("unknown key");
    assert_eq!(error.to_string(), "first: unknown key.");
    super::read_fields_with(&bytes, LoadMode::Lenient, &[], |_, _, _| Ok(()))
        .expect("lenient reads drop the key");
}

#[test]
fn type_ids_hash_the_canonical_name() {
    assert_eq!(
        Pair::TYPE_ID,
        xxhash_rust::const_xxh64::xxh64(b"Tests.Pair", 0)
    );
}
