//! Where an Acacia install keeps its executables, managed runtime and
//! resources.
//!
//! Three shapes exist. A macOS app bundle keeps the launcher, the CLI and the
//! import worker in `Contents/MacOS` and the editor and play child in a nested
//! helper app. A prefix tree keeps every executable in `bin/` beside
//! `lib/dotnet` and `resources/`. Loose cargo output keeps every executable in
//! one directory and has no managed runtime or resources of its own.
//!
//! Every tool finds the others through this one table, and the stager writes
//! the bundles from it, so a lookup cannot drift from what was staged.

use std::env::consts::{DLL_PREFIX, DLL_SUFFIX, EXE_SUFFIX};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use crate::bundle::outer_macos_contents_dir_from_helper_executable;

/// File every staged install writes into its resources directory.
///
/// Its presence is what tells an install apart from a directory that only has
/// the same shape, such as `~/.cargo/bin`, a `bin/` of command links, or
/// `/usr/bin`.
pub const INSTALL_IDENTITY_FILE: &str = "engine-build.json";

/// The editor's helper app, relative to the outer bundle's `Contents`.
pub const MACOS_EDITOR_HELPER_APP: &str = "Library/Helpers/Acacia Editor.app";

/// The file name of the engine library built for tests on this host, as
/// cargo names the `acacia-runtime-cdylib` library.
pub fn test_runtime_library_name() -> String {
    format!("{DLL_PREFIX}acacia_runtime{DLL_SUFFIX}")
}

/// An executable that ships with the engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Launcher,
    Editor,
    Cli,
    ImportWorker,
    PlayChild,
}

impl Tool {
    pub const ALL: [Tool; 5] = [
        Tool::Launcher,
        Tool::Editor,
        Tool::Cli,
        Tool::ImportWorker,
        Tool::PlayChild,
    ];

    /// The host executable's name in prefix installs and loose build output.
    pub fn file_name(self) -> String {
        format!("{}{EXE_SUFFIX}", self.base_name())
    }

    fn base_name(self) -> &'static str {
        match self {
            Tool::Launcher => "acacia-launcher-app",
            Tool::Editor => "acacia-editor-app",
            Tool::Cli => "acacia",
            Tool::ImportWorker => "acacia-import-worker",
            Tool::PlayChild => "acacia-play-child",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BundleKind {
    MacOs,
    Prefix,
}

/// A staged install: a macOS app bundle or a prefix tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bundle {
    kind: BundleKind,
    root: PathBuf,
}

impl Bundle {
    /// A macOS app bundle, rooted at its `Contents` directory.
    pub fn macos(contents: PathBuf) -> Self {
        Self {
            kind: BundleKind::MacOs,
            root: contents,
        }
    }

    /// A prefix tree holding `bin/`, `lib/dotnet` and `resources/`.
    pub fn prefix(root: PathBuf) -> Self {
        Self {
            kind: BundleKind::Prefix,
            root,
        }
    }

    pub fn tool(&self, tool: Tool) -> PathBuf {
        match self.kind {
            BundleKind::MacOs => match tool {
                Tool::Launcher | Tool::Cli | Tool::ImportWorker => self.root.join("MacOS").join(tool.base_name()),
                Tool::Editor | Tool::PlayChild => self.helper_executable_dir().join(tool.base_name()),
            },
            BundleKind::Prefix => self.root.join("bin").join(tool.file_name()),
        }
    }

    /// The managed engine and editor assemblies.
    pub fn dotnet_dir(&self) -> PathBuf {
        self.root.join("lib/dotnet")
    }

    /// The local NuGet package source holding `Acacia.Sdk.<version>.nupkg`.
    pub fn dotnet_sdk_source_dir(&self) -> PathBuf {
        self.dotnet_dir().join("nuget")
    }

    /// The .NET SDK the install builds C# with, a copy of the one the engine
    /// pins. A staged bundle has none and builds with the one in the cache.
    pub fn dotnet_toolchain_dir(&self) -> PathBuf {
        self.root.join("lib/dotnet-toolchain")
    }

    /// The program `nasm` and its `LICENSE` in an x86-64 Linux install, whose
    /// games run it when they build the AV1 decoder. Other installs have none:
    /// the decoder's assembly for their processors goes to the C compiler.
    pub fn nasm_dir(&self) -> PathBuf {
        self.root.join("lib/nasm")
    }

    /// Where an installer puts the caches of this install: beside a prefix
    /// tree, whose files an update replaces, so that removing the two leaves
    /// nothing the engine downloaded or compiled. `None` for a macOS app,
    /// which has only the system's application folder beside it and keeps its
    /// caches where macOS puts them.
    pub fn cache_dir(&self) -> Option<PathBuf> {
        match self.kind {
            BundleKind::MacOs => None,
            BundleKind::Prefix => Some(self.root.parent()?.join("engine-cache")),
        }
    }

    /// The engine library built for tests, which a game's tests load under
    /// `dotnet test` in place of a player's: it carries the script harness
    /// `Acacia.Testing` drives. It sits beside `Acacia.Testing.dll`.
    pub fn test_runtime_library(&self) -> PathBuf {
        self.dotnet_dir().join(test_runtime_library_name())
    }

    /// The run-path entry that lets [`Bundle::test_runtime_library`] find
    /// [`Bundle::native_libs_dir`] from where it sits, relative to the
    /// library itself.
    pub fn test_runtime_rpath(&self) -> &'static str {
        match self.kind {
            BundleKind::MacOs => "@loader_path/../../Frameworks",
            BundleKind::Prefix => Self::prefix_library_rpath(cfg!(target_vendor = "apple")),
        }
    }

    fn prefix_library_rpath(apple_loader: bool) -> &'static str {
        if apple_loader { "@loader_path/.." } else { "$ORIGIN/.." }
    }

    /// The engine source snapshot: every tracked file of the engine checkout
    /// the install was built from, `vendor/`, the samples and the identity
    /// stamp.
    pub fn engine_source_dir(&self) -> PathBuf {
        self.resources_dir().join("engine")
    }

    /// The engine-wide resources: the engine source snapshot, the package
    /// manifest and the install identity. On macOS this is the outer bundle's, not the editor
    /// helper's own.
    pub fn resources_dir(&self) -> PathBuf {
        match self.kind {
            BundleKind::MacOs => self.root.join("Resources"),
            BundleKind::Prefix => self.root.join("resources"),
        }
    }

    /// The shared libraries the engine's executables load from the install:
    /// `Contents/Frameworks` of a macOS app, `lib/` of a prefix tree.
    pub fn native_libs_dir(&self) -> PathBuf {
        match self.kind {
            BundleKind::MacOs => self.root.join("Frameworks"),
            BundleKind::Prefix => self.root.join("lib"),
        }
    }

    /// The run-path entry that lets `tool` find [`Bundle::native_libs_dir`]
    /// from where it runs: relative to the executable, so the install can be
    /// moved. A prefix tree names it in the host's loader syntax. The editor
    /// helper app sits below the outer bundle, so its entry climbs out of the
    /// helper first.
    pub fn native_rpath(&self, tool: Tool) -> String {
        match self.kind {
            BundleKind::MacOs => {
                let depth = match tool {
                    Tool::Launcher | Tool::Cli | Tool::ImportWorker => 1,
                    Tool::Editor | Tool::PlayChild => Path::new(MACOS_EDITOR_HELPER_APP).components().count() + 2,
                };
                format!("@executable_path/{}Frameworks", "../".repeat(depth))
            }
            BundleKind::Prefix => Self::prefix_rpath(cfg!(target_vendor = "apple")).to_string(),
        }
    }

    fn prefix_rpath(apple_loader: bool) -> &'static str {
        if apple_loader {
            "@executable_path/../lib"
        } else {
            "$ORIGIN/../lib"
        }
    }

    fn helper_executable_dir(&self) -> PathBuf {
        self.root.join(MACOS_EDITOR_HELPER_APP).join("Contents/MacOS")
    }

    fn is_installed(&self) -> bool {
        self.resources_dir().join(INSTALL_IDENTITY_FILE).is_file()
    }

    /// The install `executable` sits in, judged by its path alone.
    fn containing(executable: &Path) -> Option<Self> {
        let helper = outer_macos_contents_dir_from_helper_executable(executable)
            .map(|contents| Self::macos(contents.to_path_buf()));
        let app = parent_named(executable, "MacOS")
            .and_then(|macos| parent_named(macos, "Contents"))
            .map(|contents| Self::macos(contents.to_path_buf()));
        let prefix = parent_named(executable, "bin")
            .and_then(Path::parent)
            .map(|root| Self::prefix(root.to_path_buf()));
        [helper, app, prefix].into_iter().flatten().find(Self::is_installed)
    }
}

/// How the engine's executables are laid out around one of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstallLayout {
    Bundle(Bundle),
    /// Loose cargo output: every tool sits in this directory.
    Flat(PathBuf),
}

impl InstallLayout {
    /// The layout around the running executable.
    pub fn current() -> Option<Self> {
        let executable = std::env::current_exe().ok()?;
        Self::of_executable(&executable)
    }

    /// The layout around `executable`.
    ///
    /// The path it was launched by is tried before its canonical path. A
    /// bundle may link its CLI to cargo output, and a command link in `bin/`
    /// may point into a bundle; each tool must be judged by where it was
    /// started from first. Pass the launch path, not a canonical one: a tool
    /// spawned from [`InstallLayout::tool`] is then judged by the same bundle.
    pub fn of_executable(executable: &Path) -> Option<Self> {
        let launch_dir = executable.parent()?;
        if let Some(bundle) = Bundle::containing(executable) {
            return Some(Self::Bundle(bundle));
        }
        let canonical = executable.canonicalize().ok();
        if let Some(bundle) = canonical.as_deref().and_then(Bundle::containing) {
            return Some(Self::Bundle(bundle));
        }
        let linked = executable
            .symlink_metadata()
            .is_ok_and(|metadata| metadata.file_type().is_symlink());
        let dir = canonical
            .as_deref()
            .and_then(Path::parent)
            .filter(|_| linked)
            .unwrap_or(launch_dir);
        Some(Self::Flat(dir.to_path_buf()))
    }

    pub fn tool(&self, tool: Tool) -> PathBuf {
        match self {
            Self::Bundle(bundle) => bundle.tool(tool),
            Self::Flat(dir) => dir.join(tool.file_name()),
        }
    }

    pub fn bundle(&self) -> Option<&Bundle> {
        match self {
            Self::Bundle(bundle) => Some(bundle),
            Self::Flat(_) => None,
        }
    }
}

fn parent_named<'a>(path: &'a Path, name: &str) -> Option<&'a Path> {
    path.parent()
        .filter(|parent| parent.file_name() == Some(OsStr::new(name)))
}

#[cfg(test)]
#[path = "tests/install/mod.rs"]
mod tests;
