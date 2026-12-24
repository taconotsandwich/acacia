use std::sync::{Arc, mpsc};

use crate::pipeline_cache::worker::Compilation;

/// Holds the pipeline compiler, so that every pipeline queued after it stays
/// pending until the block is released or dropped. The compiler serves the
/// whole process: a thread that waits for a pipeline while it holds the block
/// never wakes.
pub struct CompilerBlock {
    release: Option<mpsc::Sender<()>>,
}

impl CompilerBlock {
    /// Returns once the compiler is held, after everything queued before.
    #[must_use]
    pub fn new() -> Self {
        let entry = Arc::new(Compilation::new());
        let (started, running) = mpsc::channel();
        let (release, released) = mpsc::channel();
        entry.enqueue(move || {
            let _ = started.send(());
            let _ = released.recv();
            Ok(())
        });
        let blocked = Self { release: Some(release) };
        running.recv().expect("compiler blocker must start");
        blocked
    }

    pub fn release(mut self) {
        self.unblock();
    }

    fn unblock(&mut self) {
        if let Some(release) = self.release.take() {
            let _ = release.send(());
        }
    }
}

impl Default for CompilerBlock {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for CompilerBlock {
    fn drop(&mut self) {
        self.unblock();
    }
}
