//! Channel buffers on `Mesh.Create`/`Update`: a null pointer with a count is an
//! argument error that changes nothing, and a zero count is an absent channel.

use super::*;
use acacia_loader::AssetEvent;
use acacia_scripting_core::abi::IdIn;

type MeshDataExport = unsafe extern "C" fn(
    IdIn<'_>,
    *const f32,
    u32,
    *const f32,
    u32,
    *const f32,
    u32,
    *const f32,
    u32,
    *const u32,
    u32,
) -> StatusCode;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Channel {
    Normals,
    Uvs,
    Colors,
}

const CHANNELS: [Channel; 3] = [Channel::Normals, Channel::Uvs, Channel::Colors];

impl Channel {
    fn arg(self) -> &'static str {
        match self {
            Channel::Normals => "normals_ptr",
            Channel::Uvs => "uvs_ptr",
            Channel::Colors => "colors_ptr",
        }
    }
}

/// Call `export` with the test triangle and every optional channel present,
/// except `null`, which is passed as a null pointer with `count` elements.
fn call_with_null(
    export: MeshDataExport,
    bytes: &[u8; 16],
    null: Channel,
    count: u32,
) -> StatusCode {
    let (positions, normals, uvs, indices) = triangle();
    let colors = [1.0f32; 12];
    let pick = |channel: Channel, data: *const f32| {
        if channel == null {
            (std::ptr::null(), count)
        } else {
            (data, 3)
        }
    };
    let (normals_ptr, normal_count) = pick(Channel::Normals, normals.as_ptr());
    let (uvs_ptr, uv_count) = pick(Channel::Uvs, uvs.as_ptr());
    let (colors_ptr, color_count) = pick(Channel::Colors, colors.as_ptr());
    // SAFETY: each non-null channel pointer is a live array holding its count of elements.
    unsafe {
        export(
            Some(bytes),
            positions.as_ptr(),
            3,
            normals_ptr,
            normal_count,
            uvs_ptr,
            uv_count,
            colors_ptr,
            color_count,
            indices.as_ptr(),
            3,
        )
    }
}

fn mesh_for(world: &World, id: uuid::Uuid) -> Option<std::sync::Arc<Mesh>> {
    let server = world.get_resource::<AssetServer>().unwrap();
    server
        .get_handle::<Mesh>(AssetId::from_uuid(id))
        .and_then(|handle| handle.get())
}

#[test]
fn create_with_null_optional_channel_and_count_registers_nothing() {
    crate::register();
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        for channel in CHANNELS {
            let id = uuid::Uuid::new_v4();
            let bytes = id.into_bytes();
            let status = call_with_null(acacia_mesh_create_from_data, &bytes, channel, 3);
            assert_eq!(status, StatusCode::InvalidArgument, "{channel:?}");
            assert_eq!(
                peek_last_error(),
                format!("{}: null pointer with length 3", channel.arg())
            );
            scope.with_mut(|world| {
                let server = world.get_resource::<AssetServer>().unwrap();
                assert!(server.get_handle::<Mesh>(AssetId::from_uuid(id)).is_none());
            });
        }
    })
    .expect("no world is bound");
}

#[test]
fn update_with_null_optional_channel_and_count_keeps_the_mesh() {
    crate::register();
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let id = uuid::Uuid::new_v4();
        let bytes = id.into_bytes();
        assert_eq!(create_triangle(&bytes), StatusCode::Ok);
        let before = scope
            .with_mut(|world| mesh_for(world, id))
            .expect("mesh loaded");
        let _ = scope.with_mut(|world| world.get_resource::<AssetServer>().unwrap().drain_events());

        for channel in CHANNELS {
            let status = call_with_null(acacia_mesh_update_from_data, &bytes, channel, 3);
            assert_eq!(status, StatusCode::InvalidArgument, "{channel:?}");
            assert_eq!(
                peek_last_error(),
                format!("{}: null pointer with length 3", channel.arg())
            );
        }

        let events =
            scope.with_mut(|world| world.get_resource::<AssetServer>().unwrap().drain_events());
        assert!(
            !events
                .iter()
                .any(|event| matches!(event, AssetEvent::Reloaded { .. })),
            "a rejected update must not reload the mesh"
        );
        let after = scope
            .with_mut(|world| mesh_for(world, id))
            .expect("mesh loaded");
        assert_eq!(encode_mesh(&after).unwrap(), encode_mesh(&before).unwrap());
    })
    .expect("no world is bound");
}

#[test]
fn null_optional_channel_with_zero_count_is_absent() {
    crate::register();
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        for channel in CHANNELS {
            let id = uuid::Uuid::new_v4();
            let bytes = id.into_bytes();
            let status = call_with_null(acacia_mesh_create_from_data, &bytes, channel, 0);
            assert_eq!(status, StatusCode::Ok, "{channel:?}");
            let mesh = scope
                .with_mut(|world| mesh_for(world, id))
                .expect("mesh loaded");
            let (normals, uvs, colors) = (mesh.normals.len(), mesh.uvs.len(), mesh.colors.len());
            // Without normals the vertex format is position-only, which drops
            // the uvs as well.
            let expected = match channel {
                Channel::Normals => (0, 0, 3),
                Channel::Uvs => (3, 0, 3),
                Channel::Colors => (3, 3, 0),
            };
            assert_eq!((normals, uvs, colors), expected, "{channel:?}");
        }
    })
    .expect("no world is bound");
}

#[test]
fn null_positions_with_count_names_the_buffer_and_zero_count_stays_empty() {
    crate::register();
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let bytes = uuid::Uuid::new_v4().into_bytes();
        let indices = [0u32, 1, 2];
        for (count, message) in [
            (3, "positions_ptr: null pointer with length 3"),
            (0, "mesh positions must be non-empty"),
        ] {
            // SAFETY: `indices` holds three indices; the positions buffer is rejected first.
            let status = unsafe {
                acacia_mesh_create_from_data(
                    Some(&bytes),
                    std::ptr::null(),
                    count,
                    std::ptr::null(),
                    0,
                    std::ptr::null(),
                    0,
                    std::ptr::null(),
                    0,
                    indices.as_ptr(),
                    3,
                )
            };
            assert_eq!(status, StatusCode::InvalidArgument);
            assert_eq!(peek_last_error(), message);
        }
    })
    .expect("no world is bound");
}
