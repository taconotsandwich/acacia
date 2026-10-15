use std::{
    collections::HashMap,
    io::{Error, ErrorKind},
    path::{Component, Path, PathBuf},
};

struct Reservation {
    owner: String,
    directory: bool,
}

pub struct StagedDestinations {
    paths: HashMap<PathBuf, Reservation>,
    insensitive: bool,
    windows: bool,
}

impl StagedDestinations {
    pub fn new(platform: &str) -> Self {
        Self {
            paths: HashMap::new(),
            insensitive: matches!(platform, "windows" | "macos" | "ios" | "ios-sim"),
            windows: platform == "windows",
        }
    }

    pub fn validate_relative_destination(&self, path: &Path) -> Result<(), Error> {
        if !self.windows {
            return Ok(());
        }
        for component in path.components() {
            let Component::Normal(name) = component else {
                if component == Component::CurDir {
                    continue;
                }
                return Err(Error::new(
                    ErrorKind::InvalidInput,
                    format!(
                        "Windows bundle destination must be relative: '{}'",
                        path.display()
                    ),
                ));
            };
            let name = name.to_str().ok_or_else(|| {
                Error::new(ErrorKind::InvalidInput, "bundle destination must be UTF-8")
            })?;
            if name.ends_with(['.', ' '])
                || name.contains([':', '<', '>', '"', '|', '?', '*', '\\'])
                || name.chars().any(|character| character <= '\u{1f}')
                || is_windows_device_name(name)
            {
                return Err(Error::new(
                    ErrorKind::InvalidInput,
                    format!("invalid Windows bundle destination '{}'", path.display()),
                ));
            }
        }
        Ok(())
    }

    fn key(&self, path: &Path) -> Result<PathBuf, Error> {
        let mut result = PathBuf::new();
        for component in path.components() {
            match component {
                Component::ParentDir => {
                    if matches!(result.components().next_back(), Some(Component::Normal(_))) {
                        result.pop();
                    } else if !result.has_root() {
                        result.push("..");
                    }
                }
                Component::CurDir => {}
                Component::Normal(name) => {
                    let name = name.to_str().ok_or_else(|| {
                        Error::new(ErrorKind::InvalidInput, "bundle destination must be UTF-8")
                    })?;
                    result.push(if self.insensitive {
                        name.to_lowercase()
                    } else {
                        name.to_owned()
                    });
                }
                _ => result.push(component.as_os_str()),
            }
        }
        Ok(result)
    }

    fn reserve(&mut self, destination: &Path, owner: &str, directory: bool) -> Result<(), Error> {
        let key = self.key(destination)?;
        for (existing_path, existing) in &self.paths {
            let collision = if existing_path == &key {
                !(directory && existing.directory)
            } else {
                (!existing.directory && key.starts_with(existing_path))
                    || (!directory && existing_path.starts_with(&key))
            };
            if collision {
                return Err(Error::new(
                    ErrorKind::InvalidInput,
                    format!(
                        "{owner} stages to '{}' which conflicts with '{}' already used by {}",
                        destination.display(),
                        existing_path.display(),
                        existing.owner
                    ),
                ));
            }
        }
        self.paths.entry(key).or_insert_with(|| Reservation {
            owner: owner.into(),
            directory,
        });
        Ok(())
    }
}

fn is_windows_device_name(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or(name)
        .trim_end_matches(' ')
        .to_ascii_uppercase();
    matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"))
        .is_some_and(|suffix| {
            matches!(suffix.as_bytes(), [b'1'..=b'9'])
                || matches!(suffix, "\u{00b9}" | "\u{00b2}" | "\u{00b3}")
        })
}

pub fn reserve_destination(
    destinations: &mut StagedDestinations,
    destination: &Path,
    owner: &str,
) -> Result<(), Error> {
    destinations.reserve(destination, owner, false)
}

pub fn reserve_directory(
    destinations: &mut StagedDestinations,
    destination: &Path,
    owner: &str,
) -> Result<(), Error> {
    destinations.reserve(destination, owner, true)
}

pub fn reserve_tree(
    destinations: &mut StagedDestinations,
    path: &Path,
    owner: &str,
) -> Result<(), Error> {
    let metadata = match std::fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    if metadata.is_dir() {
        reserve_directory(destinations, path, owner)?;
        for entry in std::fs::read_dir(path)? {
            reserve_tree(destinations, &entry?.path(), owner)?;
        }
        Ok(())
    } else {
        reserve_destination(destinations, path, owner)
    }
}
