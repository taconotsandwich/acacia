//! Native half of the managed `AsyncGpuReadback` + immediate `Dispose` tests:
//! pins a real `App` with `GpuPlugin` and `GpuComputePlugin` backed by an
//! in-memory `RhiDevice` that stores buffer and texture bytes, so C# tests can
//! run rendered and unrendered frames without requiring a hardware GPU. Built
//! only with `test-fixtures` and `acacia-compute`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use acacia_app::{App, FrameExecution, MinimalPlugins};
use acacia_core::SoftwareAdapterPolicy;
use acacia_ecs::World;
use acacia_gpu::api::TexelCopyTextureInfo;
use acacia_gpu::{GpuComputePlugin, GpuDevice, GpuPlugin, GraphicsConfig, RenderTextureRegistry, TextureStore};
use acacia_rhi::*;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::world_ptr::{InstalledWorld, with_world_mut};

thread_local! {
    static READBACK_APP: RefCell<Option<(u64, InstalledWorld<App>)>> = const { RefCell::new(None) };
}

fn app_world(app: &mut App) -> &mut World {
    &mut app.world
}

struct TextureData {
    width: u32,
    bpp: usize,
    bytes: Vec<u8>,
}

#[derive(Default)]
struct MemoryState {
    next_id: u32,
    latest_submission: Option<SubmissionId>,
    buffers: HashMap<BufferHandle, Vec<u8>>,
    textures: HashMap<TextureHandle, TextureData>,
}

impl MemoryState {
    fn next_object(&mut self) -> u32 {
        self.next_id += 1;
        self.next_id
    }
}

struct MemoryDevice {
    adapter: AdapterInfo,
    state: Mutex<MemoryState>,
}

impl MemoryDevice {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            adapter: AdapterInfo {
                backend: BackendId::new(0x74657375).unwrap(),
                backend_adapter_index: 0,
                name: "compute-readback in-memory test device".into(),
                vendor_id: None,
                device_id: None,
                driver: None,
                physical_device_id: None,
                device_class: DeviceClass::Software,
                address_space: Fact::exact(AddressSpace::Unknown),
                power_class: Fact::unavailable(),
                removable: Fact::unavailable(),
                headless: Fact::exact(true),
                queues: Vec::new(),
                memory_heaps: Vec::new(),
                capabilities: GraphicsCapabilities {
                    features: GraphicsFeatures::empty(),
                    limits: GraphicsLimits::default(),
                    formats: Vec::new(),
                    timestamp_period_picoseconds: Fact::unavailable(),
                },
            },
            state: Mutex::new(MemoryState::default()),
        })
    }
}

struct MemoryFactory(Arc<MemoryDevice>);

impl RhiBackendFactory for MemoryFactory {
    fn backend_id(&self) -> BackendId {
        self.0.adapter.backend
    }

    fn enumerate_adapters(&self, _: Option<SharedSurfaceTarget>) -> RhiFuture<'_, RhiResult<Vec<AdapterInfo>>> {
        Box::pin(async { Ok(vec![self.0.adapter.clone()]) })
    }

    fn open_device(&self, _: AdapterRequest) -> RhiFuture<'_, RhiResult<OpenedDevice>> {
        Box::pin(async {
            Ok(OpenedDevice {
                adapter: self.0.adapter.clone(),
                device: self.0.clone(),
            })
        })
    }
}

fn format_bpp(format: TextureFormat) -> usize {
    match format {
        TextureFormat::R8Unorm => 1,
        TextureFormat::Rg8Unorm | TextureFormat::Rg16Float => 2,
        TextureFormat::Rgba16Float => 8,
        TextureFormat::Rgba32Float => 16,
        _ => 4,
    }
}

impl RhiDevice for MemoryDevice {
    fn as_any(&self) -> &(dyn std::any::Any + Send + Sync) {
        self
    }

    fn adapter_info(&self) -> &AdapterInfo {
        &self.adapter
    }

    fn video_decode_profile_support(&self, _: VideoDecodeProfile) -> RhiResult<Fact<bool>> {
        Ok(Fact::exact(false))
    }

    fn create_buffer(&self, descriptor: &BufferDescriptor) -> RhiResult<BufferHandle> {
        let mut state = self.state.lock().unwrap();
        let handle = BufferHandle::from_parts(state.next_object(), 1).unwrap();
        state.buffers.insert(handle, vec![0; descriptor.size as usize]);
        Ok(handle)
    }

    fn create_texture(&self, descriptor: &TextureDescriptor) -> RhiResult<TextureHandle> {
        let mut state = self.state.lock().unwrap();
        let handle = TextureHandle::from_parts(state.next_object(), 1).unwrap();
        let bpp = format_bpp(descriptor.format);
        let size = (descriptor.size.width as usize) * (descriptor.size.height as usize) * bpp;
        state.textures.insert(
            handle,
            TextureData {
                width: descriptor.size.width,
                bpp,
                bytes: vec![0; size],
            },
        );
        Ok(handle)
    }

    fn create_texture_view(&self, _: TextureHandle, _: &TextureViewDescriptor) -> RhiResult<TextureViewHandle> {
        let mut state = self.state.lock().unwrap();
        Ok(TextureViewHandle::from_parts(state.next_object(), 1).unwrap())
    }

    fn create_sampler(&self, _: &SamplerDescriptor) -> RhiResult<SamplerHandle> {
        let mut state = self.state.lock().unwrap();
        Ok(SamplerHandle::from_parts(state.next_object(), 1).unwrap())
    }

    fn create_shader(&self, _: &ShaderDescriptor) -> RhiResult<ShaderHandle> {
        let mut state = self.state.lock().unwrap();
        Ok(ShaderHandle::from_parts(state.next_object(), 1).unwrap())
    }

    fn create_bind_group_layout(&self, _: &BindGroupLayoutDescriptor) -> RhiResult<BindGroupLayoutHandle> {
        let mut state = self.state.lock().unwrap();
        Ok(BindGroupLayoutHandle::from_parts(state.next_object(), 1).unwrap())
    }

    fn create_bind_group(&self, _: &BindGroupDescriptor) -> RhiResult<BindGroupHandle> {
        let mut state = self.state.lock().unwrap();
        Ok(BindGroupHandle::from_parts(state.next_object(), 1).unwrap())
    }

    fn create_render_pipeline(&self, _: &RenderPipelineDescriptor) -> RhiResult<RenderPipelineHandle> {
        let mut state = self.state.lock().unwrap();
        Ok(RenderPipelineHandle::from_parts(state.next_object(), 1).unwrap())
    }

    fn create_compute_pipeline(&self, _: &ComputePipelineDescriptor) -> RhiResult<ComputePipelineHandle> {
        let mut state = self.state.lock().unwrap();
        Ok(ComputePipelineHandle::from_parts(state.next_object(), 1).unwrap())
    }

    fn create_query_set(&self, _: &QuerySetDescriptor) -> RhiResult<QuerySetHandle> {
        let mut state = self.state.lock().unwrap();
        Ok(QuerySetHandle::from_parts(state.next_object(), 1).unwrap())
    }

    fn destroy(&self, object: ObjectHandle) -> RhiResult<()> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        match object {
            ObjectHandle::Buffer(handle) => {
                state.buffers.remove(&handle);
            }
            ObjectHandle::Texture(handle) => {
                state.textures.remove(&handle);
            }
            _ => {}
        }
        Ok(())
    }

    fn submit(&self, submission: OrderedSubmission) -> RhiResult<SubmissionId> {
        let mut state = self.state.lock().unwrap();
        for packet in submission.packets {
            for operation in packet.operations {
                let FrameOperation::Transfer(transfer) = operation else {
                    continue;
                };
                for command in transfer.commands {
                    match command {
                        TransferCommand::WriteBuffer { buffer, offset, data } => {
                            let Some(dst) = state.buffers.get_mut(&buffer) else {
                                return Err(RhiError::InvalidHandle {
                                    kind: ObjectHandle::Buffer(buffer).kind(),
                                    bits: ObjectHandle::Buffer(buffer).bits(),
                                });
                            };
                            let start = offset as usize;
                            dst[start..start + data.len()].copy_from_slice(&data);
                        }
                        TransferCommand::WriteTexture {
                            destination,
                            layout,
                            size,
                            data,
                        } => {
                            let Some(tex) = state.textures.get_mut(&destination.texture) else {
                                return Err(RhiError::InvalidHandle {
                                    kind: ObjectHandle::Texture(destination.texture).kind(),
                                    bits: ObjectHandle::Texture(destination.texture).bits(),
                                });
                            };
                            let row_bytes = (size.width as usize) * tex.bpp;
                            let src_stride = layout.bytes_per_row.map_or(row_bytes, |v| v as usize);
                            let dst_stride = (tex.width as usize) * tex.bpp;
                            let base = layout.offset as usize;
                            for row in 0..size.height as usize {
                                let src = &data[base + row * src_stride..base + row * src_stride + row_bytes];
                                let dst = &mut tex.bytes[row * dst_stride..row * dst_stride + row_bytes];
                                dst.copy_from_slice(src);
                            }
                        }
                        TransferCommand::CopyBufferToBuffer {
                            source,
                            source_offset,
                            destination,
                            destination_offset,
                            size,
                        } => {
                            let Some(bytes) = state.buffers.get(&source).map(|src| {
                                let start = source_offset as usize;
                                src[start..start + size as usize].to_vec()
                            }) else {
                                return Err(RhiError::InvalidHandle {
                                    kind: ObjectHandle::Buffer(source).kind(),
                                    bits: ObjectHandle::Buffer(source).bits(),
                                });
                            };
                            let Some(dst) = state.buffers.get_mut(&destination) else {
                                return Err(RhiError::InvalidHandle {
                                    kind: ObjectHandle::Buffer(destination).kind(),
                                    bits: ObjectHandle::Buffer(destination).bits(),
                                });
                            };
                            let start = destination_offset as usize;
                            dst[start..start + bytes.len()].copy_from_slice(&bytes);
                        }
                        TransferCommand::CopyTextureToBuffer {
                            source,
                            destination,
                            size,
                        } => {
                            let Some((bpp, src_stride, src_bytes)) = state
                                .textures
                                .get(&source.texture)
                                .map(|tex| (tex.bpp, (tex.width as usize) * tex.bpp, tex.bytes.clone()))
                            else {
                                return Err(RhiError::InvalidHandle {
                                    kind: ObjectHandle::Texture(source.texture).kind(),
                                    bits: ObjectHandle::Texture(source.texture).bits(),
                                });
                            };
                            let Some(dst) = state.buffers.get_mut(&destination.buffer) else {
                                return Err(RhiError::InvalidHandle {
                                    kind: ObjectHandle::Buffer(destination.buffer).kind(),
                                    bits: ObjectHandle::Buffer(destination.buffer).bits(),
                                });
                            };
                            let row_bytes = (size.width as usize) * bpp;
                            let dst_stride = destination.layout.bytes_per_row.map_or(row_bytes, |v| v as usize);
                            let base = destination.layout.offset as usize;
                            for row in 0..size.height as usize {
                                let src = &src_bytes[row * src_stride..row * src_stride + row_bytes];
                                let out = &mut dst[base + row * dst_stride..base + row * dst_stride + row_bytes];
                                out.copy_from_slice(src);
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        let next = state.latest_submission.map_or(1, |id| id.value() + 1);
        let id = SubmissionId::new(next).unwrap();
        state.latest_submission = Some(id);
        Ok(id)
    }

    fn poll(&self, _: PollMode) -> RhiResult<SubmissionProgress> {
        let state = self.state.lock().unwrap();
        Ok(SubmissionProgress {
            latest_submitted: state.latest_submission,
            latest_completed: state.latest_submission,
        })
    }

    fn map_buffer<'a>(&'a self, readback: BufferReadback, mut visit: BufferVisit<'a>) -> RhiFuture<'a, RhiResult<()>> {
        let bytes = {
            let state = self.state.lock().unwrap();
            let Some(buf) = state.buffers.get(&readback.buffer) else {
                return Box::pin(async move {
                    Err(RhiError::InvalidHandle {
                        kind: ObjectHandle::Buffer(readback.buffer).kind(),
                        bits: ObjectHandle::Buffer(readback.buffer).bits(),
                    })
                });
            };
            buf[readback.range.start as usize..readback.range.end as usize].to_vec()
        };
        visit(&bytes);
        Box::pin(async { Ok(()) })
    }

    fn read_timestamps(&self, _: &TimestampReadback) -> RhiResult<Option<TimestampResults>> {
        Ok(None)
    }

    fn transfer_statistics(&self) -> TransferStatistics {
        TransferStatistics::default()
    }

    fn buffer_idle(&self, _: BufferHandle) -> RhiResult<bool> {
        Ok(true)
    }

    fn create_surface(&self, _: SurfaceDescriptor) -> RhiResult<SurfaceHandle> {
        panic!("unexpected surface")
    }

    fn surface_capabilities(&self, _: SurfaceHandle) -> RhiResult<SurfaceCapabilities> {
        panic!("unexpected surface query")
    }

    fn configure_surface(&self, _: SurfaceHandle, _: &SurfaceConfiguration) -> RhiResult<()> {
        panic!("unexpected surface config")
    }

    fn acquire_surface_frame(
        &self,
        _: SurfaceHandle,
        _: &std::task::Waker,
    ) -> RhiResult<std::task::Poll<SurfaceFrame>> {
        panic!("unexpected surface frame")
    }

    fn present_surface_frame(&self, _: SurfaceFrame) -> RhiResult<()> {
        panic!("unexpected present")
    }

    fn discard_surface_frame(&self, _: SurfaceFrame) -> RhiResult<()> {
        panic!("unexpected discard")
    }
}

/// Pin a fresh `App` with `GpuPlugin` (backed by the in-memory `RhiDevice`)
/// and `GpuComputePlugin` on this thread. Returns its handle, or zero when a
/// world is already pinned here.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_compute_readback_world_install() -> u64 {
    acacia_ffi_abi::guard(|| {
        let mut config = GraphicsConfig::default();
        config.adapter.software = SoftwareAdapterPolicy::Require;
        let Ok(gpu) = GpuDevice::new_with_backend_factory(
            None,
            &config,
            "compute-readback-mock",
            Arc::new(MemoryFactory(MemoryDevice::new())),
        ) else {
            set_last_error("failed to create in-memory test GPU device");
            return 0;
        };
        let mut app = Box::new(App::new());
        app.add_plugins(MinimalPlugins);
        GpuPlugin::insert_device(&mut app, gpu);
        app.add_plugin(GpuComputePlugin);
        let handle = &*app as *const App as u64;
        let Ok(app) = InstalledWorld::install(app, app_world) else {
            set_last_error("script world pointer already set");
            return 0;
        };
        READBACK_APP.with(|slot| *slot.borrow_mut() = Some((handle, app)));
        handle
    })
}

/// Unpin and free an app from [`acacia_test_compute_readback_world_install`].
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_compute_readback_world_uninstall(handle: u64) -> bool {
    acacia_ffi_abi::guard(|| {
        let removed = READBACK_APP.with(|slot| {
            let mut slot = slot.borrow_mut();
            let pinned = slot
                .as_mut()
                .is_some_and(|(pinned, app)| *pinned == handle && app.try_uninstall());
            if pinned { slot.take() } else { None }
        });
        let uninstalled = removed.is_some();
        drop(removed);
        uninstalled
    })
}

/// Run one frame of the pinned compute-readback app (`app.update()` when
/// `unrendered == 0`, or `FrameExecution::UpdateOnly` + `end_unrendered_frame`
/// otherwise).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_compute_readback_step(handle: u64, unrendered: u8) -> bool {
    acacia_ffi_abi::guard(|| {
        READBACK_APP
            .with(|slot| {
                let mut slot = slot.borrow_mut();
                let (_, app) = slot.as_mut().filter(|(pinned, _)| *pinned == handle)?;
                app.with_owner(|app| {
                    if unrendered == 0 {
                        app.update();
                    } else {
                        app.run_frame(FrameExecution::UpdateOnly);
                        app.end_unrendered_frame();
                    }
                });
                Some(())
            })
            .is_some()
    })
}

/// Upload `len` tightly packed pixel bytes into the GPU color texture of
/// `render_texture_handle`, allocating its GPU target first if needed.
///
/// # Safety
///
/// `pixels` must point to `len` readable bytes when `len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_test_compute_readback_fill_texture(
    render_texture_handle: u64,
    pixels: *const u8,
    len: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if pixels.is_null() || len <= 0 {
            set_last_error("pixel buffer must be non-null and non-empty");
            return StatusCode::InvalidArgument;
        }
        // SAFETY: caller guarantees `pixels` is valid for `len` readable bytes.
        let data = unsafe { std::slice::from_raw_parts(pixels, len as usize) };
        match with_world_mut(|world| {
            let Some(gpu) = world.get_resource::<GpuDevice>().map(|g| g.clone()) else {
                set_last_error("no GpuDevice installed");
                return StatusCode::InternalError;
            };
            let rt_h = Handle::from_bits(render_texture_handle).unwrap_or(Handle::PLACEHOLDER);
            let result = world.resource_scope::<TextureStore, _>(|world, mut textures| {
                let mut rt_reg = world.resource_mut::<RenderTextureRegistry>();
                let Some(target) = rt_reg.ensure_gpu_target(rt_h, &gpu, &mut textures) else {
                    return Err("invalid RenderTexture handle".to_owned());
                };
                let rt = rt_reg.get(rt_h).unwrap();
                let bpp = rt.format.bytes_per_pixel();
                let tex = textures.texture(target.color_texture).unwrap();
                gpu.write_texture(
                    TexelCopyTextureInfo {
                        texture: tex,
                        mip_level: 0,
                        origin: Origin3d::default(),
                        aspect: TextureAspect::All,
                    },
                    data,
                    BufferDataLayout {
                        offset: 0,
                        bytes_per_row: Some(rt.width * bpp as u32),
                        rows_per_image: Some(rt.height),
                    },
                    Extent3d {
                        width: rt.width,
                        height: rt.height,
                        depth_or_array_layers: 1,
                    },
                )
                .map_err(|error| error.to_string())
            });
            match result {
                Some(Ok(_)) => StatusCode::Ok,
                Some(Err(message)) => {
                    set_last_error(&message);
                    if message == "invalid RenderTexture handle" {
                        StatusCode::InvalidArgument
                    } else {
                        StatusCode::InternalError
                    }
                }
                None => {
                    set_last_error("no TextureStore installed");
                    StatusCode::InternalError
                }
            }
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}
