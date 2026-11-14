use crate::support::fixture;
use crate::tree_object;
use crate::types::TreeStats;
use acacia_tree::{
    Implementation, LoadMode, Shared, Table, TreeError, TreeObject, TreeReader, TreeReference,
    TreeWriter, Value,
};
use std::collections::{HashMap, HashSet};

pub type Ability = Shared<ITreeAbility>;

/// The managed `TreeDash : ITreeAbility`.
#[derive(Debug, PartialEq)]
pub struct TreeDash {
    pub distance: f32,
}

impl Default for TreeDash {
    fn default() -> Self {
        Self { distance: 2.0 }
    }
}

tree_object!(TreeDash, "Acacia.Engine.Tests.TreeDash", [distance]);

/// The managed `TreeChain : ITreeAbility`, whose `next` may point back along the chain.
#[derive(Debug, Default)]
pub struct TreeChain {
    pub label: String,
    pub next: Option<Ability>,
}

tree_object!(TreeChain, "Acacia.Engine.Tests.TreeChain", [label, next]);

/// The managed `TreeLink : ITreeAbility`, whose set may hold a link that holds it back.
#[derive(Debug, Default)]
pub struct TreeLink {
    label: String,
    links: HashSet<Ability>,
}

tree_object!(TreeLink, "Acacia.Engine.Tests.TreeLink", [label, links]);

/// The managed `ITreeAbility` contract.
#[derive(Debug)]
pub enum ITreeAbility {
    Dash(TreeDash),
    Chain(TreeChain),
    Link(TreeLink),
}

impl TreeReference for ITreeAbility {
    const CONTRACT: &'static str = "Acacia.Engine.Tests.ITreeAbility";
    const IMPLEMENTATIONS: &'static [Implementation] = &[
        Implementation::of::<TreeDash>(),
        Implementation::of::<TreeChain>(),
        Implementation::of::<TreeLink>(),
    ];

    fn implementation(&self) -> usize {
        match self {
            Self::Dash(_) => 0,
            Self::Chain(_) => 1,
            Self::Link(_) => 2,
        }
    }

    fn create(index: usize) -> Self {
        match index {
            0 => Self::Dash(TreeDash::default()),
            1 => Self::Chain(TreeChain::default()),
            _ => Self::Link(TreeLink::default()),
        }
    }

    fn write_fields(&mut self, writer: &mut TreeWriter) -> Result<Table, TreeError> {
        match self {
            Self::Dash(dash) => dash.write_fields(writer),
            Self::Chain(chain) => chain.write_fields(writer),
            Self::Link(link) => link.write_fields(writer),
        }
    }

    fn read_fields<'a>(
        &mut self,
        reader: &mut TreeReader<'a>,
        table: &'a Table,
        reserved: usize,
    ) -> Result<(), TreeError> {
        match self {
            Self::Dash(dash) => dash.read_fields(reader, table, reserved),
            Self::Chain(chain) => chain.read_fields(reader, table, reserved),
            Self::Link(link) => link.read_fields(reader, table, reserved),
        }
    }
}

/// The managed `TreeAbilityBook`.
#[derive(Debug, Default)]
struct TreeAbilityBook {
    all: Vec<Option<Ability>>,
    first: Option<Ability>,
    named: HashMap<String, Option<Ability>>,
    second: Option<Ability>,
}

tree_object!(
    TreeAbilityBook,
    "Acacia.Engine.Tests.TreeAbilityBook",
    [all, first, named, second]
);

/// The managed `TreeAbilitySet`: a set of references after a list that may hold them.
#[derive(Debug, Default)]
struct TreeAbilitySet {
    owned: Vec<Ability>,
    set: HashSet<Ability>,
}

tree_object!(
    TreeAbilitySet,
    "Acacia.Engine.Tests.TreeAbilitySet",
    [owned, set]
);

/// The managed `TreeRange<T>`.
#[derive(Debug, Default)]
struct TreeRange<T> {
    max: T,
    min: T,
    step: T,
}

tree_object!(
    TreeRange<i32>,
    "Acacia.Engine.Tests.TreeRange",
    [max, min, step]
);
tree_object!(
    TreeRange<f32>,
    "Acacia.Engine.Tests.TreeRange",
    [max, min, step]
);

/// The managed `TreeSecret`, whose fields are private in C#.
#[derive(Debug)]
struct TreeSecret {
    hidden: i32,
    note: String,
}

impl Default for TreeSecret {
    fn default() -> Self {
        Self {
            hidden: 3,
            note: String::from("n"),
        }
    }
}

tree_object!(TreeSecret, "Acacia.Engine.Tests.TreeSecret", [hidden, note]);

/// The managed `TreeHolder`, which holds itself by value through a nullable field.
#[derive(Debug, Default)]
struct TreeHolder {
    child: Option<Box<TreeHolder>>,
    ratio: TreeRange<f32>,
    secret: TreeSecret,
    span: TreeRange<i32>,
    stats: TreeStats,
}

tree_object!(
    TreeHolder,
    "Acacia.Engine.Tests.TreeHolder",
    [child, ratio, secret, span, stats]
);

/// A second contract one implementation also belongs to in C#; in Rust a reference names
/// one contract.
#[derive(Debug)]
enum IOther {
    Dash(TreeDash),
}

impl TreeReference for IOther {
    const CONTRACT: &'static str = "Tests.IOther";
    const IMPLEMENTATIONS: &'static [Implementation] = &[Implementation::of::<TreeDash>()];

    fn implementation(&self) -> usize {
        0
    }

    fn create(_: usize) -> Self {
        Self::Dash(TreeDash::default())
    }

    fn write_fields(&mut self, writer: &mut TreeWriter) -> Result<Table, TreeError> {
        let Self::Dash(dash) = self;
        dash.write_fields(writer)
    }

    fn read_fields<'a>(
        &mut self,
        reader: &mut TreeReader<'a>,
        table: &'a Table,
        reserved: usize,
    ) -> Result<(), TreeError> {
        let Self::Dash(dash) = self;
        dash.read_fields(reader, table, reserved)
    }
}

#[derive(Debug, Default)]
struct Mixed {
    ability: Option<Ability>,
    other: Option<Shared<IOther>>,
}

tree_object!(Mixed, "Tests.Mixed", [ability, other]);

fn chain(label: &str, next: Option<Ability>) -> Ability {
    Shared::new(ITreeAbility::Chain(TreeChain {
        label: String::from(label),
        next,
    }))
}

fn dash(distance: f32) -> Ability {
    Shared::new(ITreeAbility::Dash(TreeDash { distance }))
}

/// The next link of a chain.
fn next(ability: &Ability) -> Option<Ability> {
    match &*ability.borrow() {
        ITreeAbility::Chain(chain) => chain.next.clone(),
        ITreeAbility::Dash(_) | ITreeAbility::Link(_) => None,
    }
}

fn label(ability: &Ability) -> String {
    match &*ability.borrow() {
        ITreeAbility::Chain(chain) => chain.label.clone(),
        ITreeAbility::Link(link) => link.label.clone(),
        ITreeAbility::Dash(_) => String::new(),
    }
}

fn link(label: &str) -> Ability {
    Shared::new(ITreeAbility::Link(TreeLink {
        label: String::from(label),
        links: HashSet::new(),
    }))
}

/// The links a link holds.
fn links(ability: &Ability) -> HashSet<Ability> {
    match &*ability.borrow() {
        ITreeAbility::Link(link) => link.links.clone(),
        _ => HashSet::new(),
    }
}

fn add_link(ability: &Ability, target: &Ability) {
    if let ITreeAbility::Link(link) = &mut *ability.borrow_mut() {
        link.links.insert(target.clone());
    }
}

/// The value the managed fixture test writes: a two-link cycle, shared from four places.
fn sample() -> TreeAbilityBook {
    let head = chain("head", None);
    let tail = chain("tail", Some(head.clone()));
    if let ITreeAbility::Chain(link) = &mut *head.borrow_mut() {
        link.next = Some(tail.clone());
    }
    let dash = dash(4.0);
    TreeAbilityBook {
        all: vec![None, Some(dash.clone()), Some(tail)],
        first: Some(head.clone()),
        named: HashMap::from([(String::from("$self"), Some(head))]),
        second: Some(dash),
    }
}

fn entries(pairs: Vec<(&str, Value)>) -> Value {
    Value::Table(
        pairs
            .into_iter()
            .map(|(key, value)| (String::from(key), value))
            .collect(),
    )
}

fn root(pairs: Vec<(&str, Value)>) -> Table {
    match entries(pairs) {
        Value::Table(table) => table,
        _ => unreachable!(),
    }
}

fn text(value: &str) -> Value {
    Value::String(String::from(value))
}

#[test]
fn references_write_the_csharp_fixture() {
    let bytes = fixture("references.aval");
    assert_eq!(acacia_tree::write(&mut sample()).expect("writes"), bytes);
}

#[test]
fn references_read_back_shared_and_to_the_same_bytes() {
    let bytes = fixture("references.aval");
    let mut read: TreeAbilityBook = acacia_tree::read(&bytes, LoadMode::Strict).expect("reads");
    let head = read.first.clone().expect("first");
    let tail = next(&head).expect("head.next");
    assert_eq!(
        (label(&head), label(&tail)),
        (String::from("head"), String::from("tail"))
    );
    assert!(next(&tail).expect("tail.next").ptr_eq(&head));
    assert!(read.all[2].as_ref().expect("all[2]").ptr_eq(&tail));
    assert!(
        read.second
            .as_ref()
            .expect("second")
            .ptr_eq(read.all[1].as_ref().expect("all[1]"))
    );
    assert!(read.named["$self"].as_ref().expect("named").ptr_eq(&head));
    assert!(read.all[0].is_none());
    assert_eq!(acacia_tree::write(&mut read).expect("rewrites"), bytes);
}

#[test]
fn invalid_references_fail_strict_with_the_managed_path() {
    let cases = [
        (
            "ref_unresolved",
            "first",
            "'$ref' 9 names no object in the tree.",
        ),
        (
            "ref_unknown_type",
            "first",
            "'Acacia.Engine.Tests.Missing' is not a known [Reference] implementation of 'Acacia.Engine.Tests.ITreeAbility'.",
        ),
        (
            "ref_with_fields",
            "first",
            "A '$ref' table holds no other keys.",
        ),
        ("id_duplicate", "second", "'$id' 1 appears twice."),
    ];
    for (name, path, detail) in cases {
        let bytes = fixture(&format!("{name}.invalid.aval"));
        let error = acacia_tree::read::<TreeAbilityBook>(&bytes, LoadMode::Strict).expect_err(name);
        assert_eq!((error.path(), error.detail()), (path, detail), "{name}");
    }
}

#[test]
fn null_with_another_key_is_an_object_whose_null_key_is_unknown() {
    let bytes = fixture("null_extra_key.invalid.aval");
    let error = acacia_tree::read::<TreeHolder>(&bytes, LoadMode::Strict).expect_err("strict");
    assert_eq!(
        (error.path(), error.detail()),
        ("child.$null", "unknown key.")
    );
}

#[test]
fn lenient_reads_leave_unreadable_references_null() {
    for name in ["ref_unresolved", "ref_unknown_type"] {
        let bytes = fixture(&format!("{name}.invalid.aval"));
        let read: TreeAbilityBook = acacia_tree::read(&bytes, LoadMode::Lenient).expect(name);
        assert!(read.first.is_none(), "{name}");
    }
}

#[test]
fn a_ref_before_its_object_reads_the_later_first_occurrence() {
    let tree = root(vec![
        ("first", entries(vec![("$ref", Value::Integer(1))])),
        (
            "second",
            entries(vec![
                ("$id", Value::Integer(1)),
                ("$type", text("Acacia.Engine.Tests.TreeDash")),
                ("distance", Value::Float(3.0)),
            ]),
        ),
    ]);
    let mut book = TreeAbilityBook::default();
    acacia_tree::read_table_into(&tree, &mut book, LoadMode::Strict).expect("reads");
    let first = book.first.expect("first");
    assert!(first.ptr_eq(book.second.as_ref().expect("second")));
    assert!(
        matches!(&*first.borrow(), ITreeAbility::Dash(TreeDash { distance }) if *distance == 3.0)
    );
}

#[test]
fn a_chain_that_points_at_itself_round_trips() {
    let link = chain("loop", None);
    if let ITreeAbility::Chain(inner) = &mut *link.borrow_mut() {
        inner.next = Some(link.clone());
    }
    let mut book = TreeAbilityBook {
        first: Some(link),
        ..TreeAbilityBook::default()
    };
    let table = acacia_tree::write_table(&mut book).expect("writes");
    assert_eq!(
        table["first"],
        entries(vec![
            ("$id", Value::Integer(1)),
            ("$type", text("Acacia.Engine.Tests.TreeChain")),
            ("label", text("loop")),
            ("next", entries(vec![("$ref", Value::Integer(1))])),
        ])
    );
    let mut read = TreeAbilityBook::default();
    acacia_tree::read_table_into(&table, &mut read, LoadMode::Strict).expect("reads");
    let first = read.first.expect("first");
    assert!(next(&first).expect("next").ptr_eq(&first));
}

#[test]
fn a_ref_to_an_object_of_another_contract_fails_strict() {
    let tree = root(vec![
        (
            "ability",
            entries(vec![
                ("$id", Value::Integer(1)),
                ("$type", text("Acacia.Engine.Tests.TreeDash")),
            ]),
        ),
        ("other", entries(vec![("$ref", Value::Integer(1))])),
    ]);
    let error = acacia_tree::read_table_into(&tree, &mut Mixed::default(), LoadMode::Strict)
        .expect_err("strict");
    assert_eq!(
        (error.path(), error.detail()),
        (
            "other",
            "'$ref' 1 names a 'Acacia.Engine.Tests.TreeDash', which is not a 'Tests.IOther'."
        )
    );
    let mut lenient = Mixed::default();
    acacia_tree::read_table_into(&tree, &mut lenient, LoadMode::Lenient).expect("lenient");
    assert!(lenient.ability.is_some());
    assert!(lenient.other.is_none());
}

#[test]
fn bad_reference_keys_fail_strict() {
    let cases = [
        (
            entries(vec![
                ("$id", Value::Integer(0)),
                ("$type", text("Acacia.Engine.Tests.TreeDash")),
            ]),
            "'$id' must be positive, found 0.",
        ),
        (
            entries(vec![("distance", Value::Float(1.0))]),
            "A [Reference] object needs a '$type' key.",
        ),
        (
            entries(vec![("$type", Value::Integer(1))]),
            "'$type' expects a string, found an integer.",
        ),
    ];
    for (first, detail) in cases {
        let tree = root(vec![("first", first)]);
        let error =
            acacia_tree::read_table_into(&tree, &mut TreeAbilityBook::default(), LoadMode::Strict)
                .expect_err(detail);
        assert_eq!((error.path(), error.detail()), ("first", detail));
    }
}

#[test]
fn a_reference_set_writes_written_objects_by_id_then_the_rest_by_bytes() {
    let (near, far, owned) = (dash(2.0), dash(4.0), chain("kept", None));
    let mut forward = TreeAbilitySet {
        owned: vec![owned.clone()],
        set: HashSet::from([far.clone(), owned.clone(), near.clone()]),
    };
    let table = acacia_tree::write_table(&mut forward).expect("writes");
    let Value::Array(set) = &table["set"] else {
        panic!("set is an array");
    };
    assert_eq!(set[0], entries(vec![("$ref", Value::Integer(1))]));
    let distances: Vec<&Value> = set[1..]
        .iter()
        .map(|item| match item {
            Value::Table(fields) => &fields["distance"],
            other => other,
        })
        .collect();
    assert_eq!(distances, [&Value::Float(2.0), &Value::Float(4.0)]);
    let mut reversed = TreeAbilitySet {
        owned: vec![owned],
        set: HashSet::from([near, far]),
    };
    reversed.set.extend(forward.owned.iter().cloned());
    assert_eq!(
        acacia_tree::write_table(&mut reversed).expect("writes"),
        table
    );
}

/// The value the managed cycle fixture test writes: two links holding each other through
/// their sets, one of them also holding a dash.
fn linked() -> TreeAbilitySet {
    let (left, right) = (link("left"), link("right"));
    add_link(&left, &right);
    add_link(&right, &dash(1.0));
    add_link(&right, &left);
    TreeAbilitySet {
        owned: Vec::new(),
        set: HashSet::from([right, left]),
    }
}

#[test]
fn a_reference_set_in_a_cycle_writes_the_csharp_fixture() {
    let bytes = fixture("reference_set_cycle.aval");
    // Each build hashes in its own order; the bytes do not follow it.
    for _ in 0..8 {
        assert_eq!(acacia_tree::write(&mut linked()).expect("writes"), bytes);
    }
    let mut read: TreeAbilitySet = acacia_tree::read(&bytes, LoadMode::Strict).expect("reads");
    let left = read.set.iter().find(|item| label(item) == "left").cloned();
    let left = left.expect("the left link");
    let right = Vec::from_iter(links(&left));
    assert_eq!(right.iter().map(label).collect::<Vec<_>>(), ["right"]);
    assert!(links(&right[0]).contains(&left));
    assert_eq!(acacia_tree::write(&mut read).expect("rewrites"), bytes);
}
