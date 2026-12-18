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

    #[error("cannot install run interrupt handler: {source}")]
    InterruptHandler {
        #[source]
        source: ctrlc::Error,
    },

    #[error("packaged player not found: {}", .path.display())]
    PlayerNotFound { path: PathBuf },

    #[error("player has no working directory")]
    PlayerMissingWorkingDir,

    #[error(transparent)]
    PlayerSpawn(#[from] acacia_process_supervisor::ProcessSpawnError),

    #[error("player run interrupted")]
    PlayerInterrupted,

    #[error("player exited before the smoke duration elapsed: {status}")]
    PlayerSmokeExitedEarly { status: ExitStatus },

    #[error("player exited with status {status}")]
    PlayerNonZeroExit { status: ExitStatus },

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

    #[error("failed to bind the Web development server on port {port}: {source}")]
    WebServerBind {
        port: u16,
        #[source]
        source: std::io::Error,
    },

    #[error("HTTP request headers exceeded limit")]
    WebHttpHeadersTooLarge,

    #[error("failed to open the default browser: {source}")]
    BrowserSpawn {
        #[source]
        source: std::io::Error,
    },

    #[error("default browser launcher exited with {status}")]
    BrowserNonZeroExit { status: ExitStatus },

    #[error("opening the default browser is not supported on host OS `{os}`; rerun with --no-open")]
    UnsupportedBrowserHostOs { os: String },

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
