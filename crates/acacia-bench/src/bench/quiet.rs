#[derive(Debug)]
pub(super) struct Session {
    #[cfg(target_os = "linux")]
    linux: LinuxSession,
}

impl Session {
    /// `--quiet` attests that the host is reserved. Linux also checks a finite
    /// cgroup CPU budget and outside CPU activity before and during measurement;
    /// failed qualification makes relative timing inconclusive, without hiding
    /// measured values or disabling absolute limits.
    pub(super) fn begin(attested: bool) -> Result<Self, String> {
        if !attested {
            return Err(
                "relative timing comparisons require --quiet confirming a reserved host".into(),
            );
        }
        #[cfg(target_os = "linux")]
        {
            Ok(Self {
                linux: LinuxSession::begin()?,
            })
        }
        #[cfg(not(target_os = "linux"))]
        {
            Ok(Self {})
        }
    }

    pub(super) fn reason(&mut self) -> Option<String> {
        #[cfg(target_os = "linux")]
        {
            self.linux.reason()
        }
        #[cfg(not(target_os = "linux"))]
        {
            None
        }
    }
}

#[cfg(any(target_os = "linux", test))]
use std::time::{Duration, Instant};

#[cfg(any(target_os = "linux", test))]
const WINDOW: Duration = Duration::from_millis(250);

#[cfg(any(target_os = "linux", test))]
#[derive(Clone, Copy, Debug)]
struct Budget {
    allocated: f64,
    period: Duration,
    clock_ticks: u64,
    host_cpus: usize,
}

#[cfg(any(target_os = "linux", test))]
#[derive(Clone, Debug)]
struct Snapshot {
    cpu: [u64; 8],
    own_usec: u64,
    at: Instant,
    read_span: Duration,
}

#[cfg(any(target_os = "linux", test))]
fn assess(
    before: &Snapshot,
    after: &Snapshot,
    budget: Budget,
    initial: bool,
) -> Result<Option<String>, String> {
    if !budget.allocated.is_finite()
        || budget.allocated <= 0.0
        || budget.clock_ticks == 0
        || budget.host_cpus == 0
    {
        return Err("invalid CPU quota, count or CLK_TCK".into());
    }
    let elapsed = after
        .at
        .checked_duration_since(before.at)
        .filter(|time| *time >= WINDOW)
        .ok_or("CPU telemetry window is too short or reset")?
        .as_secs_f64();
    let mut busy_ticks = 0_u64;
    let mut total_ticks = 0_u64;
    for index in 0..8 {
        let delta = after.cpu[index]
            .checked_sub(before.cpu[index])
            .ok_or("host CPU counters reset")?;
        total_ticks = total_ticks
            .checked_add(delta)
            .ok_or("host CPU counter overflow")?;
        if index != 3 && index != 4 {
            busy_ticks = busy_ticks
                .checked_add(delta)
                .ok_or("host CPU counter overflow")?;
        }
    }
    if total_ticks == 0 {
        return Err("host CPU telemetry did not advance".into());
    }
    let own = after
        .own_usec
        .checked_sub(before.own_usec)
        .ok_or("cgroup CPU counter reset")? as f64
        / 1_000_000.0;
    let busy = busy_ticks as f64 / budget.clock_ticks as f64;
    let tolerance = (budget.allocated + 1.0) / budget.clock_ticks as f64
        + budget.allocated * (before.read_span + after.read_span).as_secs_f64();
    if busy > elapsed * budget.host_cpus as f64 + tolerance
        || own
            > elapsed * budget.allocated
                + budget.allocated * budget.period.as_secs_f64()
                + tolerance
        || own > busy + tolerance
    {
        return Err("inconsistent host/cgroup CPU accounting".into());
    }
    if initial && own / elapsed > 0.10 {
        return Ok(Some(
            "reserved cgroup is not idle before measurement".into(),
        ));
    }
    let external = (busy - own).max(0.0) / elapsed;
    if external > budget.allocated / 2.0 {
        return Ok(Some(format!(
            "host is busy: outside CPU use {external:.2} exceeds half the allocated {:.2} CPUs",
            budget.allocated
        )));
    }
    Ok(None)
}

#[cfg(any(target_os = "linux", test))]
fn quota(text: &str, effective: usize) -> Result<(f64, Duration), String> {
    let fields: Vec<_> = text.split_whitespace().collect();
    let [amount, period] = fields.as_slice() else {
        return Err("invalid finite CPU quota".into());
    };
    let amount = amount
        .parse::<u64>()
        .ok()
        .filter(|n| *n > 0)
        .ok_or("a dedicated cgroup with a finite CPU quota is required")?;
    let period = period
        .parse::<u64>()
        .ok()
        .filter(|n| *n > 0)
        .ok_or("invalid CPU quota period")?;
    if effective == 0 {
        return Err("effective CPU count is zero".into());
    }
    let allocated = (amount as f64 / period as f64).min(effective as f64);
    if !allocated.is_finite() || allocated <= 0.0 {
        return Err("invalid finite CPU quota".into());
    }
    Ok((allocated, Duration::from_micros(period)))
}

#[cfg(any(target_os = "linux", test))]
fn cpu_stat(text: &str) -> Result<u64, String> {
    let mut value = None;
    for line in text.lines() {
        let fields: Vec<_> = line.split_whitespace().collect();
        if fields.first() == Some(&"usage_usec") {
            if fields.len() != 2 || value.is_some() {
                return Err("invalid cgroup CPU usage".into());
            }
            value = Some(
                fields[1]
                    .parse::<u64>()
                    .map_err(|_| "invalid cgroup CPU usage")?,
            );
        }
    }
    value.ok_or_else(|| "cgroup CPU usage is missing".into())
}

#[cfg(any(target_os = "linux", test))]
fn host_stat(text: &str) -> Result<([u64; 8], usize), String> {
    let mut aggregate = None;
    let mut cpus = std::collections::BTreeSet::new();
    for line in text.lines() {
        let mut fields = line.split_whitespace();
        let Some(name) = fields.next() else {
            continue;
        };
        if name == "cpu" {
            if aggregate.is_some() {
                return Err("duplicate host CPU aggregate".into());
            }
            let fields = fields
                .map(str::parse::<u64>)
                .collect::<Result<Vec<_>, _>>()
                .map_err(|_| "invalid host CPU counters")?;
            if fields.len() < 8 {
                return Err("host CPU counters are incomplete".into());
            }
            aggregate = Some(std::array::from_fn(|index| fields[index]));
        } else if let Some(id) = name.strip_prefix("cpu") {
            let id = id
                .parse::<usize>()
                .map_err(|_| "invalid host CPU identity")?;
            if !cpus.insert(id) {
                return Err("duplicate host CPU identity".into());
            }
        }
    }
    if cpus.is_empty() {
        return Err("host CPU count is missing".into());
    }
    Ok((
        aggregate.ok_or("host CPU aggregate is missing")?,
        cpus.len(),
    ))
}

#[cfg(target_os = "linux")]
#[derive(Debug)]
struct LinuxSession {
    cgroup: std::path::PathBuf,
    membership: String,
    inode: (u64, u64),
    boot: String,
    quota: String,
    effective: usize,
    budget: Budget,
    previous: Snapshot,
    invalid: Option<String>,
}

#[cfg(target_os = "linux")]
impl LinuxSession {
    fn begin() -> Result<Self, String> {
        use std::os::unix::fs::MetadataExt;
        let membership = read("/proc/self/cgroup")?;
        let cgroup = current_cgroup(&membership, &read("/proc/self/mountinfo")?)?;
        isolated(&cgroup)?;
        let quota_text = read(cgroup.join("cpu.max"))?;
        let effective = std::thread::available_parallelism()
            .map_err(|error| {
                format!(
                    "cannot verify quiet host: read effective CPU count for {}: {error}",
                    cgroup.display()
                )
            })?
            .get();
        let (allocated, period) = quota(&quota_text, effective)?;
        let output = std::process::Command::new("getconf")
            .arg("CLK_TCK")
            .output()
            .map_err(|error| {
                format!("cannot verify quiet host: program getconf CLK_TCK: {error}")
            })?;
        if !output.status.success() {
            return Err("cannot read actual CLK_TCK".into());
        }
        let clock_ticks = String::from_utf8(output.stdout)
            .map_err(|error| {
                format!("cannot verify quiet host: decode program getconf CLK_TCK output: {error}")
            })?
            .trim()
            .parse::<u64>()
            .ok()
            .filter(|n| *n > 0)
            .ok_or("invalid CLK_TCK")?;
        let metadata = std::fs::metadata(&cgroup).map_err(|error| {
            format!(
                "cannot verify quiet host: read cgroup metadata {}: {error}",
                cgroup.display()
            )
        })?;
        let boot = read("/proc/sys/kernel/random/boot_id")?;
        let (cpu, host_cpus) = host_stat(&read("/proc/stat")?)?;
        let previous = Snapshot {
            cpu,
            own_usec: cpu_stat(&read(cgroup.join("cpu.stat"))?)?,
            at: Instant::now(),
            read_span: Duration::ZERO,
        };
        let mut session = Self {
            cgroup,
            membership,
            inode: (metadata.dev(), metadata.ino()),
            boot,
            quota: quota_text,
            effective,
            budget: Budget {
                allocated,
                period,
                clock_ticks,
                host_cpus,
            },
            previous,
            invalid: None,
        };
        std::thread::sleep(WINDOW);
        let after = session.snapshot()?;
        if let Some(reason) = assess(&session.previous, &after, session.budget, true)? {
            return Err(reason);
        }
        session.previous = after;
        Ok(session)
    }

    fn snapshot(&self) -> Result<Snapshot, String> {
        use std::os::unix::fs::MetadataExt;
        let beginning = Instant::now();
        isolated(&self.cgroup)?;
        let metadata = std::fs::metadata(&self.cgroup).map_err(|error| {
            format!(
                "cannot verify quiet host: read cgroup metadata {}: {error}",
                self.cgroup.display()
            )
        })?;
        if read("/proc/self/cgroup")? != self.membership
            || (metadata.dev(), metadata.ino()) != self.inode
            || read("/proc/sys/kernel/random/boot_id")? != self.boot
            || read(self.cgroup.join("cpu.max"))? != self.quota
            || std::thread::available_parallelism()
                .map_err(|error| {
                    format!(
                        "cannot verify quiet host: read effective CPU count for {}: {error}",
                        self.cgroup.display()
                    )
                })?
                .get()
                != self.effective
        {
            return Err("CPU isolation, quota or boot identity changed".into());
        }
        let (cpu, count) = host_stat(&read("/proc/stat")?)?;
        if count != self.budget.host_cpus {
            return Err("host CPU count changed".into());
        }
        let own_usec = cpu_stat(&read(self.cgroup.join("cpu.stat"))?)?;
        let at = Instant::now();
        let read_span = at.duration_since(beginning);
        if read_span > Duration::from_millis(25) {
            return Err("CPU telemetry read was interrupted or delayed".into());
        }
        Ok(Snapshot {
            cpu,
            own_usec,
            at,
            read_span,
        })
    }

    fn reason(&mut self) -> Option<String> {
        if let Some(reason) = &self.invalid {
            return Some(reason.clone());
        }
        std::thread::sleep(WINDOW.saturating_sub(self.previous.at.elapsed()));
        let checked = self.snapshot().and_then(|after| {
            let result = assess(&self.previous, &after, self.budget, false);
            self.previous = after;
            result
        });
        match checked {
            Ok(reason) => reason,
            Err(reason) => {
                self.invalid = Some(reason.clone());
                Some(reason)
            }
        }
    }
}

#[cfg(target_os = "linux")]
fn read(path: impl AsRef<std::path::Path>) -> Result<String, String> {
    let path = path.as_ref();
    std::fs::read_to_string(path)
        .map_err(|e| format!("cannot verify quiet host: read {}: {e}", path.display()))
}

#[cfg(target_os = "linux")]
fn isolated(path: &std::path::Path) -> Result<(), String> {
    if read(path.join("cgroup.type"))?.trim() != "domain"
        || !read(path.join("cgroup.subtree_control"))?.trim().is_empty()
    {
        return Err("quiet measurements require a dedicated leaf CPU cgroup".into());
    }
    if !read(path.join("cgroup.procs"))?
        .lines()
        .any(|line| line.parse::<u32>().ok() == Some(std::process::id()))
    {
        return Err("CPU accounting cgroup does not contain this worker".into());
    }
    for entry in std::fs::read_dir(path).map_err(|error| {
        format!(
            "cannot verify quiet host: list cgroup {}: {error}",
            path.display()
        )
    })? {
        let entry = entry.map_err(|error| {
            format!(
                "cannot verify quiet host: read entry in cgroup {}: {error}",
                path.display()
            )
        })?;
        if entry.path().join("cgroup.procs").is_file() {
            return Err("CPU accounting cgroup contains other worker groups".into());
        }
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn current_cgroup(membership: &str, mounts: &str) -> Result<std::path::PathBuf, String> {
    use std::path::{Component, Path};
    let groups: Vec<_> = membership
        .lines()
        .filter_map(|line| line.strip_prefix("0::"))
        .collect();
    let [group] = groups.as_slice() else {
        return Err("unified CPU cgroup membership is missing".into());
    };
    let group = Path::new(group);
    if !group.is_absolute()
        || group
            .components()
            .any(|part| matches!(part, Component::ParentDir))
    {
        return Err("invalid CPU cgroup membership".into());
    }
    for line in mounts.lines() {
        let Some((head, tail)) = line.split_once(" - ") else {
            continue;
        };
        if tail.split_whitespace().next() != Some("cgroup2") {
            continue;
        }
        let fields: Vec<_> = head.split_whitespace().collect();
        if fields.len() < 5 {
            continue;
        }
        let root = mount_path(fields[3])?;
        let mount = mount_path(fields[4])?;
        if let Ok(relative) = group.strip_prefix(root) {
            return Ok(mount.join(relative));
        }
    }
    Err("cannot locate this worker's unified CPU cgroup".into())
}

#[cfg(target_os = "linux")]
fn mount_path(text: &str) -> Result<std::path::PathBuf, String> {
    use std::{ffi::OsString, os::unix::ffi::OsStringExt};
    let bytes = text.as_bytes();
    let mut decoded = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'\\' {
            let digits = bytes
                .get(index + 1..index + 4)
                .filter(|digits| digits.iter().all(|byte| (b'0'..=b'7').contains(byte)))
                .ok_or("invalid cgroup mount escape")?;
            let value = u16::from(digits[0] - b'0') * 64
                + u16::from(digits[1] - b'0') * 8
                + u16::from(digits[2] - b'0');
            decoded.push(u8::try_from(value).map_err(|_| "invalid cgroup mount escape")?);
            index += 4;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    Ok(std::path::PathBuf::from(OsString::from_vec(decoded)))
}

#[cfg(test)]
#[path = "../tests/bench/quiet.rs"]
mod tests;
