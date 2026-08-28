//! Which filesystem paths a `<video>` may be read from.
//!
//! An authored `src` is a catalog key first. What this governs is the fallback
//! after a catalog miss: reading the path off the disk, which exists so an
//! author can point at media the project has not imported yet.
//!
//! # The policy
//!
//! **A path is read only when an approved root contains it, and nothing is
//! approved by default.** That one rule is the whole policy, and it is stated
//! as a rule about roots rather than as a rule about builds on purpose. The
//! engine has no runtime signal for "this is a development build" -- there is
//! no packaged-player flag to read, and `debug_assertions` answers a question
//! about the compiler's optimisation level rather than about who is running
//! the binary. A default of deny needs no such signal: a shipped player
//! configures no roots and therefore reads no files, while the editor approves
//! the project directory it already knows, and the affordance survives exactly
//! where it was meant to.
//!
//! **There is no environment override**, and that is the one place this
//! departs from how [`crate::decode::registry`] is configured. `ACACIA_VIDEO_BACKEND`
//! forces a decoder, which changes how a clip is decoded; a variable that
//! widened this would change *what a process is allowed to read*, and a
//! sandbox any environment can open is not one.
//!
//! # What "contains it" means
//!
//! Both the root and the request are resolved before they are compared, so
//! neither `..` nor a symlink pointing outside an approved root gets through.
//! The comparison is by path component rather than by string prefix: `/media`
//! approved does not admit `/media-private`.
//!
//! A path that cannot be resolved is compared in its normalized lexical form
//! instead -- `..` already folded away, relative paths joined onto the working
//! directory. Such a path cannot be opened either way, so what the lexical
//! form decides is only which failure the author is told about: a missing file
//! inside an approved root reports that it is missing, rather than reporting a
//! refusal that would send them looking at the wrong thing.

use std::path::{Component, Path, PathBuf};

use acacia_app::{PreparedSettingsApply, SettingsError, SettingsProvider};
use acacia_binary::{Table, Value};
use acacia_ecs::{Resource, World};

use crate::instance::VideoState;

/// The roots a `<video>` may read files from. Empty denies every path.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FilesystemSources {
    roots: Vec<PathBuf>,
}

impl FilesystemSources {
    /// No path may be read. The default, and what a shipped player carries
    /// unless its host says otherwise.
    pub fn deny_all() -> Self {
        Self::default()
    }

    /// Approve everything under `root`.
    ///
    /// Builder-shaped for the reason [`crate::BackendPolicy`] is: a policy is
    /// usually written where the host is assembled, in one expression, and a
    /// list built by mutation in several places is a list nobody can read off
    /// a single site.
    pub fn allow_root(mut self, root: impl AsRef<Path>) -> Self {
        self.add_root(root);
        self
    }

    /// Approve everything under `root`, in place.
    ///
    /// Separate from [`Self::allow_root`] because a host that learns its
    /// project directory after the world exists -- which the editor does --
    /// holds the state rather than the value.
    pub fn add_root(&mut self, root: impl AsRef<Path>) {
        let root = resolve(root.as_ref());
        if !self.roots.contains(&root) {
            self.roots.push(root);
        }
    }

    /// The approved roots, resolved. Empty means no path may be read.
    pub fn roots(&self) -> &[PathBuf] {
        &self.roots
    }

    /// The path `src` may be read from, or `None` when no approved root
    /// contains it.
    ///
    /// Answers with a path rather than with a boolean because everything that
    /// follows -- the read itself, and the fingerprint that notices the file
    /// changing -- has to touch the same resolved path this decision was made
    /// about. Two resolutions of one string is how a check and the thing it
    /// guards come to disagree.
    pub fn resolve(&self, src: &str) -> Option<PathBuf> {
        if self.roots.is_empty() {
            return None;
        }
        let path = resolve(Path::new(src));
        self.roots
            .iter()
            .any(|root| path.starts_with(root))
            .then_some(path)
    }

    /// Why `src` was refused, for the message an author reads.
    pub fn refusal(&self, src: &str) -> String {
        if self.roots.is_empty() {
            return format!(
                "'{src}' is not in the asset catalog, and this build reads no video from the \
                 filesystem: no root is approved"
            );
        }
        let mut message = format!(
            "'{src}' is not in the asset catalog, and no approved root contains it. Approved: "
        );
        for (index, root) in self.roots.iter().enumerate() {
            if index > 0 {
                message.push_str(", ");
            }
            message.push_str(&root.display().to_string());
        }
        message
    }
}

/// The path to compare, canonical where the filesystem can say so and lexical
/// where it cannot. See the module's note on what each form decides.
fn resolve(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| lexical(path))
}

/// `path` made absolute with `.` and `..` folded away, touching no disk.
///
/// `..` is dropped at the root rather than escaping it, which is what the
/// filesystem itself does with `/..`.
fn lexical(path: &Path) -> PathBuf {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("/"))
            .join(path)
    };
    let mut out = PathBuf::new();
    for component in absolute.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                // Only an ordinary segment may be popped: a prefix or the root
                // is what `..` is not allowed to climb past.
                if out
                    .components()
                    .next_back()
                    .is_some_and(|last| matches!(last, Component::Normal(_)))
                {
                    out.pop();
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// The project's own answer to the policy above: the roots a game approves.
///
/// Authored as `settings/project/video_filesystem.toml`, which the build bakes
/// beside every other project setting:
///
/// ```toml
/// roots = ["media", "/opt/shared-footage"]
/// ```
///
/// **This is the only way a game that is not written in Rust opts in, and that
/// it is a setting rather than a function is the point.** A setting is
/// authored, baked into the package, and fixed before the process starts,
/// where a call a script could make would let running code widen its own
/// sandbox -- the objection the module already states against an environment
/// override, seen from the scripting side.
///
/// A relative root is resolved against the process working directory, which is
/// the same rule a relative `src` follows. Resolving the two against different
/// bases is how a root comes to describe something other than the sources it
/// admits.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VideoFilesystemSettings {
    /// Kept private because the empty string is rejected when the setting is
    /// read, and a field anyone may write is a rejection anyone may skip: an
    /// empty path resolves to the working directory, so one would approve the
    /// whole tree the game was started in.
    roots: Vec<String>,
}

impl VideoFilesystemSettings {
    /// The roots as authored, before resolution.
    pub fn roots(&self) -> &[String] {
        &self.roots
    }
}

impl Resource for VideoFilesystemSettings {}

impl SettingsProvider for VideoFilesystemSettings {
    const KEY: &'static str = "video_filesystem";

    fn from_value_table(table: &Table) -> Result<Self, SettingsError> {
        let mut roots = Vec::new();
        match table.get("roots") {
            None => {}
            Some(Value::Array(values)) => {
                for value in values {
                    let Value::String(root) = value else {
                        return Err(invalid_root("every approved root must be a path string"));
                    };
                    if root.trim().is_empty() {
                        return Err(invalid_root(
                            "an approved root must name a directory: the empty path is the                              working directory, which would approve everything under it",
                        ));
                    }
                    roots.push(root.clone());
                }
            }
            Some(_) => return Err(invalid_root("'roots' must be an array of paths")),
        }
        Ok(Self { roots })
    }

    fn prepare_apply(self, _world: &World) -> Result<PreparedSettingsApply, SettingsError> {
        Ok(Box::new(move |world| {
            // Added rather than assigned, so this composes with a host that has
            // already approved a root of its own -- the editor names the open
            // project's directory, and which of the two runs first is the app
            // builder's business rather than this policy's. Nothing is lost by
            // never removing: the default approves nothing, so the only root an
            // assignment could take away is one a host asked for on purpose.
            if let Some(state) = world.get_resource_mut::<VideoState>() {
                for root in &self.roots {
                    state.allow_filesystem_root(root);
                }
            }
            world.insert_resource(self);
        }))
    }
}

fn invalid_root(message: &str) -> SettingsError {
    SettingsError::InvalidValue {
        field: "roots".to_string(),
        message: message.to_string(),
    }
}

#[cfg(test)]
#[path = "tests/filesystem/mod.rs"]
mod tests;
