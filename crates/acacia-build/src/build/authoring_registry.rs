//! The ECS side of the build tool's authoring components.
//!
//! The descriptor registry the node importer and the build share lives in
//! acacia-import ([`acacia_import::authoring_components`]). Deserializing
//! authored components into a world also needs each component's ECS type
//! registered, which this module does for every engine package the build
//! tool is compiled with.

/// Register every ECS component type backing
/// [`acacia_import::authoring_components`] on `app` so component
/// deserializers run with the same component storage and enablement
/// metadata the runtime uses.
pub(super) fn register_authoring_ecs_components(app: &mut acacia_app::App) {
    acacia_node::register_node_runtime_components(&mut app.world);
    acacia_spline::engine::install_splines(&mut app.world);

    #[cfg(feature = "acacia-rendering")]
    {
        if app
            .world
            .get_resource::<acacia_render::CameraViewportProviders>()
            .is_none()
        {
            app.add_resource(acacia_render::CameraViewportProviders::new());
        }
        app.world
            .register_component::<acacia_render::TextRenderer>("TextRenderer");
        app.world
            .register_component::<acacia_render::CameraRenderOverrides>("CameraRenderOverrides");
        app.world
            .register_component::<acacia_gizmos::GizmoRenderer2D>("GizmoRenderer2D");
        app.world
            .register_component::<acacia_gizmos::GizmoRenderer3D>("GizmoRenderer3D");
    }

    #[cfg(feature = "acacia-rendering3d")]
    {
        app.world.register_component::<acacia_render3d::Camera3D>("Camera3D");
        app.world
            .register_component::<acacia_render3d::MeshRenderer>("MeshRenderer");
        app.world
            .register_component::<acacia_render3d::MeshFilter>("MeshFilter");
        app.world
            .register_component::<acacia_render3d::SkinnedMeshRenderer>("SkinnedMeshRenderer");
        app.world
            .register_component::<acacia_render3d::BillboardRenderer>("BillboardRenderer");
        app.world.register_component::<acacia_render3d::Decal>("Decal");
        app.world
            .register_component::<acacia_line::LineRenderer>("LineRenderer");
        app.world
            .register_component::<acacia_line::TrailRenderer>("TrailRenderer");
        app.world
            .register_component::<acacia_light3d::DirectionalLight3D>("DirectionalLight3D");
        app.world
            .register_component::<acacia_light3d::PointLight3D>("PointLight3D");
        app.world
            .register_component::<acacia_light3d::SpotLight3D>("SpotLight3D");
        app.world.register_component::<acacia_light3d::RectLight>("RectLight");
        app.world.register_component::<acacia_light3d::DiscLight>("DiscLight");
        app.world
            .register_component::<acacia_light3d::ReflectionProbe>("ReflectionProbe");
        app.world
            .register_component::<acacia_light3d::ProbeVolume>("ProbeVolume");
        app.world
            .resource_mut::<acacia_render::CameraViewportProviders>()
            .register_target_validator(acacia_render3d::is_camera_3d_target);
    }

    #[cfg(feature = "acacia-rendering2d")]
    {
        app.world.register_component::<acacia_render2d::Camera2D>("Camera2D");
        app.world
            .register_component::<acacia_render2d::SpriteRenderer>("SpriteRenderer");
        app.world.register_component::<acacia_render2d::YSort>("YSort");
        app.world
            .register_component::<acacia_render2d::IsometricSort>("IsometricSort");
        app.world
            .register_component::<acacia_render2d::ParallaxLayer>("ParallaxLayer");
        app.world
            .resource_mut::<acacia_render::CameraViewportProviders>()
            .register_target_validator(|world, target| {
                world.get_component::<acacia_render2d::Camera2D>(target).is_some()
            });
    }

    #[cfg(feature = "acacia-animation2d")]
    {
        app.world
            .register_component::<acacia_animation2d::SpriteAnimator>("SpriteAnimator");
        app.world
            .register_component::<acacia_animation2d::Animator2D>("Animator2D");
        app.world
            .register_component::<acacia_animation2d::SkeletonRenderer>("SkeletonRenderer");
        app.world
            .register_component::<acacia_animation2d::SkeletonShadowCaster>("SkeletonShadowCaster");
        app.world
            .register_component::<acacia_animation2d::SocketAttachment2D>("SocketAttachment2D");
        app.world
            .register_component::<acacia_animation2d::TransformAnimationTarget2D>("TransformAnimationTarget2D");
        app.world
            .register_component::<acacia_animation2d::SkeletonCollider>("SkeletonCollider");
        app.world
            .register_component::<acacia_animation2d::RagdollMapping2D>("RagdollMapping2D");
    }

    #[cfg(feature = "acacia-tilemap")]
    {
        app.world.register_component::<acacia_tilemap::Tilemap2D>("Tilemap2D");
        app.world
            .register_component::<acacia_tilemap::TilemapAnimator>("TilemapAnimator");
    }

    #[cfg(feature = "acacia-tilemap3d")]
    {
        app.world.register_component::<acacia_tilemap3d::Tilemap3D>("Tilemap3D");
    }

    #[cfg(feature = "acacia-ui")]
    {
        app.world.register_component::<acacia_ui::UICanvas>("UICanvas");
    }

    #[cfg(feature = "acacia-audio")]
    {
        app.world
            .register_component::<acacia_audio::AudioSource3D>("AudioSource3D");
        app.world
            .register_component::<acacia_audio::AudioSource2D>("AudioSource2D");
        app.world
            .register_component::<acacia_audio::AudioListener3D>("AudioListener3D");
        app.world
            .register_component::<acacia_audio::AudioListener2D>("AudioListener2D");
        app.world.register_component::<acacia_audio::AudioRoom>("AudioRoom");
        app.world.register_component::<acacia_audio::AudioPortal>("AudioPortal");
        app.world
            .register_component::<acacia_audio::AudioSurface>("AudioSurface");
        app.world
            .register_component::<acacia_audio::MultiPositionEmitter>("MultiPositionEmitter");
    }

    #[cfg(feature = "acacia-animation3d")]
    {
        app.world
            .register_component::<acacia_animation3d::components::SkeletonRef>("SkeletonRef");
        app.world.register_component::<acacia_animation3d::SkinRef>("SkinRef");
        app.world
            .register_component::<acacia_animation3d::MorphTargetRef>("MorphTargetRef");
        app.world
            .register_component::<acacia_animation3d::MorphWeights>("MorphWeights");
        app.world
            .register_component::<acacia_animation3d::Animator3D>("Animator3D");
        app.world
            .register_component::<acacia_animation3d::components::PoseOutput>("PoseOutput");
        app.world
            .register_component::<acacia_animation3d::SkinningData>("SkinningData");
        app.world
            .register_component::<acacia_animation3d::TransformAnimationTarget3D>("TransformAnimationTarget3D");
        app.world
            .register_component::<acacia_animation3d::ragdoll::RagdollMapping3D>("RagdollMapping3D");
    }

    #[cfg(feature = "acacia-navigation2d")]
    {
        acacia_navigation2d::register_navigation_2d_components(app);
    }

    #[cfg(feature = "acacia-navigation3d")]
    {
        acacia_navigation3d::register_navigation_3d_components(app);
    }

    #[cfg(feature = "acacia-terrain2d")]
    {
        app.world.register_component::<acacia_terrain2d::Terrain2D>("Terrain2D");
    }

    #[cfg(feature = "acacia-terrain3d")]
    {
        app.world.register_component::<acacia_terrain::Terrain3D>("Terrain3D");
        app.world
            .register_component::<acacia_terrain::TerrainStreamingSource>("TerrainStreamingSource");
    }

    #[cfg(feature = "acacia-physics3d")]
    {
        app.world
            .register_component::<acacia_physics3d::Collider3D>("Collider3D");
        app.world
            .register_component::<acacia_physics3d::Rigidbody3D>("Rigidbody3D");
        app.world
            .register_component::<acacia_physics3d::CharacterController3D>("CharacterController3D");
        app.world.register_component::<acacia_physics3d::Joint3D>("Joint3D");
    }

    #[cfg(feature = "acacia-physics2d")]
    {
        app.world
            .register_component::<acacia_physics2d::Rigidbody2D>("Rigidbody2D");
        app.world
            .register_component::<acacia_physics2d::CharacterController2D>("CharacterController2D");
        app.world.register_component::<acacia_physics2d::Joint2D>("Joint2D");
        app.world
            .register_component::<acacia_physics2d::Collider2D>("Collider2D");
    }

    #[cfg(feature = "acacia-cloth")]
    {
        app.world.register_component::<acacia_cloth::Cloth>("Cloth");
    }

    #[cfg(feature = "acacia-environment3d")]
    {
        app.world
            .register_component::<acacia_environment::Atmosphere>("Atmosphere");
        app.world
            .register_component::<acacia_environment::SkyCubemap>("SkyCubemap");
        app.world
            .register_component::<acacia_environment::VolumetricClouds>("VolumetricClouds");
        app.world
            .register_component::<acacia_environment::VolumetricFog>("VolumetricFog");
    }

    #[cfg(feature = "acacia-lighting2d")]
    {
        app.world
            .register_component::<acacia_light2d::AmbientLight>("AmbientLight");
        app.world
            .register_component::<acacia_light2d::DirectionalLight2D>("DirectionalLight2D");
        app.world
            .register_component::<acacia_light2d::PointLight2D>("PointLight2D");
        app.world
            .register_component::<acacia_light2d::SpotLight2D>("SpotLight2D");
        app.world
            .register_component::<acacia_light2d::ShadowCaster>("ShadowCaster");
    }

    #[cfg(feature = "acacia-particles3d")]
    {
        app.world
            .register_component::<acacia_particles3d::CpuParticleSystem3D>("CpuParticleSystem3D");
        app.world
            .register_component::<acacia_particles3d::GpuParticleSystem3D>("GpuParticleSystem3D");
    }

    #[cfg(feature = "acacia-particles2d")]
    {
        app.world
            .register_component::<acacia_particles2d::CpuParticleSystem2D>("CpuParticleSystem2D");
        app.world
            .register_component::<acacia_particles2d::GpuParticleSystem2D>("GpuParticleSystem2D");
    }

    #[cfg(feature = "acacia-water")]
    {
        app.world
            .register_component::<acacia_water::WaterSurface>("WaterSurface");
        app.world.register_component::<acacia_water::Buoyancy>("Buoyancy");
    }

    app.world.register_component::<acacia_zone::Zone2D>("Zone2D");
    app.world.register_component::<acacia_zone::Zone3D>("Zone3D");
}

#[cfg(test)]
#[path = "../tests/build/authoring_registry/mod.rs"]
mod tests;
