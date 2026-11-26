use crate::schema::{FunctionDesc, ManagedComponentDesc};

pub(super) fn csharp_function_package(function: &FunctionDesc) -> Option<&str> {
    // The render-pipeline natives are compiled under either renderer package
    // (see `emit_rust::ffi_retention_cfg`), so their managed declarations must
    // not be gated on the 3D package alone.
    if function.name.starts_with("acacia_render_pipeline") {
        return Some("internal-render-pipeline");
    }
    let package = function.package.trim();
    if !package.is_empty() {
        return Some(package);
    }
    crate::emit_rust::inferred_ffi_package(function.name.as_str())
}

pub(super) fn csharp_package_condition(package: &str) -> Option<&'static str> {
    match package {
        "acacia-behavior" => {
            Some("!ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_BEHAVIOR")
        }
        "acacia-animation3d" => {
            Some("!ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_ANIMATION3D")
        }
        "acacia-animation2d" => {
            Some("!ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_ANIMATION2D")
        }
        "acacia-audio" => {
            Some("!ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_AUDIO")
        }
        "acacia-cloth" => {
            Some("!ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_CLOTH")
        }
        "acacia-environment3d" => {
            Some("!ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_ENVIRONMENT3D")
        }
        "acacia-physics2d" => {
            Some("!ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS2D")
        }
        "acacia-physics3d" => {
            Some("!ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS3D")
        }
        "acacia-lighting2d" => {
            Some("!ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_LIGHTING2D")
        }
        "acacia-rendering2d" => {
            Some("!ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING2D")
        }
        "acacia-tilemap" => {
            Some("!ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TILEMAP")
        }
        "acacia-tilemap3d" => {
            Some("!ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TILEMAP3D")
        }
        "acacia-rendering3d" => {
            Some("!ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING3D")
        }
        "acacia-ui" => Some("!ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_UI"),
        "acacia-navigation" => {
            Some("!ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_NAVIGATION")
        }
        "acacia-navigation2d" => {
            Some("!ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_NAVIGATION2D")
        }
        "acacia-navigation3d" => {
            Some("!ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_NAVIGATION3D")
        }
        "acacia-particles" => Some(
            "!ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PARTICLES2D || ACACIA_ENGINE_PACKAGE_ACACIA_PARTICLES3D",
        ),
        "acacia-particles2d" => {
            Some("!ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PARTICLES2D")
        }
        "acacia-particles3d" => {
            Some("!ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PARTICLES3D")
        }
        "acacia-video" => {
            Some("!ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_VIDEO")
        }
        "acacia-water" => {
            Some("!ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_WATER")
        }
        "acacia-rendering" => {
            Some("!ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING")
        }
        "acacia-compute" => {
            Some("!ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_COMPUTE")
        }
        "acacia-terrain2d" => {
            Some("!ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TERRAIN2D")
        }
        "acacia-terrain3d" => {
            Some("!ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TERRAIN3D")
        }
        "acacia-cameras" => {
            Some("!ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_CAMERAS")
        }
        "acacia-tweening" => {
            Some("!ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TWEENING")
        }
        "acacia-networking" => {
            Some("!ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_NETWORKING")
        }
        "acacia-persistence" => {
            Some("!ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PERSISTENCE")
        }
        "acacia-collections" => {
            Some("!ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_COLLECTIONS")
        }
        "acacia-window" => {
            Some("!ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_WINDOW")
        }
        "internal-physics" => Some(
            "!ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS2D || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS3D",
        ),
        "internal-navigation" => Some(
            "!ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_NAVIGATION2D || ACACIA_ENGINE_PACKAGE_ACACIA_NAVIGATION3D",
        ),
        "internal-render-pipeline" => Some(
            "!ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING2D || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING3D",
        ),
        "acacia-core" => None,
        "engine" | "editor-core" | "internal-window" | "dimension-2d" | "dimension-3d" => None,
        _ => None,
    }
}

pub(super) fn managed_component_package(component: &ManagedComponentDesc) -> Option<&'static str> {
    match component.name.as_str() {
        "Animator3D" => Some("acacia-animation3d"),
        "AudioSource3D" | "AudioListener3D" | "AudioSource2D" | "AudioListener2D" => {
            Some("acacia-audio")
        }
        "BoxCollider3D"
        | "SphereCollider3D"
        | "CapsuleCollider3D"
        | "CylinderCollider3D"
        | "ConeCollider3D"
        | "MeshCollider3D"
        | "HeightfieldCollider3D"
        | "CharacterController3D"
        | "Rigidbody3D"
        | "FixedJoint3D"
        | "RevoluteJoint3D"
        | "PrismaticJoint3D"
        | "SphericalJoint3D"
        | "RopeJoint3D"
        | "SpringJoint3D" => Some("acacia-physics3d"),
        "Cloth" => Some("acacia-cloth"),
        "Atmosphere" | "SkyCubemap" | "VolumetricClouds" | "VolumetricFog" => {
            Some("acacia-environment3d")
        }
        "Camera3D"
        | "DirectionalLight3D"
        | "PointLight3D"
        | "SpotLight3D"
        | "RectLight"
        | "DiscLight"
        | "ReflectionProbe"
        | "ProbeVolume"
        | "LineRenderer3D"
        | "TrailRenderer3D"
        | "MeshRenderer3D"
        | "MeshFilter3D"
        | "Decal"
        | "SkinnedMeshRenderer3D"
        | "BillboardRenderer" => Some("acacia-rendering3d"),
        "SpriteRenderer" | "Camera2D" => Some("acacia-rendering2d"),
        "Animator2D" => Some("acacia-animation2d"),
        "Tilemap2D" => Some("acacia-tilemap"),
        "Tilemap3D" => Some("acacia-tilemap3d"),
        "Terrain3D" | "TerrainStreamingSource" => Some("acacia-terrain3d"),
        "Terrain2D" => Some("acacia-terrain2d"),
        "PointLight2D" | "DirectionalLight2D" | "AmbientLight2D" | "ShadowCaster2D" => {
            Some("acacia-lighting2d")
        }
        "CpuParticleSystem3D" | "GpuParticleSystem3D" => Some("acacia-particles3d"),
        "CpuParticleSystem2D" | "GpuParticleSystem2D" => Some("acacia-particles2d"),
        "WaterSurface" | "Buoyancy" => Some("acacia-water"),
        "Rigidbody2D"
        | "CharacterController2D"
        | "CircleCollider2D"
        | "BoxCollider2D"
        | "CapsuleCollider2D"
        | "PolygonCollider2D"
        | "EdgeCollider2D"
        | "FixedJoint2D"
        | "RevoluteJoint2D"
        | "PrismaticJoint2D"
        | "DistanceJoint2D"
        | "SpringJoint2D" => Some("acacia-physics2d"),
        "UICanvas" | "TextRenderer" => Some("acacia-ui"),
        "NavMeshAgent3D" | "NavMeshSurface3D" | "NavMeshObstacle3D" => Some("acacia-navigation3d"),
        "NavMeshAgent2D" | "NavMeshSurface2D" | "NavMeshObstacle2D" => Some("acacia-navigation2d"),
        "Transform2D" | "Transform3D" => Some("acacia-core"),
        _ => None,
    }
}

pub(super) fn native_component_category_package(category: &str) -> Option<&'static str> {
    match category {
        "Collider2D" | "Joint2D" => Some("acacia-physics2d"),
        "Collider3D" | "Joint3D" => Some("acacia-physics3d"),
        "Renderer2D" => Some("acacia-rendering2d"),
        "Renderer3D" => Some("acacia-rendering3d"),
        "Renderer" => Some("acacia-rendering"),
        "ParticleSystem2D" => Some("acacia-particles2d"),
        "ParticleSystem3D" => Some("acacia-particles3d"),
        "Component" => Some("acacia-core"),
        _ => None,
    }
}

pub(super) fn csharp_type_package(ty: &crate::schema::TypeDef) -> Option<&'static str> {
    let name = if ty.csharp_name.is_empty() {
        ty.name.as_str()
    } else {
        ty.csharp_name.as_str()
    };

    match name {
        "FfiBehaviorYield" | "FfiBehaviorState" => Some("acacia-behavior"),
        "FfiAudioSource"
        | "FfiAudioBusInfo"
        | "FfiAudioBusMeter"
        | "FfiAudioSidechain"
        | "FfiAudioCone"
        | "FfiAudioNotice"
        | "FfiAudioDeviceInfo"
        | "FfiAudioOutputFormat"
        | "FfiAudioInputFormat"
        | "FfiAudioInputPosition"
        | "FfiAudioInputDiagnostics"
        | "FfiAudioSpectrumSnapshot"
        | "FfiAudioLoudnessSnapshot"
        | "FfiAudioCaptureStatus"
        | "FfiAudioCpuCost" => Some("acacia-audio"),
        "CameraClearMode" => Some("acacia-rendering"),
        "ProjectionType"
        | "CameraRenderType"
        | "ExposureMode"
        | "ExposureMetering"
        | "FfiCamera3D"
        | "LightType"
        | "FfiLight"
        | "FfiMeshFilter"
        | "FfiMeshRenderer"
        | "GlobalIllumination"
        | "FfiSkinInfluence"
        | "FfiDecal"
        | "FfiBillboardRenderer" => Some("acacia-rendering3d"),
        "FfiShapePoint" => Some("acacia-terrain2d"),
        "FfiCamera2D" => Some("acacia-rendering2d"),
        "FfiAabb3D" | "FfiSpatialHandle" | "FfiBvhHandle" | "FfiNearestResult" | "FfiRayHit" => {
            Some("acacia-collections")
        }
        "ColliderProps"
        | "FfiBoxCollider"
        | "FfiSphereCollider"
        | "FfiCapsuleCollider"
        | "FfiCylinderCollider"
        | "FfiConeCollider"
        | "JointType3D"
        | "FfiJoint"
        | "FfiPhysicsQuery"
        | "FfiRaycastHit"
        | "BVec3"
        | "BodyType3D"
        | "FfiRigidbody3D" => Some("acacia-physics3d"),
        "FfiColliderProps2D"
        | "FfiCircleCollider2D"
        | "FfiBoxCollider2D"
        | "FfiCapsuleCollider2D"
        | "JointType2D"
        | "FfiJoint2D"
        | "FfiPhysicsQuery2D"
        | "FfiRaycastHit2D"
        | "BVec2"
        | "BodyType2D"
        | "FfiRigidbody2D" => Some("acacia-physics2d"),
        "ActionPhase" | "GamepadModel" | "ActionEvent" | "IntentEntry" | "ControlValue" => {
            Some("acacia-input")
        }
        "FfiNavMeshHit" | "FfiNavMeshBakeSettings" | "FfiNavMeshStats" => {
            Some("internal-navigation")
        }
        "FfiNavMeshHit2D" => Some("acacia-navigation2d"),
        "FfiOffMeshLinkData" => Some("acacia-navigation3d"),
        "FfiParticleSystem"
        | "FfiParticleSystemStatus"
        | "FfiParticleEmitParams"
        | "FfiParticle"
        | "FfiParticleParameterValue"
        | "FfiParticleDeathEvent"
        | "FfiParticleCollisionEvent"
        | "FfiParticleSystemFinishedEvent" => Some("acacia-particles"),
        "FfiTweenCompleted" | "FfiTweenDebugInfo" => Some("acacia-tweening"),
        "FfiTextRenderer" | "FfiRenderMode" | "FfiCanvasScaleMode" => Some("acacia-ui"),
        "FfiCanvasScreenMatchMode" | "FfiUiCanvas" | "FfiUiCanvasMount" => Some("acacia-ui"),
        "UiBindingValueKind" | "FfiUiBindingWrite" | "FfiUiBindingValue" => Some("acacia-ui"),
        "UiCollectionKeyEncoding" | "UiCollectionDiffKind" => Some("acacia-ui"),
        "FfiUiCollectionKey" | "FfiUiCollectionField" | "FfiUiCollectionChange" => {
            Some("acacia-ui")
        }
        "FfiVideoEvent" => Some("acacia-video"),
        "FfiAtmosphere"
        | "FfiAtmosphereMedium"
        | "FfiMediumSample"
        | "FfiSkyCubemap"
        | "FfiVolumetricClouds"
        | "FfiVolumetricFog" => Some("acacia-environment3d"),
        "FfiTerrainSettings" | "FfiTerrainPhysics" => Some("acacia-terrain3d"),
        "FfiWaterSurface" | "FfiWaterSample" | "FfiBuoyancy" => Some("acacia-water"),
        "HandleState"
        | "Entity"
        | "Vec2"
        | "Vec3"
        | "Quat"
        | "FfiTransform3D"
        | "FfiTransform2D"
        | "ComponentTypeId"
        | "ScriptTypeId"
        | "GCHandle"
        | "StatusCode"
        | "FfiColor"
        | "FfiWindowDescriptor" => Some("acacia-core"),
        _ => None,
    }
}
