//! `#[serializable(reference)]` contracts held through `Shared`: the managed `[Reference]`
//! fixtures write and read the same bytes, a read shares each object once, and a cycle the
//! Rust side writes is the one the managed side reads.

use crate::support::{authored_fixture, tree_fixture};
use acacia_script_rs::serializable;
use acacia_script_rs::tree::{self, Implementation, LoadMode, Shared, TreeReference};
use std::collections::{HashMap, HashSet};

type Ability = Shared<TreeAbility>;

/// The managed `ITreeAbility` contract.
#[serializable(reference, name = "Acacia.Engine.Tests.ITreeAbility")]
#[derive(Debug)]
enum TreeAbility {
    Dash(TreeDash),
    Chain(TreeChain),
    Link(TreeLink),
}

/// The managed `TreeDash : ITreeAbility`.
#[serializable(name = "Acacia.Engine.Tests.TreeDash")]
#[derive(Debug, PartialEq)]
struct TreeDash {
    distance: f32,
}

impl Default for TreeDash {
    fn default() -> Self {
        Self { distance: 2.0 }
    }
}

/// The managed `TreeChain : ITreeAbility`, whose `next` may point back along the chain.
#[serializable(name = "Acacia.Engine.Tests.TreeChain")]
#[derive(Debug, Default)]
struct TreeChain {
    label: String,
    next: Option<Ability>,
}

/// The managed `TreeLink : ITreeAbility`, whose set may hold a link that holds it back.
#[serializable(name = "Acacia.Engine.Tests.TreeLink")]
#[derive(Debug, Default)]
struct TreeLink {
    label: String,
    links: HashSet<Ability>,
}

/// The managed `TreeAbilityBook`.
#[serializable(name = "Acacia.Engine.Tests.TreeAbilityBook")]
#[derive(Debug, Default)]
struct TreeAbilityBook {
    first: Option<Ability>,
    second: Option<Ability>,
    all: Vec<Option<Ability>>,
    named: HashMap<String, Option<Ability>>,
}

/// The managed `TreeAbilitySet`: a set of references after a list that may hold them.
#[serializable(name = "Acacia.Engine.Tests.TreeAbilitySet")]
#[derive(Debug, Default)]
struct TreeAbilitySet {
    owned: Vec<Ability>,
    set: HashSet<Ability>,
}

fn chain(label: &str, next: Option<Ability>) -> Ability {
    Shared::new(TreeAbility::Chain(TreeChain {
        label: String::from(label),
        next,
    }))
}

fn dash(distance: f32) -> Ability {
    Shared::new(TreeAbility::Dash(TreeDash { distance }))
}

fn link(label: &str) -> Ability {
    Shared::new(TreeAbility::Link(TreeLink {
        label: String::from(label),
        links: HashSet::new(),
    }))
}

fn set_next(ability: &Ability, next: &Ability) {
    if let TreeAbility::Chain(chain) = &mut *ability.borrow_mut() {
        chain.next = Some(next.clone());
    }
}

fn next(ability: &Ability) -> Option<Ability> {
    match &*ability.borrow() {
        TreeAbility::Chain(chain) => chain.next.clone(),
        TreeAbility::Dash(_) | TreeAbility::Link(_) => None,
    }
}

fn label(ability: &Ability) -> String {
    match &*ability.borrow() {
        TreeAbility::Chain(chain) => chain.label.clone(),
        TreeAbility::Link(link) => link.label.clone(),
        TreeAbility::Dash(_) => String::new(),
    }
}

fn links(ability: &Ability) -> HashSet<Ability> {
    match &*ability.borrow() {
        TreeAbility::Link(link) => link.links.clone(),
        TreeAbility::Dash(_) | TreeAbility::Chain(_) => HashSet::new(),
    }
}

fn add_link(ability: &Ability, target: &Ability) {
    if let TreeAbility::Link(link) = &mut *ability.borrow_mut() {
        link.links.insert(target.clone());
    }
}

/// The value the managed fixture test writes: a two-link cycle, shared from four places.
fn sample() -> TreeAbilityBook {
    let head = chain("head", None);
    let tail = chain("tail", Some(head.clone()));
    set_next(&head, &tail);
    let dash = dash(4.0);
    TreeAbilityBook {
        all: vec![None, Some(dash.clone()), Some(tail)],
        first: Some(head.clone()),
        named: HashMap::from([(String::from("$self"), Some(head))]),
        second: Some(dash),
    }
}

#[test]
fn a_contract_lists_its_implementations_in_variant_order() {
    let names: Vec<&str> = TreeAbility::IMPLEMENTATIONS
        .iter()
        .map(|each| each.simple_name)
        .collect();
    assert_eq!(names, ["TreeDash", "TreeChain", "TreeLink"]);
    assert_eq!(
        TreeAbility::IMPLEMENTATIONS[0],
        Implementation {
            name: "Acacia.Engine.Tests.TreeDash",
            simple_name: "TreeDash",
            former_names: &[],
        }
    );
    assert_eq!(TreeAbility::CONTRACT, "Acacia.Engine.Tests.ITreeAbility");
    for index in 0..3 {
        assert_eq!(TreeAbility::create(index).implementation(), index);
    }
    assert!(matches!(
        TreeAbility::create(0),
        TreeAbility::Dash(TreeDash { distance }) if distance == 2.0
    ));
}

#[test]
fn references_write_and_read_the_csharp_fixture() {
    let bytes = tree_fixture("references.aval");
    assert_eq!(tree::write(&mut sample()).expect("writes"), bytes);
    let mut read: TreeAbilityBook = tree::read(&bytes, LoadMode::Strict).expect("reads");
    let head = read.first.clone().expect("first");
    let tail = next(&head).expect("head.next");
    assert_eq!((label(&head), label(&tail)), ("head".into(), "tail".into()));
    assert!(next(&tail).expect("tail.next").ptr_eq(&head));
    assert!(read.all[2].as_ref().expect("all[2]").ptr_eq(&tail));
    let second = read.second.as_ref().expect("second");
    assert!(second.ptr_eq(read.all[1].as_ref().expect("all[1]")));
    assert!(read.named["$self"].as_ref().expect("named").ptr_eq(&head));
    assert!(read.all[0].is_none());
    assert_eq!(tree::write(&mut read).expect("rewrites"), bytes);
}

#[test]
fn a_reference_set_in_a_cycle_writes_the_csharp_fixture() {
    let bytes = tree_fixture("reference_set_cycle.aval");
    let linked = || {
        let (left, right) = (link("left"), link("right"));
        add_link(&left, &right);
        add_link(&right, &dash(1.0));
        add_link(&right, &left);
        TreeAbilitySet {
            owned: Vec::new(),
            set: HashSet::from([right, left]),
        }
    };
    // Each build hashes in its own order; the bytes do not follow it.
    for _ in 0..8 {
        assert_eq!(tree::write(&mut linked()).expect("writes"), bytes);
    }
    let mut read: TreeAbilitySet = tree::read(&bytes, LoadMode::Strict).expect("reads");
    let left = read.set.iter().find(|item| label(item) == "left").cloned();
    let left = left.expect("the left link");
    let right = Vec::from_iter(links(&left));
    assert_eq!(right.iter().map(label).collect::<Vec<_>>(), ["right"]);
    assert!(links(&right[0]).contains(&left));
    assert_eq!(tree::write(&mut read).expect("rewrites"), bytes);
}

#[test]
fn invalid_references_fail_strict_with_the_managed_path_and_read_lenient_as_none() {
    let cases = [
        (
            "ref_unresolved",
            "first",
            "'$ref' 9 names no object in the tree.",
        ),
        (
            "ref_unknown_type",
            "first",
            "'Acacia.Engine.Tests.Missing' is not a known [Reference] implementation of \
             'Acacia.Engine.Tests.ITreeAbility'.",
        ),
        (
            "ref_with_fields",
            "first",
            "A '$ref' table holds no other keys.",
        ),
        ("id_duplicate", "second", "'$id' 1 appears twice."),
    ];
    for (name, path, detail) in cases {
        let bytes = tree_fixture(&format!("{name}.invalid.aval"));
        let error = tree::read::<TreeAbilityBook>(&bytes, LoadMode::Strict).expect_err(name);
        assert_eq!((error.path(), error.detail()), (path, detail), "{name}");
    }
    for name in ["ref_unresolved", "ref_unknown_type"] {
        let bytes = tree_fixture(&format!("{name}.invalid.aval"));
        let read: TreeAbilityBook = tree::read(&bytes, LoadMode::Lenient).expect(name);
        assert!(read.first.is_none(), "{name}");
    }
}

/// The book the managed suite reads from `cycle.rust.aval`: a chain that points at itself
/// and a dash, each shared from a list, a field and an escaped dictionary key.
fn looped() -> TreeAbilityBook {
    let looped = chain("loop", None);
    set_next(&looped, &looped);
    let dash = dash(3.5);
    TreeAbilityBook {
        first: Some(looped.clone()),
        second: Some(dash.clone()),
        all: vec![Some(dash.clone()), None, Some(looped.clone())],
        named: HashMap::from([
            (String::from("self"), Some(looped)),
            (String::from("$dash"), Some(dash)),
        ]),
    }
}

#[test]
fn a_rust_written_cycle_reads_back_shared() {
    let bytes = authored_fixture(
        "aval/tree/cycle.rust.aval",
        &tree::write(&mut looped()).expect("writes"),
    );
    let mut read: TreeAbilityBook = tree::read(&bytes, LoadMode::Strict).expect("reads");
    let looped = read.first.clone().expect("first");
    assert!(next(&looped).expect("next").ptr_eq(&looped));
    assert!(read.all[2].as_ref().expect("all[2]").ptr_eq(&looped));
    assert!(read.named["self"].as_ref().expect("self").ptr_eq(&looped));
    let dash = read.second.clone().expect("second");
    assert!(read.all[0].as_ref().expect("all[0]").ptr_eq(&dash));
    assert!(read.named["$dash"].as_ref().expect("$dash").ptr_eq(&dash));
    assert_eq!(tree::write(&mut read).expect("rewrites"), bytes);
}
