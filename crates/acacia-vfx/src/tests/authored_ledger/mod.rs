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
//! authored types themselves, with every optional section filled in so it
//! appears.
//!
//! Enum payloads ([`crate::effect::EmitterShapeDesc`],
//! [`crate::effect::ModifierDesc`] and the value modes) are deliberately out
//! of scope: `CompiledShape::compile` and the op compiler destructure every
//! variant field by name, so adding one there is a compile error rather than
//! a silent drop.

use std::collections::{BTreeMap, BTreeSet};

use acacia_core::{AssetId, AssetRef};
use acacia_node::NodeComponentRegistry;
use serde::Serialize;

use crate::budget::CullingConfig;
use crate::effect::{
    Burst, EmissionConfig, InitialValues, LifecycleConfig, MeshRef, ModifierDesc, ParticleEffect,
    RenderConfig, ShapeOptions, StretchConfig, SubEmitterDesc, TrailConfig,
};
use crate::events::{CollisionConfig, EventConfig};
use crate::lod::LodConfig;
use crate::node_descriptors::register_emitter_descriptors;
use crate::parameters::{ParameterDecl, ParameterValue};

/// How an authored field reaches shipping behavior.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Claim {
    /// Read by shipping code; the locus names where.
    Consumed(&'static str),
    /// Read on some paths only; the locus names where, and what is left out.
    /// The frozen surface has no partial field; the variant stays so a new
    /// field can be claimed as one honestly.
    #[allow(dead_code)]
    Partial(&'static str),
    /// Authored and read nowhere; the locus says what is missing. No field
    /// is a gap; the variant stays for the same reason.
    #[allow(dead_code)]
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

/// Claims for the authored fields of every particle system component (they
/// declare the same nine).
const EMITTER_CLAIMS: &[Entry] = &[
    (
        "auto_play",
        Claim::Consumed(
            "from_authored derives the initial playback state, the one construction chokepoint the serde shadow routes through",
        ),
    ),
    (
        "effect",
        Claim::Consumed(
            "render::view::try_resolve_effect_ref and the simulate systems resolve the asset every frame",
        ),
    ),
    (
        "finished_action",
        Claim::Consumed(
            "simulate::systems::report_finished deactivates or despawns the node when the emitter finishes",
        ),
    ),
    (
        "max_particles",
        Claim::Consumed(
            "emitter::components::capacity_for overrides the effect's cap when non-zero; simulate::core, render::prepare and render_gpu::compute all size from that one value",
        ),
    ),
    (
        "parameters",
        Claim::Consumed(
            "emitter::core::resolve_parameters resolves the overrides against the effect's declarations every step on both backends",
        ),
    ),
    (
        "seed",
        Claim::Consumed(
            "random::fold_seed keys every particle's counter-based seed on the CPU; the GPU spawn step carries it into SimParams",
        ),
    ),
    (
        "seed_mode",
        Claim::Consumed(
            "emitter::components::active_seed picks the authored or the drawn seed for each play",
        ),
    ),
    (
        "simulation_speed",
        Claim::Consumed(
            "emitter::components::scaled_dt scales the frame time of the CPU step, the GPU spawn step and the sub-emitters",
        ),
    ),
    (
        "sorting_order",
        Claim::Consumed(
            "render::resources::compare_draws orders emitters by it before camera distance",
        ),
    ),
];

/// Claims for the sections of the `ParticleEffect` asset. Each section's
/// fields carry their own claims below.
const EFFECT_CLAIMS: &[Entry] = &[
    (
        "collision",
        Claim::Consumed(
            "compiled::CompiledEffect keeps it for the swept query; its fields are claimed under CollisionConfig",
        ),
    ),
    (
        "culling",
        Claim::Consumed(
            "budget::should_simulate_while_culled gates the simulate step and the GPU spawn step",
        ),
    ),
    (
        "emission",
        Claim::Consumed(
            "compiled::CompiledEffect::compile lowers it for emitter::playback; its fields are claimed under EmissionConfig",
        ),
    ),
    (
        "events",
        Claim::Consumed("simulate::core fills the emitter's death and collision event queues"),
    ),
    (
        "initial",
        Claim::Consumed(
            "compiled::CompiledEffect::compile lowers it for the spawn step; its fields are claimed under InitialValues",
        ),
    ),
    (
        "lifecycle",
        Claim::Consumed(
            "compiled::CompiledEffect::compile lowers it for emitter::playback; its fields are claimed under LifecycleConfig",
        ),
    ),
    (
        "lod",
        Claim::Consumed(
            "lod::lod_spawn_scale scales the spawn rate in simulate::core and in the GPU spawn step",
        ),
    ),
    (
        "modifiers",
        Claim::Consumed(
            "compiled::ops lowers them to ops that both backends run in authored order: simulate::execute on the CPU, the particle_sim kernel through gpu::program on the GPU",
        ),
    ),
    (
        "parameters",
        Claim::Consumed(
            "compiled::CompiledEffect lays them out as the default values every Binding reads",
        ),
    ),
    (
        "render",
        Claim::Consumed(
            "render::view and render::prepare read it; its fields are claimed under RenderConfig",
        ),
    ),
    (
        "schema",
        Claim::Consumed(
            "effect::decode_effect dispatches on it: absent runs the version-1 upgrade, 2 reads strictly, anything newer is refused",
        ),
    ),
    (
        "shape",
        Claim::Consumed(
            "compiled::shape samples spawn positions on the CPU, gpu::SimParams::from_compiled carries it to the GPU, shape::resolve_mesh_sample_data feeds MeshSurface on both",
        ),
    ),
    (
        "shape_options",
        Claim::Consumed(
            "compiled::shape applies them on the CPU; gpu::program encodes them for the particle_shape sampler of the GPU spawn kernels",
        ),
    ),
    (
        "sub_emitters",
        Claim::Consumed(
            "emitter::sub_emitters releases the children on the CPU; render_gpu releases them from the kernels' event buffers on the GPU",
        ),
    ),
];

const LIFECYCLE_CLAIMS: &[Entry] = &[
    (
        "duration",
        Claim::Consumed("emitter::playback::plan ends each emission cycle at it on both backends"),
    ),
    (
        "looping",
        Claim::Consumed("emitter::playback::plan restarts the cycle or stops emitting at its end"),
    ),
    (
        "max_particles",
        Claim::Consumed(
            "emitter::components::capacity_for caps every emitter whose own cap is 0 on both backends, and sub_emitter::release caps a child with it",
        ),
    ),
    (
        "prewarm",
        Claim::Consumed(
            "simulate::core runs one cycle before the first step on both backends (a GPU emitter records the prewarm steps in its frame plan)",
        ),
    ),
    (
        "simulation_space",
        Claim::Consumed(
            "simulate::core stores Local particles in the emitter frame and render::prepare maps them to world; the GPU kernels read PROGRAM_LOCAL and the step transform",
        ),
    ),
    (
        "start_delay",
        Claim::Consumed(
            "emitter::playback::begin draws it once per play and plan holds emission back by it",
        ),
    ),
];

const EMISSION_CLAIMS: &[Entry] = &[
    (
        "bursts",
        Claim::Consumed(
            "emitter::playback::fire_burst, from both the CPU simulate step and the GPU spawn step",
        ),
    ),
    (
        "rate_over_distance",
        Claim::Consumed(
            "emitter::playback::plan spawns by the distance the emitter moved, on both backends",
        ),
    ),
    (
        "rate_over_time",
        Claim::Consumed("emitter::playback::plan spawns by elapsed time, on both backends"),
    ),
];

const BURST_CLAIMS: &[Entry] = &[
    (
        "count",
        Claim::Consumed("emitter::playback::fire_burst releases that many per fire"),
    ),
    (
        "cycles",
        Claim::Consumed(
            "emitter::playback::fire_burst fires that many times in all (0 repeats forever)",
        ),
    ),
    (
        "interval",
        Claim::Consumed("emitter::playback::fire_burst spaces the fires by it"),
    ),
    (
        "probability",
        Claim::Consumed("emitter::playback::fire_burst rolls it for every fire"),
    ),
    (
        "time",
        Claim::Consumed("emitter::playback::fire_burst places the first fire at it"),
    ),
];

const SHAPE_OPTION_CLAIMS: &[Entry] = &[
    (
        "arc",
        Claim::Consumed("compiled::shape limits Cone and Circle draws to it"),
    ),
    (
        "emit_from",
        Claim::Consumed("compiled::shape picks volume, shell or edge draws by it"),
    ),
    (
        "offset",
        Claim::Consumed("compiled::shape moves every spawn by it"),
    ),
    (
        "randomize_direction",
        Claim::Consumed("compiled::shape blends each direction toward a random one by it"),
    ),
    (
        "rotation",
        Claim::Consumed("compiled::shape turns every spawn and direction by it"),
    ),
    (
        "scale",
        Claim::Consumed("compiled::shape scales every spawn by it"),
    ),
    (
        "spherize_direction",
        Claim::Consumed("compiled::shape blends each direction toward the outward one by it"),
    ),
];

const INITIAL_CLAIMS: &[Entry] = &[
    (
        "angular_velocity",
        Claim::Consumed(
            "simulate::core::initial_values draws it; simulate::execute spins rotation by it",
        ),
    ),
    (
        "color",
        Claim::Consumed(
            "simulate::core::initial_values draws it; gpu::SimParams::from_compiled carries the constant to the GPU",
        ),
    ),
    (
        "lifetime",
        Claim::Consumed(
            "simulate::core::initial_values draws it; gpu::SimParams::from_compiled carries its range to the GPU",
        ),
    ),
    (
        "rotation",
        Claim::Consumed(
            "simulate::core::initial_values draws it; gpu::SimParams::from_compiled carries the constant to the GPU",
        ),
    ),
    (
        "size",
        Claim::Consumed(
            "simulate::core::initial_values draws it; gpu::SimParams::from_compiled carries the constant to the GPU",
        ),
    ),
    (
        "speed",
        Claim::Consumed(
            "simulate::core::spawn_batch draws it; gpu::SimParams::from_compiled carries its range to the GPU",
        ),
    ),
];

const RENDER_CLAIMS: &[Entry] = &[
    (
        "blend",
        Claim::Consumed(
            "render::targets::blend_pipeline_state builds a pipeline per mode; the CPU draws and render::gpu_draw bind the emitter's",
        ),
    ),
    (
        "mesh",
        Claim::Consumed(
            "render::view::effect_mesh instances it for RenderMode::Mesh, and the loader registers it as a load dependency",
        ),
    ),
    (
        "mode",
        Claim::Consumed(
            "mode picks the draw in render::view::emitter_draw_for_mode on the CPU and render_gpu::state::GpuDrawShape on the GPU; StretchedBillboard turns on the emitter's own render::targets::VfxDrawUniform stretch on both",
        ),
    ),
    (
        "sort",
        Claim::Consumed(
            "sort orders emitters in render::draw_order::compare_draws and particles in render::view::particle_draw_order on the CPU and the particle_sort kernel on the GPU",
        ),
    ),
    (
        "stretch",
        Claim::Consumed(
            "render::targets::VfxDrawUniform::for_render reads the section; its fields are claimed under StretchConfig",
        ),
    ),
    (
        "texture",
        Claim::Consumed(
            "render::view::effect_texture binds it for both backends, and the loader registers it as a load dependency",
        ),
    ),
    (
        "trail",
        Claim::Consumed(
            "compiled::CompiledEffect compiles the section; its fields are claimed under TrailConfig",
        ),
    ),
];

const STRETCH_CLAIMS: &[Entry] = &[
    (
        "length_scale",
        Claim::Consumed(
            "VfxDrawUniform::for_render passes it to billboard.wgsl, which lengthens the quad by size * length_scale",
        ),
    ),
    (
        "velocity_scale",
        Claim::Consumed(
            "VfxDrawUniform::for_render passes it to billboard.wgsl, which adds size * speed * velocity_scale to the length",
        ),
    ),
];

const TRAIL_CLAIMS: &[Entry] = &[
    (
        "lifetime",
        Claim::Consumed(
            "compiled::CompiledEffect::trail_interval spaces buffer::ParticleBuffer::record_trail's samples so the ribbon spans it",
        ),
    ),
    (
        "width",
        Claim::Consumed(
            "render::prepare evaluates compiled trail_width along the ribbon for geometry::build_trail_ribbons",
        ),
    ),
];

const SUB_EMITTER_CLAIMS: &[Entry] = &[
    (
        "count",
        Claim::Consumed("sub_emitter::release releases that many particles per firing"),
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

const PARAMETER_CLAIMS: &[Entry] = &[
    (
        "default",
        Claim::Consumed(
            "compiled::CompiledEffect stores it in the parameter slot every Binding reads",
        ),
    ),
    (
        "name",
        Claim::Consumed("compiled::CompiledEffect resolves Binding values against it"),
    ),
];

const LOD_CLAIMS: &[Entry] = &[
    (
        "factor",
        Claim::Consumed(
            "lod::lod_spawn_scale returns it as the spawn multiplier in the reduced band",
        ),
    ),
    (
        "far",
        Claim::Consumed(
            "lod::lod_spawn_scale ends the reduced band at it, so nothing spawns past it",
        ),
    ),
    (
        "near",
        Claim::Consumed("lod::lod_spawn_scale holds the full spawn rate up to it"),
    ),
];

const EVENT_CLAIMS: &[Entry] = &[
    (
        "collision",
        Claim::Consumed("simulate::core captures the swept query's hits as ParticleCollisionEvent"),
    ),
    (
        "death",
        Claim::Consumed("simulate::core pushes ParticleDeathEvent from the kill pass"),
    ),
];

const COLLISION_CLAIMS: &[Entry] = &[
    (
        "bounce",
        Claim::Consumed(
            "simulate::collision::apply_collision_response reflects the normal velocity by it",
        ),
    ),
    (
        "dampen",
        Claim::Consumed(
            "simulate::collision::apply_collision_response removes that share of the speed at a contact",
        ),
    ),
    (
        "layers",
        Claim::Consumed("the swept raycast in simulate::core masks colliders with it"),
    ),
    (
        "lifetime_loss",
        Claim::Consumed(
            "simulate::collision::apply_collision_response ages the particle by that share of its lifetime per contact",
        ),
    ),
    (
        "mode",
        Claim::Consumed(
            "World runs the swept physics query in simulate::core (CPU); Depth runs the particle_collision kernel against the scene depth in render_gpu::collision (3D GPU); validate::capability rejects either on a backend without it",
        ),
    ),
    (
        "response",
        Claim::Consumed(
            "simulate::core and the particle_collision kernel apply the contact response only when set",
        ),
    ),
];

const CULLING_CLAIMS: &[Entry] = &[(
    "simulate_off_screen",
    Claim::Consumed(
        "budget::should_simulate_while_culled decides whether a culled emitter keeps simulating",
    ),
)];

/// The authored surface that is not fully consumed, as
/// `(subject, field, category)`. The surface is frozen with none: every
/// authored field does what it says on every backend that runs it, and
/// letting a partial field in has to be written down here.
const UNCONSUMED_SURFACE: &[(&str, &str, &str)] = &[];

/// An effect with every optional section filled in, so serializing it
/// writes every key an author can set.
fn full_effect() -> ParticleEffect {
    let mut effect = ParticleEffect::default();
    effect.parameters = vec![ParameterDecl::new("p", ParameterValue::Float(1.0))];
    effect.modifiers = vec![ModifierDesc::LinearDrag(crate::effect::DragModifier::new(
        1.0,
    ))];
    effect.lod = Some(LodConfig::default());
    effect.sub_emitters = vec![SubEmitterDesc::default()];
    effect.render = full_render();
    effect
}

/// Render settings with the optional asset references set.
fn full_render() -> RenderConfig {
    RenderConfig {
        texture: AssetRef::new(AssetId::new()),
        mesh: MeshRef::new(AssetId::new()),
        ..Default::default()
    }
}

/// One authored surface: what it is called, the field names an author can set,
/// and the claim each of those fields carries.
struct Surface {
    subject: &'static str,
    authored: BTreeSet<String>,
    ledger: BTreeMap<&'static str, Claim>,
}

fn surfaces() -> Vec<Surface> {
    let mut surfaces = registered_component_surfaces();
    let burst = Burst::once(0.0, 1);
    let parameter = ParameterDecl::new("p", ParameterValue::Float(1.0));
    for (subject, authored, claims) in [
        (
            "ParticleEffect",
            document_keys(&full_effect(), "ParticleEffect"),
            EFFECT_CLAIMS,
        ),
        (
            "LifecycleConfig",
            document_keys(&lifecycle_with_duration(), "LifecycleConfig"),
            LIFECYCLE_CLAIMS,
        ),
        (
            "EmissionConfig",
            document_keys(&EmissionConfig::default(), "EmissionConfig"),
            EMISSION_CLAIMS,
        ),
        ("Burst", document_keys(&burst, "Burst"), BURST_CLAIMS),
        (
            "ShapeOptions",
            document_keys(&ShapeOptions::default(), "ShapeOptions"),
            SHAPE_OPTION_CLAIMS,
        ),
        (
            "InitialValues",
            document_keys(&InitialValues::default(), "InitialValues"),
            INITIAL_CLAIMS,
        ),
        (
            "RenderConfig",
            document_keys(&full_render(), "RenderConfig"),
            RENDER_CLAIMS,
        ),
        (
            "StretchConfig",
            document_keys(&StretchConfig::default(), "StretchConfig"),
            STRETCH_CLAIMS,
        ),
        (
            "TrailConfig",
            document_keys(&TrailConfig::default(), "TrailConfig"),
            TRAIL_CLAIMS,
        ),
        (
            "SubEmitterDesc",
            document_keys(&SubEmitterDesc::default(), "SubEmitterDesc"),
            SUB_EMITTER_CLAIMS,
        ),
        (
            "ParameterDecl",
            document_keys(&parameter, "ParameterDecl"),
            PARAMETER_CLAIMS,
        ),
        (
            "LodConfig",
            document_keys(&LodConfig::default(), "LodConfig"),
            LOD_CLAIMS,
        ),
        (
            "EventConfig",
            document_keys(&EventConfig::default(), "EventConfig"),
            EVENT_CLAIMS,
        ),
        (
            "CollisionConfig",
            document_keys(&CollisionConfig::default(), "CollisionConfig"),
            COLLISION_CLAIMS,
        ),
        (
            "CullingConfig",
            document_keys(&CullingConfig::default(), "CullingConfig"),
            CULLING_CLAIMS,
        ),
    ] {
        surfaces.push(surface(subject, authored, validated(&[claims], subject)));
    }
    surfaces
}

/// Lifecycle settings with the optional duration set.
fn lifecycle_with_duration() -> LifecycleConfig {
    LifecycleConfig {
        duration: Some(1.0),
        ..Default::default()
    }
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
        "CpuParticleSystem3D" => document_keys(&crate::CpuParticleSystem3D::default(), subject),
        #[cfg(feature = "particles3d")]
        "GpuParticleSystem3D" => document_keys(&crate::GpuParticleSystem3D::default(), subject),
        #[cfg(feature = "particles2d")]
        "CpuParticleSystem2D" => document_keys(&crate::CpuParticleSystem2D::default(), subject),
        #[cfg(feature = "particles2d")]
        "GpuParticleSystem2D" => document_keys(&crate::GpuParticleSystem2D::default(), subject),
        other => panic!(
            "the consumption ledger has no authored document for the registered component `{other}`"
        ),
    }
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
