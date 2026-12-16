use std::sync::Arc;
use std::task::{Poll, Waker};

use acacia_rhi::{
    CompositeAlphaMode, DescriptorValidationError, MemoryIntent, PresentMode, RhiError, RhiResult, SurfaceCapabilities,
    SurfaceConfiguration, SurfaceDescriptor, SurfaceFrame, SurfaceFrameInfo, SurfaceHandle, SurfaceIssue,
    TextureDescriptor, TextureDimension, TextureFormat, TextureUsages,
};
use objc2::{
    MainThreadMarker,
    rc::{Retained, autoreleasepool},
    runtime::ProtocolObject,
};
use objc2_app_kit::NSView;
use objc2_core_foundation::CGSize;
use objc2_metal::{MTLCommandBuffer, MTLCommandQueue, MTLDrawable};
use objc2_quartz_core::{CAMetalDrawable, CAMetalLayer};
use parking_lot::Mutex;
use raw_window_handle::{HandleError, RawWindowHandle};

use super::{
    device::MetalDevice,
    formats::metal_pixel_format,
    resources::{
        AcquiredDrawable, DeferredObject, DeferredResource, MetalTexture, NativeSurface, NativeSurfaceFrame,
        NativeTexture,
    },
};

struct DrawableSource {
    layer: Retained<CAMetalLayer>,
    _target: acacia_rhi::SharedSurfaceTarget,
    configuration: Option<SurfaceConfiguration>,
}

// SAFETY: the layer is installed on its AppKit view on the main thread before the source moves
// to the acquisition worker, which then alone configures it and calls nextDrawable. The retained
// window target is never messaged by the worker.
unsafe impl Send for DrawableSource {}

impl DrawableSource {
    fn acquire(&mut self, configuration: SurfaceConfiguration) -> RhiResult<AcquiredDrawable> {
        autoreleasepool(|_| {
            if self.configuration.as_ref() != Some(&configuration) {
                self.layer.setPixelFormat(metal_pixel_format(configuration.format));
                self.layer
                    .setWantsExtendedDynamicRangeContent(configuration.format == TextureFormat::Rgba16Float);
                self.layer.setDrawableSize(CGSize {
                    width: f64::from(configuration.width),
                    height: f64::from(configuration.height),
                });
                self.layer
                    .setMaximumDrawableCount(configuration.desired_maximum_frame_latency as usize + 1);
                self.layer
                    .setDisplaySyncEnabled(configuration.present_mode == PresentMode::Fifo);
                self.layer
                    .setFramebufferOnly(configuration.usage == TextureUsages::RENDER_ATTACHMENT);
                self.layer
                    .setOpaque(configuration.alpha_mode == CompositeAlphaMode::Opaque);
                self.configuration = Some(configuration);
            }
            let started = tracing::enabled!(target: "acacia_rhi_metal::surface", tracing::Level::TRACE)
                .then(std::time::Instant::now);
            let drawable = self.layer.nextDrawable();
            if let Some(started) = started {
                tracing::trace!(target: "acacia_rhi_metal::surface",
                    elapsed_us = started.elapsed().as_micros() as u64,
                    available = drawable.is_some(), "worker acquire end");
            }
            drawable
                .map(AcquiredDrawable)
                .ok_or(RhiError::Surface(SurfaceIssue::Timeout))
        })
    }
}

impl MetalDevice {
    pub(crate) fn create_surface_impl(&self, descriptor: SurfaceDescriptor) -> RhiResult<SurfaceHandle> {
        let window = descriptor
            .target
            .get()
            .window_handle()
            .map_err(|error| RhiError::InvalidDescriptor {
                object: "surface",
                reason: match error {
                    HandleError::NotSupported => {
                        DescriptorValidationError::RawWindowHandleNotSupported { kind: "window" }
                    }
                    _ => DescriptorValidationError::RawWindowHandleUnavailable { kind: "window" },
                },
            })?;
        let RawWindowHandle::AppKit(handle) = window.as_raw() else {
            return Err(RhiError::InvalidDescriptor {
                object: "surface",
                reason: DescriptorValidationError::UnsupportedWindowHandle { backend: "Metal" },
            });
        };
        let _main_thread = MainThreadMarker::new().ok_or_else(|| RhiError::Backend {
            backend: acacia_rhi::BackendId::METAL,
            code: "appkit-thread".to_string(),
            message: "surface creation must occur on the AppKit main thread".to_string(),
        })?;
        // SAFETY: the AppKit handle stays valid while `descriptor.target` lives, which outlives
        // this call, and its ns_view is the window's live NSView, messaged here on the main thread.
        let view = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
        let layer = CAMetalLayer::layer();
        layer.setDevice(Some(&self.native));
        layer.setPixelFormat(metal_pixel_format(TextureFormat::Bgra8UnormSrgb));
        layer.setFramebufferOnly(true);
        layer.setMaximumDrawableCount(3);
        layer.setAllowsNextDrawableTimeout(true);
        view.setWantsLayer(true);
        view.setLayer(Some(&layer));
        let mut source = DrawableSource {
            layer,
            _target: descriptor.target,
            configuration: None,
        };
        let acquisition = crate::acquisition::Acquisition::new(move |configuration| source.acquire(configuration))?;
        Ok(self.surfaces.lock().insert(Arc::new(NativeSurface {
            configuration: Mutex::new(None),
            acquisition,
        })))
    }

    pub(crate) fn surface_capabilities_impl(&self, surface: SurfaceHandle) -> RhiResult<SurfaceCapabilities> {
        self.surfaces.lock().get(surface)?;
        Ok(SurfaceCapabilities {
            formats: vec![
                TextureFormat::Bgra8UnormSrgb,
                TextureFormat::Bgra8Unorm,
                TextureFormat::Rgba16Float,
            ],
            present_modes: vec![PresentMode::Fifo, PresentMode::Immediate],
            alpha_modes: vec![CompositeAlphaMode::Opaque, CompositeAlphaMode::Premultiplied],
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
        let mut desired = native.configuration.lock();
        if self.surface_frames.lock().any(|frame| frame.surface == surface) {
            return Err(RhiError::InvalidDescriptor {
                object: "surface",
                reason: DescriptorValidationError::SurfaceHasAcquiredFrame,
            });
        }
        let capabilities = self.surface_capabilities_impl(surface)?;
        if configuration.width == 0 || configuration.height == 0 {
            return Err(RhiError::InvalidDescriptor {
                object: "surface configuration",
                reason: DescriptorValidationError::ZeroSurfaceExtent {
                    width: configuration.width,
                    height: configuration.height,
                },
            });
        }
        if !capabilities.formats.contains(&configuration.format) {
            return Err(RhiError::InvalidDescriptor {
                object: "surface configuration",
                reason: DescriptorValidationError::SurfaceFormatUnsupported {
                    format: configuration.format,
                },
            });
        }
        if !capabilities.usages.contains(configuration.usage) {
            return Err(RhiError::InvalidDescriptor {
                object: "surface configuration",
                reason: DescriptorValidationError::SurfaceUsageUnsupported {
                    usage: configuration.usage,
                },
            });
        }
        if !capabilities.present_modes.contains(&configuration.present_mode) {
            return Err(RhiError::InvalidDescriptor {
                object: "surface configuration",
                reason: DescriptorValidationError::SurfacePresentModeUnsupported {
                    mode: configuration.present_mode,
                },
            });
        }
        if !capabilities.alpha_modes.contains(&configuration.alpha_mode) {
            return Err(RhiError::InvalidDescriptor {
                object: "surface configuration",
                reason: DescriptorValidationError::SurfaceAlphaModeUnsupported {
                    mode: configuration.alpha_mode,
                },
            });
        }
        if !(1..=2).contains(&configuration.desired_maximum_frame_latency) {
            return Err(RhiError::InvalidDescriptor {
                object: "surface configuration",
                reason: DescriptorValidationError::SurfaceFrameLatencyOutOfRange {
                    requested: configuration.desired_maximum_frame_latency,
                    min: 1,
                    max: 2,
                },
            });
        }
        for &format in &configuration.view_formats {
            if !capabilities.formats.contains(&format) {
                return Err(RhiError::InvalidDescriptor {
                    object: "surface configuration",
                    reason: DescriptorValidationError::SurfaceFormatUnsupported { format },
                });
            }
            if configuration.format == format || configuration.format.view_family() != format.view_family() {
                return Err(RhiError::InvalidDescriptor {
                    object: "surface configuration",
                    reason: DescriptorValidationError::IncompatibleViewFormat {
                        texture_format: configuration.format,
                        view_format: format,
                    },
                });
            }
        }
        native.acquisition.invalidate();
        *desired = Some(configuration.clone());
        Ok(())
    }

    pub(crate) fn acquire_surface_frame_impl(
        &self,
        surface: SurfaceHandle,
        waker: &Waker,
    ) -> RhiResult<Poll<SurfaceFrame>> {
        let native = self.surfaces.lock().get(surface)?.clone();
        if self.surface_frames.lock().any(|frame| frame.surface == surface) {
            return Err(RhiError::InvalidDescriptor {
                object: "surface",
                reason: DescriptorValidationError::SurfaceHasAcquiredFrame,
            });
        }
        let configuration = native
            .configuration
            .lock()
            .clone()
            .ok_or(RhiError::Surface(SurfaceIssue::Outdated))?;
        let Poll::Ready(drawable) = native.acquisition.poll(configuration.clone(), waker)? else {
            return Ok(Poll::Pending);
        };
        let value = MetalTexture::new(drawable.0.texture(), None);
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
        Ok(Poll::Ready(SurfaceFrame {
            surface,
            token,
            texture,
            info: SurfaceFrameInfo {
                width: configuration.width,
                height: configuration.height,
                format: configuration.format,
                suboptimal: false,
            },
        }))
    }

    pub(crate) fn finish_surface_frame(&self, frame: SurfaceFrame, present: bool) -> RhiResult<()> {
        let stored = {
            let mut frames = self.surface_frames.lock();
            let stored = frames.get(frame.token)?;
            if stored.surface != frame.surface || stored.texture != frame.texture {
                return Err(RhiError::InvalidDescriptor {
                    object: "surface frame",
                    reason: DescriptorValidationError::SurfaceFrameIdentityMismatch,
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
                reason: DescriptorValidationError::SurfaceFrameTextureOwnershipMismatch,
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
            let command_buffer = self.queue.commandBuffer().ok_or_else(|| RhiError::DeviceLost {
                reason: "Metal could not create a presentation command buffer".to_string(),
            })?;
            let drawable = ProtocolObject::<dyn MTLDrawable>::from_ref(&*stored.drawable.0);
            command_buffer.presentDrawable(drawable);
            command_buffer.commit();
        }
        Ok(())
    }
}
