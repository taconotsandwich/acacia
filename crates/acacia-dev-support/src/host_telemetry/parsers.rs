//! Pure text parsers for Linux `/proc` & DRM sysfs, macOS `ps`/`vm_stat`/`sysctl`/`ioreg`/`df`,
//! and `nvidia-smi` outputs, separated for deterministic cross-platform unit testing.

use super::{GpuUsage, HostMemory, ProcessSample, exe_basename};

/// Parses a Linux `/proc/<pid>/stat` line into `(ppid, cpu_seconds, comm)`.
pub fn parse_proc_stat(content: &str, ticks_per_second: f64) -> Option<(u32, f64, String)> {
    if ticks_per_second <= 0.0 {
        return None;
    }
    let open = content.find('(')?;
    let close = content.rfind(')')?;
    if close <= open {
        return None;
    }
    let comm = content[open + 1..close].to_string();
    let rest = content.get(close + 1..)?.trim_start();
    let mut fields = rest.split_ascii_whitespace();
    let _state = fields.next()?;
    let ppid = fields.next()?.parse::<u32>().ok()?;
    let utime = fields.nth(9)?.parse::<u64>().ok()?;
    let stime = fields.next()?.parse::<u64>().ok()?;
    let cpu_seconds = (utime.saturating_add(stime)) as f64 / ticks_per_second;
    Some((ppid, cpu_seconds, comm))
}

/// Parses `/proc/<pid>/statm` into resident set size in KiB.
pub fn parse_proc_statm_kib(content: &str, page_size_bytes: u64) -> Option<u64> {
    let resident_pages = content.split_ascii_whitespace().nth(1)?.parse::<u64>().ok()?;
    Some(resident_pages.saturating_mul(page_size_bytes) / 1024)
}

/// Parses NUL-delimited `/proc/<pid>/cmdline` bytes into a space-joined command line.
pub fn parse_proc_cmdline(bytes: &[u8]) -> Option<String> {
    let parts = bytes
        .split(|byte| *byte == 0)
        .filter(|part| !part.is_empty())
        .map(|part| String::from_utf8_lossy(part).into_owned())
        .collect::<Vec<_>>();
    if parts.is_empty() { None } else { Some(parts.join(" ")) }
}

/// Parses `/proc/meminfo` into total and in-use KiB.
pub fn parse_proc_meminfo(content: &str) -> Option<HostMemory> {
    let mut total_kib = None;
    let mut available_kib = None;
    let mut free_kib = None;
    for line in content.lines() {
        let Some((key, rest)) = line.split_once(':') else {
            continue;
        };
        let Some(value) = rest.split_ascii_whitespace().next().and_then(|v| v.parse::<u64>().ok()) else {
            continue;
        };
        match key {
            "MemTotal" => total_kib = Some(value),
            "MemAvailable" => available_kib = Some(value),
            "MemFree" => free_kib = Some(value),
            _ => {}
        }
    }
    let total = total_kib?;
    let available = available_kib.or(free_kib)?;
    Some(HostMemory {
        total_kib: total,
        used_kib: total.saturating_sub(available),
    })
}

/// Parses `/proc/loadavg` into the 1-minute load average.
pub fn parse_proc_loadavg(content: &str) -> Option<f64> {
    content.split_ascii_whitespace().next()?.parse::<f64>().ok()
}

/// Parses `ps` elapsed/CPU time formatted as `[[DD-]HH:]MM:SS[.frac]`.
pub fn parse_ps_seconds(text: &str) -> Option<f64> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let (days, rest) = if let Some((d, r)) = text.split_once('-') {
        (d.parse::<f64>().ok()?, r)
    } else {
        (0.0, text)
    };
    let mut total = 0.0;
    let mut parts = 0;
    for part in rest.split(':') {
        let value = part.replace(',', ".").parse::<f64>().ok()?;
        total = total * 60.0 + value;
        parts += 1;
    }
    if parts == 0 {
        return None;
    }
    Some(days * 86400.0 + total)
}

/// Parses a single line of `ps -A -ww -o pid=,ppid=,rss=,time=,command=`.
pub fn parse_ps_line(line: &str) -> Option<ProcessSample> {
    let trimmed = line.trim_start();
    if trimmed.is_empty() {
        return None;
    }
    let (pid_str, rest) = split_next_token(trimmed)?;
    let (ppid_str, rest) = split_next_token(rest)?;
    let (rss_str, rest) = split_next_token(rest)?;
    let (time_str, rest) = split_next_token(rest)?;
    let pid = pid_str.parse::<u32>().ok()?;
    let ppid = ppid_str.parse::<u32>().ok()?;
    let rss_kib = rss_str.parse::<u64>().ok()?;
    let cpu_seconds = parse_ps_seconds(time_str)?;
    let command = rest.trim_start().to_string();
    let exe_name = exe_basename(&command);
    Some(ProcessSample {
        pid,
        ppid,
        rss_kib,
        cpu_seconds,
        command,
        exe_name,
    })
}

fn split_next_token(input: &str) -> Option<(&str, &str)> {
    let trimmed = input.trim_start();
    if trimmed.is_empty() {
        return None;
    }
    match trimmed.find(char::is_whitespace) {
        Some(index) => Some((&trimmed[..index], &trimmed[index..])),
        None => Some((trimmed, "")),
    }
}

/// Parses macOS `ps -A -ww -o pid=,ppid=,rss=,time=,command=` output.
pub fn parse_ps_output(output: &str) -> Vec<ProcessSample> {
    output.lines().filter_map(parse_ps_line).collect()
}

/// Parses macOS `vm_stat` output into host memory in use in KiB.
pub fn parse_vm_stat(output: &str) -> Option<u64> {
    let mut page_size: Option<u64> = None;
    let mut pages: u64 = 0;
    for line in output.lines() {
        if let Some(rest) = line.split("page size of ").nth(1) {
            if let Some(num) = rest.split_whitespace().next().and_then(|s| s.parse::<u64>().ok()) {
                page_size = Some(num);
            }
            continue;
        }
        if (line.starts_with("Pages active:")
            || line.starts_with("Pages wired down:")
            || line.starts_with("Pages occupied by compressor:"))
            && let Some(last) = line.split_whitespace().last()
            && let Ok(count) = last.trim_end_matches('.').parse::<u64>()
        {
            pages = pages.saturating_add(count);
        }
    }
    Some(pages.saturating_mul(page_size?) / 1024)
}

/// Parses `sysctl -n vm.loadavg` output (`{ 1.23 1.45 1.67 }`).
pub fn parse_sysctl_loadavg(output: &str) -> Option<f64> {
    for token in output.split_whitespace() {
        if token == "{" || token == "}" {
            continue;
        }
        if let Ok(value) = token.parse::<f64>() {
            return Some(value);
        }
    }
    None
}

/// Parses `df -Pk <path>` output into used KiB.
pub fn parse_df_pk(output: &str) -> Option<u64> {
    let line = output.lines().nth(1)?;
    line.split_whitespace().nth(2)?.parse::<u64>().ok()
}

/// Parses macOS `ioreg -r -d 1 -w 0 -c IOAccelerator` output for GPU busy% and VRAM KiB.
pub fn parse_ioreg_io_accelerator(output: &str) -> Option<GpuUsage> {
    let mut seen_busy = false;
    let mut max_busy = 0u32;
    let mut mem_bytes_sum = 0u64;

    for value in extract_quoted_key_u64(output, "\"Device Utilization %\"=") {
        seen_busy = true;
        max_busy = max_busy.max(value.min(100) as u32);
    }
    for value in extract_quoted_key_u64(output, "\"In use system memory\"=") {
        mem_bytes_sum = mem_bytes_sum.saturating_add(value);
    }

    seen_busy.then_some(GpuUsage {
        busy_percent: max_busy,
        memory_used_kib: mem_bytes_sum / 1024,
    })
}

fn extract_quoted_key_u64(haystack: &str, key: &str) -> Vec<u64> {
    let mut values = Vec::new();
    let mut rest = haystack;
    while let Some(pos) = rest.find(key) {
        let after = &rest[pos + key.len()..];
        let digits: String = after.chars().take_while(char::is_ascii_digit).collect();
        if let Ok(value) = digits.parse::<u64>() {
            values.push(value);
        }
        rest = after;
    }
    values
}

/// Parses `nvidia-smi --query-gpu=utilization.gpu,memory.used --format=csv,noheader,nounits`.
pub fn parse_nvidia_smi(output: &str) -> Option<GpuUsage> {
    let mut seen = false;
    let mut max_busy = 0u32;
    let mut mem_kib_sum = 0u64;

    for line in output.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Some((util_str, mem_str)) = line.split_once(',') else {
            continue;
        };
        if let Ok(util) = util_str.trim().parse::<u32>() {
            seen = true;
            max_busy = max_busy.max(util.min(100));
        }
        if let Ok(mem_mib) = mem_str.trim().parse::<u64>() {
            seen = true;
            mem_kib_sum = mem_kib_sum.saturating_add(mem_mib.saturating_mul(1024));
        }
    }

    seen.then_some(GpuUsage {
        busy_percent: max_busy,
        memory_used_kib: mem_kib_sum,
    })
}
