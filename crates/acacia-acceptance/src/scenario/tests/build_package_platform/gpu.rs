use std::{
    panic::{catch_unwind, AssertUnwindSafe},
    rc::Rc,
};

use acacia_gpu::api::{
    BufferInitDescriptor, CommandEncoderDescriptor, RenderPassColorAttachment,
    RenderPassDescriptor, TexelCopyBufferInfo, TexelCopyTextureInfo, Texture,
};
use acacia_gpu::{
    read_texture_rgba8, BufferUsages, Color, Extent3d, GpuDevice, LoadOp, Operations, Origin3d,
    StoreOp, TexelCopyBufferLayout, TextureAspect, TextureDescriptor, TextureDimension,
    TextureFormat, TextureHandle, TextureStore, TextureUsages, COPY_BYTES_PER_ROW_ALIGNMENT,
};

use super::super::super::{
    oracles::{
        qualify_quadrant_readback, qualify_resize_readback, QuadrantReadbackObservation,
        ResizeReadbackObservation, Rgba8ReadbackProjection,
    },
    panic_payload,
};
use crate::{
    collect_host_capability_probes, contract::runner_capability,
    preflight_runner_capability_environment, validate_runner_capability_declaration_environment,
    AcceptanceEnvironment, AutomationMode, CapabilityExecutionDecision, CapabilityPreflightStatus,
    CapabilityProbeLease, ExecutionTarget, GherkinScenarioId, ScenarioCapability,
    ScenarioExecutionId,
};

mod worker;

const RGBA8_BYTES_PER_PIXEL: u32 = 4;
const STAGING_SENTINEL: u8 = 0xa5;

const QUADRANT_WIDTH: u32 = 8;
const QUADRANT_HEIGHT: u32 = 6;
const QUADRANT_CELL_WIDTH: u32 = 4;
const QUADRANT_CELL_HEIGHT: u32 = 3;

const RESIZE_BEFORE_WIDTH: u32 = 4;
const RESIZE_BEFORE_HEIGHT: u32 = 3;
const RESIZE_AFTER_WIDTH: u32 = 7;
const RESIZE_AFTER_HEIGHT: u32 = 2;

const RED: Color = Color {
    r: 1.0,
    g: 0.0,
    b: 0.0,
    a: 1.0,
};
const GREEN: Color = Color {
    r: 0.0,
    g: 1.0,
    b: 0.0,
    a: 1.0,
};
const BLUE: Color = Color {
    r: 0.0,
    g: 0.0,
    b: 1.0,
    a: 1.0,
};
const WHITE: Color = Color {
    r: 1.0,
    g: 1.0,
    b: 1.0,
    a: 1.0,
};

const FAILURE_CONTROL: &str = "injected GPU adapter failure after texture allocation";

#[test]
#[ignore = "requires formal GPU and complete-descendant-containment capability decision"]
fn real_gpu_quadrant_readback_matches_the_cpu_reference() {
    let Some(artifact) = formal_gpu_worker_artifact(worker::GpuWorkerCase::QuadrantReadback) else {
        return;
    };
    let observation = artifact
        .quadrant_readback()
        .expect("quadrant worker must publish a quadrant observation");
    qualify_quadrant_readback(observation)
        .expect("real GPU quadrant readback must satisfy the reviewed CPU reference");
}

#[test]
#[ignore = "requires formal GPU and complete-descendant-containment capability decision"]
fn real_gpu_resize_invalidates_the_old_handle_without_stale_pixels() {
    let Some(artifact) = formal_gpu_worker_artifact(worker::GpuWorkerCase::ResizeIntegrity) else {
        return;
    };
    let observation = artifact
        .resize_readback()
        .expect("resize worker must publish a resize observation");
    qualify_resize_readback(observation)
        .expect("real GPU resize readback must satisfy the reviewed replacement contract");
}

#[test]
fn gpu_failure_path_closes_the_adapter_and_preserves_the_retained_lease() {
    let artifact = match worker::run_nonformal_gpu_worker(worker::GpuWorkerCase::FailureCleanup)
        .expect("bounded non-formal GPU failure-cleanup worker must qualify")
    {
        worker::NonformalGpuWorkerOutcome::Completed(artifact) => artifact,
        worker::NonformalGpuWorkerOutcome::Unavailable(outcome) => {
            assert_eq!(
                outcome.status(),
                CapabilityPreflightStatus::Unavailable,
                "non-formal GPU exercise must retain typed Unavailable preflight"
            );
            return;
        }
    };
    let (failure, followup) = artifact
        .failure_cleanup()
        .expect("failure-cleanup worker must publish its exact failure and follow-up");
    assert_eq!(failure, FAILURE_CONTROL);
    qualify_quadrant_readback(followup)
        .expect("the retained GPU lease must remain usable after failure-path cleanup");
}

fn formal_gpu_worker_artifact(case: worker::GpuWorkerCase) -> Option<worker::GpuWorkerArtifact> {
    match worker::run_formal_gpu_worker(case).expect("bounded formal GPU worker must qualify") {
        worker::FormalGpuWorkerOutcome::Completed(artifact) => Some(artifact),
        worker::FormalGpuWorkerOutcome::Unavailable(decision) => {
            assert_eq!(
                decision.status(),
                CapabilityPreflightStatus::Unavailable,
                "non-runnable formal GPU scenario must retain typed Unavailable preflight"
            );
            None
        }
    }
}

fn required_gpu_decision(scenario_id: &str) -> Result<CapabilityExecutionDecision, String> {
    let requirements = [
        runner_capability(ScenarioCapability::Gpu),
        runner_capability(ScenarioCapability::CompleteDescendantContainment),
    ];
    let declared = requirements
        .iter()
        .copied()
        .filter(|requirement| {
            validate_runner_capability_declaration_environment(*requirement).is_ok()
        })
        .collect::<Vec<_>>();
    let probes = collect_host_capability_probes(
        &declared,
        ExecutionTarget::new(AutomationMode::Automated, AcceptanceEnvironment::Gpu),
    )
    .map_err(|error| {
        format!("the host GPU and containment collectors rejected the probe request: {error}")
    })?;
    let preflight = preflight_runner_capability_environment(&requirements, &probes);
    let execution_id = ScenarioExecutionId::ordinary(
        GherkinScenarioId::parse(scenario_id)
            .map_err(|error| format!("GPU test scenario ID is invalid: {error}"))?,
    );
    Ok(CapabilityExecutionDecision::for_test(
        execution_id,
        preflight.outcomes().to_vec(),
    ))
}

fn gpu_lease(decision: &CapabilityExecutionDecision) -> Result<&CapabilityProbeLease, String> {
    let mut gpu = None;
    let mut containment_count = 0_usize;
    for lease in decision.available_leases() {
        match lease.capability() {
            ScenarioCapability::Gpu => {
                if gpu.replace(lease).is_some() {
                    return Err("GPU readback received duplicate GPU leases".to_owned());
                }
            }
            ScenarioCapability::CompleteDescendantContainment => containment_count += 1,
            unexpected => {
                return Err(format!(
                    "GPU readback received unexpected `{}` lease",
                    unexpected.as_str()
                ));
            }
        }
    }
    if containment_count != 1 {
        return Err(format!(
            "GPU readback requires exactly one separate complete-descendant-containment lease; \
             observed {containment_count}"
        ));
    }
    gpu.ok_or_else(|| "GPU readback has no retained GPU lease".to_owned())
}

fn run_gpu_quadrant_readback_scenario(
    decision: &CapabilityExecutionDecision,
) -> Result<QuadrantReadbackObservation, String> {
    let lease = gpu_lease(decision)?;
    run_gpu_quadrant_readback_with_lease(lease)
}

fn run_gpu_quadrant_readback_with_lease(
    lease: &CapabilityProbeLease,
) -> Result<QuadrantReadbackObservation, String> {
    run_with_gpu_lease(lease, |adapter| {
        let observation = adapter.render_quadrants()?;
        qualify_quadrant_readback(&observation)
            .map_err(|error| format!("qualify reviewed GPU quadrant readback: {error}"))?;
        Ok(observation)
    })
}

fn run_gpu_resize_integrity_scenario(
    decision: &CapabilityExecutionDecision,
) -> Result<ResizeReadbackObservation, String> {
    run_with_gpu_adapter(decision, |adapter| {
        let observation = adapter.render_resize_transition()?;
        qualify_resize_readback(&observation)
            .map_err(|error| format!("qualify reviewed GPU resize transition: {error}"))?;
        Ok(observation)
    })
}

fn run_with_gpu_adapter<Observation>(
    decision: &CapabilityExecutionDecision,
    run: impl FnOnce(&mut GpuReadbackAdapter) -> Result<Observation, String>,
) -> Result<Observation, String> {
    if !decision.qualifies_execution() {
        return Err(format!(
            "GPU readback scenario was entered with {:?} capability preflight",
            decision.status()
        ));
    }
    let lease = gpu_lease(decision)?;
    run_with_gpu_lease(lease, run)
}

fn run_with_gpu_lease<Observation>(
    lease: &CapabilityProbeLease,
    run: impl FnOnce(&mut GpuReadbackAdapter) -> Result<Observation, String>,
) -> Result<Observation, String> {
    let mut adapter = GpuReadbackAdapter::install(lease)?;
    let observation = match catch_unwind(AssertUnwindSafe(|| run(&mut adapter))) {
        Ok(result) => result,
        Err(payload) => Err(format!(
            "GPU readback scenario panicked: {}",
            panic_payload(payload)
        )),
    };
    let close = match catch_unwind(AssertUnwindSafe(|| adapter.close())) {
        Ok(result) => result,
        Err(payload) => Err(format!(
            "GPU readback adapter close panicked: {}",
            panic_payload(payload)
        )),
    };
    match (observation, close) {
        (Ok(observation), Ok(())) => Ok(observation),
        (Err(error), Ok(())) => Err(error),
        (Ok(_), Err(close_error)) => Err(close_error),
        (Err(error), Err(close_error)) => Err(format!(
            "{error}; GPU readback adapter close also failed: {close_error}"
        )),
    }
}

struct GpuReadbackAdapter {
    device: Rc<GpuDevice>,
    textures: TextureStore,
    closed: bool,
}

impl GpuReadbackAdapter {
    fn install(lease: &CapabilityProbeLease) -> Result<Self, String> {
        let device = lease
            .gpu_device()
            .map_err(|error| format!("acquire retained GPU device: {error}"))?;
        if device.is_device_lost() {
            return Err(
                "retained GPU device was already lost before the readback scenario began"
                    .to_owned(),
            );
        }
        Ok(Self {
            device,
            textures: TextureStore::new(),
            closed: false,
        })
    }

    fn render_quadrants(&mut self) -> Result<QuadrantReadbackObservation, String> {
        let target = self.create_texture(
            "c11 reviewed quadrant target",
            QUADRANT_WIDTH,
            QUADRANT_HEIGHT,
            TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC | TextureUsages::COPY_DST,
        );
        let sources = [
            self.create_quadrant_source("c11 quadrant red", RED)?,
            self.create_quadrant_source("c11 quadrant green", GREEN)?,
            self.create_quadrant_source("c11 quadrant blue", BLUE)?,
            self.create_quadrant_source("c11 quadrant white", WHITE)?,
        ];
        let destinations = [
            Origin3d { x: 0, y: 0, z: 0 },
            Origin3d {
                x: QUADRANT_CELL_WIDTH,
                y: 0,
                z: 0,
            },
            Origin3d {
                x: 0,
                y: QUADRANT_CELL_HEIGHT,
                z: 0,
            },
            Origin3d {
                x: QUADRANT_CELL_WIDTH,
                y: QUADRANT_CELL_HEIGHT,
                z: 0,
            },
        ];

        let mut encoder = self
            .device
            .create_command_encoder(&CommandEncoderDescriptor {
                label: Some("c11 compose reviewed quadrants"),
            });
        for (source, destination) in sources.iter().copied().zip(destinations) {
            let source = self
                .textures
                .texture(source)
                .map_err(|error| format!("resolve rendered quadrant source: {error}"))?;
            let target_texture = self
                .textures
                .texture(target)
                .map_err(|error| format!("resolve quadrant target: {error}"))?;
            encoder.copy_texture_to_texture(
                TexelCopyTextureInfo {
                    texture: source,
                    mip_level: 0,
                    origin: Origin3d::default(),
                    aspect: TextureAspect::All,
                },
                TexelCopyTextureInfo {
                    texture: target_texture,
                    mip_level: 0,
                    origin: destination,
                    aspect: TextureAspect::All,
                },
                Extent3d {
                    width: QUADRANT_CELL_WIDTH,
                    height: QUADRANT_CELL_HEIGHT,
                    depth_or_array_layers: 1,
                },
            );
        }
        self.device
            .submit(encoder.finish())
            .map_err(|error| format!("submit reviewed quadrant composition: {error}"))?;

        let (tight, padded) = self.capture(target)?;
        self.textures
            .destroy(target)
            .map_err(|error| format!("destroy quadrant target: {error}"))?;
        for source in sources {
            self.textures
                .destroy(source)
                .map_err(|error| format!("destroy quadrant source: {error}"))?;
        }
        Ok(QuadrantReadbackObservation { tight, padded })
    }

    fn render_resize_transition(&mut self) -> Result<ResizeReadbackObservation, String> {
        let before = self.create_texture(
            "c11 resize target before",
            RESIZE_BEFORE_WIDTH,
            RESIZE_BEFORE_HEIGHT,
            TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        );
        self.clear_texture(before, RED)?;
        let (before_tight, before_padded) = self.capture(before)?;

        self.textures
            .release(before)
            .map_err(|error| format!("release pre-resize target: {error}"))?;

        let after = self.create_texture(
            "c11 resize target after",
            RESIZE_AFTER_WIDTH,
            RESIZE_AFTER_HEIGHT,
            TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        );
        if after == before {
            return Err(
                "post-resize allocation reused the exact released texture handle identity"
                    .to_owned(),
            );
        }
        if self.textures.texture(before).is_ok() {
            return Err(
                "pre-resize texture handle became live again after replacement allocation"
                    .to_owned(),
            );
        }
        self.clear_texture(after, BLUE)?;
        let (after_tight, after_padded) = self.capture(after)?;
        self.textures
            .destroy(after)
            .map_err(|error| format!("destroy post-resize target: {error}"))?;

        Ok(ResizeReadbackObservation {
            before_tight,
            before_padded,
            after_tight,
            after_padded,
        })
    }

    fn create_quadrant_source(
        &mut self,
        label: &str,
        color: Color,
    ) -> Result<TextureHandle, String> {
        let handle = self.create_texture(
            label,
            QUADRANT_CELL_WIDTH,
            QUADRANT_CELL_HEIGHT,
            TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        );
        self.clear_texture(handle, color)?;
        Ok(handle)
    }

    fn create_texture(
        &mut self,
        label: &str,
        width: u32,
        height: u32,
        usage: TextureUsages,
    ) -> TextureHandle {
        self.textures.create(
            &self.device,
            &TextureDescriptor {
                label,
                size: Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                format: TextureFormat::Rgba8Unorm,
                usage,
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
            },
        )
    }

    fn clear_texture(&self, handle: TextureHandle, color: Color) -> Result<(), String> {
        let view = self
            .textures
            .view(handle)
            .map_err(|error| format!("resolve render attachment: {error}"))?;
        let attachments = [Some(RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: Operations {
                load: LoadOp::Clear(color),
                store: StoreOp::Store,
            },
        })];
        let mut encoder = self
            .device
            .create_command_encoder(&CommandEncoderDescriptor {
                label: Some("c11 render reviewed solid attachment"),
            });
        {
            let _pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("c11 render reviewed solid attachment"),
                color_attachments: &attachments,
                ..Default::default()
            });
        }
        self.device
            .submit(encoder.finish())
            .map_err(|error| format!("submit reviewed solid render: {error}"))?;
        Ok(())
    }

    fn capture(
        &self,
        handle: TextureHandle,
    ) -> Result<(Rgba8ReadbackProjection, Rgba8ReadbackProjection), String> {
        let texture = self
            .textures
            .texture(handle)
            .map_err(|error| format!("resolve readback texture: {error}"))?;
        let width = texture.width();
        let height = texture.height();
        let padded = self.capture_padded(texture, width, height)?;
        let tight_bytes = read_texture_rgba8(&self.device, texture, width, height);
        let tight = Rgba8ReadbackProjection {
            width,
            height,
            bytes_per_row: usize::try_from(
                width
                    .checked_mul(RGBA8_BYTES_PER_PIXEL)
                    .ok_or_else(|| "tight readback row byte count overflowed".to_owned())?,
            )
            .map_err(|_| "tight readback row byte count exceeds usize".to_owned())?,
            bytes: tight_bytes,
        };
        Ok((tight, padded))
    }

    fn capture_padded(
        &self,
        texture: &Texture,
        width: u32,
        height: u32,
    ) -> Result<Rgba8ReadbackProjection, String> {
        let row_bytes = width
            .checked_mul(RGBA8_BYTES_PER_PIXEL)
            .ok_or_else(|| "padded readback row byte count overflowed".to_owned())?;
        let padded_row_bytes = row_bytes
            .div_ceil(COPY_BYTES_PER_ROW_ALIGNMENT)
            .checked_mul(COPY_BYTES_PER_ROW_ALIGNMENT)
            .ok_or_else(|| "padded readback alignment overflowed".to_owned())?;
        let readback_size = u64::from(padded_row_bytes)
            .checked_mul(u64::from(height))
            .ok_or_else(|| "padded readback size overflowed".to_owned())?;
        let readback_len = usize::try_from(readback_size)
            .map_err(|_| "padded readback size exceeds usize".to_owned())?;
        let initialized = vec![STAGING_SENTINEL; readback_len];
        let staging = self
            .device
            .create_buffer_init(&BufferInitDescriptor {
                label: Some("c11 sentinel initialized padded readback"),
                contents: &initialized,
                usage: BufferUsages::COPY_SRC | BufferUsages::COPY_DST,
            })
            .map_err(|error| format!("create sentinel readback buffer: {error}"))?;

        let mut encoder = self
            .device
            .create_command_encoder(&CommandEncoderDescriptor {
                label: Some("c11 padded texture readback"),
            });
        encoder.copy_texture_to_buffer(
            TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: Origin3d::default(),
                aspect: TextureAspect::All,
            },
            TexelCopyBufferInfo {
                buffer: &staging,
                layout: TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_row_bytes),
                    rows_per_image: Some(height),
                },
            },
            Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        let submission = self
            .device
            .submit(encoder.finish())
            .map_err(|error| format!("submit padded texture readback: {error}"))?;
        let bytes = futures::executor::block_on(self.device.read_buffer(
            &staging,
            0..readback_size,
            Some(submission),
        ))
        .map_err(|error| format!("map padded texture readback: {error}"))?;

        Ok(Rgba8ReadbackProjection {
            width,
            height,
            bytes_per_row: usize::try_from(padded_row_bytes)
                .map_err(|_| "padded row byte count exceeds usize".to_owned())?,
            bytes,
        })
    }

    fn close(&mut self) -> Result<(), String> {
        if self.closed {
            return Err("GPU readback adapter was closed more than once".to_owned());
        }
        let textures = std::mem::take(&mut self.textures);
        drop(textures);
        let poll = self
            .device
            .poll_and_destroy()
            .map_err(|error| format!("wait for GPU readback teardown: {error}"));
        self.closed = true;
        poll.map(|_| ())
    }
}
