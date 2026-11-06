//! Authored-vs-consumed ledger for everything this crate lets an author set.
//!
//! Every authored field carries exactly one claim here, naming the code that
//! reads it. A field with no claim fails
//! [`every_authored_field_carries_exactly_one_consumption_claim`], so authoring
//! surface cannot be added without saying what consumes it; a claim with no
//! field fails the same test from the other side, so a deleted field cannot
//! leave a claim behind. The claims that are short of `Consumed` are pinned as
//! a set by [`the_unconsumed_authored_surface_is_exactly_what_is_recorded`],
//! which is empty today: every field a cloth authors reaches the solver.
//!
//! The authored names are read out of the crate, never hand-copied: component
//! fields come from the descriptor [`register_cloth_descriptor`] puts in a fresh
//! [`NodeComponentRegistry`], the nested skinning-coefficient fields come from
//! that same descriptor, and document keys come from serializing the authored
//! types themselves.

use std::collections::{BTreeMap, BTreeSet};

use acacia_api_desc as desc;
use acacia_node::NodeComponentRegistry;
use serde::Serialize;

use crate::ClothData;
use crate::cloth_data::ClothSkinningCoefficient;
use crate::node_descriptor::register_cloth_descriptor;

/// How an authored field reaches shipping behavior.
///
/// `Partial` and `Gap` carry no entry today — every field a cloth authors is
/// read — and stay declared so that recording one is an edit to the ledger
/// rather than a redesign of it.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Claim {
    /// Read by shipping code; the locus names where.
    Consumed(&'static str),
    /// Read on some paths only; the locus names where, and what is left out.
    Partial(&'static str),
    /// Authored and read nowhere; the locus says what is missing.
    Gap(&'static str),
}

impl Claim {
    /// The machine-checkable half of the claim.
    fn category(self) -> &'static str {
        match self {
            Claim::Consumed(_) => "consumed",
            Claim::Partial(_) => "partial",
            Claim::Gap(_) => "gap",
        }
    }

    /// The human-readable half of the claim.
    fn locus(self) -> &'static str {
        match self {
            Claim::Consumed(locus) | Claim::Partial(locus) | Claim::Gap(locus) => locus,
        }
    }
}

type Entry = (&'static str, Claim);

/// Claims for the authored fields of the `Cloth` component.
const CLOTH_CLAIMS: &[Entry] = &[
    (
        "bend_constraints",
        Claim::Consumed(
            "solver::simulate solves them each substep through constraint::solve_bend_constraints",
        ),
    ),
    (
        "bend_stiffness",
        Claim::Consumed(
            "solver::simulate hands it to constraint::solve_bend_constraints as the correction share",
        ),
    ),
    (
        "coefficients",
        Claim::Consumed(
            "generate::vertex_inv_mass pins from it and the contact stage reads it through collision::vertex_collision_radius",
        ),
    ),
    (
        "damping",
        Claim::Consumed("solver::simulate scales every particle's velocity by one minus it"),
    ),
    (
        "external_acceleration",
        Claim::Consumed("solver::simulate adds it to the per-substep acceleration"),
    ),
    (
        "friction",
        Claim::Consumed(
            "solver::simulate carries it into ContactParams, which rubs that share off the tangential motion at a contact",
        ),
    ),
    (
        "gravity",
        Claim::Consumed(
            "solver::simulate adds it to the per-substep acceleration when use_gravity is set",
        ),
    ),
    (
        "mesh",
        Claim::Consumed(
            "mesh_source::cloth_geometry_system regenerates the particles and constraints whenever it names a mesh other than the generated one",
        ),
    ),
    (
        "particles",
        Claim::Consumed(
            "solver::simulate integrates them; generate::apply_pinning fixes the pinned ones",
        ),
    ),
    (
        "self_collision_distance",
        Claim::Consumed(
            "solver::simulate runs self_collision::solve_self_collisions at it, and skips the pass at zero",
        ),
    ),
    (
        "solver_frequency",
        Claim::Consumed("solver::simulate splits each tick into that many constraint substeps"),
    ),
    (
        "stretch_constraints",
        Claim::Consumed(
            "solver::simulate solves them each substep through constraint::solve_distance_constraints",
        ),
    ),
    (
        "stretch_stiffness",
        Claim::Consumed(
            "solver::simulate hands it to constraint::solve_distance_constraints as the correction share",
        ),
    ),
    (
        "use_gravity",
        Claim::Consumed("solver::simulate applies gravity only when it is set"),
    ),
    (
        "world_collision_distance",
        Claim::Consumed(
            "solver::simulate carries it into ContactParams as the collider skin thickness",
        ),
    ),
];

/// Claims for the authored fields of one entry of `Cloth::coefficients`.
const COEFFICIENT_CLAIMS: &[Entry] = &[
    (
        "collision_sphere_distance",
        Claim::Consumed(
            "collision::vertex_collision_radius holds the vertex that much further off every body collider",
        ),
    ),
    (
        "max_distance",
        Claim::Consumed("generate::vertex_inv_mass pins a vertex whose max_distance is zero"),
    ),
];

/// The authored surface that is not fully consumed today, as
/// `(subject, field, category)`. Empty: everything a cloth authors is read.
/// Pinned so that letting a new one in has to be written down here.
const UNCONSUMED_SURFACE: &[(&str, &str, &str)] = &[];

/// One authored surface: what it is called, the field names an author can set,
/// and the claim each of those fields carries.
struct Surface {
    subject: &'static str,
    authored: BTreeSet<String>,
    ledger: BTreeMap<&'static str, Claim>,
}

fn surfaces() -> Vec<Surface> {
    let mut surfaces = registered_component_surfaces();
    let mut coefficient = document_keys(
        &ClothSkinningCoefficient::default(),
        "ClothSkinningCoefficient",
    );
    coefficient.extend(nested_table_fields("coefficients"));
    surfaces.push(surface(
        "ClothSkinningCoefficient",
        coefficient,
        validated(&[COEFFICIENT_CLAIMS], "ClothSkinningCoefficient"),
    ));
    surfaces
}

/// Every component this crate registers, with the fields its descriptor
/// declares unioned with the keys its authored document carries.
fn registered_component_surfaces() -> Vec<Surface> {
    registry()
        .descriptors()
        .map(|descriptor| {
            let subject = descriptor.name;
            let mut authored: BTreeSet<String> = descriptor
                .component_descriptor
                .fields
                .iter()
                .map(|field| field.name.clone())
                .collect();
            authored.extend(component_document_keys(subject));
            surface(subject, authored, validated(&[CLOTH_CLAIMS], subject))
        })
        .collect()
}

/// The authored document keys of a registered component. An unrecognized name
/// is a component that was registered without being brought into this ledger.
fn component_document_keys(subject: &str) -> BTreeSet<String> {
    match subject {
        "Cloth" => document_keys(&ClothData::default(), subject),
        other => panic!(
            "the consumption ledger has no authored document for the registered component `{other}`"
        ),
    }
}

/// The fields the `Cloth` descriptor declares inside an array-of-table field,
/// so a nested editor-visible field is claimed too.
fn nested_table_fields(field_name: &str) -> BTreeSet<String> {
    let registry = registry();
    let descriptor = registry.get_by_name("Cloth").expect("Cloth is registered");
    let field = descriptor
        .component_descriptor
        .fields
        .iter()
        .find(|field| field.name == field_name)
        .unwrap_or_else(|| panic!("Cloth declares a `{field_name}` field"));
    let desc::FieldType::Array { element } = &field.ty else {
        panic!("`{field_name}` must author an array");
    };
    let desc::FieldType::Table { fields } = &**element else {
        panic!("`{field_name}` must author an array of tables");
    };
    fields.iter().map(|field| field.name.clone()).collect()
}

fn registry() -> NodeComponentRegistry {
    let mut registry = NodeComponentRegistry::new();
    register_cloth_descriptor(&mut registry);
    registry
}

fn surface(
    subject: &'static str,
    authored: BTreeSet<String>,
    ledger: BTreeMap<&'static str, Claim>,
) -> Surface {
    Surface {
        subject,
        authored,
        ledger,
    }
}

/// The keys an authored document of `value` carries, which is the on-disk
/// authoring surface of its type.
fn document_keys<T: Serialize>(value: &T, subject: &str) -> BTreeSet<String> {
    match serde_json::to_value(value) {
        Ok(serde_json::Value::Object(fields)) => fields.keys().cloned().collect(),
        Ok(other) => panic!("{subject} must author a table of fields, not `{other}`"),
        Err(error) => panic!("{subject} must serialize into its authored document: {error}"),
    }
}

/// Merge the declared blocks into one ledger, requiring each block to be
/// strictly sorted and no field to be claimed twice.
fn validated(blocks: &[&[Entry]], subject: &str) -> BTreeMap<&'static str, Claim> {
    let mut ledger: BTreeMap<&'static str, Claim> = BTreeMap::new();
    for block in blocks {
        let mut previous: Option<&str> = None;
        for &(field, claim) in *block {
            assert!(
                previous.is_none_or(|previous| previous < field),
                "the {subject} consumption ledger must be strictly sorted and unique at `{field}`"
            );
            previous = Some(field);
            assert!(
                ledger.insert(field, claim).is_none(),
                "the {subject} consumption ledger claims `{field}` twice"
            );
        }
    }
    ledger
}

#[test]
fn every_authored_field_carries_exactly_one_consumption_claim() {
    for surface in surfaces() {
        let subject = surface.subject;
        let claimed: BTreeSet<String> = surface
            .ledger
            .keys()
            .map(|field| (*field).to_owned())
            .collect();
        let unclaimed: Vec<&String> = surface.authored.difference(&claimed).collect();
        assert!(
            unclaimed.is_empty(),
            "every authored {subject} field must carry exactly one consumption claim; unclaimed={unclaimed:?}"
        );
        let stale: Vec<&String> = claimed.difference(&surface.authored).collect();
        assert!(
            stale.is_empty(),
            "the {subject} consumption ledger claims fields {subject} no longer authors: {stale:?}"
        );
    }
}

#[test]
fn every_consumption_claim_names_where_the_field_is_read() {
    for surface in surfaces() {
        let subject = surface.subject;
        for (&field, &claim) in &surface.ledger {
            let locus = claim.locus();
            let category = claim.category();
            assert!(
                !locus.is_empty() && locus == locus.trim() && !locus.chars().any(char::is_control),
                "the {category} claim on {subject}::{field} needs a non-empty single-line locus"
            );
            assert!(
                matches!(claim, Claim::Consumed(_)) || locus.contains(field),
                "the {category} claim on {subject}::{field} must name `{field}` and say what is left out"
            );
        }
    }
}

#[test]
fn the_unconsumed_authored_surface_is_exactly_what_is_recorded() {
    let mut unconsumed: Vec<(&str, &str, &str)> = Vec::new();
    for surface in surfaces() {
        for (&field, &claim) in &surface.ledger {
            if !matches!(claim, Claim::Consumed(_)) {
                unconsumed.push((surface.subject, field, claim.category()));
            }
        }
    }
    unconsumed.sort_unstable();
    assert_eq!(
        unconsumed.as_slice(),
        UNCONSUMED_SURFACE,
        "the authored surface that is not fully consumed has moved; record it here with an honest note rather than leaving it implicit"
    );
}
