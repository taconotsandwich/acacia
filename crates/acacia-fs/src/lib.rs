#![forbid(unsafe_code)]

use std::{
    ffi::{OsStr, OsString},
    fs, io,
    num::NonZeroUsize,
    path::{Path, PathBuf},
    sync::{
        Arc,
        mpsc::{self, Sender},
    },
};

use ignore::{DirEntry, WalkBuilder, WalkState};

pub mod file_stamp;
pub mod ignore_rules;
pub use ignore_rules::{IgnoreError, IgnoreRules};

#[cfg(feature = "watch")]
pub mod watch;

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
    /// Maximum traversal workers. Defaults to two; one uses the same walker.
    pub threads: NonZeroUsize,
}

impl Default for WalkOptions {
    fn default() -> Self {
        Self {
            sorted: true,
            missing_dir: MissingDir::Error,
            skip_hidden: false,
            skip_dirs: &[],
            symlinks: SymlinkPolicy::AsFile,
            threads: NonZeroUsize::new(2).expect("two is nonzero"),
        }
    }
}

impl WalkOptions {
    /// Leave results in unspecified traversal order instead of sorting.
    ///
    /// The order may vary between walks, including with a single worker.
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

    /// Set the nonzero traversal worker budget.
    #[must_use]
    pub const fn threads(mut self, threads: NonZeroUsize) -> Self {
        self.threads = threads;
        self
    }
}

/// Recursively collect every non-directory entry below `dir`.
///
/// Directories named in [`WalkOptions::skip_dirs`] are pruned rather than
/// descended into. Directory symlinks below the root are never descended into.
/// The root follows [`fs::read_dir`] semantics, including following a directory
/// symlink. The root itself is excluded. When sorting is enabled, the final
/// vector is sorted with [`Vec::sort`] using component-wise [`PathBuf`] ordering.
///
/// # Errors
///
/// Returns an I/O error when the root or a nested directory cannot be read, an
/// entry's type cannot be inspected, or the walk encounters a symbolic link
/// while using [`SymlinkPolicy::Reject`].
pub fn walk_files(dir: &Path, options: WalkOptions) -> io::Result<Vec<PathBuf>> {
    walk_files_pruned(dir, options, |_| false)
}

/// Like [`walk_files`], and also prunes every directory whose path below
/// `dir` satisfies `prune`, so that subtree is never read.
///
/// # Errors
///
/// The same as [`walk_files`].
pub fn walk_files_pruned(
    dir: &Path,
    options: WalkOptions,
    prune: impl Fn(&Path) -> bool + Send + Sync + 'static,
) -> io::Result<Vec<PathBuf>> {
    walk_files_with_filter(dir, options, None, prune)
}

/// Like [`walk_files_pruned`], and also filters files and prunes directories
/// matched by `ignore`.
///
/// # Errors
///
/// The same as [`walk_files`].
pub fn walk_files_ignoring(
    dir: &Path,
    options: WalkOptions,
    ignore: Arc<IgnoreRules>,
    prune: impl Fn(&Path) -> bool + Send + Sync + 'static,
) -> io::Result<Vec<PathBuf>> {
    walk_files_with_filter(dir, options, Some(ignore), prune)
}

fn walk_files_with_filter(
    dir: &Path,
    options: WalkOptions,
    ignore: Option<Arc<IgnoreRules>>,
    prune: impl Fn(&Path) -> bool + Send + Sync + 'static,
) -> io::Result<Vec<PathBuf>> {
    // Only this initial read may turn NotFound into an empty success. It also
    // preserves read_dir's errors for file roots and its handling of root links.
    match fs::read_dir(dir) {
        Ok(_) => {}
        Err(error)
            if error.kind() == io::ErrorKind::NotFound
                && options.missing_dir == MissingDir::Empty
                && missing_directory(dir) =>
        {
            return Ok(Vec::new());
        }
        Err(error) => return Err(error),
    }

    if ignore.as_ref().is_some_and(|rules| rules.is_ignored(dir, true)) {
        return Ok(Vec::new());
    }

    // ignore treats a bare `-` as stdin, while our API treats it as a directory.
    let walk_root = if dir == Path::new("-") {
        Path::new(".").join(dir)
    } else {
        dir.to_path_buf()
    };
    let (sender, results) = mpsc::channel();
    let prune_root = walk_root.clone();
    let filter_dir = dir.to_path_buf();
    WalkBuilder::new(&walk_root)
        .standard_filters(false)
        .follow_links(false)
        .threads(options.threads.get())
        // A visitor's Skip happens after read_dir. Filter before scheduling so
        // pruned, hidden and ignored subtrees are never opened in the first place.
        .filter_entry(move |entry| {
            let is_dir = entry.file_type().is_some_and(|kind| kind.is_dir());
            let hidden = options.skip_hidden && entry.file_name().as_encoded_bytes().starts_with(b".");
            let pruned = is_dir
                && (options.skip_dirs.iter().any(|name| entry.file_name() == *name)
                    || entry.path().strip_prefix(&prune_root).is_ok_and(&prune));
            let ignored = ignore.as_ref().is_some_and(|rules| {
                let candidate = if filter_dir == Path::new("-") {
                    entry
                        .path()
                        .strip_prefix(&prune_root)
                        .map(|rel| filter_dir.join(rel))
                        .unwrap_or_else(|_| entry.path().to_path_buf())
                } else {
                    entry.path().to_path_buf()
                };
                rules.is_ignored(&candidate, is_dir)
            });
            !(hidden || pruned || ignored)
        })
        .build_parallel()
        .run(|| {
            let mut visitor = FileVisitor {
                sender: &sender,
                symlinks: options.symlinks,
                root: dir,
                walk_root: &walk_root,
                files: Vec::new(),
                error: None,
            };
            Box::new(move |entry| visitor.visit(entry))
        });
    drop(sender);

    let mut files = Vec::new();
    // run joins every worker. Each visitor sends one buffer on drop, including
    // the setup visitor that can report root errors before workers are started.
    for result in results {
        files.extend(result?);
    }
    if options.sorted {
        files.sort();
    }
    Ok(files)
}

fn missing_directory(path: &Path) -> bool {
    // Windows also reports NotFound when an ancestor is a regular file.
    // Stop at the first existing ancestor so that error remains an error.
    for ancestor in path.ancestors() {
        let ancestor = if ancestor.as_os_str().is_empty() {
            Path::new(".")
        } else {
            ancestor
        };
        match fs::metadata(ancestor) {
            Ok(metadata) => return metadata.is_dir(),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(_) => return false,
        }
    }
    false
}

struct FileVisitor<'a> {
    sender: &'a Sender<io::Result<Vec<PathBuf>>>,
    symlinks: SymlinkPolicy,
    root: &'a Path,
    walk_root: &'a Path,
    files: Vec<PathBuf>,
    error: Option<io::Error>,
}

impl FileVisitor<'_> {
    fn visit(&mut self, entry: Result<DirEntry, ignore::Error>) -> WalkState {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                self.error = Some(if error.io_error().is_some() {
                    error.into_io_error().expect("I/O error was inspected")
                } else {
                    io::Error::other(error)
                });
                return WalkState::Quit;
            }
        };
        if entry.depth() == 0 || entry.file_type().is_some_and(|kind| kind.is_dir()) {
            return WalkState::Continue;
        }

        let path = if self.root == Path::new("-") {
            self.root
                .join(entry.path().strip_prefix(self.walk_root).expect("entry below root"))
        } else {
            entry.path().to_path_buf()
        };
        if entry.path_is_symlink() {
            match self.symlinks {
                SymlinkPolicy::AsFile => {}
                SymlinkPolicy::Skip => return WalkState::Continue,
                SymlinkPolicy::Reject => {
                    self.error = Some(io::Error::new(
                        io::ErrorKind::InvalidData,
                        format!("noncanonical symlink `{}`", path.display()),
                    ));
                    return WalkState::Quit;
                }
            }
        }
        self.files.push(path);
        WalkState::Continue
    }
}

impl Drop for FileVisitor<'_> {
    fn drop(&mut self) {
        let result = match self.error.take() {
            Some(error) => Err(error),
            None => Ok(std::mem::take(&mut self.files)),
        };
        self.sender.send(result).expect("receiver lives until the walk joins");
    }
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
pub fn find_executable_in<D: AsRef<Path>>(name: &str, dirs: impl IntoIterator<Item = D>) -> Option<PathBuf> {
    if name.chars().any(std::path::is_separator) || Path::new(name).file_name() != Some(OsStr::new(name)) {
        return None;
    }

    dirs.into_iter().find_map(|dir| {
        let dir = dir.as_ref();
        // A candidate path bypasses PATH parsing and tilde expansion. Prefixing
        // `.` also makes an empty directory an explicit current-directory lookup.
        let candidate = Path::new(".").join(dir).join(name);
        // On Windows `which` can yield a symlink without checking its target.
        let found = which::which_in_all(candidate, None::<&OsStr>, Path::new(""))
            .ok()?
            .find(|path| path.is_file())?;
        // `which` may normalize `.` while resolving a relative candidate. Keep
        // the caller's directory spelling and the executable name it selected.
        Some(dir.join(found.file_name()?))
    })
}

/// [`find_executable`] with the `PATH` value supplied, so the unset case stays
/// testable without mutating the process environment.
fn find_executable_on(name: &str, paths: Option<OsString>) -> Option<PathBuf> {
    let paths = paths?;
    find_executable_in(name, std::env::split_paths(&paths))
}

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;
