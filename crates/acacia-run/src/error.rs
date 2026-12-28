use std::fmt;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitStatus;

struct ExitDetail<'a>(ExitStatus, Option<&'a str>);

impl fmt::Display for ExitDetail<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.1 {
            Some(stderr) => write!(f, ": {stderr}"),
            None => write!(f, " with {}", self.0),
        }
    }
}

/// An instance of a plan that ended by itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstanceExit {
    pub instance: String,
    pub status: ExitStatus,
}

impl fmt::Display for InstanceExit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "'{}' ended with {}", self.instance, self.status)
    }
}

/// The plans a project has, for the error about one it has not.
fn plan_list(plans: &[String]) -> String {
    if plans.is_empty() {
        "the project manifest has no [plans]".to_owned()
    } else {
        format!("its plans are: {}", plans.join(", "))
    }
}

fn instance_list(waiting: &[String], failed: &[String], exits: &[InstanceExit]) -> String {
    let waiting = waiting.iter().map(|instance| format!("'{instance}' never started"));
    let failed = failed
        .iter()
        .map(|instance| format!("'{instance}' shows an error in its page"));
    let exits = exits.iter().map(ToString::to_string);
    waiting.chain(failed).chain(exits).collect::<Vec<_>>().join(", ")
}

impl RunError {
    /// The end of an instance that this error is about, if there is one.
    pub fn instance_exit(&self) -> Option<&InstanceExit> {
        match self {
            Self::PlanValueNeverPublished { exit, .. } | Self::PlanCompanionEnded { exit } => Some(exit),
            _ => None,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum RunError {
    #[error(transparent)]
    Build(#[from] acacia_build::BuildError),

    #[error(transparent)]
    Manifest(#[from] acacia_project::manifest::ManifestError),

    #[error(transparent)]
    IO(#[from] std::io::Error),

    #[error(transparent)]
    InspectConfig(#[from] acacia_inspection::RemoteWireError),

    #[error("--web-port and --no-open are only valid with --target web")]
    WebOnlyFlags,

    #[error(
        "`acacia run` does not support target `{}` (use a native desktop, Android, iOS Simulator, or Web target)",
        .target.as_str()
    )]
    UnsupportedTarget { target: acacia_build::TargetPlatform },

    #[error("--smoke-seconds must be at least 1")]
    ZeroSmokeDuration,

    #[error("target '{}' does not support dedicated servers", .target.package_token())]
    ServerUnsupportedTarget { target: acacia_build::TargetPlatform },

    #[error(
        "cannot run server target '{}' ({target_arch}) on this {host_arch} host; \
         use `acacia build --role server --target {}` for cross-platform builds",
        .target.package_token(),
        .target.package_token()
    )]
    ServerHostMismatch {
        target: acacia_build::TargetPlatform,
        target_arch: &'static str,
        host_arch: &'static str,
    },

    #[error("server executable is unavailable for target '{}'", .target.package_token())]
    ServerExecutableUnavailable { target: acacia_build::TargetPlatform },

    #[error("server executable was not staged at {}", .path.display())]
    ServerExecutableNotStaged { path: PathBuf },

    #[error("server executable has no working directory: {}", .path.display())]
    ServerMissingWorkingDir { path: PathBuf },

    #[error("failed to run server executable {}: {source}", .path.display())]
    ServerSpawn {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("server exited with status {status}")]
    ServerNonZeroExit { status: ExitStatus },

    #[error(
        "cannot run target '{}' on this {host_os} {host_arch} host; use acacia build --target {} to cross-build",
        .target.package_token(),
        .target.package_token()
    )]
    DesktopHostMismatch {
        target: acacia_build::TargetPlatform,
        host_os: &'static str,
        host_arch: &'static str,
    },

    #[error("run interrupted")]
    Interrupted,

    #[error("packaged player not found: {}", .path.display())]
    PlayerNotFound { path: PathBuf },

    #[error("player has no working directory")]
    PlayerMissingWorkingDir,

    #[error(transparent)]
    PlayerSpawn(#[from] acacia_process_supervisor::ProcessSpawnError),

    #[error("player exited before the smoke duration elapsed: {status}")]
    PlayerSmokeExitedEarly { status: ExitStatus },

    #[error("player exited with status {status}")]
    PlayerNonZeroExit { status: ExitStatus },

    #[error("the project has no plan '{plan}'; {}", plan_list(.existing))]
    UnknownPlan {
        plan: String,
        /// The project's plans, in alphabetical order.
        existing: Vec<String>,
    },

    #[error("plan '{plan}' has no instance '{instance}'; its instances are: {}", .existing.join(", "))]
    UnknownPlanInstance {
        plan: String,
        instance: String,
        /// The plan's instances, in its order.
        existing: Vec<String>,
    },

    #[error(
        "instance '{instance}' runs on the web, and only a native instance can be replaced; replace another \
         instance, or set its target to 'native'"
    )]
    PlanReplacedOnWeb { instance: String },

    #[error(
        "instance '{instance}' refers to '{{{replaced}:{key}}}', and what replaces '{replaced}' publishes nothing; \
         replace another instance, or remove the reference"
    )]
    PlanReplacedReference {
        instance: String,
        replaced: String,
        key: String,
    },

    #[error("{exit} before the game beside it did")]
    PlanCompanionEnded { exit: InstanceExit },

    #[error(
        "instance '{instance}' refers to '{{session:{key}}}', which this plan has no value for; the only session \
         value is '{{session:web.origin}}', in a plan with a web instance"
    )]
    PlanSessionReference { instance: String, key: String },

    #[error(
        "instance '{instance}' is essential and runs on the web, where `acacia` cannot see that a page in a window \
         was closed; remove `essential`"
    )]
    PlanWebEssential { instance: String },

    #[error(
        "instance '{instance}' sets {setting}, and a web build always starts in the world it was built with; remove it"
    )]
    PlanWebWorld {
        instance: String,
        /// The setting as the plan writes it.
        setting: &'static str,
    },

    #[error("instance '{instance}' sets both `world` and the launch value 'world.startup'; remove one of them")]
    PlanWorldSetTwice { instance: String },

    #[error("instance '{instance}': {source}")]
    PlanLaunchKey {
        instance: String,
        #[source]
        source: acacia_app::LaunchValueError,
    },

    #[error("failed to start instance '{instance}' from {}: {source}", .path.display())]
    PlanInstanceSpawn {
        instance: String,
        path: PathBuf,
        #[source]
        source: acacia_process_supervisor::ProcessSpawnError,
    },

    #[error("failed to open the page of instance '{instance}': {source}")]
    PlanPageNotOpened {
        instance: String,
        #[source]
        source: Box<RunError>,
    },

    #[error("{exit} before it published '{key}', which instance '{waiting}' waits for")]
    PlanValueNeverPublished {
        exit: InstanceExit,
        waiting: String,
        key: String,
    },

    #[error("instances of the plan failed: {}", instance_list(&[], &[], .exits))]
    PlanNonZeroExits { exits: Vec<InstanceExit> },

    #[error("not every instance of the plan ran for the smoke duration: {}", instance_list(.waiting, .failed, .exits))]
    PlanSmokeNotRunning {
        /// The instances that never started.
        waiting: Vec<String>,
        /// The web instances whose page shows why its game failed.
        failed: Vec<String>,
        exits: Vec<InstanceExit>,
    },

    #[error("expected an Android Gradle project at {} but found none", .path.display())]
    AndroidGradleProjectNotFound { path: PathBuf },

    #[error("failed to launch Gradle at {}: {source}", .path.display())]
    GradleSpawn {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("{wrapper} assembleDebug failed with status {status}")]
    GradleNonZeroExit { wrapper: &'static str, status: ExitStatus },

    #[error("gradle reported success but no APK was found under {}", .dir.display())]
    AndroidApkNotFound { dir: PathBuf },

    #[error("could not find `adb`; install Android platform-tools or set ANDROID_HOME")]
    AdbNotFound,

    #[error(
        "no Android device or emulator is connected (`adb devices` is empty); \
         start an emulator or plug in a device"
    )]
    NoAndroidDevice,

    #[error("failed to run `{command}`: {source}")]
    AdbSpawn {
        command: &'static str,
        #[source]
        source: std::io::Error,
    },

    #[error("`{command}` failed{}", ExitDetail(*status, .stderr.as_deref()))]
    AdbNonZeroExit {
        command: &'static str,
        status: ExitStatus,
        stderr: Option<String>,
    },

    #[error("`adb shell am start` failed to launch {app_id}/android.app.NativeActivity: {detail}")]
    AndroidLaunchFailed { app_id: String, detail: String },

    #[error("Android app {app_id} was not running after {seconds}s")]
    AndroidSmokeNotRunning { app_id: String, seconds: u64 },

    #[error("iOS Simulator run requires macOS, not {host_os}")]
    IosSimulatorRequiresMacOs { host_os: &'static str },

    #[error("expected an iOS Simulator Xcode project at {} but found none", .path.display())]
    IosXcodeProjectNotFound { path: PathBuf },

    #[error("failed to resolve iOS Simulator project path {}: {source}", .path.display())]
    IosProjectResolve {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("failed to create iOS Simulator build dir {}: {source}", .path.display())]
    IosBuildDirCreate {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("could not find `xcodebuild` on PATH; install Xcode")]
    XcodebuildNotFound,

    #[error("failed to launch xcodebuild at {}: {source}", .path.display())]
    XcodebuildSpawn {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("xcodebuild iOS Simulator build failed with status {status}")]
    XcodebuildNonZeroExit { status: ExitStatus },

    #[error("xcodebuild reported success but no app bundle was found at {}", .path.display())]
    IosAppBundleNotFound { path: PathBuf },

    #[error("could not find `xcrun` on PATH; install Xcode")]
    XcrunNotFound,

    #[error("no available iOS Simulator devices found; install a Simulator runtime in Xcode")]
    NoIosSimulatorAvailable,

    #[error("failed to run {command}: {source}")]
    XcrunSpawn {
        command: &'static str,
        #[source]
        source: std::io::Error,
    },

    #[error("{command} failed{}", ExitDetail(*status, .stderr.as_deref()))]
    XcrunNonZeroExit {
        command: String,
        status: ExitStatus,
        stderr: Option<String>,
    },

    #[error("iOS Simulator app {bundle_id} was not running after {seconds}s: {stderr}")]
    IosSmokeNotRunning {
        bundle_id: String,
        seconds: u64,
        stderr: String,
    },

    #[error("expected a Web bundle at {} but index.html was not found", .dir.display())]
    WebBundleNotFound { dir: PathBuf },

    #[error(transparent)]
    WebServer(#[from] acacia_web_bundle_server::WebBundleServerError),

    #[error(transparent)]
    HeadlessBrowser(#[from] acacia_web_bundle_server::HeadlessBrowserError),

    #[error("failed to open the default browser: {source}")]
    BrowserSpawn {
        #[source]
        source: std::io::Error,
    },

    #[error("default browser launcher exited with {status}")]
    BrowserNonZeroExit { status: ExitStatus },

    #[error(
        "opening the default browser is not supported on host OS `{os}`; \
         `acacia run --target web --no-open` serves the page without opening it"
    )]
    UnsupportedBrowserHostOs { os: String },

    #[error(
        "the Web inspect relay listens only on a loopback address such as 127.0.0.1:{}, not on {addr}",
        .addr.port()
    )]
    WebRelayNotLoopback { addr: SocketAddr },

    #[error("failed to bind Web inspect relay on {addr}: {source}")]
    WebRelayBind {
        addr: SocketAddr,
        #[source]
        source: std::io::Error,
    },

    #[error("failed to spawn inspect relay thread: {source}")]
    WebRelayThreadSpawn {
        #[source]
        source: std::io::Error,
    },
}
