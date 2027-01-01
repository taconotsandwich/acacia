use alloc::collections::BTreeSet;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::{DescriptorError, DescriptorId, DescriptorKey, DescriptorRef, FieldDescriptor};

#[cfg(feature = "authoring")]
use serde::{Deserialize, Serialize};

#[cfg(feature = "authoring")]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ComponentCategory {
    Core,
    Rendering,
    Physics,
    Audio,
    Animation,
    Input,
    #[serde(rename = "ui")]
    UI,
    Scripting,
    Editor,
    Tooling,
    Custom(String),
}

/// The node dimension a component requires to function.
///
/// A node has exactly one dimension kind (general, 2D, or 3D); a general node
/// carries no transform of any kind. A component that needs a position in any of
/// its modes is `Requires2D`/`Requires3D` and may only attach to a node of that
/// dimension; `Any` components function without a transform and may attach to a
/// general node (they may still consume a transform opportunistically when one is
/// present, e.g. `UICanvas` world-space mode).
///
/// The model is dimension-open: a future kind (e.g. 4D) is one new variant.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "authoring", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "authoring", serde(rename_all = "camelCase"))]
pub enum ComponentDimension {
    /// Functions on any node; the only dimension a general node accepts.
    #[default]
    Any,
    /// Requires a 2D node (carries `Transform2D`).
    Requires2D,
    /// Requires a 3D node (carries `Transform3D`).
    Requires3D,
}

/// The roles of a game, client and server, that something belongs to.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "authoring", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "authoring", serde(rename_all = "camelCase"))]
pub enum RoleScope {
    /// Belongs to both roles.
    #[default]
    Any,
    /// Belongs to the client only.
    Client,
    /// Belongs to the server only.
    Server,
}

impl RoleScope {
    /// Whether what has this scope belongs to all of `role`: `Any` includes
    /// every scope, and one role includes only itself.
    pub fn includes(self, role: Self) -> bool {
        self == Self::Any || self == role
    }

    /// The scope as node files and descriptors write it.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Any => "any",
            Self::Client => "client",
            Self::Server => "server",
        }
    }
}

#[cfg(feature = "authoring")]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ComponentClassification {
    pub authoring: bool,
    pub runtime_only: bool,
    pub hidden: bool,
    pub serializable: bool,
    pub script_visible: bool,
}

#[cfg(feature = "authoring")]
impl ComponentClassification {
    pub const fn authoring() -> Self {
        Self {
            authoring: true,
            runtime_only: false,
            hidden: false,
            serializable: true,
            script_visible: true,
        }
    }

    pub const fn runtime_only() -> Self {
        Self {
            authoring: false,
            runtime_only: true,
            hidden: true,
            serializable: false,
            script_visible: false,
        }
    }

    pub const fn hidden_serializable() -> Self {
        Self {
            authoring: false,
            runtime_only: false,
            hidden: true,
            serializable: true,
            script_visible: false,
        }
    }
}

#[cfg(feature = "authoring")]
impl Default for ComponentClassification {
    fn default() -> Self {
        Self::authoring()
    }
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "authoring", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "authoring", serde(rename_all = "camelCase", deny_unknown_fields))]
pub struct ComponentDescriptor {
    pub id: DescriptorId,
    pub key: DescriptorKey,
    pub name: String,
    #[cfg(feature = "authoring")]
    pub display_name: String,
    #[cfg(feature = "authoring")]
    pub category: ComponentCategory,
    #[cfg(feature = "authoring")]
    pub classification: ComponentClassification,
    /// Where the component sits within its category in the add-component
    /// picker: lower first, ties broken by display name.
    #[cfg(feature = "authoring")]
    #[serde(default, skip_serializing_if = "is_zero")]
    pub menu_order: i32,
    /// The component's documentation page: an absolute http(s) URL.
    #[cfg(feature = "authoring")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub help_url: Option<String>,
    /// An `EditorIcons` name or a project asset path under `assets/`.
    #[cfg(feature = "authoring")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Whether a viewport pick on a descendant selects the node carrying this
    /// component first.
    #[cfg(feature = "authoring")]
    #[serde(default, skip_serializing_if = "core::ops::Not::not")]
    pub selection_base: bool,
    /// The node dimension this component requires. Builtin descriptors classify
    /// this explicitly at construction so omitting it is a compile error.
    pub dimension: ComponentDimension,
    /// The roles whose games this component belongs to. A build for another
    /// role leaves it off the nodes that carry it.
    #[cfg_attr(feature = "authoring", serde(default, skip_serializing_if = "is_any_role"))]
    pub role: RoleScope,
    #[cfg_attr(feature = "authoring", serde(default, skip_serializing_if = "Vec::is_empty"))]
    pub required: Vec<DescriptorRef>,
    /// The component groups this component is a member of. A group is a key
    /// with no component of its own (a parent type such as
    /// `acacia.particles3d.ParticleSystem3D`) that any member stands in for:
    /// a reference typed by the group accepts a node carrying any member.
    #[cfg_attr(feature = "authoring", serde(default, skip_serializing_if = "Vec::is_empty"))]
    pub groups: Vec<DescriptorRef>,
    #[cfg_attr(feature = "authoring", serde(default, skip_serializing_if = "Option::is_none"))]
    pub layout_hash: Option<u64>,
    #[cfg_attr(feature = "authoring", serde(default, skip_serializing_if = "Vec::is_empty"))]
    pub fields: Vec<FieldDescriptor>,
    /// Whether the component's type declares enablement, so a node can carry
    /// an enabled flag for it. The world's registration of the type is the
    /// source; a descriptor built on its own leaves it false.
    #[cfg_attr(feature = "authoring", serde(default, skip_serializing_if = "core::ops::Not::not"))]
    pub enableable: bool,
}

impl ComponentDescriptor {
    pub fn new(key: DescriptorKey, name: impl Into<String>, dimension: ComponentDimension) -> Self {
        Self {
            id: key.descriptor_id(),
            key,
            name: name.into(),
            #[cfg(feature = "authoring")]
            display_name: String::new(),
            #[cfg(feature = "authoring")]
            category: ComponentCategory::Custom(String::new()),
            #[cfg(feature = "authoring")]
            classification: ComponentClassification::default(),
            #[cfg(feature = "authoring")]
            menu_order: 0,
            #[cfg(feature = "authoring")]
            help_url: None,
            #[cfg(feature = "authoring")]
            icon: None,
            #[cfg(feature = "authoring")]
            selection_base: false,
            dimension,
            role: RoleScope::Any,
            required: Vec::new(),
            groups: Vec::new(),
            layout_hash: None,
            fields: Vec::new(),
            enableable: false,
        }
    }

    #[cfg(feature = "authoring")]
    pub fn with_authoring(
        mut self,
        display_name: impl Into<String>,
        category: ComponentCategory,
        classification: ComponentClassification,
    ) -> Self {
        self.display_name = display_name.into();
        self.category = category;
        self.classification = classification;
        self
    }

    pub fn with_icon(self, _icon: &str) -> Self {
        #[cfg(feature = "authoring")]
        {
            Self {
                icon: Some(_icon.into()),
                ..self
            }
        }
        #[cfg(not(feature = "authoring"))]
        self
    }

    /// Make this component a member of the group `group`.
    pub fn in_group(mut self, group: DescriptorKey) -> Self {
        self.groups.push(DescriptorRef::new(group));
        self
    }

    pub fn validate(&self) -> Result<(), DescriptorError> {
        let expected = self.key.descriptor_id();
        if self.id != expected {
            return Err(DescriptorError::IdMismatch {
                key: self.key.clone(),
                expected,
                actual: self.id,
            });
        }

        if self.groups.iter().any(|group| group.key == self.key) {
            return Err(DescriptorError::SelfGroup {
                descriptor: self.key.clone(),
            });
        }

        let mut seen = BTreeSet::new();
        for field in &self.fields {
            if !seen.insert(field.name.as_str()) {
                return Err(DescriptorError::DuplicateField {
                    descriptor: self.key.clone(),
                    field: field.name.clone(),
                });
            }
            field.ty.validate_reference_contracts(&self.key, &field.name)?;
        }

        #[cfg(feature = "authoring")]
        self.validate_presentation()?;

        Ok(())
    }

    #[cfg(feature = "authoring")]
    fn validate_presentation(&self) -> Result<(), DescriptorError> {
        if let Some(icon) = &self.icon
            && let Some(reason) = if crate::EditorIcons::name(icon).is_some() {
                None
            } else if icon.starts_with("editor:") {
                Some("unknown editor icon")
            } else {
                project_asset_path_error(icon)
            }
        {
            return Err(DescriptorError::InvalidIcon {
                descriptor: self.key.clone(),
                icon: icon.clone(),
                reason,
            });
        }
        if let Some(url) = &self.help_url
            && !is_absolute_http_url(url)
        {
            return Err(DescriptorError::InvalidHelpUrl {
                descriptor: self.key.clone(),
                url: url.clone(),
            });
        }
        Ok(())
    }
}

#[cfg(feature = "authoring")]
fn is_zero(value: &i32) -> bool {
    *value == 0
}

#[cfg(feature = "authoring")]
fn is_any_role(role: &RoleScope) -> bool {
    *role == RoleScope::Any
}

/// Why `path` is not a normalized project asset path (`assets/` then one or
/// more segments, forward slashes, no `.` or `..`), or `None` when it is one.
pub fn project_asset_path_error(path: &str) -> Option<&'static str> {
    if path.chars().any(|c| (c.is_whitespace() && c != ' ') || c.is_control()) || path.trim() != path {
        return Some("it has padding or control characters");
    }
    if path.contains('\\') {
        return Some("it must use forward slashes");
    }
    let Some(rest) = path.strip_prefix("assets/") else {
        return Some("it must start with assets/");
    };
    if rest
        .split('/')
        .any(|segment| segment.is_empty() || segment == "." || segment == "..")
    {
        return Some("it must name a file without empty, . or .. segments");
    }
    None
}

/// Whether `url` is `http://` or `https://` followed by a host and nothing
/// that needs escaping.
pub fn is_absolute_http_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://")) else {
        return false;
    };
    let host_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    host_end > 0 && !url.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// Default component type names mapped to their canonical descriptor keys.
///
/// Every component an engine package registers has its row: a script names a
/// component it requires by type name, and reaches the registration only
/// through this table.
///
/// Single source of truth shared by the runtime node registry and C# binding
/// generation (`dotnet/Acacia/Shared/ComponentDescriptorKeys.g.cs`).
pub const DEFAULT_COMPONENT_DESCRIPTOR_KEYS: &[(&str, &str)] = &[
    ("Transform3D", "acacia.core.Transform3D"),
    ("Transform2D", "acacia.core.Transform2D"),
    ("WorldTransform3D", "acacia.core.WorldTransform3D"),
    ("WorldTransform2D", "acacia.core.WorldTransform2D"),
    ("RenderLayers", "acacia.core.RenderLayers"),
    ("Parent", "acacia.core.Parent"),
    ("Children", "acacia.core.Children"),
    ("Name", "acacia.core.Name"),
    ("Tags", "acacia.core.Tags"),
    ("Disabled", "acacia.core.Disabled"),
    ("NodeRole", "acacia.core.NodeRole"),
    ("Camera3D", "acacia.render3d.Camera3D"),
    ("MeshFilter", "acacia.render3d.MeshFilter"),
    ("MeshRenderer", "acacia.render3d.MeshRenderer"),
    ("InstancedMeshRenderer", "acacia.render3d.InstancedMeshRenderer"),
    ("SkinnedMeshRenderer", "acacia.render3d.SkinnedMeshRenderer"),
    ("BillboardRenderer", "acacia.render3d.BillboardRenderer"),
    ("TextRenderer", "acacia.render.TextRenderer"),
    ("CameraRenderOverrides", "acacia.render.CameraRenderOverrides"),
    ("GizmoRenderer2D", "acacia.gizmos.GizmoRenderer2D"),
    ("GizmoRenderer3D", "acacia.gizmos.GizmoRenderer3D"),
    ("Decal", "acacia.render3d.Decal"),
    // The parent of the CPU and GPU particle systems of a dimension.
    ("ParticleSystem3D", "acacia.particles3d.ParticleSystem3D"),
    ("ParticleSystem2D", "acacia.particles2d.ParticleSystem2D"),
    ("CpuParticleSystem3D", "acacia.particles3d.CpuParticleSystem3D"),
    ("GpuParticleSystem3D", "acacia.particles3d.GpuParticleSystem3D"),
    ("CpuParticleSystem2D", "acacia.particles2d.CpuParticleSystem2D"),
    ("GpuParticleSystem2D", "acacia.particles2d.GpuParticleSystem2D"),
    ("DirectionalLight3D", "acacia.render3d.DirectionalLight3D"),
    ("PointLight3D", "acacia.render3d.PointLight3D"),
    ("SpotLight3D", "acacia.render3d.SpotLight3D"),
    ("RectLight", "acacia.render3d.RectLight"),
    ("DiscLight", "acacia.render3d.DiscLight"),
    ("ReflectionProbe", "acacia.render3d.ReflectionProbe"),
    ("ProbeVolume", "acacia.render3d.ProbeVolume"),
    ("LineRenderer", "acacia.render3d.LineRenderer"),
    ("TrailRenderer", "acacia.render3d.TrailRenderer"),
    ("WaterSurface", "acacia.water.WaterSurface"),
    ("Buoyancy", "acacia.water.Buoyancy"),
    ("Animator3D", "acacia.animation.Animator3D"),
    ("SkeletonRef", "acacia.animation.SkeletonRef"),
    ("SkinRef", "acacia.animation.SkinRef"),
    ("SkinningData", "acacia.animation.SkinningData"),
    ("PoseOutput", "acacia.animation.PoseOutput"),
    ("MorphTargetRef", "acacia.animation.MorphTargetRef"),
    ("MorphWeights", "acacia.animation.MorphWeights"),
    (
        "TransformAnimationTarget3D",
        "acacia.animation.TransformAnimationTarget3D",
    ),
    ("RagdollMapping3D", "acacia.animation.RagdollMapping3D"),
    ("Camera2D", "acacia.render2d.Camera2D"),
    ("SpriteRenderer", "acacia.render2d.SpriteRenderer"),
    ("SpriteAnimator", "acacia.animation.SpriteAnimator"),
    ("Animator2D", "acacia.animation.Animator2D"),
    ("SkeletonRenderer", "acacia.animation.SkeletonRenderer"),
    ("SkeletonShadowCaster", "acacia.animation.SkeletonShadowCaster"),
    ("SocketAttachment2D", "acacia.animation.SocketAttachment2D"),
    (
        "TransformAnimationTarget2D",
        "acacia.animation.TransformAnimationTarget2D",
    ),
    ("SkeletonCollider", "acacia.animation.SkeletonCollider"),
    ("RagdollMapping2D", "acacia.animation.RagdollMapping2D"),
    ("YSort", "acacia.render2d.YSort"),
    ("IsometricSort", "acacia.render2d.IsometricSort"),
    ("ParallaxLayer", "acacia.render2d.ParallaxLayer"),
    ("SortingGroup", "acacia.render2d.SortingGroup"),
    ("SpriteMask", "acacia.render2d.SpriteMask"),
    ("Tilemap2D", "acacia.render2d.Tilemap2D"),
    ("TilemapAnimator", "acacia.render2d.TilemapAnimator"),
    ("Terrain2D", "acacia.terrain.Terrain2D"),
    ("Terrain3D", "acacia.terrain.Terrain3D"),
    ("TerrainStreamingSource", "acacia.terrain.TerrainStreamingSource"),
    ("Tilemap3D", "acacia.tilemap.Tilemap3D"),
    ("Spline3D", "acacia.curve.Spline3D"),
    ("Spline2D", "acacia.curve.Spline2D"),
    ("Zone3D", "acacia.zone.Zone3D"),
    ("Zone2D", "acacia.zone.Zone2D"),
    ("Cloth", "acacia.cloth.Cloth"),
    ("Atmosphere", "acacia.environment.Atmosphere"),
    ("SkyCubemap", "acacia.environment.SkyCubemap"),
    ("VolumetricClouds", "acacia.environment.VolumetricClouds"),
    ("VolumetricFog", "acacia.environment.VolumetricFog"),
    ("Collider3D", "acacia.physics3d.Collider3D"),
    ("Rigidbody3D", "acacia.physics3d.Rigidbody3D"),
    ("CharacterController3D", "acacia.physics3d.CharacterController3D"),
    ("Joint3D", "acacia.physics3d.Joint3D"),
    ("Rigidbody2D", "acacia.physics2d.Rigidbody2D"),
    ("Collider2D", "acacia.physics2d.Collider2D"),
    ("CharacterController2D", "acacia.physics2d.CharacterController2D"),
    ("Joint2D", "acacia.physics2d.Joint2D"),
    ("PointLight2D", "acacia.render2d.PointLight2D"),
    ("SpotLight2D", "acacia.render2d.SpotLight2D"),
    ("DirectionalLight2D", "acacia.render2d.DirectionalLight2D"),
    ("AmbientLight", "acacia.render2d.AmbientLight"),
    ("ShadowCaster", "acacia.render2d.ShadowCaster"),
    ("AudioSource3D", "acacia.audio.AudioSource3D"),
    ("AudioListener3D", "acacia.audio.AudioListener3D"),
    ("AudioSource2D", "acacia.audio.AudioSource2D"),
    ("AudioListener2D", "acacia.audio.AudioListener2D"),
    ("AudioRoom", "acacia.audio.AudioRoom"),
    ("AudioPortal", "acacia.audio.AudioPortal"),
    ("AudioSurface", "acacia.audio.AudioSurface"),
    ("MultiPositionEmitter", "acacia.audio.MultiPositionEmitter"),
    ("UICanvas", "acacia.ui.Canvas"),
    ("NavMeshAgent3D", "acacia.navigation3d.NavMeshAgent3D"),
    ("NavMeshSurface3D", "acacia.navigation3d.NavMeshSurface3D"),
    ("NavMeshObstacle3D", "acacia.navigation3d.NavMeshObstacle3D"),
    ("NavMeshAreaModifier", "acacia.navigation3d.NavMeshAreaModifier"),
    ("OffMeshLink", "acacia.navigation3d.OffMeshLink"),
    ("NavMeshAgent2D", "acacia.navigation2d.NavMeshAgent2D"),
    ("NavMeshSurface2D", "acacia.navigation2d.NavMeshSurface2D"),
    ("NavMeshObstacle2D", "acacia.navigation2d.NavMeshObstacle2D"),
];

pub fn default_descriptor_ref_for_component(name: &str) -> DescriptorRef {
    DescriptorRef::new(default_descriptor_key_for_component(name))
}

pub fn default_descriptor_key_for_component(name: &str) -> DescriptorKey {
    let key = DEFAULT_COMPONENT_DESCRIPTOR_KEYS
        .iter()
        .find_map(|&(component, key)| (component == name).then_some(key))
        .map(ToString::to_string)
        .unwrap_or_else(|| {
            if name.contains("://") || name.starts_with("acacia.") {
                name.to_string()
            } else {
                format!("acacia.component.{name}")
            }
        });
    DescriptorKey::new(key).expect("component descriptor keys must be canonical")
}

#[cfg(feature = "authoring")]
#[macro_export]
macro_rules! component_descriptor {
    ($key:expr, $name:expr, $display_name:expr, $category:expr, $classification:expr, $dimension:expr $(,)?) => {
        $crate::ComponentDescriptor::new($key, $name, $dimension).with_authoring(
            $display_name,
            $category,
            $classification,
        )
    };
}

#[cfg(not(feature = "authoring"))]
#[macro_export]
macro_rules! component_descriptor {
    ($key:expr, $name:expr, $display_name:expr, $category:expr, $classification:expr, $dimension:expr $(,)?) => {
        $crate::ComponentDescriptor::new($key, $name, $dimension)
    };
}
