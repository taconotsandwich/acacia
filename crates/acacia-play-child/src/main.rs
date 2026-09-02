//! The editor's play child: the process that statically links a project's Rust
//! scripts, emits their script manifests as JSON, and serves the
//! `PlayModeBackend` trait over a line-framed IPC protocol. The manifest-emission
//! lane fills `emit`; the out-of-process-play lane fills `serve` and `protocol`.

mod emit;
mod protocol;
mod serve;

fn main() {}
