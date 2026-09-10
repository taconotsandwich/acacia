use std::collections::BTreeSet;

use super::*;

impl DeviceLease {
    pub(super) fn forwards(
        &self,
        canceled: &Arc<AtomicBool>,
        deadline: Instant,
    ) -> Result<BTreeSet<u16>, String> {
        let output = run(
            self.command().args(["forward", "--list"]),
            canceled,
            deadline,
        )?;
        output
            .lines()
            .filter_map(|line| {
                let fields = line.split_whitespace().collect::<Vec<_>>();
                (fields.len() == 3 && fields[0] == self.device && fields[2] == "tcp:40123").then(
                    || {
                        fields[1]
                            .strip_prefix("tcp:")
                            .ok_or("unexpected ADB forwarding endpoint")?
                            .parse::<u16>()
                            .map_err(error)
                    },
                )
            })
            .collect()
    }

    pub(crate) fn close(&mut self) -> Result<(), String> {
        if self.closed {
            return Ok(());
        }
        self.closed = true;
        // Cleanup has its own bounded budget and must finish after caller cancellation.
        let canceled = Arc::new(AtomicBool::new(false));
        let deadline = Instant::now() + Duration::from_secs(30);
        let mut failures = Vec::new();
        if self.install_requested {
            let mut stop = self.command();
            if self.target == TestTarget::Android {
                stop.args(["shell", "am", "force-stop", &self.bundle]);
            } else {
                stop.args(["terminate", &self.device, &self.bundle]);
            }
            // A worker can have exited, or installation can have failed before launch.
            // Uninstall below is authoritative: failure to remove the app is reported.
            let _ = run(
                &mut stop,
                &canceled,
                deadline.min(Instant::now() + Duration::from_secs(5)),
            );
            let mut uninstall = self.command();
            if self.target == TestTarget::Android {
                uninstall.args(["uninstall", &self.bundle]);
            } else {
                uninstall.args(["uninstall", &self.device, &self.bundle]);
            }
            if let Err(failure) = run(&mut uninstall, &canceled, deadline) {
                failures.push(failure);
            }
        }
        let forwards = if let Some(port) = self.forward.take() {
            Ok(BTreeSet::from([port]))
        } else if let Some(baseline) = self.forward_baseline.take() {
            // ADB can allocate the port before its command returns. Reconcile that
            // attempt while the whole-device lease still excludes another test run.
            self.forwards(&canceled, deadline)
                .map(|current| current.difference(&baseline).copied().collect())
        } else {
            Ok(BTreeSet::new())
        };
        match forwards {
            Ok(ports) => {
                for port in ports {
                    let mut remove = self.command();
                    remove.args(["forward", "--remove", &format!("tcp:{port}")]);
                    if let Err(failure) = run(&mut remove, &canceled, deadline) {
                        failures.push(failure);
                    }
                }
            }
            Err(failure) => failures.push(failure),
        }
        if self.boot_requested {
            let mut state = Command::new("xcrun");
            state.args(["simctl", "list", "devices", "available", "--json"]);
            let state = run(&mut state, &canceled, deadline).and_then(|output| {
                let data: serde_json::Value = serde_json::from_str(&output).map_err(error)?;
                simulator_entries(&data)
                    .into_iter()
                    .find(|entry| entry["udid"].as_str() == Some(&self.device))
                    .and_then(|entry| entry["state"].as_str())
                    .map(str::to_owned)
                    .ok_or_else(|| "owned simulator disappeared during cleanup".to_owned())
            });
            match state {
                Ok(state) if state == "Shutdown" => {}
                Ok(_) => {
                    let mut shutdown = self.command();
                    shutdown.args(["shutdown", &self.device]);
                    if let Err(failure) = run(&mut shutdown, &canceled, deadline) {
                        failures.push(failure);
                    }
                }
                Err(failure) => failures.push(failure),
            }
        }
        self.device_lock.take();
        if failures.is_empty() {
            Ok(())
        } else {
            Err(failures.join("; "))
        }
    }
}
