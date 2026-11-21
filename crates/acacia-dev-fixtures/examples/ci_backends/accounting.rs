use serde_json::Value;
use std::collections::BTreeSet;

struct Host {
    boot: String,
    cpus: u64,
    ticks: u64,
    hz: u64,
    uptime: f64,
}

fn number(value: &Value, name: &str) -> Result<f64, String> {
    value[name]
        .as_f64()
        .filter(|number| number.is_finite() && *number >= 0.0)
        .ok_or_else(|| format!("CI worker {name} telemetry is incomplete"))
}

fn integer(value: &Value, name: &str) -> Result<u64, String> {
    value[name]
        .as_u64()
        .ok_or_else(|| format!("CI worker {name} counter is incomplete"))
}

fn host(value: &Value, reserved_cpus: u64) -> Result<Host, String> {
    let boot = value["boot_id"]
        .as_str()
        .filter(|boot| {
            boot.len() == 36
                && boot.bytes().enumerate().all(|(index, byte)| {
                    if [8, 13, 18, 23].contains(&index) {
                        byte == b'-'
                    } else {
                        byte.is_ascii_hexdigit()
                    }
                })
        })
        .ok_or("CI worker boot identity is invalid")?;
    let cpus = integer(value, "cpus")?;
    let hz = integer(value, "clk_tck")?;
    let uptime = number(value, "uptime_seconds")?;
    number(value, "load_1m")?;
    if number(value, "cpu_pressure_avg10")? > 100.0
        || !(1..=8).contains(&reserved_cpus)
        || cpus < reserved_cpus
        || !(1..=10_000).contains(&hz)
        || uptime <= 0.0
    {
        return Err("CI worker allocation or telemetry is invalid".into());
    }
    Ok(Host {
        boot: boot.into(),
        cpus,
        ticks: integer(value, "busy_ticks")?,
        hz,
        uptime,
    })
}

/// Load averages can contain this benchmark's preceding workers. Qualification
/// uses the complete interval's actual host and cgroup CPU counters instead.
pub(super) fn quiet_reason(value: &Value, cpus: f64) -> Option<String> {
    if !cpus.is_finite() || cpus.fract() != 0.0 || !(1.0..=8.0).contains(&cpus) {
        return Some("CI worker allocation is invalid".into());
    }
    host(value, cpus as u64).err()
}

pub(super) fn measurement_reason(
    before: &Value,
    after: &Value,
    measured: &Value,
    metadata: &Value,
    cache: &str,
) -> Option<String> {
    qualify(before, after, measured, metadata, cache).err()
}

pub(super) fn allocation(metadata: &Value) -> Result<(u64, u64), String> {
    let cpus = integer(&metadata["spec"], "cpus")?;
    let memory = integer(&metadata["spec"], "memory_mib")?;
    let per_cpu = match metadata["resource_ratio"].as_str() {
        Some("1:2") => 2048,
        Some("1:1") => 1024,
        Some("2:1") => 512,
        _ => return Err("CI worker resource ratio is invalid".into()),
    };
    if !(1..=8).contains(&cpus) || memory != cpus * per_cpu {
        return Err("CI worker allocation differs from its resource ratio".into());
    }
    Ok((cpus, memory))
}

fn qualify(
    before: &Value,
    after: &Value,
    measured: &Value,
    metadata: &Value,
    cache: &str,
) -> Result<(), String> {
    let (cpus, memory) = allocation(metadata)?;
    let before = host(before, cpus)?;
    let after = host(after, cpus)?;
    if before.boot != after.boot || before.cpus != after.cpus || before.hz != after.hz {
        return Err("CI worker host identity or clock changed during measurement".into());
    }
    let elapsed = after.uptime - before.uptime;
    let ticks = after
        .ticks
        .checked_sub(before.ticks)
        .ok_or("CI worker host CPU counter moved backwards")?;
    if elapsed <= 0.0 {
        return Err("CI worker monotonic clock did not advance".into());
    }
    let host_seconds = ticks as f64 / before.hz as f64;
    let rounding = 2.0 * before.cpus as f64 / before.hz as f64;
    if host_seconds > before.cpus as f64 * elapsed + rounding {
        return Err("CI worker host CPU counters exceed the observation interval".into());
    }
    let workers = measured["worker_runs"]
        .as_array()
        .ok_or("CI worker CPU receipts are missing")?;
    let expected_workers = match cache {
        "shared-cache-worker" => 2,
        "cold-worker" => 1,
        _ => return Err(format!("unknown CI worker cache mode: {cache}")),
    };
    if workers.len() != expected_workers {
        return Err("CI worker CPU receipts omit a warmup or measured worker".into());
    }
    let mut seen = BTreeSet::new();
    let mut owned_seconds = 0.0;
    let mut quota_edge = 0.0;
    for worker in workers {
        let run = worker["run"]
            .as_str()
            .filter(|run| !run.is_empty())
            .ok_or("CI CPU receipt has no run identity")?;
        let contract = worker["input_sha256"]
            .as_str()
            .filter(|digest| {
                digest.len() == 64 && digest.bytes().all(|byte| byte.is_ascii_hexdigit())
            })
            .ok_or("CI CPU receipt has no valid input contract")?;
        let result = &worker["result"];
        if !seen.insert(run)
            || result["schema"].as_u64() != Some(1)
            || result["id"] != run
            || result["input_sha256"] != contract
            || result["source"] != metadata["spec"]["source"]
            || result["image"] != metadata["spec"]["image"]
            || result["terminal"].as_bool() != Some(true)
            || result["outcome"] != "passed"
            || result["evidence_errors"]
                .as_array()
                .is_none_or(|errors| !errors.is_empty())
        {
            return Err("CI worker CPU receipt is foreign or incomplete".into());
        }
        let attempts = result["attempts"]
            .as_array()
            .filter(|attempts| attempts.len() == 1)
            .ok_or("CI CPU receipt requires exactly one retained worker attempt")?;
        let attempt = &attempts[0];
        if attempt["schema"].as_u64() != Some(1)
            || attempt["run"] != run
            || attempt["input_sha256"] != contract
            || attempt["source"] != metadata["spec"]["source"]
            || attempt["image"] != metadata["spec"]["image"]
            || attempt["outcome"] != "passed"
            || attempt["attempt"].as_str().is_none_or(str::is_empty)
        {
            return Err("CI worker attempt CPU receipt is foreign or incomplete".into());
        }
        let cpu = &attempt["cpu_accounting"];
        let quota = integer(cpu, "quota_usec")?;
        let period = integer(cpu, "period_usec")?;
        if cpu["boot_id"] != before.boot
            || integer(cpu, "jobs")? != cpus
            || integer(cpu, "memory_max_bytes")? != memory * 1024 * 1024
            || !(1..=1_000_000).contains(&period)
            || quota != cpus * period
        {
            return Err("CI worker cgroup quota, memory, jobs or boot identity differs".into());
        }
        owned_seconds += integer(cpu, "usage_usec")? as f64 / 1_000_000.0;
        quota_edge += quota as f64 / 1_000_000.0;
    }
    if owned_seconds > host_seconds + rounding || owned_seconds > cpus as f64 * elapsed + quota_edge
    {
        return Err("CI worker CPU usage is outside its retained host interval or quota".into());
    }
    let measured_seconds = number(measured, "elapsed_nanoseconds")? / 1_000_000_000.0;
    if measured_seconds <= 0.0 || measured_seconds > elapsed + 0.1 {
        return Err("CI worker elapsed measurement is outside its host interval".into());
    }
    let external = (host_seconds - owned_seconds).max(0.0);
    // Bound normal controller, container-start and probe work to one CPU second
    // per worker plus a tenth of one core over the observation interval.
    let overhead = workers.len() as f64 + elapsed * 0.1 + rounding;
    if external > overhead {
        return Err(format!(
            "CI worker host had external CPU activity: {external:.3}s beyond owned workers; control allowance {overhead:.3}s"
        ));
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../src/tests/ci/accounting.rs"]
mod tests;
