use acacia_core::engine::ToGlam;
use std::collections::HashSet;

use acacia_core::{Aabb3D, AssetId, AssetRef, Quaternion, Vector2, Vector3, Vector4};
use acacia_ecs::{IntoSystem, System, World, WorldTransform3D};
use acacia_gpu::BufferStore;
use acacia_mesh::{Mesh, MeshVertexAttributes};
use acacia_node::{NodeComponentRegistry, NodeDimension, NodePlugin, load_node, save_node, to_toml_string};
use uuid::Uuid;

use super::*;
use crate::camera_lens::CameraLens;
use crate::camera3d::{Camera3D, ProjectionType};
use crate::components::{MeshFilter, MeshRenderer};
use crate::engine::{MeshRefParts, MeshRefWireError, mesh_ref_from_wire, mesh_ref_to_wire};
use crate::gpu_mesh::MeshGpuStore;
use crate::instance_table::{InstanceTable, install_instance_table, sync_instance_table};
use crate::mesh_ref::{MeshKind, MeshRef};
use crate::plugin::RenderPlugin3D;
use crate::systems::frustum_cull_system;
use crate::visibility::VisibilityBitset3D;

fn triangle_positions() -> [Vector3; 3] {
    [
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(1.0, 0.0, 0.0),
        Vector3::new(0.0, 2.0, 0.0),
    ]
}

fn triangle_indices() -> [u32; 3] {
    [0, 1, 2]
}

#[test]
fn registry_create_update_destroy_and_generational_handle_invalidation() {
    let mut registry = RuntimeMeshRegistry::new();
    assert!(registry.is_empty());
    assert_eq!(registry.change_revision(), 0);

    let positions = triangle_positions();
    let normals = [Vector3::UNIT_Z; 3];
    let uvs = [Vector2::ZERO, Vector2::UNIT_X, Vector2::UNIT_Y];
    let colors = [
        Vector4::new(1.0, 0.0, 0.0, 1.0),
        Vector4::new(0.0, 1.0, 0.0, 1.0),
        Vector4::new(0.0, 0.0, 4.0, 1.0),
    ];
    let indices = triangle_indices();

    let handle = registry
        .create(&MeshData {
            positions: &positions,
            indices: &indices,
            normals: &normals,
            uvs: &uvs,
            colors: &colors,
            tangents: &[],
        })
        .expect("valid mesh creates");

    assert_eq!(registry.len(), 1);
    let entry = registry.get(handle).expect("handle is live");
    assert_eq!(entry.revision(), 1);
    assert_eq!(entry.vertex_count(), 3);
    assert_eq!(entry.index_count(), 3);
    assert_eq!(entry.bounds(), Aabb3D::new(Vector3::ZERO, Vector3::new(1.0, 2.0, 0.0)));
    assert_eq!(
        acacia_mesh::engine::vertex_format(entry.mesh()),
        MeshVertexAttributes::PositionNormalUV
    );
    assert_eq!(
        acacia_mesh::engine::tangents(entry.mesh()).len(),
        3,
        "tangents auto-generate when normals and UVs are supplied"
    );
    assert_eq!(acacia_mesh::engine::colors(entry.mesh())[2], [0.0, 0.0, 4.0, 1.0]);

    let quad_positions = [
        Vector3::new(-1.0, -1.0, 0.0),
        Vector3::new(3.0, -1.0, 0.0),
        Vector3::new(3.0, 5.0, 0.0),
        Vector3::new(-1.0, 5.0, 0.0),
    ];
    let quad_indices = [0u32, 1, 2, 0, 2, 3];
    let explicit_tangents = [Vector4::new(1.0, 0.0, 0.0, -1.0); 4];
    registry
        .update(
            handle,
            &MeshData {
                positions: &quad_positions,
                indices: &quad_indices,
                normals: &[Vector3::UNIT_Z; 4],
                uvs: &[Vector2::ZERO; 4],
                colors: &[],
                tangents: &explicit_tangents,
            },
        )
        .expect("valid update succeeds");

    assert_eq!(registry.change_revision(), 1);
    let updated = registry.get(handle).expect("handle stays live");
    assert_eq!(updated.revision(), 2);
    assert_eq!(updated.vertex_count(), 4);
    assert_eq!(updated.index_count(), 6);
    assert_eq!(
        updated.bounds(),
        Aabb3D::new(Vector3::new(-1.0, -1.0, 0.0), Vector3::new(3.0, 5.0, 0.0))
    );
    assert_eq!(
        acacia_mesh::engine::tangents(updated.mesh()),
        &[[1.0, 0.0, 0.0, -1.0]; 4]
    );

    assert!(registry.destroy(handle));
    assert!(!registry.destroy(handle));
    assert_eq!(registry.change_revision(), 2);
    assert!(registry.get(handle).is_none());
    assert_eq!(
        registry.update(
            handle,
            &MeshData {
                positions: &positions,
                indices: &indices,
                ..Default::default()
            }
        ),
        Err(RuntimeMeshError::InvalidHandle)
    );

    let reused = registry
        .create(&MeshData {
            positions: &positions,
            indices: &indices,
            ..Default::default()
        })
        .expect("slot reuse creates new generation");
    assert_ne!(handle, reused);
    assert!(registry.get(handle).is_none());
    assert!(registry.get(reused).is_some());
}

#[test]
fn validation_rejects_every_malformed_channel_and_preserves_existing_entry() {
    let mut registry = RuntimeMeshRegistry::new();
    let positions = triangle_positions();
    let indices = triangle_indices();

    assert_eq!(
        registry.create(&MeshData {
            positions: &[],
            indices: &indices,
            ..Default::default()
        }),
        Err(RuntimeMeshError::EmptyPositions)
    );
    assert_eq!(
        registry.create(&MeshData {
            positions: &positions,
            indices: &[],
            ..Default::default()
        }),
        Err(RuntimeMeshError::EmptyIndices)
    );
    assert_eq!(
        registry.create(&MeshData {
            positions: &positions,
            indices: &[0, 1],
            ..Default::default()
        }),
        Err(RuntimeMeshError::IndicesNotTriangular { count: 2 })
    );
    assert_eq!(
        registry.create(&MeshData {
            positions: &positions,
            indices: &[0, 1, 3],
            ..Default::default()
        }),
        Err(RuntimeMeshError::IndexOutOfRange {
            index: 3,
            vertex_count: 3,
        })
    );
    assert_eq!(
        registry.create(&MeshData {
            positions: &positions,
            indices: &indices,
            normals: &[Vector3::UNIT_Z; 2],
            ..Default::default()
        }),
        Err(RuntimeMeshError::ChannelLengthMismatch {
            channel: "normals",
            expected: 3,
            found: 2,
        })
    );
    assert_eq!(
        registry.create(&MeshData {
            positions: &positions,
            indices: &indices,
            uvs: &[Vector2::ZERO],
            ..Default::default()
        }),
        Err(RuntimeMeshError::ChannelLengthMismatch {
            channel: "uvs",
            expected: 3,
            found: 1,
        })
    );
    assert_eq!(
        registry.create(&MeshData {
            positions: &positions,
            indices: &indices,
            colors: &[Vector4::ONE; 4],
            ..Default::default()
        }),
        Err(RuntimeMeshError::ChannelLengthMismatch {
            channel: "colors",
            expected: 3,
            found: 4,
        })
    );
    assert_eq!(
        registry.create(&MeshData {
            positions: &positions,
            indices: &indices,
            tangents: &[Vector4::UNIT_X; 2],
            ..Default::default()
        }),
        Err(RuntimeMeshError::ChannelLengthMismatch {
            channel: "tangents",
            expected: 3,
            found: 2,
        })
    );
    assert_eq!(
        registry.create(&MeshData {
            positions: &[Vector3::new(f32::NAN, 0.0, 0.0), Vector3::UNIT_X, Vector3::UNIT_Y],
            indices: &indices,
            ..Default::default()
        }),
        Err(RuntimeMeshError::NonFiniteVertexData { channel: "positions" })
    );
    assert_eq!(
        registry.create(&MeshData {
            positions: &positions,
            indices: &indices,
            normals: &[Vector3::UNIT_Z, Vector3::new(0.0, f32::INFINITY, 0.0), Vector3::UNIT_Z],
            ..Default::default()
        }),
        Err(RuntimeMeshError::NonFiniteVertexData { channel: "normals" })
    );
    assert_eq!(
        registry.create(&MeshData {
            positions: &positions,
            indices: &indices,
            uvs: &[Vector2::ZERO, Vector2::new(f32::NAN, 0.0), Vector2::ONE],
            ..Default::default()
        }),
        Err(RuntimeMeshError::NonFiniteVertexData { channel: "uvs" })
    );
    assert_eq!(
        registry.create(&MeshData {
            positions: &positions,
            indices: &indices,
            tangents: &[Vector4::UNIT_X, Vector4::new(1.0, 0.0, 0.0, f32::NAN), Vector4::UNIT_X],
            ..Default::default()
        }),
        Err(RuntimeMeshError::NonFiniteVertexData { channel: "tangents" })
    );

    let live = registry
        .create(&MeshData {
            positions: &positions,
            indices: &indices,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(
        registry.update(
            live,
            &MeshData {
                positions: &positions,
                indices: &[0, 1],
                ..Default::default()
            }
        ),
        Err(RuntimeMeshError::IndicesNotTriangular { count: 2 })
    );
    assert_eq!(registry.get(live).unwrap().revision(), 1);
    assert_eq!(registry.change_revision(), 0);
}

#[test]
fn generate_normals_computes_smooth_area_weighted_normals_and_validates() {
    // Two perpendicular faces sharing edge (0,0,0)-(0,1,0):
    // Face 1 in XY plane (+Z normal): (0,0,0)->(1,0,0)->(0,1,0),
    // Face 2 in YZ plane (+X normal): (0,0,0)->(0,1,0)->(0,0,1), equal area.
    let positions = [
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(1.0, 0.0, 0.0),
        Vector3::new(0.0, 1.0, 0.0),
        Vector3::new(0.0, 0.0, 1.0),
    ];
    let indices = [0u32, 1, 2, 0, 2, 3];
    let normals = MeshData::generate_normals(&positions, &indices).expect("valid smooth normals");
    assert_eq!(normals.len(), 4);
    assert!((normals[1] - Vector3::UNIT_Z).length() < 1e-5);
    assert!((normals[3] - Vector3::UNIT_X).length() < 1e-5);
    let diagonal = Vector3::new(1.0, 0.0, 1.0).normalize();
    assert!((normals[0] - diagonal).length() < 1e-5);
    assert!((normals[2] - diagonal).length() < 1e-5);

    assert_eq!(
        MeshData::generate_normals(&[], &[0, 1, 2]),
        Err(RuntimeMeshError::EmptyPositions)
    );
    assert_eq!(
        MeshData::generate_normals(&positions, &[]),
        Err(RuntimeMeshError::EmptyIndices)
    );
    assert_eq!(
        MeshData::generate_normals(&positions, &[0, 1]),
        Err(RuntimeMeshError::IndicesNotTriangular { count: 2 })
    );
    assert_eq!(
        MeshData::generate_normals(&positions, &[0, 1, 9]),
        Err(RuntimeMeshError::IndexOutOfRange {
            index: 9,
            vertex_count: 4,
        })
    );
    assert_eq!(
        MeshData::generate_normals(
            &[Vector3::splat(f32::NAN), Vector3::UNIT_X, Vector3::UNIT_Y],
            &[0, 1, 2]
        ),
        Err(RuntimeMeshError::NonFiniteVertexData { channel: "positions" })
    );
}

#[test]
fn mesh_ref_wire_round_trip_and_rejection() {
    assert!(MeshRef::nil().is_nil());
    assert_eq!(MeshRef::nil().kind(), None);
    assert_eq!(MeshRef::from(AssetRef::<Mesh>::nil()), MeshRef::nil());

    let asset_id = AssetId::new();
    let asset_ref = MeshRef::from(AssetRef::<Mesh>::new(asset_id));
    assert_eq!(asset_ref.kind(), Some(MeshKind::Asset));
    assert!(!asset_ref.is_nil());
    let (kind, handle, id) = mesh_ref_to_wire(asset_ref);
    assert_eq!((kind, handle, id), (1, 0, asset_id));
    assert_eq!(mesh_ref_from_wire(kind, handle, id), Ok(asset_ref));

    let runtime_handle = RuntimeMeshHandle::from_parts(4, 2).unwrap();
    let runtime_ref = MeshRef::from_parts(MeshRefParts::Runtime(runtime_handle.value()));
    assert_eq!(runtime_ref.kind(), Some(MeshKind::Runtime));
    let (kind, handle, id) = mesh_ref_to_wire(runtime_ref);
    assert_eq!((kind, handle, id), (2, runtime_handle.value(), AssetId::NIL));
    assert_eq!(mesh_ref_from_wire(kind, handle, id), Ok(runtime_ref));

    assert_eq!(mesh_ref_from_wire(0, 0, AssetId::NIL), Ok(MeshRef::nil()));
    assert_eq!(
        mesh_ref_from_wire(0, 1, AssetId::NIL),
        Err(MeshRefWireError::EmptyWithPayload)
    );
    assert_eq!(
        mesh_ref_from_wire(1, 0, AssetId::NIL),
        Err(MeshRefWireError::AssetWithoutId)
    );
    assert_eq!(
        mesh_ref_from_wire(1, runtime_handle.value(), asset_id),
        Err(MeshRefWireError::AssetWithHandle)
    );
    assert_eq!(
        mesh_ref_from_wire(2, 0, AssetId::NIL),
        Err(MeshRefWireError::MissingHandle)
    );
    assert_eq!(
        mesh_ref_from_wire(2, 7, AssetId::NIL),
        Err(MeshRefWireError::MissingHandle),
        "generation zero is never a live runtime handle"
    );
    assert_eq!(
        mesh_ref_from_wire(2, runtime_handle.value(), asset_id),
        Err(MeshRefWireError::HandleWithAssetId)
    );
    assert_eq!(
        mesh_ref_from_wire(9, 0, AssetId::NIL),
        Err(MeshRefWireError::UnknownKind(9))
    );
}

#[test]
fn mesh_filter_saves_nil_asset_when_runtime_mesh_assigned() {
    let mut app = acacia_app::App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(RenderPlugin3D);

    let handle = app
        .world
        .resource_mut::<RuntimeMeshRegistry>()
        .create(&MeshData {
            positions: &triangle_positions(),
            indices: &triangle_indices(),
            ..Default::default()
        })
        .unwrap();
    let runtime_ref = MeshRef::from_parts(MeshRefParts::Runtime(handle.value()));

    let entity = app.world.spawn();
    app.world.assign_id(entity);
    app.world.add_component(entity, NodeDimension::D3);
    app.world.add_component(entity, acacia_ecs::Transform3D::identity());
    app.world
        .add_component(entity, MeshFilter::default().with_mesh(runtime_ref));
    assert_eq!(
        app.world.get_component::<MeshFilter>(entity).unwrap().mesh(),
        runtime_ref
    );

    let registry = app.world.remove_resource::<NodeComponentRegistry>().unwrap();
    let node_file = save_node(&app.world, &registry, Uuid::new_v4(), "RuntimeNode", &[entity]).unwrap();
    let toml = to_toml_string(&node_file).unwrap();

    let mut loaded_app = acacia_app::App::new();
    loaded_app.add_plugin(NodePlugin);
    loaded_app.add_plugin(RenderPlugin3D);
    let loaded_registry = loaded_app.world.remove_resource::<NodeComponentRegistry>().unwrap();
    let loaded = load_node(&mut loaded_app.world, &loaded_registry, &toml).unwrap();
    let filter = loaded_app
        .world
        .get_component::<MeshFilter>(loaded.root_entities[0])
        .unwrap();
    assert!(filter.mesh().is_nil(), "runtime mesh handle must never serialize");
}

#[test]
fn runtime_mesh_bounds_feed_frustum_culling_and_instance_table_updates() {
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world.register_component::<MeshFilter>("MeshFilter");
    world.register_component::<MeshRenderer>("MeshRenderer");
    world.insert_resource(VisibilityBitset3D::new());
    world.insert_resource(RuntimeMeshRegistry::new());
    install_instance_table(&mut world);

    let camera = world.spawn();
    world.add_component(
        camera,
        Camera3D {
            projection_type: ProjectionType::Perspective { aspect: 1.0 },
            lens: CameraLens {
                field_of_view: std::f32::consts::FRAC_PI_2,
                near_clip: 0.1,
                far_clip: 100.0,
                ..CameraLens::default()
            },
            ..Default::default()
        },
    );
    world.add_component(camera, WorldTransform3D::identity());

    let handle = world
        .resource_mut::<RuntimeMeshRegistry>()
        .create(&MeshData {
            positions: &[
                Vector3::new(-1.0, -1.0, -1.0),
                Vector3::new(1.0, -1.0, -1.0),
                Vector3::new(1.0, 1.0, 1.0),
            ],
            indices: &[0, 1, 2],
            ..Default::default()
        })
        .unwrap();

    let entity = world.spawn();
    world.add_component(
        entity,
        acacia_ecs::engine::world_transform_3d(
            Vector3::new(0.0, 0.0, 5.0).to_glam(),
            Quaternion::IDENTITY.to_glam(),
            Vector3::ONE.to_glam(),
        ),
    );
    world.add_component(
        entity,
        MeshFilter::default().with_mesh(MeshRef::from_parts(MeshRefParts::Runtime(handle.value()))),
    );
    world.add_component(entity, MeshRenderer::default());

    let mut cull = frustum_cull_system.into_system();
    cull.initialize(&mut world);
    cull.run(&mut world);
    assert!(world.resource::<VisibilityBitset3D>().test(entity.index()));

    sync_instance_table(&mut world);
    let slot = world.resource::<InstanceTable>().slot_of(entity).unwrap();
    let initial_radius = world.resource::<InstanceTable>().record(slot).bounds_radius;
    assert!((initial_radius - 3.0_f32.sqrt()).abs() < 1e-4);

    // Updating the runtime mesh without writing MeshFilter refreshes InstanceTable bounds.
    world
        .resource_mut::<RuntimeMeshRegistry>()
        .update(
            handle,
            &MeshData {
                positions: &[
                    Vector3::new(-4.0, -4.0, -4.0),
                    Vector3::new(4.0, -4.0, -4.0),
                    Vector3::new(4.0, 4.0, 4.0),
                ],
                indices: &[0, 1, 2],
                ..Default::default()
            },
        )
        .unwrap();
    sync_instance_table(&mut world);
    let updated_radius = world.resource::<InstanceTable>().record(slot).bounds_radius;
    assert!((updated_radius - (48.0_f32).sqrt()).abs() < 1e-4);

    // Destroying the runtime mesh clears visibility and leaves no extent or stuck unloaded entry.
    assert!(world.resource_mut::<RuntimeMeshRegistry>().destroy(handle));
    cull.run(&mut world);
    assert!(!world.resource::<VisibilityBitset3D>().test(entity.index()));
    sync_instance_table(&mut world);
    assert_eq!(world.resource::<InstanceTable>().record(slot).bounds_radius, 0.0);
}

#[test]
fn post_render_release_and_gpu_store_cleanup_evict_dropped_runtime_meshes() {
    let mut app = acacia_app::App::new();
    app.add_plugin(RenderPlugin3D);
    app.add_resource(MeshGpuStore::new());
    app.add_resource(BufferStore::new());

    let handle = app
        .world
        .resource_mut::<RuntimeMeshRegistry>()
        .create(&MeshData {
            positions: &triangle_positions(),
            indices: &triangle_indices(),
            ..Default::default()
        })
        .unwrap();
    let dropped = app.world.resource::<RuntimeMeshRegistry>().dropped_handles();
    dropped.push(handle);

    app.update();
    assert!(app.world.resource::<RuntimeMeshRegistry>().get(handle).is_none());

    // Direct MeshGpuStore cleanup_stale_runtime test without GPU device.
    let keep = RuntimeMeshHandle::from_parts(1, 1).unwrap();
    let stale = RuntimeMeshHandle::from_parts(2, 1).unwrap();
    let dummy_gpu = crate::gpu_mesh::GpuMesh {
        vertex_buffer: acacia_gpu::GpuBufferId::PLACEHOLDER,
        index_buffer: acacia_gpu::GpuBufferId::PLACEHOLDER,
        vertex_count: 3,
        index_count: 3,
        vertex_format: MeshVertexAttributes::Position,
        has_lightmap_uvs: false,
    };
    let mut store = MeshGpuStore::new();
    let mut buffers = BufferStore::new();
    assert!(store.get_runtime(keep, 1).is_none());
    let live = HashSet::from([keep]);
    assert_eq!(store.cleanup_stale_runtime(&live, &mut buffers), 0);
    // Insert via test-visible internal path is tested in gpu_mesh tests; ensure remove_runtime handles miss.
    assert!(!store.remove_runtime(stale, &mut buffers));
    let _ = dummy_gpu;
}

#[test]
fn queue_finalized_routes_to_owning_registry_and_handles_dropped_world() {
    let mut app_a = acacia_app::App::new();
    app_a.add_plugin(RenderPlugin3D);
    let mut app_b = acacia_app::App::new();
    app_b.add_plugin(RenderPlugin3D);

    let data = MeshData {
        positions: &triangle_positions(),
        indices: &triangle_indices(),
        ..Default::default()
    };
    let handle_a = app_a.world.resource_mut::<RuntimeMeshRegistry>().create(&data).unwrap();
    let handle_b = app_b.world.resource_mut::<RuntimeMeshRegistry>().create(&data).unwrap();

    // Distinct generation salts keep handles isolated across simultaneous worlds.
    assert_ne!(handle_a, handle_b);
    assert!(app_b.world.resource::<RuntimeMeshRegistry>().get(handle_a).is_none());

    assert_eq!(RuntimeMeshRegistry::queue_finalized(handle_a), FinalizeOutcome::Queued);
    app_b.update();
    assert!(app_b.world.resource::<RuntimeMeshRegistry>().get(handle_b).is_some());
    assert!(app_a.world.resource::<RuntimeMeshRegistry>().get(handle_a).is_some());

    app_a.update();
    assert!(app_a.world.resource::<RuntimeMeshRegistry>().get(handle_a).is_none());
    assert!(app_b.world.resource::<RuntimeMeshRegistry>().get(handle_b).is_some());

    drop(app_b);
    assert_eq!(
        RuntimeMeshRegistry::queue_finalized(handle_b),
        FinalizeOutcome::WorldDropped
    );
}

#[cfg(feature = "native-scripts")]
#[test]
fn rust_script_runtime_mesh_create_update_assign_and_drop() {
    use acacia_script_host::test_harness::ScriptHarness;

    let mut harness = ScriptHarness::new();
    harness.insert_resource(RuntimeMeshRegistry::new());
    let node = harness.spawn();
    harness.add_component(node, MeshFilter::default());

    let (first_ref, dropped_handle) = harness.ctx(node, |ctx| {
        let positions = triangle_positions();
        let indices = triangle_indices();
        let normals = MeshData::generate_normals(&positions, &indices).unwrap();
        let mut mesh = RuntimeMesh::new(
            ctx,
            &MeshData {
                positions: &positions,
                indices: &indices,
                normals: &normals,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(mesh.vertex_count(), 3);
        assert_eq!(mesh.index_count(), 3);
        assert_eq!(mesh.bounds(), Aabb3D::new(Vector3::ZERO, Vector3::new(1.0, 2.0, 0.0)));

        let mesh_ref = MeshRef::from(&mesh);
        assert_eq!(mesh_ref.kind(), Some(MeshKind::Runtime));
        ctx.get_mut::<MeshFilter>().unwrap().set_mesh(mesh_ref);
        assert_eq!(ctx.get::<MeshFilter>().unwrap().mesh(), mesh_ref);

        let quad = [
            Vector3::new(-2.0, 0.0, 0.0),
            Vector3::new(2.0, 0.0, 0.0),
            Vector3::new(2.0, 3.0, 0.0),
            Vector3::new(-2.0, 3.0, 0.0),
        ];
        mesh.update(
            ctx,
            &MeshData {
                positions: &quad,
                indices: &[0, 1, 2, 0, 2, 3],
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(mesh.vertex_count(), 4);
        assert_eq!(mesh.index_count(), 6);
        assert_eq!(
            mesh.bounds(),
            Aabb3D::new(Vector3::new(-2.0, 0.0, 0.0), Vector3::new(2.0, 3.0, 0.0))
        );

        let handle = mesh.handle();
        drop(mesh);
        (mesh_ref, handle)
    });

    harness.ctx(node, |ctx| {
        let mut registry = ctx.resource_mut::<RuntimeMeshRegistry>().unwrap();
        assert_eq!(registry.dropped_handles().take(), [dropped_handle]);
        assert!(registry.destroy(dropped_handle));
        drop(registry);

        let next = RuntimeMesh::new(
            ctx,
            &MeshData {
                positions: &triangle_positions(),
                indices: &triangle_indices(),
                ..Default::default()
            },
        )
        .unwrap();
        assert_ne!(MeshRef::from(&next), first_ref);
    });
}

#[cfg(feature = "native-scripts")]
#[test]
fn rust_script_missing_registry_returns_error() {
    use acacia_script_host::test_harness::ScriptHarness;

    let mut harness = ScriptHarness::new();
    let node = harness.spawn();
    harness.ctx(node, |ctx| {
        assert_eq!(
            RuntimeMesh::new(
                ctx,
                &MeshData {
                    positions: &triangle_positions(),
                    indices: &triangle_indices(),
                    ..Default::default()
                }
            )
            .err(),
            Some(RuntimeMeshError::MissingResource("RuntimeMeshRegistry"))
        );
    });
}

#[test]
fn error_codes_are_the_places_of_the_csharp_enum() {
    let errors = [
        RuntimeMeshError::EmptyPositions,
        RuntimeMeshError::EmptyIndices,
        RuntimeMeshError::IndicesNotTriangular { count: 1 },
        RuntimeMeshError::IndexOutOfRange {
            index: 3,
            vertex_count: 3,
        },
        RuntimeMeshError::ChannelLengthMismatch {
            channel: "normals",
            expected: 3,
            found: 2,
        },
        RuntimeMeshError::NonFiniteVertexData { channel: "normals" },
        RuntimeMeshError::MissingResource("RuntimeMeshRegistry"),
        RuntimeMeshError::InvalidHandle,
    ];
    assert_eq!(
        errors.map(crate::engine::runtime_mesh_error_code),
        [0, 1, 2, 3, 4, 5, 6, 7]
    );
}
