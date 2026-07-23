//! Shared model-import intermediate representation and emitter.
//!
//! Format frontends (FBX, glTF, ...) parse their source into a
//! [`ModelDocument`] and call [`emit_model`]. The emitter owns the single,
//! authoritative mapping from model data to Acacia assets: primary / sub-asset
//! assignment, byte-stable fragment strings, per-mesh LOD generation, skin
//! top-4 truncation, and node-file synthesis. Two frontends over one emitter
//! guarantee FBX and glTF produce identical asset structures.
//!
//! # Supported formats and versions
//!
//! * **FBX** -- all FBX versions in both ASCII and binary encodings, parsed via
//!   `ufbx` (crate `acacia-fbx`). Meshes, materials (Phong/Lambert mapped to the
//!   PBR pipeline), skins, blend-shape morphs, skeletal animation takes,
//!   cameras, and lights.
//! * **glTF 2.0 / GLB** -- text and binary, parsed via the `gltf` crate (crate
//!   `acacia-gltf`). Meshes, PBR materials with the common KHR extensions,
//!   skins, morph targets, animations, cameras, and punctual lights.
//! * **OBJ / MTL** -- static geometry plus materials, reusing the FBX frontend's
//!   document builder (crate `acacia-import`'s OBJ importer feeds this crate the
//!   externally resolved texture bytes).
//!
//! # Architecture: one IR, one emitter
//!
//! Each frontend is deliberately thin. It converts its parsed source into a
//! [`ModelDocument`] -- a format-neutral bag of nodes, meshes, materials,
//! textures, an optional skeleton, skins, animations, morphs, and diagnostics --
//! and hands it to [`emit_model`]. Because every asset-shaping decision (fragment
//! naming, primary selection, LOD generation, skin truncation, node-file
//! synthesis, material serialization) lives in the emitter and never in a
//! frontend, two formats describing the same model converge on byte-identical
//! outputs *by construction*. Any cross-format divergence can therefore only
//! originate in a frontend's coordinate/unit handling or data extraction, which
//! is exactly what the `acacia-import` `model_parity` integration test pins down.
//!
//! # Sub-asset fragment layout (byte-stable contract)
//!
//! A single source file explodes into one primary asset plus a set of
//! sub-assets addressed by stable *fragment* strings. Downstream ids are derived
//! from these strings, so they are a compatibility contract: changing a fragment
//! string re-keys every dependent asset. The layout:
//!
//! ```text
//! <primary>                     # first of: mesh 0, else skeleton, else material 0, else node file
//! mesh/{i}.mesh                 # each non-primary mesh split (one per material slot / primitive)
//! lod/{j}.mesh                  # generated LOD levels, namespaced under their owning mesh's id
//! skeleton.acskeleton           # the shared skeleton (bincode)
//! animation/{i}.animclip        # one clip per FBX take / glTF animation
//! animation/0.acanimgraph       # a play-clip-0 graph wiring skeleton + clip 0
//! skin/{i}.acskin               # per-mesh skin influences (top-4, renormalized)
//! morph/{i}.acmorph             # per-mesh morph-target set
//! material/{i}.acaciadata       # each PBR/unlit/stylized material envelope
//! texture/{i}.{ext}             # each embedded texture, encoded by the injected texture encoder
//! diagnostics/{name}.txt        # human-readable import notes ("fbx-import" / "gltf-import" / ...)
//! node.acacia                   # the generated node file
//! ```
//!
//! The primary id is assigned to mesh 0 when geometry is emitted (the `mesh`
//! feature); otherwise it falls to the skeleton, then the first material, then
//! the node file, so a materials-only or skeleton-only import still has a primary
//! asset. The node file is the engine's authored placement document -- there is
//! no "scene" concept; a model produces exactly one node file.
//!
//! # Settings sidecars
//!
//! Import behaviour is driven by an optional per-source sidecar sharing one
//! schema ([`ModelImportSettings`]) across every format, only the extension
//! differs: `.fbximport`, `.gltfimport`, `.objimport`. Absent a sidecar the
//! defaults apply. Frontends translate these settings into the document; the
//! emitter itself consumes only `generate_node` and `lod`.
//!
//! ```toml
//! generate_node        = true      # emit the node file
//! import_materials     = true
//! import_animations    = true
//! import_skinning      = true
//! import_morphs        = true
//! animation_sample_rate = 30.0     # resample rate for baked/cubic curves
//! animation_loop       = false
//! scale                = 1.0       # extra uniform scale, folded into root node transforms
//! flip_uv_v            = false
//! material_pipeline    = "pbr"     # "pbr" | "unlit" | "stylized"
//! cubic_spline         = "resample" # "resample" | "keyframes"
//! texture_color_space  = "auto"    # "auto" | "srgb" | "linear"
//!
//! [lod]
//! enabled = true
//! target_ratios = [0.5, 0.25]
//!
//! [textures."wood.png"]            # reference -> project asset id override
//!
//! [materials.MaterialName]         # per-material overrides (base_color, metallic, *_texture, ...)
//! base_color = [0.2, 0.9, 0.3, 1.0]
//! double_sided = true
//! ```
//!
//! # Coordinate and unit conventions (the parity guarantee)
//!
//! Acacia is right-handed, Y-up, with node-forward = local `+Z`, expressed in
//! metres.
//!
//! * **glTF** is natively right-handed Y-up `+Z`-forward, so positions, normals,
//!   and transforms are copied through with no axis change; a non-unit `scale`
//!   setting is folded into each root node's transform.
//! * **FBX** is normalized by `ufbx` to the same right-handed Y-up target with
//!   `SpaceConversion::AdjustTransforms`, which bakes the axis/unit conversion
//!   into node transforms while leaving geometry in object space. A
//!   centimetre-unit file (`UnitScaleFactor = 1`) imported to metres therefore
//!   carries a `0.01` scale on its top node; an axis mismatch would surface as a
//!   sign flip on a node transform.
//!
//! Because both frontends target the same handedness and unit, the same model
//! authored in either format yields the same node transforms. The
//! `model_parity` test proves this with an asymmetric marker node at
//! `(1, 2, -3)` -- a mirrored axis in either frontend would flip a sign there.
//!
//! # Material extension keys
//!
//! Beyond the core PBR keys, [`emit_model`] writes each set extension into the
//! `.acaciadata` envelope (unset keys are omitted). Texture slots serialize as
//! `<slot>_texture` when bound to an embedded/resolved texture asset, or
//! `<slot>_source` when only an unresolved external path is known -- e.g. glTF's
//! resolved base-color image emits `albedo_texture`, while an FBX external
//! reference emits `albedo_source`. Recognized extension keys include:
//! `double_sided`, `emissive_strength`, `ior`, `specular` / `specular_color`
//! (+ textures), `transmission` (+ texture), `thickness`, `attenuation_color`,
//! `attenuation_distance`, `clearcoat` / `clearcoat_roughness` (+ textures),
//! `sheen_color` / `sheen_roughness` (+ textures), `anisotropy_strength` /
//! `anisotropy_rotation` (+ texture), `uv_rotation`, and per-slot `*_sampler`
//! wrap/filter tables.
//!
//! # Known cuts and diagnostics
//!
//! Rather than fail, unsupported inputs are recorded to `diagnostics/{name}.txt`
//! and the affected data is skipped:
//!
//! * **Mesh compression** -- `KHR_draco_mesh_compression` and
//!   `EXT_meshopt_compression` are not decoded; affected primitives are skipped
//!   and diagnosed (a hard error only when compression is *required* and no
//!   uncompressed geometry remains).
//! * **Cubic-spline animation** -- glTF `CUBICSPLINE` channels are, by default,
//!   resampled to dense linear keyframes at `animation_sample_rate`; the
//!   `cubic_spline = "keyframes"` policy instead keeps native value keys (tangents
//!   dropped). The IR carries one interpolation per bone track, so mixed
//!   interpolations resample.
//! * **Multi-clip graph wiring** -- every take/animation becomes its own clip,
//!   but only clip 0 is wired into the generated `animation/0.acanimgraph`;
//!   additional clips are emitted and left for the author to reference.
//! * Divergent per-slot `KHR_texture_transform`, extra UV sets beyond UV0, and
//!   vertex colors are preserved where possible and otherwise diagnosed.

mod document;
mod emit;
mod material;
mod node_build;
mod settings;
mod settings_schema;
mod texture;

pub use document::{
    CameraProjection, ColorSpace, MaterialCore, MaterialExt, MaterialPipeline, MaterialSamplers,
    MaterialTextures, ModelAnimation, ModelBoneTrack, ModelBoneTransform, ModelCamera,
    ModelDocument, ModelInfluence, ModelInterpolation, ModelKeyframe, ModelLight, ModelMaterial,
    ModelMesh, ModelMorph, ModelMorphTrack, ModelNode, ModelSkeleton, ModelSkin, ModelTexture,
    ModelTransform, NodeAttachment, SamplerFilter, SamplerWrap, TextureBinding, TextureSampler,
    TextureSource,
};
pub use emit::emit_model;
pub use settings::{
    CubicSplineMode, LodSettings, MaterialSettingsFile, ModelImportSettings,
    TextureColorSpacePolicy,
};
pub use settings_schema::model_import_settings_schema;
pub use texture::{EncodedTexture, PassthroughEncoder, TextureEncodeRequest, TextureEncoder};
