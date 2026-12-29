//! Channel buffers on `acacia_runtime_mesh_create`/`update`: a null pointer
//! with a non-zero count is an argument error that changes nothing, and a zero
//! count is an absent channel.

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Channel {
    Normals,
    UVs,
    Colors,
    Tangents,
}

const CHANNELS: [Channel; 4] = [Channel::Normals, Channel::UVs, Channel::Colors, Channel::Tangents];

impl Channel {
    fn arg(self) -> &'static str {
        match self {
            Channel::Normals => "normals_ptr",
            Channel::UVs => "uvs_ptr",
            Channel::Colors => "colors_ptr",
            Channel::Tangents => "tangents_ptr",
        }
    }
}

fn call_create_with_null(null: Channel, count: u32) -> (StatusCode, u64) {
    let (positions, normals, uvs, indices) = triangle();
    let colors = [1.0f32; 12];
    let tangents = [1.0f32, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0];
    let pick = |channel: Channel, data: *const f32| {
        if channel == null {
            (std::ptr::null(), count)
        } else {
            (data, 3)
        }
    };
    let (normals_ptr, normal_count) = pick(Channel::Normals, normals.as_ptr());
    let (uvs_ptr, uv_count) = pick(Channel::UVs, uvs.as_ptr());
    let (colors_ptr, color_count) = pick(Channel::Colors, colors.as_ptr());
    let (tangents_ptr, tangent_count) = pick(Channel::Tangents, tangents.as_ptr());
    out_value(|out_handle| {
        // SAFETY: each non-null channel pointer is a live array holding its count of elements.
        unsafe {
            acacia_runtime_mesh_create(
                positions.as_ptr(),
                3,
                normals_ptr,
                normal_count,
                uvs_ptr,
                uv_count,
                colors_ptr,
                color_count,
                tangents_ptr,
                tangent_count,
                indices.as_ptr(),
                3,
                out_handle,
            )
        }
    })
}

fn call_update_with_null(handle: u64, null: Channel, count: u32) -> StatusCode {
    let (positions, normals, uvs, indices) = triangle();
    let colors = [1.0f32; 12];
    let tangents = [1.0f32, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0];
    let pick = |channel: Channel, data: *const f32| {
        if channel == null {
            (std::ptr::null(), count)
        } else {
            (data, 3)
        }
    };
    let (normals_ptr, normal_count) = pick(Channel::Normals, normals.as_ptr());
    let (uvs_ptr, uv_count) = pick(Channel::UVs, uvs.as_ptr());
    let (colors_ptr, color_count) = pick(Channel::Colors, colors.as_ptr());
    let (tangents_ptr, tangent_count) = pick(Channel::Tangents, tangents.as_ptr());
    // SAFETY: each non-null channel pointer is a live array holding its count of elements.
    unsafe {
        acacia_runtime_mesh_update(
            handle,
            positions.as_ptr(),
            3,
            normals_ptr,
            normal_count,
            uvs_ptr,
            uv_count,
            colors_ptr,
            color_count,
            tangents_ptr,
            tangent_count,
            indices.as_ptr(),
            3,
        )
    }
}

#[test]
fn create_with_null_optional_channel_and_count_registers_nothing() {
    crate::register();
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        for channel in CHANNELS {
            let (status, _) = call_create_with_null(channel, 3);
            assert_eq!(status, StatusCode::InvalidArgument, "{channel:?}");
            assert_eq!(
                peek_last_error(),
                format!("{}: null pointer with length 3", channel.arg())
            );
            scope.with_mut(|world| {
                assert!(world.get_resource::<RuntimeMeshRegistry>().unwrap().is_empty());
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
        let (status, handle) = create_triangle();
        assert_eq!(status, StatusCode::Ok);

        for channel in CHANNELS {
            let status = call_update_with_null(handle, channel, 3);
            assert_eq!(status, StatusCode::InvalidArgument, "{channel:?}");
            assert_eq!(
                peek_last_error(),
                format!("{}: null pointer with length 3", channel.arg())
            );
        }

        scope.with_mut(|world| {
            let registry = world.get_resource::<RuntimeMeshRegistry>().unwrap();
            let entry = registry
                .get(runtime_mesh_handle_from_bits(handle).unwrap())
                .expect("mesh preserved");
            assert_eq!(entry.revision(), 1, "rejected updates must not bump revision");
        });
    })
    .expect("no world is bound");
}

#[test]
fn null_optional_channel_with_zero_count_is_absent() {
    crate::register();
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        for channel in CHANNELS {
            let (status, handle) = call_create_with_null(channel, 0);
            assert_eq!(status, StatusCode::Ok, "{channel:?}");
            let (normals, uvs, colors, tangents) = scope.with_mut(|world| {
                let registry = world.get_resource::<RuntimeMeshRegistry>().unwrap();
                let mesh = registry
                    .get(runtime_mesh_handle_from_bits(handle).unwrap())
                    .unwrap()
                    .mesh();
                (
                    acacia_mesh::engine::normals(mesh).len(),
                    acacia_mesh::engine::uvs(mesh).len(),
                    acacia_mesh::engine::colors(mesh).len(),
                    acacia_mesh::engine::tangents(mesh).len(),
                )
            });
            // Tangents auto-generate when omitted and normals + UVs are both present.
            let expected = match channel {
                Channel::Normals => (0, 3, 3, 3),
                Channel::UVs => (3, 0, 3, 3),
                Channel::Colors => (3, 3, 0, 3),
                Channel::Tangents => (3, 3, 3, 3),
            };
            assert_eq!((normals, uvs, colors, tangents), expected, "{channel:?}");
        }
    })
    .expect("no world is bound");
}

#[test]
fn null_positions_with_count_names_the_buffer_and_zero_count_stays_empty() {
    crate::register();
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let indices = [0u32, 1, 2];
        for (count, message) in [
            (3, "positions_ptr: null pointer with length 3"),
            (0, "mesh positions must be non-empty"),
        ] {
            let (status, _) = out_value(|out_handle| {
                // SAFETY: `indices` holds three indices; the positions buffer is rejected first.
                unsafe {
                    acacia_runtime_mesh_create(
                        std::ptr::null(),
                        count,
                        std::ptr::null(),
                        0,
                        std::ptr::null(),
                        0,
                        std::ptr::null(),
                        0,
                        std::ptr::null(),
                        0,
                        indices.as_ptr(),
                        3,
                        out_handle,
                    )
                }
            });
            assert_eq!(status, StatusCode::InvalidArgument);
            assert_eq!(peek_last_error(), message);
        }
    })
    .expect("no world is bound");
}
