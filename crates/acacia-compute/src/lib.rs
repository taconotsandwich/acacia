//! The Rust script surface of the compute package: [`ComputeShader`],
//! [`ComputeBuffer`] and [`AsyncGpuReadback`], the twins of the C# classes of
//! `Acacia.Engine.Compute`, over the registries and the dispatch queue that
//! `acacia-gpu` owns.
#![forbid(unsafe_code)]

mod async_gpu_readback;
mod compute_buffer;
mod compute_shader;
mod error;
pub mod script;

pub use async_gpu_readback::AsyncGpuReadback;
pub use compute_buffer::ComputeBuffer;
pub use compute_shader::ComputeShader;
pub use error::{ComputeBufferError, ComputeShaderError};
