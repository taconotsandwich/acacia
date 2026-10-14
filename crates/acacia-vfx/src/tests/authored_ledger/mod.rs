//! Authored-vs-consumed ledger for everything this crate lets an author set.
//!
//! Every authored field carries exactly one claim here, naming the code that
//! reads it. A field with no claim fails
//! [`every_authored_field_carries_exactly_one_consumption_claim`], so authoring
//! surface cannot be added without saying what consumes it; a claim with no
//! field fails the same test from the other side, so a deleted field cannot
//! leave a claim behind. The claims that are short of `Consumed` are pinned as
//! a set by [`the_unconsumed_authored_surface_is_exactly_what_is_recorded`], so
//! closing a gap — or opening one — is a deliberate edit.
//!
//! The authored names are read out of the crate, never hand-copied: component
//! fields come from the descriptors [`register_emitter_descriptors`] puts in a
//! fresh [`NodeComponentRegistry`], and document keys come from serializing the
//! authored types themselves.
//!
//! Enum payloads ([`crate::effect::EmitterShapeDesc`],
//! [`crate::effect::ModifierDesc`]) are deliberately out of scope: `to_shape_3d`,
//! `to_shape_2d` and `to_modifier` destructure every variant field by name, so
//! adding one there is a compile error rather than a silent drop.
//!
//! Neither backend authors a particle *start* color: the GPU spawn kernel writes
//! the constant `SimParams::start_color` (white) and the CPU spawn path writes
//! the same `DEFAULT_PARTICLE_COLOR`, so the white start is a shared default
//! rather than a dropped authored field. Authored color reaches both backends
//! through the `ColorOverLifetime` modifier.

use std::collections::{BTreeMap, BTreeSet};

use acacia_node::NodeComponentRegistry;
use serde::Serialize;

use crate::budget::CullingConfig;
use crate::effect::{Burst, ParticleEffect, SubEmitterDesc};
use crate::events::{CollisionConfig, EventConfig};
use crate::lod::LodConfig;
use crate::node_descriptors::register_emitter_descriptors;

/// How an authored field reaches shipping behavior.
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

/// Claims for the authored fields of both emitter components (they declare the
/// same five).
const EMITTER_CLAIMS: &[Entry] = &[
    ("auto_play", Claim::Consumed("from_authored derives the initial EmitterState, the one construction chokepoint the serde shadow routes through")),
    ("backend", Claim::Consumed("emitter::components::effective_backend routes it at runtime without rewriting it: simulate::core skips GPU emitters, render::prepare skips non-CPU emitters, render_gpu::compute admits the GPU ones")),
    ("effect", Claim::Consumed("render::view::resolve_effect_ref and the simulate systems resolve the asset every frame")),
    ("max_particles", Claim::Consumed("emitter::components::effective_capacity overrides the effect's cap when non-zero; simulate::core, render::prepare and render_gpu::compute all size from that one value")),
    ("seed", Claim::Consumed("simulate::core seeds the per-step Rng; the GPU spawn step carries it into SimParams")),
];

/// Claims for the authored fields of the `ParticleEffect` asset.
const EFFECT_CLAIMS: &[Entry] = &[
    ("bursts", Claim::Consumed("spawn::burst_spawn_count, from both the CPU simulate step and the GPU spawn step")),
    ("collision", Claim::Consumed("simulate::core sweeps each step and simulate::collision applies the contact response")),
    ("culling", Claim::Consumed("budget::should_simulate_while_culled gates the simulate step")),
    ("events", Claim::Consumed("simulate::core fills the emitter's death and collision event queues")),
    ("lifetime_range", Claim::Consumed("spawn sampling on the CPU, gpu::SimParams::from_effect on the GPU")),
    ("lod", Claim::Consumed("lod::lod_spawn_scale scales the spawn rate in simulate::core and in the GPU spawn step")),
    ("max_particles", Claim::Consumed("emitter::components::effective_capacity caps every emitter whose own cap is 0 on both backends, and emitter::sub_emitters caps a child with it")),
    ("modifiers", Claim::Partial("modifiers drive simulate::core and gpu::SimParams/OverLifetimeLuts; TextureSheetAnimation has no GPU sim block (gpu::variant::modifier_define) and the GPU billboard samples the whole texture, so sheet animation is CPU-only")),
    ("render_mode", Claim::Partial("render_mode picks the draw in render::view::emitter_draw_for_mode, and render_gpu::routing sends Trail, Mesh and StretchedBillboard to the CPU backend; the stretch is one view-wide value (render::view::max_active_stretch_3d), so once any emitter is StretchedBillboard every billboard in that view stretches")),
    ("shape", Claim::Consumed("spawn position sampling on the CPU, gpu::SimParams::from_effect plus shape::resolve_mesh_sample_data on the GPU")),
    ("soft_distance", Claim::Gap("soft_distance has no reader at all: the depth fade needs the scene depth texture bound to the particle pass, which render.rs records as an open TODO")),
    ("sorting", Claim::Consumed("render::prepare sorts PerParticle instances back-to-front, render::resources::emitter_draw_order draws PerEmitter and PerParticle emitters back-to-front against each other, and render_gpu::routing hands PerParticle to the CPU backend")),
    ("spawn_rate", Claim::Consumed("spawn::rate_spawn_count, from both the CPU simulate step and the GPU spawn step")),
    ("speed_range", Claim::Consumed("spawn sampling on the CPU, gpu::SimParams::from_effect on the GPU")),
    ("sub_emitters", Claim::Consumed("emitter::sub_emitters releases the children; render_gpu::routing hands an effect that authors any to the CPU backend")),
    ("texture", Claim::Consumed("render::view::effect_texture binds it for both backends, and the loader registers it as a load dependency")),
];

/// The 3D-only half of the effect's authored fields.
#[cfg(feature = "particles3d")]
const EFFECT_CLAIMS_PARTICLES3D: &[Entry] = &[
    ("mesh", Claim::Consumed("render::view::effect_mesh instances it for RenderMode::Mesh, and the loader registers it as a load dependency")),
];

const BURST_CLAIMS: &[Entry] = &[
    (
        "count",
        Claim::Consumed("spawn::burst_spawn_count multiplies every fire by it"),
    ),
    (
        "cycles",
        Claim::Consumed("spawn::burst_fires_in_window schedules cycles + 1 fires"),
    ),
    (
        "interval",
        Claim::Consumed("spawn::burst_fires_in_window spaces those fires by it"),
    ),
    (
        "time",
        Claim::Consumed("spawn::burst_fires_in_window places the first fire at it"),
    ),
];

const SUB_EMITTER_CLAIMS: &[Entry] = &[
    (
        "count",
        Claim::Consumed("emitter::sub_emitters releases that many particles per firing"),
    ),
    (
        "effect",
        Claim::Consumed(
            "sub_emitter::sync_states resolves the child asset each release spawns from",
        ),
    ),
    (
        "event",
        Claim::Consumed(
            "sub_emitter::authored_events selects which parent-particle events are recorded",
        ),
    ),
];

const LOD_CLAIMS: &[Entry] = &[
    ("factor", Claim::Consumed("lod::lod_spawn_scale returns it as the spawn multiplier in the reduced band")),
    ("far", Claim::Partial("far ends the reduced band in lod::lod_spawn_scale, so nothing spawns past it, but the renderer does not additionally skip the emitter — lod.rs records that half as a later unit")),
    ("near", Claim::Consumed("lod::lod_spawn_scale holds the full spawn rate up to it")),
];

const EVENT_CLAIMS: &[Entry] = &[
    (
        "collision",
        Claim::Consumed("simulate::core runs the swept query and pushes ParticleCollisionEvent"),
    ),
    (
        "death",
        Claim::Consumed("simulate::core pushes ParticleDeathEvent from the kill pass"),
    ),
];

const COLLISION_CLAIMS: &[Entry] = &[
    ("bounce", Claim::Consumed("simulate::collision::apply_collision_response reflects the normal velocity by it")),
    ("dampen", Claim::Consumed("simulate::collision::apply_collision_response removes that share of the speed at a contact")),
    ("layers", Claim::Consumed("the swept raycast in simulate::core masks colliders with it")),
    ("lifetime_loss", Claim::Consumed("simulate::collision::apply_collision_response ages the particle by that share of its lifetime per contact")),
    ("response", Claim::Consumed("simulate::core applies the contact response only when set, and render_gpu::routing reads it to hand the emitter to the CPU backend")),
];

const CULLING_CLAIMS: &[Entry] = &[(
    "simulate_off_screen",
    Claim::Consumed(
        "budget::should_simulate_while_culled decides whether a culled emitter keeps simulating",
    ),
)];

/// The authored surface that is not fully consumed today, as
/// `(subject, field, category)`. Pinned so that closing one of these — or
/// letting a new one in — has to be written down here.
const UNCONSUMED_SURFACE: &[(&str, &str, &str)] = &[
    ("LodConfig", "far", "partial"),
    ("ParticleEffect", "modifiers", "partial"),
    ("ParticleEffect", "render_mode", "partial"),
    ("ParticleEffect", "soft_distance", "gap"),
];

/// One authored surface: what it is called, the field names an author can set,
/// and the claim each of those fields carries.
struct Surface {
    subject: &'static str,
    authored: BTreeSet<String>,
    ledger: BTreeMap<&'static str, Claim>,
}

fn surfaces() -> Vec<Surface> {
    let mut surfaces = registered_component_surfaces();
    surfaces.push(surface(
        "ParticleEffect",
        document_keys(&ParticleEffect::default(), "ParticleEffect"),
        effect_claims(),
    ));
    for (subject, authored, claims) in [
        (
            "Burst",
            document_keys(&Burst::default(), "Burst"),
            vec![BURST_CLAIMS],
        ),
        (
            "SubEmitterDesc",
            document_keys(&SubEmitterDesc::default(), "SubEmitterDesc"),
            vec![SUB_EMITTER_CLAIMS],
        ),
        (
            "LodConfig",
            document_keys(&LodConfig::default(), "LodConfig"),
            vec![LOD_CLAIMS],
        ),
        (
            "EventConfig",
            document_keys(&EventConfig::default(), "EventConfig"),
            vec![EVENT_CLAIMS],
        ),
        (
            "CollisionConfig",
            document_keys(&CollisionConfig::default(), "CollisionConfig"),
            vec![COLLISION_CLAIMS],
        ),
        (
            "CullingConfig",
            document_keys(&CullingConfig::default(), "CullingConfig"),
            vec![CULLING_CLAIMS],
        ),
    ] {
        surfaces.push(surface(subject, authored, validated(&claims, subject)));
    }
    surfaces
}

/// Every component this crate registers, with the fields its descriptor
/// declares unioned with the keys its authored document carries.
fn registered_component_surfaces() -> Vec<Surface> {
    let mut registry = NodeComponentRegistry::new();
    register_emitter_descriptors(&mut registry);
    registry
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
            surface(subject, authored, validated(&[EMITTER_CLAIMS], subject))
        })
        .collect()
}

/// The authored document keys of a registered component. An unrecognized name
/// is a component that was registered without being brought into this ledger.
fn component_document_keys(subject: &str) -> BTreeSet<String> {
    match subject {
        #[cfg(feature = "particles3d")]
        "ParticleSystem3D" => document_keys(&crate::ParticleSystem3D::default(), subject),
        #[cfg(feature = "particles2d")]
        "ParticleSystem2D" => document_keys(&crate::ParticleSystem2D::default(), subject),
        other => panic!(
            "the consumption ledger has no authored document for the registered component `{other}`"
        ),
    }
}

fn effect_claims() -> BTreeMap<&'static str, Claim> {
    #[cfg(feature = "particles3d")]
    let blocks: &[&[Entry]] = &[EFFECT_CLAIMS, EFFECT_CLAIMS_PARTICLES3D];
    #[cfg(not(feature = "particles3d"))]
    let blocks: &[&[Entry]] = &[EFFECT_CLAIMS];
    validated(blocks, "ParticleEffect")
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
