use std::{
    io::BufReader,
    net::TcpListener,
    time::{Duration, Instant},
};

pub fn run_packaged_player_tcp(port: u16) -> Result<(), String> {
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port))
        .map_err(|error| format!("bind Player test transport: {error}"))?;
    serve_listener(listener, Instant::now() + Duration::from_secs(15))
}

fn serve_listener(listener: TcpListener, deadline: Instant) -> Result<(), String> {
    listener
        .set_nonblocking(true)
        .map_err(|error| error.to_string())?;
    let stream = loop {
        match listener.accept() {
            Ok((stream, _)) => break stream,
            Err(error)
                if error.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < deadline =>
            {
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                return Err("Player test transport did not connect within 15 seconds".into());
            }
            Err(error) => return Err(format!("accept Player test transport: {error}")),
        }
    };
    drop(listener);
    stream
        .set_nonblocking(false)
        .map_err(|error| error.to_string())?;
    stream
        .set_read_timeout(Some(Duration::from_secs(30)))
        .map_err(|error| error.to_string())?;
    stream
        .set_write_timeout(Some(Duration::from_secs(30)))
        .map_err(|error| error.to_string())?;
    let reader = stream.try_clone().map_err(|error| error.to_string())?;
    crate::worker::serve(
        BufReader::new(reader),
        stream,
        &mut super::PlayerWorker::remote().map_err(|error| error.to_string())?,
    )
    .map_err(|error| format!("serve Player test transport: {error}"))
}

#[cfg(test)]
#[path = "../tests/player/tcp/mod.rs"]
mod tests;
