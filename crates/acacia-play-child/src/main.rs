//! The editor's play child: the process that statically links a project's Rust
//! scripts, emits their script manifests as JSON, and serves the
//! `PlayModeBackend` trait over a line-framed IPC protocol. The manifest-emission
//! lane fills `emit`.

mod emit;
mod protocol;
mod serve;

#[cfg(test)]
mod tests;

/// Serve the real runtime backend over stdin and stdout.
///
/// The child takes no arguments: every capability it offers is reached through
/// the protocol, so the host needs no command line to drive a session.
fn main() {
    let mut backend = acacia_editor_runtime::RuntimePlayBackend::new();
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    if let Err(error) = serve::run(stdin.lock(), stdout.lock(), &mut backend) {
        eprintln!("acacia-play-child: serving play mode failed: {error}");
        std::process::exit(1);
    }
}
