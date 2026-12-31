use crate::GpuError;
use std::sync::{Arc, Condvar, Mutex};
#[cfg(not(target_arch = "wasm32"))]
use std::sync::{OnceLock, mpsc};

type Job = Box<dyn FnOnce() + Send>;

#[cfg(not(target_arch = "wasm32"))]
fn queue() -> &'static mpsc::Sender<Job> {
    static QUEUE: OnceLock<mpsc::Sender<Job>> = OnceLock::new();
    QUEUE.get_or_init(|| {
        let (sender, receiver) = mpsc::channel::<Job>();
        // One compiler across devices bounds transient driver/JIT memory without
        // limiting the number of concurrently running tests or renderers.
        std::thread::Builder::new()
            .name("pipeline-compiler".into())
            .spawn(move || {
                for job in receiver {
                    job();
                }
            })
            .expect("start pipeline compiler");
        sender
    })
}

pub(crate) struct Compilation<T> {
    result: Mutex<CompilationState<T>>,
    finished: Condvar,
}

enum CompilationState<T> {
    Pending,
    Ready(Result<T, String>),
    Invalidated,
}

impl<T: Clone + Send + 'static> Compilation<T> {
    pub fn new() -> Self {
        Self {
            result: Mutex::new(CompilationState::Pending),
            finished: Condvar::new(),
        }
    }

    pub fn enqueue(self: &Arc<Self>, compile: impl FnOnce() -> Result<T, GpuError> + Send + 'static) {
        let entry = self.clone();
        let job: Job = Box::new(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(compile))
                .map_err(|_| "pipeline compiler panicked".to_string())
                .and_then(|result| result.map_err(|error| error.to_string()));
            let mut state = entry.result.lock().expect("pipeline result poisoned");
            if matches!(*state, CompilationState::Pending) {
                *state = CompilationState::Ready(result);
            }
            entry.finished.notify_all();
        });
        #[cfg(not(target_arch = "wasm32"))]
        queue().send(job).expect("pipeline compiler running");
        #[cfg(target_arch = "wasm32")]
        job();
    }
}

impl<T: Clone> Compilation<T> {
    pub fn invalidate(&self) {
        *self.result.lock().expect("pipeline result poisoned") = CompilationState::Invalidated;
        self.finished.notify_all();
    }

    pub fn get(&self, wait: bool) -> Result<T, GpuError> {
        let mut result = self.result.lock().expect("pipeline result poisoned");
        while wait && matches!(*result, CompilationState::Pending) {
            result = self.finished.wait(result).expect("pipeline result poisoned");
        }
        match &*result {
            CompilationState::Pending => Err(GpuError::PipelineNotReady),
            CompilationState::Ready(result) => result
                .as_ref()
                .cloned()
                .map_err(|error| GpuError::ShaderCompilation(error.clone())),
            CompilationState::Invalidated => Err(GpuError::PipelineNotReady),
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "../tests/pipeline_cache/worker.rs"]
mod tests;
