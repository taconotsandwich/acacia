use super::*;

pub fn default_descriptor_ref_for_component(name: &str) -> DescriptorRef {
    DescriptorRef::new(default_descriptor_key_for_component(name))
}

pub fn default_descriptor_key_for_component(name: &str) -> DescriptorKey {
    let key = match name {
        "LocalTransform3D" | "Transform3D" => "acacia.core.Transform3D".to_string(),
        "LocalTransform2D" | "Transform2D" => "acacia.core.Transform2D".to_string(),
        "GlobalTransform3D" => "acacia.core.GlobalTransform3D".to_string(),
        "Layers" => "acacia.core.Layers".to_string(),
        "Parent" => "acacia.core.Parent".to_string(),
        "Children" => "acacia.core.Children".to_string(),
        "Name" => "acacia.core.Name".to_string(),
        "GameTag" => "acacia.core.GameTag".to_string(),
        "Disabled" => "acacia.core.Disabled".to_string(),
        "DisabledByParent" => "acacia.core.DisabledByParent".to_string(),
        "Camera3D" => "acacia.render3d.Camera3D".to_string(),
        "MeshFilter3D" => "acacia.render3d.MeshFilter3D".to_string(),
        "MeshRenderer3D" => "acacia.render3d.MeshRenderer3D".to_string(),
        "SkinnedMeshRenderer3D" => "acacia.render3d.SkinnedMeshRenderer3D".to_string(),
        "BillboardRenderer3D" => "acacia.render3d.BillboardRenderer3D".to_string(),
        "Decal3D" => "acacia.render3d.Decal3D".to_string(),
        "ParticleSystem3D" | "ParticleEmitter" => "acacia.particles3d.ParticleSystem3D".to_string(),
        "ParticleSystem2D" | "ParticleEmitter2D" => {
            "acacia.particles2d.ParticleSystem2D".to_string()
        }
        "DirectionalLight3D" => "acacia.render3d.DirectionalLight3D".to_string(),
        "PointLight3D" => "acacia.render3d.PointLight3D".to_string(),
        "SpotLight3D" => "acacia.render3d.SpotLight3D".to_string(),
        "LineRenderer3D" => "acacia.render3d.LineRenderer3D".to_string(),
        "TrailRenderer3D" => "acacia.render3d.TrailRenderer3D".to_string(),
        "Animator3D" => "acacia.animation.Animator3D".to_string(),
        "Camera2D" => "acacia.render2d.Camera2D".to_string(),
        "SpriteRenderer2D" => "acacia.render2d.SpriteRenderer2D".to_string(),
        "Animator2D" => "acacia.animation.Animator2D".to_string(),
        "YSort" => "acacia.render2d.YSort".to_string(),
        "IsometricSort" => "acacia.render2d.IsometricSort".to_string(),
        "ParallaxLayer" => "acacia.render2d.ParallaxLayer".to_string(),
        "Tilemap" => "acacia.render2d.Tilemap".to_string(),
        "Cloth3D" => "acacia.cloth.Cloth3D".to_string(),
        "BoxCollider3D"
        | "SphereCollider3D"
        | "CapsuleCollider3D"
        | "CylinderCollider3D"
        | "ConeCollider3D"
        | "MeshCollider3D"
        | "HeightfieldCollider3D"
        | "Collider3D" => "acacia.physics3d.Collider3D".to_string(),
        "ColliderProps" => "acacia.physics3d.ColliderProps".to_string(),
        "Rigidbody3D" => "acacia.physics3d.Rigidbody3D".to_string(),
        "CharacterController3D" => "acacia.physics3d.CharacterController3D".to_string(),
        "Rigidbody2D" => "acacia.physics2d.Rigidbody2D".to_string(),
        "CircleCollider2D" | "BoxCollider2D" | "CapsuleCollider2D" | "PolygonCollider2D"
        | "EdgeCollider2D" | "Collider2D" => "acacia.physics2d.Collider2D".to_string(),
        "ColliderProps2D" => "acacia.physics2d.ColliderProps2D".to_string(),
        "CharacterController2D" => "acacia.physics2d.CharacterController2D".to_string(),
        "Layers2D" => "acacia.physics2d.Layers2D".to_string(),
        "PointLight2D" => "acacia.render2d.PointLight2D".to_string(),
        "DirectionalLight2D" => "acacia.render2d.DirectionalLight2D".to_string(),
        "AmbientLight2D" => "acacia.render2d.AmbientLight2D".to_string(),
        "ShadowCaster2D" => "acacia.render2d.ShadowCaster2D".to_string(),
        "AudioSource3D" => "acacia.audio.AudioSource3D".to_string(),
        "AudioListener3D" => "acacia.audio.AudioListener3D".to_string(),
        "AudioSource2D" => "acacia.audio.AudioSource2D".to_string(),
        "AudioListener2D" => "acacia.audio.AudioListener2D".to_string(),
        "UICanvas" => "acacia.ui.Canvas".to_string(),
        "NavMeshAgent3D" | "NavMeshAgent" => "acacia.navigation3d.NavMeshAgent".to_string(),
        "NavMeshSurface3D" | "NavMeshSurface" => "acacia.navigation3d.NavMeshSurface".to_string(),
        "NavMeshObstacle3D" | "NavMeshObstacle" => {
            "acacia.navigation3d.NavMeshObstacle".to_string()
        }
        "NavMeshAgent2D" => "acacia.navigation2d.NavMeshAgent2D".to_string(),
        "NavMeshSurface2D" => "acacia.navigation2d.NavMeshSurface2D".to_string(),
        "NavMeshObstacle2D" => "acacia.navigation2d.NavMeshObstacle2D".to_string(),
        "VideoPlayer" => "acacia.video.VideoPlayer".to_string(),
        name if name.contains("://") || name.starts_with("acacia.") => name.to_string(),
        name => format!("acacia.component.{name}"),
    };
    DescriptorKey::new(key).expect("component descriptor keys must be canonical")
}
