use std::io::{self, BufRead, Read, Write};

use acacia_test::{ProjectTestWorker, WorkerRequest, WorkerRequestEnvelope, WorkerResponse, WorkerResponseEnvelope};

const MAX_REQUEST_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum WorkerServeError {
    #[error("serve project tests: {0}")]
    IO(#[source] io::Error),
}

/// Serve `worker` over this process's own stdin and stdout. On Unix it has both
/// to itself: what a test prints goes to standard error, and what it reads is at
/// its end.
pub fn serve_stdio(worker: &mut dyn ProjectTestWorker) -> Result<(), WorkerServeError> {
    #[cfg(unix)]
    let (stdin, stdout) = acacia_process_supervisor::take_stdin()
        .and_then(|stdin| Ok((stdin, acacia_process_supervisor::take_stdout()?)))
        .map_err(WorkerServeError::IO)?;
    #[cfg(not(unix))]
    let (stdin, stdout) = (io::stdin(), io::stdout());
    serve(io::BufReader::new(stdin), io::BufWriter::new(stdout), worker).map_err(WorkerServeError::IO)
}

pub fn serve(mut reader: impl BufRead, mut writer: impl Write, worker: &mut dyn ProjectTestWorker) -> io::Result<()> {
    let mut stopped = false;
    let outcome = (|| {
        let mut bytes = Vec::new();
        loop {
            bytes.clear();
            if reader
                .by_ref()
                .take(MAX_REQUEST_BYTES + 1)
                .read_until(b'\n', &mut bytes)?
                == 0
            {
                return Ok(());
            }
            if bytes.len() as u64 > MAX_REQUEST_BYTES {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "test request exceeds 16 MiB",
                ));
            }
            let (id, response, stop) = match serde_json::from_slice::<WorkerRequestEnvelope>(&bytes) {
                Ok(WorkerRequestEnvelope {
                    id,
                    request: WorkerRequest::Session(request),
                }) => (Some(id), WorkerResponse::Session(worker.test_session(request)), false),
                Ok(WorkerRequestEnvelope {
                    id,
                    request: WorkerRequest::Evidence(request),
                }) => (Some(id), WorkerResponse::Evidence(worker.evidence(request)), false),
                Ok(WorkerRequestEnvelope {
                    id,
                    request: WorkerRequest::Shutdown,
                }) => {
                    stopped = true;
                    (Some(id), WorkerResponse::Stopped(worker.shutdown_test_worker()), true)
                }
                Err(error) => (None, WorkerResponse::Invalid(error.to_string()), false),
            };
            serde_json::to_writer(&mut writer, &WorkerResponseEnvelope { id, response }).map_err(io::Error::other)?;
            writer.write_all(b"\n")?;
            writer.flush()?;
            if stop {
                return Ok(());
            }
        }
    })();
    let cleanup = if stopped {
        Ok(())
    } else {
        worker.shutdown_test_worker().map_err(io::Error::other)
    };
    match (outcome, cleanup) {
        (Ok(()), cleanup) => cleanup,
        (Err(error), Ok(())) => Err(error),
        (Err(error), Err(cleanup)) => Err(io::Error::other(format!("{error}; cleanup: {cleanup}"))),
    }
}

#[cfg(test)]
#[path = "tests/worker.rs"]
mod tests;
