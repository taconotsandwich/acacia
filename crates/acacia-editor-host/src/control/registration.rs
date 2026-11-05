use super::*;
use serde_json::{json, Value};

struct Registration {
    record: Value,
    path: Option<PathBuf>,
}

impl Registration {
    fn update(&mut self, project: Option<PathBuf>) -> std::io::Result<()> {
        let id = self.record["session"]
            .as_str()
            .ok_or_else(|| std::io::Error::other("Missing session identity"))?;
        let path = project.as_ref().map(|project| {
            project
                .join(".acacia/editor/sessions")
                .join(format!("{id}.json"))
        });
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
        self.record["project"] = json!(project);
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)?;
        self.path = Some(path);
        if let Err(error) = file.write_all(self.record.to_string().as_bytes()) {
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
        mut record: Value,
        project: impl Fn() -> Option<PathBuf> + Send + 'static,
    ) -> std::io::Result<()> {
        let socket = if self.socket_path.is_absolute() {
            self.socket_path.clone()
        } else {
            std::env::current_dir()?.join(&self.socket_path)
        };
        record["socket"] = json!(socket);
        let mut registration = Registration { record, path: None };
        registration.update(project())?;
        let stop = self.stop.clone();
        self.registration = Some(
            std::thread::Builder::new()
                .name("editor-session-registration".into())
                .spawn(move || {
                    let mut last_error = None;
                    while !stop.load(Ordering::SeqCst) {
                        let error = registration
                            .update(project())
                            .err()
                            .map(|error| error.to_string());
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
mod tests {
    use super::*;
    #[test]
    fn discovery_moves_with_the_project_and_removes_retired_records() {
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        let mut registration = Registration {
            record: json!({"session":"fixture","mode":"live"}),
            path: None,
        };
        registration.update(Some(first.path().into())).unwrap();
        let first_path = registration.path.clone().unwrap();
        assert!(first_path.exists());
        registration.update(Some(second.path().into())).unwrap();
        let second_path = registration.path.clone().unwrap();
        assert!(!first_path.exists());
        let record: Value = serde_json::from_slice(&std::fs::read(&second_path).unwrap()).unwrap();
        assert_eq!(record["project"], json!(second.path()));
        registration.update(None).unwrap();
        assert!(!second_path.exists());
    }
}
