use super::storage;
use serde::Serialize;
use std::{env, path::PathBuf};

const COMMAND_STATUS_SCHEMA: u32 = 0;

pub(crate) struct Destination {
    path: PathBuf,
    token: String,
}

#[derive(Serialize)]
#[serde(rename_all = "kebab-case")]
enum Status {
    Completed,
    Inconclusive,
    Failed,
}

impl Destination {
    pub(crate) fn from_environment() -> Result<Option<Self>, String> {
        let path = env::var_os("ACACIA_BENCH_STATUS_FILE");
        let token = env::var("ACACIA_BENCH_STATUS_TOKEN");
        match (path, token) {
            (None, Err(env::VarError::NotPresent)) => Ok(None),
            (Some(path), Ok(token)) => Self::new(path.into(), token).map(Some),
            _ => Err("benchmark status requires both a private file path and a token".into()),
        }
    }

    fn new(path: PathBuf, token: String) -> Result<Self, String> {
        if !path.is_absolute() || token.trim().is_empty() || token.len() > 128 {
            return Err("benchmark status requires an absolute path and a nonempty token".into());
        }
        Ok(Self { path, token })
    }

    pub(crate) fn record(&self, action: &str, result: &Result<bool, super::Failure>) -> Result<(), String> {
        let status = match result {
            Ok(false) => Status::Completed,
            Ok(true) => Status::Inconclusive,
            Err(_) => Status::Failed,
        };
        storage::write(
            &self.path,
            &serde_json::json!({
                "schema": COMMAND_STATUS_SCHEMA, "tool": "acacia-bench", "action": action,
                "token": self.token, "status": status,
            }),
        )
    }
}

#[cfg(test)]
#[path = "../tests/bench/command_status.rs"]
mod tests;
