use std::path::{Path, PathBuf};

use acacia_asset::RuntimeRole;

use super::context::TestBuildHost;
use crate::platform::{BuildProfile, TargetPlatform};

/// Every path a build of one product reads or writes, owned in one place.
///
/// A product is one role, target and profile of a project. A build writes
/// only below its own [`product_dir`](Self::product_dir) and
/// [`cache_dir`](Self::cache_dir), so no consumer derives or parses a path
/// from another. [`BuildContext`](super::BuildContext) builds one, a build
/// returns it, and every tool that needs a product's files reads them from it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuildPaths {
    project_dir: PathBuf,
    role: RuntimeRole,
    target: TargetPlatform,
    profile: BuildProfile,
    product_name: String,
    target_token: String,
    product_dir: PathBuf,
    cache_dir: PathBuf,
    bundle_override: Option<PathBuf>,
    test_host: Option<TestBuildHost>,
}

/// The product name of the project-tests player, which no [`RuntimeRole`]
/// names.
const TESTS_PRODUCT: &str = "tests";

/// The folder of one product below the builds and the caches roots:
/// `<product>/<target token>/<profile>`. The one place the layout is written.
fn product_segment(product: &str, target_token: &str, profile: BuildProfile) -> PathBuf {
    Path::new(product).join(target_token).join(profile.cargo_profile())
}

impl BuildPaths {
    /// The paths of the `role` product of the project at `project_dir` for
    /// `target`; `host_profile` is the selected `[build.host.<name>]` profile
    /// of a bare target.
    pub(crate) fn new(
        project_dir: &Path,
        role: RuntimeRole,
        target: TargetPlatform,
        profile: BuildProfile,
        host_profile: Option<&str>,
        product_name: String,
    ) -> Self {
        let target_token = if target == TargetPlatform::Bare {
            format!(
                "{}-{}",
                target.package_token(),
                host_profile.expect("a resolved bare target always has a selected host profile")
            )
        } else {
            target.package_token().to_owned()
        };
        let segment = product_segment(role.as_str(), &target_token, profile);
        Self {
            project_dir: project_dir.to_path_buf(),
            role,
            target,
            profile,
            product_name,
            target_token,
            product_dir: acacia_paths::project_builds_dir(project_dir).join(&segment),
            cache_dir: acacia_paths::project_cache_dir(project_dir).join(segment),
            bundle_override: None,
            test_host: None,
        }
    }

    /// These paths for a build that compiles the project's tests: the Player
    /// host packages them in a product of their own, the App host runs them
    /// in the editor's script output.
    pub(super) fn for_test_host(mut self, host: TestBuildHost) -> Self {
        match host {
            TestBuildHost::Player => {
                let segment = product_segment(TESTS_PRODUCT, &self.target_token, self.profile);
                self.product_dir = acacia_paths::project_builds_dir(&self.project_dir).join(&segment);
                self.cache_dir = acacia_paths::project_cache_dir(&self.project_dir).join(segment);
            }
            TestBuildHost::App => {
                self.product_dir = acacia_paths::project_builds_dir(&self.project_dir).join("editor/debug");
                self.cache_dir = acacia_paths::project_cache_dir(&self.project_dir);
            }
        }
        self.test_host = Some(host);
        self
    }

    /// These paths with the finished bundle written to `dir` in place of
    /// [`product_dir`](Self::product_dir)`/bundle`.
    pub(crate) fn with_bundle_dir(mut self, dir: PathBuf) -> Self {
        self.bundle_override = Some(dir);
        self
    }

    /// The product's own tree: everything the build stages, links and bundles.
    pub(crate) fn product_dir(&self) -> &Path {
        &self.product_dir
    }

    /// The product's own cache: the intermediates that make the next build
    /// incremental.
    pub(crate) fn cache_dir(&self) -> &Path {
        &self.cache_dir
    }

    /// Where the finished bundle goes: the build's `--output-path`, else
    /// `bundle/` in the product tree.
    pub(crate) fn bundle_dir(&self) -> PathBuf {
        self.bundle_override
            .clone()
            .unwrap_or_else(|| self.product_dir.join("bundle"))
    }

    /// The linked player executable of a desktop target, before bundling.
    pub fn linked_executable(&self) -> Option<PathBuf> {
        let filename = match self.target {
            TargetPlatform::Windows => format!("{}.exe", self.product_name),
            TargetPlatform::Linux
            | TargetPlatform::SteamOS
            | TargetPlatform::Fedora
            | TargetPlatform::Ubuntu
            | TargetPlatform::MacOS => self.product_name.clone(),
            TargetPlatform::Android
            | TargetPlatform::Ios
            | TargetPlatform::IosSimulator
            | TargetPlatform::Web
            | TargetPlatform::Bare => return None,
        };
        Some(self.linked_dir().join(filename))
    }

    /// What the bundler writes for the product, and what a consumer opens: the
    /// `.app` on macOS, the product folder on the other desktop targets and
    /// bare, the Gradle project on Android, the Xcode project folder on iOS,
    /// and the web root on the web.
    pub fn bundle_entry(&self) -> PathBuf {
        let bundle = self.bundle_dir();
        match self.target {
            TargetPlatform::MacOS => bundle.join(format!("{}.app", self.product_name)),
            TargetPlatform::Windows
            | TargetPlatform::Linux
            | TargetPlatform::SteamOS
            | TargetPlatform::Fedora
            | TargetPlatform::Ubuntu
            | TargetPlatform::Bare => bundle.join(&self.product_name),
            TargetPlatform::Android => bundle.join(format!("{}-android", self.product_name)),
            TargetPlatform::Ios | TargetPlatform::IosSimulator => bundle.join(format!("{}-ios", self.product_name)),
            TargetPlatform::Web => bundle,
        }
    }

    /// The executable inside a desktop bundle.
    pub fn bundle_executable(&self) -> Option<PathBuf> {
        let entry = self.bundle_entry();
        match self.target {
            TargetPlatform::MacOS => Some(entry.join("Contents/MacOS").join(&self.product_name)),
            TargetPlatform::Windows => Some(entry.join(format!("{}.exe", self.product_name))),
            TargetPlatform::Linux | TargetPlatform::SteamOS | TargetPlatform::Fedora | TargetPlatform::Ubuntu => {
                Some(entry.join(&self.product_name))
            }
            TargetPlatform::Android
            | TargetPlatform::Ios
            | TargetPlatform::IosSimulator
            | TargetPlatform::Web
            | TargetPlatform::Bare => None,
        }
    }

    pub(crate) fn project_dir(&self) -> &Path {
        &self.project_dir
    }

    pub(crate) fn target(&self) -> TargetPlatform {
        self.target
    }

    pub(crate) fn profile(&self) -> BuildProfile {
        self.profile
    }

    pub(crate) fn product_name(&self) -> &str {
        &self.product_name
    }

    pub(crate) fn data_dir(&self) -> PathBuf {
        self.product_dir.join("data")
    }

    pub(crate) fn runtime_host_dir(&self) -> PathBuf {
        self.product_dir.join("runtime-host")
    }

    pub(crate) fn runtime_dir(&self) -> PathBuf {
        self.product_dir.join("runtime")
    }

    pub(crate) fn engine_managed_dir(&self) -> PathBuf {
        self.product_dir.join("engine-managed")
    }

    pub(crate) fn engine_browser_dir(&self) -> PathBuf {
        self.product_dir.join("engine-browser")
    }

    /// The product's script output: the web build's own folder on the web,
    /// the native one elsewhere.
    pub(crate) fn scripts_dir(&self) -> PathBuf {
        if self.target == TargetPlatform::Web {
            self.product_dir.join("scripts-web")
        } else {
            self.product_dir.join(acacia_paths::SCRIPTS_NATIVE_SUBDIR)
        }
    }

    pub(crate) fn linked_dir(&self) -> PathBuf {
        self.product_dir.join("linked")
    }

    #[cfg(feature = "acacia-rendering")]
    pub(crate) fn shader_library(&self) -> PathBuf {
        self.product_dir.join("shaders.acsl")
    }

    /// The folder `Acacia.Sdk` appends its `scripts` or `project-tests`
    /// intermediates to.
    pub(crate) fn msbuild_root(&self) -> &Path {
        &self.cache_dir
    }

    pub(crate) fn msbuild_dir(&self) -> PathBuf {
        self.cache_dir.join(if self.test_host.is_some() {
            "project-tests"
        } else {
            "scripts"
        })
    }

    pub(crate) fn script_metadata_dir(&self) -> PathBuf {
        self.cache_dir.join("script-metadata")
    }

    /// The project's scripts as the editor compiles them, which the build's
    /// import worker loads the project's managed importers from.
    pub(crate) fn managed_importer_scripts_dir(&self) -> PathBuf {
        self.cache_dir.join("managed-importers")
    }

    /// The assembly list of the build into
    /// [`managed_importer_scripts_dir`](Self::managed_importer_scripts_dir).
    pub(crate) fn managed_importer_assembly_list(&self) -> PathBuf {
        self.script_metadata_dir().join("importer-assemblies.txt")
    }

    pub(crate) fn web_bridge_dir(&self) -> PathBuf {
        self.cache_dir.join("web-bridge")
    }

    pub(crate) fn wasm_bindgen_tool_dir(&self, version: &str) -> PathBuf {
        acacia_paths::project_cache_dir(&self.project_dir)
            .join("tools")
            .join("wasm-bindgen")
            .join(version)
    }
}
