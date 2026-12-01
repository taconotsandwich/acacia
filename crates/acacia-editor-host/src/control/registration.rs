use super::*;
use acacia_editor_protocol::agentic::{SessionRegistration, session_record_path};

struct Registration {
    record: SessionRegistration,
    path: Option<PathBuf>,
}

impl Registration {
    fn update(&mut self, project: Option<PathBuf>) -> std::io::Result<()> {
        if self.record.session.is_empty() {
            return Err(std::io::Error::other("Missing session identity"));
        }
        let path = project
            .as_ref()
            .map(|project| session_record_path(project, &self.record.session));
        if self.path == path {
            return Ok(());
        }
        if let Some(previous) = self.path.take() {
            let _ = std::fs::remove_file(previous);
        }
        let Some(path) = path else {
            return Ok(());
        };
        let directory = path
            .parent()
            .ok_or_else(|| std::io::Error::other("Missing registration directory"))?;
        std::fs::create_dir_all(directory)?;
        self.record.project = project;
        let bytes = serde_json::to_vec(&self.record).map_err(std::io::Error::other)?;
        let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&path)?;
        self.path = Some(path);
        if let Err(error) = file.write_all(&bytes) {
            if let Some(path) = self.path.take() {
                let _ = std::fs::remove_file(path);
            }
            return Err(error);
        }
        Ok(())
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        if let Some(path) = &self.path {
            let _ = std::fs::remove_file(path);
        }
    }
}

impl ControlGuard {
    pub(crate) fn track_session(
        &mut self,
        mut record: SessionRegistration,
        project: impl Fn() -> Option<PathBuf> + Send + 'static,
    ) -> std::io::Result<()> {
        let socket = if self.socket_path.is_absolute() {
            self.socket_path.clone()
        } else {
            std::env::current_dir()?.join(&self.socket_path)
        };
        record.socket = Some(socket);
        let mut registration = Registration { record, path: None };
        registration.update(project())?;
        let stop = self.stop.clone();
        self.registration = Some(
            std::thread::Builder::new()
                .name("editor-session-registration".into())
                .spawn(move || {
                    let mut last_error = None;
                    while !stop.load(Ordering::SeqCst) {
                        let error = registration.update(project()).err().map(|error| error.to_string());
                        if error != last_error {
                            if let Some(error) = &error {
                                tracing::warn!(%error, "Cannot update editor session registration");
                            }
                            last_error = error;
                        }
                        std::thread::park_timeout(POLL_INTERVAL);
                    }
                })?,
        );
        Ok(())
    }
}

#[cfg(test)]
#[path = "../tests/control/registration.rs"]
mod tests;
