use super::validate_shared_texture_descriptor;
use crate::{
    Extent3d, MemoryIntent, RhiError, TextureDescriptor, TextureDimension, TextureFormat,
    TextureUsages,
};
#[cfg(unix)]
use crate::{SharedMemoryHandle, SharedTextureMemory};

fn frame() -> TextureDescriptor {
    TextureDescriptor {
        label: None,
        size: Extent3d {
            width: 64,
            height: 32,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: TextureFormat::Rgba8UnormSrgb,
        usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
        memory: MemoryIntent::GpuOnly,
        view_formats: Vec::new(),
    }
}

#[test]
fn a_shared_texture_is_one_plain_2d_colour_image() {
    assert!(validate_shared_texture_descriptor(&frame()).is_ok());
    let refused = [
        TextureDescriptor {
            dimension: TextureDimension::D3,
            ..frame()
        },
        TextureDescriptor {
            size: Extent3d {
                depth_or_array_layers: 2,
                ..frame().size
            },
            ..frame()
        },
        TextureDescriptor {
            mip_level_count: 2,
            ..frame()
        },
        TextureDescriptor {
            sample_count: 4,
            ..frame()
        },
        TextureDescriptor {
            format: TextureFormat::Depth32Float,
            ..frame()
        },
        TextureDescriptor {
            format: TextureFormat::Bc7RgbaUnorm,
            ..frame()
        },
        TextureDescriptor {
            view_formats: vec![TextureFormat::Rgba8Unorm],
            ..frame()
        },
        TextureDescriptor {
            memory: MemoryIntent::TransientAttachment,
            ..frame()
        },
    ];
    for descriptor in refused {
        assert!(
            matches!(
                validate_shared_texture_descriptor(&descriptor),
                Err(RhiError::InvalidDescriptor {
                    object: "shared texture",
                    ..
                })
            ),
            "{descriptor:?}"
        );
    }
}

#[cfg(unix)]
#[test]
fn a_cloned_fd_reaches_the_same_memory_after_the_original_closes() {
    use std::io::{Read, Write};
    use std::os::unix::net::UnixStream;

    let (ours, mut peer) = UnixStream::pair().unwrap();
    let memory = SharedTextureMemory {
        layout: vec![7, 8],
        handle: SharedMemoryHandle::Fd(ours.into()),
    };
    let clone = memory.try_clone().unwrap();
    drop(memory);

    assert_eq!(clone.layout, [7, 8]);
    let mut stream = UnixStream::from(clone.handle.into_fd().unwrap());
    stream.write_all(b"same").unwrap();
    let mut read = [0; 4];
    peer.read_exact(&mut read).unwrap();
    assert_eq!(&read, b"same");
}

#[cfg(target_os = "macos")]
#[test]
fn a_cloned_send_right_holds_a_reference_of_its_own() {
    use crate::MachSendRight;

    const MACH_PORT_RIGHT_SEND: u32 = 0;
    const MACH_PORT_RIGHT_RECEIVE: u32 = 1;
    const MACH_MSG_TYPE_MAKE_SEND: u32 = 20;
    unsafe extern "C" {
        static mach_task_self_: u32;
        fn mach_port_allocate(task: u32, right: u32, name: *mut u32) -> i32;
        fn mach_port_insert_right(task: u32, name: u32, right: u32, kind: u32) -> i32;
        fn mach_port_get_refs(task: u32, name: u32, right: u32, refs: *mut u32) -> i32;
        fn mach_port_mod_refs(task: u32, name: u32, right: u32, delta: i32) -> i32;
    }
    let send_refs = |name: u32| {
        let mut refs = 0;
        // SAFETY: `name` is a port name of this task and `refs` is a live out-parameter.
        let status =
            unsafe { mach_port_get_refs(mach_task_self_, name, MACH_PORT_RIGHT_SEND, &mut refs) };
        assert_eq!(status, 0);
        refs
    };
    let mut name = 0;
    // SAFETY: the calls make a receive right of this task and one send right to it, which the
    // `MachSendRight` below takes over.
    let right = unsafe {
        assert_eq!(
            mach_port_allocate(mach_task_self_, MACH_PORT_RIGHT_RECEIVE, &mut name),
            0
        );
        assert_eq!(
            mach_port_insert_right(mach_task_self_, name, name, MACH_MSG_TYPE_MAKE_SEND),
            0
        );
        MachSendRight::from_raw(name)
    };

    let clone = right.try_clone().unwrap();
    assert_eq!(clone.as_raw(), name);
    assert_eq!(send_refs(name), 2);
    drop(clone);
    assert_eq!(send_refs(name), 1);
    drop(right);
    assert_eq!(send_refs(name), 0);
    // SAFETY: the receive right made above is this test's to release.
    unsafe { mach_port_mod_refs(mach_task_self_, name, MACH_PORT_RIGHT_RECEIVE, -1) };
}
