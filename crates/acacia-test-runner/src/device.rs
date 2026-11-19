use std::{
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use crate::{TestImage, TestTarget};

mod cleanup;
mod lease;

pub(crate) struct DeviceLease {
    target: TestTarget,
    device: String,
    bundle: String,
    forward: Option<u16>,
    install_requested: bool,
    boot_requested: bool,
    forward_baseline: Option<std::collections::BTreeSet<u16>>,
    closed: bool,
    device_lock: Option<acacia_file_lock::FileLock>,
}

impl DeviceLease {
    pub(crate) fn launch(
        image: &TestImage,
        device: Option<&str>,
        grant_microphone: bool,
        canceled: &Arc<AtomicBool>,
        deadline: Instant,
    ) -> Result<(Self, TcpStream), String> {
        let bundle = image
            .bundle_id
            .clone()
            .ok_or("device test image has no bundle ID")?;
        if !bundle.ends_with(".acaciatests") {
            return Err("device worker must use a dedicated test bundle ID".into());
        }
        let device = select(image.target, device, canceled, deadline)?;
        let device_lock = lease::acquire(image.target, &device, &bundle, canceled, deadline)?;
        let mut lease = Self {
            target: image.target,
            device,
            bundle,
            forward: None,
            install_requested: false,
            boot_requested: false,
            forward_baseline: None,
            closed: false,
            device_lock: Some(device_lock),
        };
        let result = (|| {
            let port = match image.target {
                TestTarget::Android => {
                    let mut install = lease.command();
                    install
                        .args(["install", "-r", "--no-streaming"])
                        .arg(&image.artifact);
                    lease.install_requested = true;
                    run(&mut install, canceled, deadline)?;
                    if grant_microphone {
                        let mut grant = lease.command();
                        grant.args([
                            "shell",
                            "pm",
                            "grant",
                            &lease.bundle,
                            "android.permission.RECORD_AUDIO",
                        ]);
                        run(&mut grant, canceled, deadline)?;
                    }
                    let mut stop = lease.command();
                    stop.args(["shell", "am", "force-stop", &lease.bundle]);
                    run(&mut stop, canceled, deadline)?;
                    lease.forward_baseline = Some(lease.forwards(canceled, deadline)?);
                    let mut forward = lease.command();
                    forward.args(["forward", "tcp:0", "tcp:40123"]);
                    let port = run(&mut forward, canceled, deadline)?
                        .trim()
                        .parse::<u16>()
                        .map_err(error)?;
                    lease.forward = Some(port);
                    let mut launch = lease.command();
                    launch.args([
                        "shell",
                        "am",
                        "start",
                        "-W",
                        "-n",
                        &format!("{}/android.app.NativeActivity", lease.bundle),
                    ]);
                    let output = run(&mut launch, canceled, deadline)?;
                    if output.contains("Error:") {
                        return Err(output);
                    }
                    port
                }
                TestTarget::IosSimulator => {
                    let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
                        .map_err(error)?
                        .local_addr()
                        .map_err(error)?
                        .port();
                    let mut state = Command::new("xcrun");
                    state.args(["simctl", "list", "devices", "available", "--json"]);
                    let devices: serde_json::Value =
                        serde_json::from_str(&run(&mut state, canceled, deadline)?)
                            .map_err(error)?;
                    let booted = simulator_entries(&devices).into_iter().any(|entry| {
                        entry["udid"].as_str() == Some(&lease.device)
                            && entry["state"].as_str() == Some("Booted")
                    });
                    if !booted {
                        let mut boot = Command::new("xcrun");
                        boot.args(["simctl", "boot", &lease.device]);
                        lease.boot_requested = true;
                        run(&mut boot, canceled, deadline)?;
                        let mut ready = Command::new("xcrun");
                        ready.args(["simctl", "bootstatus", &lease.device, "-b"]);
                        run(&mut ready, canceled, deadline)?;
                    }
                    let mut install = lease.command();
                    install
                        .arg("install")
                        .arg(&lease.device)
                        .arg(&image.artifact);
                    lease.install_requested = true;
                    run(&mut install, canceled, deadline)?;
                    if grant_microphone {
                        let mut grant = lease.command();
                        grant.args([
                            "privacy",
                            &lease.device,
                            "grant",
                            "microphone",
                            &lease.bundle,
                        ]);
                        run(&mut grant, canceled, deadline)?;
                    }
                    let mut launch = lease.command();
                    launch.env("SIMCTL_CHILD_ACACIA_TEST_PORT", port.to_string());
                    launch.args([
                        "launch",
                        "--terminate-running-process",
                        &lease.device,
                        &lease.bundle,
                    ]);
                    run(&mut launch, canceled, deadline)?;
                    port
                }
                _ => return Err("image is not a mobile test target".into()),
            };
            let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
            loop {
                if canceled.load(Ordering::Acquire) {
                    return Err("device test launch canceled".into());
                }
                if Instant::now() >= deadline {
                    return Err("device test worker did not connect before its deadline".into());
                }
                match TcpStream::connect_timeout(&address, Duration::from_millis(100)) {
                    Ok(stream) => return Ok(stream),
                    Err(_) => std::thread::sleep(Duration::from_millis(10)),
                }
            }
        })();
        match result {
            Ok(stream) => Ok((lease, stream)),
            Err(failure) => match lease.close() {
                Ok(()) => Err(failure),
                Err(cleanup) => Err(format!("{failure}; device cleanup failed: {cleanup}")),
            },
        }
    }

    fn command(&self) -> Command {
        if self.target == TestTarget::Android {
            let mut command = Command::new("adb");
            command.args(["-s", &self.device]);
            command
        } else {
            let mut command = Command::new("xcrun");
            command.arg("simctl");
            command
        }
    }
}

impl Drop for DeviceLease {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

fn select(
    target: TestTarget,
    selected: Option<&str>,
    canceled: &Arc<AtomicBool>,
    deadline: Instant,
) -> Result<String, String> {
    let devices = if target == TestTarget::Android {
        let mut command = Command::new("adb");
        command.arg("devices");
        run(&mut command, canceled, deadline)?
            .lines()
            .skip(1)
            .filter_map(|line| {
                let mut fields = line.split_whitespace();
                let serial = fields.next()?;
                (fields.next()? == "device").then(|| serial.to_owned())
            })
            .collect::<Vec<_>>()
    } else {
        let mut command = Command::new("xcrun");
        command.args(["simctl", "list", "devices", "available", "--json"]);
        let data: serde_json::Value =
            serde_json::from_str(&run(&mut command, canceled, deadline)?).map_err(error)?;
        let entries = simulator_entries(&data);
        let booted = entries
            .iter()
            .filter(|entry| entry["state"].as_str() == Some("Booted"))
            .collect::<Vec<_>>();
        if selected.is_none() && booted.len() == 1 {
            return booted[0]["udid"]
                .as_str()
                .map(str::to_owned)
                .ok_or("simulator has no UDID".into());
        }
        entries
            .into_iter()
            .filter_map(|entry| entry["udid"].as_str().map(str::to_owned))
            .collect()
    };
    if let Some(selected) = selected {
        return devices
            .into_iter()
            .find(|device| device == selected)
            .ok_or_else(|| format!("test device is unavailable: {selected}"));
    }
    if devices.len() == 1 {
        Ok(devices[0].clone())
    } else {
        Err(format!(
            "expected one available test device, found {}; select one with --device",
            devices.len()
        ))
    }
}

fn simulator_entries(data: &serde_json::Value) -> Vec<&serde_json::Value> {
    data["devices"]
        .as_object()
        .into_iter()
        .flat_map(|runtimes| runtimes.values())
        .filter_map(serde_json::Value::as_array)
        .flatten()
        .filter(|entry| entry["isAvailable"].as_bool() == Some(true))
        .collect()
}

fn run(
    command: &mut Command,
    canceled: &Arc<AtomicBool>,
    deadline: Instant,
) -> Result<String, String> {
    let output = acacia_process_supervisor::run_captured(
        command,
        "device test operation",
        Some(deadline),
        &|| canceled.load(Ordering::Acquire),
    )
    .map_err(error)?;
    if !output.status.success() {
        return Err(format!(
            "device operation failed ({}): {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    String::from_utf8(output.stdout).map_err(error)
}
fn error(error: impl std::fmt::Display) -> String {
    error.to_string()
}

#[cfg(all(test, unix))]
#[path = "tests/device/failure_tests/mod.rs"]
mod failure_tests;
