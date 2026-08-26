use std::{
    ffi::OsString,
    fs::{self, ReadDir},
    io,
    path::{Path, PathBuf},
};

/// Controls how symbolic links encountered during a directory walk are handled.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SymlinkPolicy {
    /// Return the symbolic link path as a non-directory entry.
    AsFile,
    /// Omit symbolic links from the result.
    Skip,
    /// Fail with [`io::ErrorKind::InvalidData`] when a symbolic link is found.
    Reject,
}

/// Controls how a missing root directory is handled.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MissingDir {
    /// Propagate the error from reading the root directory.
    Error,
    /// Return an empty result when the root directory does not exist.
    Empty,
}

/// Options for recursively collecting non-directory entries.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WalkOptions {
    /// Whether to sort the final result with [`Vec::sort`].
    ///
    /// This uses component-wise [`PathBuf`] ordering. It is deliberately not a
    /// lossy-string sort, because those orders differ for sibling names
    /// containing `-` versus a path separator.
    pub sorted: bool,
    /// How to handle a missing root directory.
    pub missing_dir: MissingDir,
    /// Whether to skip entries whose file name starts with `.`.
    pub skip_hidden: bool,
    /// Directory names that are pruned instead of descended into.
    ///
    /// Matching is on the exact file name at any depth. Pruning at the
    /// directory means the subtree is never read, which matters when it holds
    /// build output that a caller would otherwise walk and discard.
    pub skip_dirs: &'static [&'static str],
    /// How to handle symbolic links.
    pub symlinks: SymlinkPolicy,
}

impl Default for WalkOptions {
    fn default() -> Self {
        Self {
            sorted: true,
            missing_dir: MissingDir::Error,
            skip_hidden: false,
            skip_dirs: &[],
            symlinks: SymlinkPolicy::AsFile,
        }
    }
}

impl WalkOptions {
    /// Preserve the filesystem's directory-entry order instead of sorting.
    #[must_use]
    pub const fn unsorted(mut self) -> Self {
        self.sorted = false;
        self
    }

    /// Return an empty result when the root directory does not exist.
    #[must_use]
    pub const fn missing_dir_empty(mut self) -> Self {
        self.missing_dir = MissingDir::Empty;
        self
    }

    /// Skip dot-prefixed files and whole dot-prefixed directory trees.
    #[must_use]
    pub const fn skip_hidden(mut self) -> Self {
        self.skip_hidden = true;
        self
    }

    /// Prune directories with any of these exact names, at any depth.
    #[must_use]
    pub const fn skip_dirs(mut self, names: &'static [&'static str]) -> Self {
        self.skip_dirs = names;
        self
    }

    /// Set the symbolic-link policy.
    #[must_use]
    pub const fn symlinks(mut self, policy: SymlinkPolicy) -> Self {
        self.symlinks = policy;
        self
    }
}

/// Recursively collect every non-directory entry below `dir`.
///
/// Directories named in [`WalkOptions::skip_dirs`] are pruned rather than
/// descended into. Directory symlinks are never descended into. When sorting is enabled, the
/// final vector is sorted with [`Vec::sort`] using component-wise [`PathBuf`]
/// ordering.
///
/// # Errors
///
/// Returns an I/O error when the root or a nested directory cannot be read, an
/// entry's type cannot be inspected, or the walk encounters a symbolic link
/// while using [`SymlinkPolicy::Reject`].
pub fn walk_files(dir: &Path, options: WalkOptions) -> io::Result<Vec<PathBuf>> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error)
            if error.kind() == io::ErrorKind::NotFound
                && options.missing_dir == MissingDir::Empty =>
        {
            return Ok(Vec::new());
        }
        Err(error) => return Err(error),
    };

    let mut files = Vec::new();
    walk_entries(entries, &options, &mut files)?;
    if options.sorted {
        files.sort();
    }
    Ok(files)
}

fn walk_entries(
    entries: ReadDir,
    options: &WalkOptions,
    files: &mut Vec<PathBuf>,
) -> io::Result<()> {
    for entry in entries {
        let entry = entry?;
        if options.skip_hidden && entry.file_name().as_encoded_bytes().starts_with(b".") {
            continue;
        }

        let path = entry.path();
        let file_type = entry.file_type()?;
        if file_type.is_symlink() {
            match options.symlinks {
                SymlinkPolicy::AsFile => files.push(path),
                SymlinkPolicy::Skip => {}
                SymlinkPolicy::Reject => {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        format!("noncanonical symlink `{}`", path.display()),
                    ));
                }
            }
            continue;
        }

        if file_type.is_dir() {
            if options
                .skip_dirs
                .iter()
                .any(|name| entry.file_name() == *name)
            {
                continue;
            }
            walk_entries(fs::read_dir(path)?, options, files)?;
        } else {
            files.push(path);
        }
    }
    Ok(())
}

/// Recursively copy the contents of `src` into `dst`.
///
/// The destination directory and every nested destination directory are
/// created as needed. Directory symlinks are never descended into.
///
/// # Errors
///
/// Returns an I/O error when a directory cannot be created or read, an entry's
/// type cannot be inspected, or a non-directory entry cannot be copied.
pub fn copy_dir_recursive(src: &Path, dst: &Path) -> io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let src_path = entry.path();
        let dst_path = dst.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir_recursive(&src_path, &dst_path)?;
        } else {
            fs::copy(src_path, dst_path)?;
        }
    }
    Ok(())
}

/// Recursively copy `src` into `dst` when `src` exists.
///
/// A missing source is a successful no-op and does not create `dst`.
///
/// # Errors
///
/// Returns an I/O error when source existence cannot be determined or the
/// directory cannot be copied.
pub fn copy_dir_if_exists(src: &Path, dst: &Path) -> io::Result<()> {
    if !src.try_exists()? {
        return Ok(());
    }
    copy_dir_recursive(src, dst)
}

/// Locate the executable `name` on the process `PATH`.
///
/// Directories are searched in `PATH` order and the first match wins. An unset
/// `PATH` resolves nothing rather than falling back to the current directory,
/// so a caller that wants to distinguish "no `PATH`" from "tool missing" must
/// read [`std::env::var_os`] itself.
///
/// A `name` holding a path separator is not a `PATH` name and is rejected
/// instead of being joined onto every search directory: a caller that already
/// has a path should use that path directly.
#[must_use]
pub fn find_executable(name: &str) -> Option<PathBuf> {
    find_executable_on(name, std::env::var_os("PATH"))
}

/// Locate the executable `name` in `dirs`, in the order given.
///
/// Matching follows the same rules as [`find_executable`], over
/// caller-supplied directories instead of `PATH`.
#[must_use]
pub fn find_executable_in<D: AsRef<Path>>(
    name: &str,
    dirs: impl IntoIterator<Item = D>,
) -> Option<PathBuf> {
    if name.is_empty() || name.chars().any(std::path::is_separator) {
        return None;
    }

    let names = executable_candidate_names(name);
    dirs.into_iter().find_map(|dir| {
        names.iter().find_map(|candidate| {
            let path = dir.as_ref().join(candidate);
            is_executable_file(&path).then_some(path)
        })
    })
}

/// [`find_executable`] with the `PATH` value supplied, so the unset case stays
/// testable without mutating the process environment.
fn find_executable_on(name: &str, paths: Option<OsString>) -> Option<PathBuf> {
    let paths = paths?;
    find_executable_in(name, std::env::split_paths(&paths))
}

/// Extensions probed on Windows when `PATHEXT` is unset or empty.
#[cfg(windows)]
const DEFAULT_EXECUTABLE_EXTENSIONS: [&str; 4] = [".exe", ".cmd", ".bat", ".com"];

/// The file names that can satisfy `name` inside one search directory.
///
/// Windows resolution tries the bare name first and then each `PATHEXT`
/// extension, so a `cargo` lookup finds `cargo.exe`.
#[cfg(windows)]
fn executable_candidate_names(name: &str) -> Vec<String> {
    let configured = std::env::var("PATHEXT").unwrap_or_default();
    let mut extensions: Vec<&str> = configured
        .split(';')
        .map(str::trim)
        .filter(|extension| !extension.is_empty())
        .collect();
    if extensions.is_empty() {
        extensions.extend(DEFAULT_EXECUTABLE_EXTENSIONS);
    }

    let mut names = Vec::with_capacity(extensions.len() + 1);
    names.push(name.to_string());
    names.extend(
        extensions
            .iter()
            .map(|extension| format!("{name}{extension}")),
    );
    names
}

/// Every other platform names its executables exactly as they are invoked.
#[cfg(not(windows))]
fn executable_candidate_names(name: &str) -> Vec<String> {
    vec![name.to_string()]
}

/// Whether `path` is a regular file with an executable mode bit set.
///
/// This is the reason every lookup funnels through here: a plain `is_file`
/// test accepts a non-executable file that happens to carry a tool's name, and
/// resolving one only defers the failure to the spawn.
#[cfg(unix)]
fn is_executable_file(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;

    fs::metadata(path)
        .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
}

/// Whether `path` is a regular file. Windows carries no executable mode bit;
/// the extension list in [`executable_candidate_names`] does that work.
#[cfg(not(unix))]
fn is_executable_file(path: &Path) -> bool {
    path.is_file()
}

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;
