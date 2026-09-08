use std::sync::Arc;

use acacia_rhi::{
    CompositeAlphaMode, MemoryIntent, PresentMode, RhiError, RhiResult, SurfaceCapabilities,
    SurfaceConfiguration, SurfaceDescriptor, SurfaceFrame, SurfaceFrameInfo, SurfaceHandle,
    SurfaceIssue, TextureDescriptor, TextureDimension, TextureFormat, TextureUsages,
};
use objc2::{runtime::ProtocolObject, MainThreadMarker};
use objc2_app_kit::NSView;
use objc2_core_foundation::CGSize;
use objc2_metal::{MTLCommandBuffer, MTLCommandQueue, MTLDrawable};
use objc2_quartz_core::{CAMetalDrawable, CAMetalLayer};
use parking_lot::Mutex;
use raw_window_handle::RawWindowHandle;

use super::{
    device::MetalDevice,
    formats::metal_pixel_format,
    resources::{
        DeferredObject, DeferredResource, NativeSurface, NativeSurfaceFrame, NativeSurfaceState,
        NativeTexture,
    },
};

impl MetalDevice {
    pub(crate) fn create_surface_impl(
        &self,
        descriptor: SurfaceDescriptor,
    ) -> RhiResult<SurfaceHandle> {
        let window = descriptor.target.get().window_handle().map_err(|error| {
            RhiError::InvalidDescriptor {
                object: "surface",
                reason: error.to_string(),
            }
        })?;
        let RawWindowHandle::AppKit(handle) = window.as_raw() else {
            return Err(RhiError::InvalidDescriptor {
                object: "surface",
                reason: "the Metal backend requires an AppKit window handle".to_string(),
            });
        };
        let _main_thread = MainThreadMarker::new().ok_or_else(|| RhiError::Backend {
            backend: acacia_rhi::BackendId::METAL,
            code: "appkit-thread".to_string(),
            message: "surface creation must occur on the AppKit main thread".to_string(),
        })?;
        let view = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
        let layer = CAMetalLayer::layer();
        layer.setDevice(Some(&self.native));
        layer.setPixelFormat(metal_pixel_format(TextureFormat::Bgra8UnormSrgb));
        layer.setFramebufferOnly(true);
        layer.setMaximumDrawableCount(3);
        view.setWantsLayer(true);
        view.setLayer(Some(&layer));
        Ok(self.surfaces.lock().insert(Arc::new(NativeSurface {
            state: Mutex::new(NativeSurfaceState {
                layer,
                configuration: None,
            }),
            _target: descriptor.target,
        })))
    }

    pub(crate) fn surface_capabilities_impl(
        &self,
        surface: SurfaceHandle,
    ) -> RhiResult<SurfaceCapabilities> {
        self.surfaces.lock().get(surface)?;
        Ok(SurfaceCapabilities {
            formats: vec![
                TextureFormat::Bgra8UnormSrgb,
                TextureFormat::Bgra8Unorm,
                TextureFormat::Rgba16Float,
            ],
            present_modes: vec![PresentMode::Fifo, PresentMode::Immediate],
            alpha_modes: vec![
                CompositeAlphaMode::Opaque,
                CompositeAlphaMode::Premultiplied,
            ],
            usages: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
            max_frame_latency: Some(2),
        })
    }

    pub(crate) fn configure_surface_impl(
        &self,
        surface: SurfaceHandle,
        configuration: &SurfaceConfiguration,
    ) -> RhiResult<()> {
        let native = self.surfaces.lock().get(surface)?.clone();
        let mut state = native.state.lock();
        if self
            .surface_frames
            .lock()
            .any(|frame| frame.surface == surface)
        {
            return Err(RhiError::InvalidDescriptor {
                object: "surface",
                reason: "cannot configure while a frame is acquired".to_string(),
            });
        }
        let capabilities = self.surface_capabilities_impl(surface)?;
        if configuration.width == 0
            || configuration.height == 0
            || !capabilities.formats.contains(&configuration.format)
            || !capabilities.usages.contains(configuration.usage)
            || !capabilities
                .present_modes
                .contains(&configuration.present_mode)
            || !capabilities.alpha_modes.contains(&configuration.alpha_mode)
            || !(1..=2).contains(&configuration.desired_maximum_frame_latency)
        {
            return Err(RhiError::InvalidDescriptor {
                object: "surface configuration",
                reason:
                    "format, extent, usage, presentation, alpha, or frame latency is unsupported"
                        .to_string(),
            });
        }
        if configuration.view_formats.iter().any(|format| {
            !capabilities.formats.contains(format)
                || configuration.format == *format
                || configuration.format.view_family() != format.view_family()
        }) {
            return Err(RhiError::InvalidDescriptor {
                object: "surface configuration",
                reason: "view format is unsupported".to_string(),
            });
        }
        state
            .layer
            .setPixelFormat(metal_pixel_format(configuration.format));
        state.layer.setWantsExtendedDynamicRangeContent(
            configuration.format == TextureFormat::Rgba16Float,
        );
        state.layer.setDrawableSize(CGSize {
            width: f64::from(configuration.width),
            height: f64::from(configuration.height),
        });
        state
            .layer
            .setMaximumDrawableCount(configuration.desired_maximum_frame_latency as usize + 1);
        state
            .layer
            .setDisplaySyncEnabled(configuration.present_mode == PresentMode::Fifo);
        state
            .layer
            .setFramebufferOnly(configuration.usage == TextureUsages::RENDER_ATTACHMENT);
        state
            .layer
            .setOpaque(configuration.alpha_mode == CompositeAlphaMode::Opaque);
        state.configuration = Some(configuration.clone());
        Ok(())
    }

    pub(crate) fn acquire_surface_frame_impl(
        &self,
        surface: SurfaceHandle,
    ) -> RhiResult<SurfaceFrame> {
        let native = self.surfaces.lock().get(surface)?.clone();
        let state = native.state.lock();
        let configuration = state
            .configuration
            .clone()
            .ok_or(RhiError::Surface(SurfaceIssue::Outdated))?;
        let tracing = tracing::enabled!(target: "acacia_rhi_metal::surface", tracing::Level::TRACE);
        let started = tracing.then(std::time::Instant::now);
        if tracing {
            let submissions = self.submissions.lock();
            tracing::trace!(target: "acacia_rhi_metal::surface",
                ?surface,
                live_frame = self.surface_frames.lock().any(|frame| frame.surface == surface),
                inflight = submissions.inflight.len(),
                front_status = ?submissions.inflight.front().map(|entry| entry.command_buffer.status()),
                latest_completed = ?submissions.latest_completed,
                deferred = self.deferred.lock().len(),
                "acquire begin");
        }
        let drawable = state.layer.nextDrawable();
        if let Some(started) = started {
            tracing::trace!(target: "acacia_rhi_metal::surface", ?surface,
                elapsed_us = started.elapsed().as_micros() as u64,
                available = drawable.is_some(), "acquire end");
        }
        let drawable = drawable.ok_or(RhiError::Surface(SurfaceIssue::Timeout))?;
        let value = drawable.texture();
        let texture_descriptor = TextureDescriptor {
            label: Some("Metal surface frame".to_string()),
            size: acacia_rhi::Extent3d {
                width: configuration.width,
                height: configuration.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: configuration.format,
            usage: configuration.usage,
            memory: MemoryIntent::GpuOnly,
            view_formats: configuration.view_formats.clone(),
        };
        let texture = self.textures.lock().insert(NativeTexture {
            value,
            descriptor: Arc::new(texture_descriptor),
            surface_frame: None,
        });
        let token = self.surface_frames.lock().insert(NativeSurfaceFrame {
            surface,
            texture,
            drawable,
            presentation_scheduled: false,
        });
        self.textures.lock().get_mut(texture)?.surface_frame = Some(token);
        drop(state);
        Ok(SurfaceFrame {
            surface,
            token,
            texture,
            info: SurfaceFrameInfo {
                width: configuration.width,
                height: configuration.height,
                format: configuration.format,
                suboptimal: false,
            },
        })
    }

    pub(crate) fn finish_surface_frame(&self, frame: SurfaceFrame, present: bool) -> RhiResult<()> {
        let stored = {
            let mut frames = self.surface_frames.lock();
            let stored = frames.get(frame.token)?;
            if stored.surface != frame.surface || stored.texture != frame.texture {
                return Err(RhiError::InvalidDescriptor {
                    object: "surface frame",
                    reason: "frame token, surface, and texture do not match".to_string(),
                });
            }
            frames.remove(frame.token)?
        };
        tracing::trace!(target: "acacia_rhi_metal::surface", surface = ?frame.surface,
            token = ?frame.token, present, scheduled = stored.presentation_scheduled,
            "release frame");
        let texture = self.textures.lock().remove(frame.texture)?;
        if texture.surface_frame != Some(frame.token) {
            return Err(RhiError::InvalidDescriptor {
                object: "surface frame",
                reason: "transient texture does not belong to this frame".to_string(),
            });
        }
        let views = self
            .texture_views
            .lock()
            .remove_where(|view| view.texture == frame.texture);
        let retire_after = self.submissions.lock().latest_submitted;
        let mut deferred = self.deferred.lock();
        deferred.push(DeferredObject {
            retire_after,
            _resource: DeferredResource::Texture(texture),
        });
        deferred.extend(views.into_iter().map(|view| DeferredObject {
            retire_after,
            _resource: DeferredResource::TextureView(view),
        }));
        drop(deferred);
        if present && !stored.presentation_scheduled {
            let command_buffer =
                self.queue
                    .commandBuffer()
                    .ok_or_else(|| RhiError::DeviceLost {
                        reason: "Metal could not create a presentation command buffer".to_string(),
                    })?;
            let drawable = ProtocolObject::<dyn MTLDrawable>::from_ref(&*stored.drawable);
            command_buffer.presentDrawable(drawable);
            command_buffer.commit();
        }
        Ok(())
    }
}
