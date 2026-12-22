use acacia_app::LaunchValues;
use std::{
    io::BufReader,
    net::TcpListener,
    path::PathBuf,
    time::{Duration, Instant},
};

use super::PackagedPlayerError;

const ACCEPT_TIMEOUT_SECS: u64 = 15;

/// Serve one Player test session on `port`, booted with `launch_values`.
/// `data_dir` is the packed project data the platform resolved, or `None` to
/// discover it, where `data.dir` directs or beside the executable.
pub fn run_packaged_player_tcp(
    port: u16,
    data_dir: Option<PathBuf>,
    launch_values: LaunchValues,
) -> Result<(), PackagedPlayerError> {
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port))
        .map_err(|source| PackagedPlayerError::Bind { port, source })?;
    serve_listener(
        listener,
        Instant::now() + Duration::from_secs(ACCEPT_TIMEOUT_SECS),
        data_dir,
        launch_values,
    )
}

fn serve_listener(
    listener: TcpListener,
    deadline: Instant,
    data_dir: Option<PathBuf>,
    launch_values: LaunchValues,
) -> Result<(), PackagedPlayerError> {
    listener
        .set_nonblocking(true)
        .map_err(PackagedPlayerError::ConfigureTransport)?;
    let stream = loop {
        match listener.accept() {
            Ok((stream, _)) => break stream,
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                return Err(PackagedPlayerError::AcceptTimeout {
                    timeout_secs: ACCEPT_TIMEOUT_SECS,
                });
            }
            Err(source) => return Err(PackagedPlayerError::Accept(source)),
        }
    };
    drop(listener);
    stream
        .set_nonblocking(false)
        .map_err(PackagedPlayerError::ConfigureTransport)?;
    stream
        .set_read_timeout(Some(Duration::from_secs(30)))
        .map_err(PackagedPlayerError::ConfigureTransport)?;
    stream
        .set_write_timeout(Some(Duration::from_secs(30)))
        .map_err(PackagedPlayerError::ConfigureTransport)?;
    let reader = stream.try_clone().map_err(PackagedPlayerError::ConfigureTransport)?;
    crate::worker::serve(
        BufReader::new(reader),
        stream,
        &mut super::PlayerWorker::remote(data_dir, launch_values).map_err(PackagedPlayerError::RemoteSetup)?,
    )
    .map_err(PackagedPlayerError::Serve)
}

#[cfg(test)]
#[path = "../tests/player/tcp/mod.rs"]
mod tests;
