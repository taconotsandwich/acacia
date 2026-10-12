use std::{env, time::Duration};

pub(super) const EXTENDED_ENV: &str = "ACACIA_NET_IMPAIRMENT_EXTENDED";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Behavior {
    Standard,
    Constrained,
    Partition,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Profile {
    pub(super) name: &'static str,
    pub(super) qdisc_args: &'static [&'static str],
    pub(super) qdisc_fragments: &'static [&'static str],
    pub(super) behavior: Behavior,
    pub(super) client_count: usize,
    pub(super) iterations: usize,
    pub(super) soak_seconds: u64,
    pub(super) loopback_mtu: Option<u16>,
    pub(super) live_client_probe: Option<usize>,
    pub(super) elapsed_deadline_ms: u64,
    extended: bool,
}

impl Profile {
    pub(super) fn setup_qdisc_args(self) -> &'static [&'static str] {
        if self.behavior == Behavior::Partition {
            &[]
        } else {
            self.qdisc_args
        }
    }

    pub(super) fn setup_qdisc_fragments(self) -> &'static [&'static str] {
        if self.behavior == Behavior::Partition {
            &[]
        } else {
            self.qdisc_fragments
        }
    }

    pub(super) fn child_timeout(self) -> Duration {
        Duration::from_secs(600 + self.soak_seconds.min(60))
    }
}

const STANDARD_CLIENTS: usize = 2;
const STANDARD_ITERATIONS: usize = 16;

// Netem delay values are one-way loopback-egress delays. A request and response
// cross loopback egress separately, so `delay 50ms` represents about 100ms RTT.
// Required matrix:
// baseline: no impairment; latency: delay 50ms 10ms distribution normal;
// loss: loss 1%; constrained: rate 5mbit limit 64; partition: loss 100% for 3s.
static REQUIRED_PROFILES: [Profile; 5] = [
    Profile {
        name: "baseline",
        qdisc_args: &[],
        qdisc_fragments: &[],
        behavior: Behavior::Standard,
        client_count: STANDARD_CLIENTS,
        iterations: STANDARD_ITERATIONS,
        soak_seconds: 0,
        loopback_mtu: None,
        live_client_probe: None,
        elapsed_deadline_ms: 15_000,
        extended: false,
    },
    Profile {
        name: "latency",
        qdisc_args: &["delay", "50ms", "10ms", "distribution", "normal"],
        qdisc_fragments: &["delay 50ms", "10ms"],
        behavior: Behavior::Standard,
        client_count: STANDARD_CLIENTS,
        iterations: STANDARD_ITERATIONS,
        soak_seconds: 0,
        loopback_mtu: None,
        live_client_probe: None,
        elapsed_deadline_ms: 30_000,
        extended: false,
    },
    Profile {
        name: "loss",
        qdisc_args: &["loss", "1%"],
        qdisc_fragments: &["loss 1%"],
        behavior: Behavior::Standard,
        client_count: STANDARD_CLIENTS,
        iterations: STANDARD_ITERATIONS,
        soak_seconds: 0,
        loopback_mtu: None,
        live_client_probe: None,
        elapsed_deadline_ms: 30_000,
        extended: false,
    },
    Profile {
        name: "constrained",
        qdisc_args: &["rate", "5mbit", "limit", "64"],
        qdisc_fragments: &["rate 5mbit", "limit 64"],
        behavior: Behavior::Constrained,
        client_count: STANDARD_CLIENTS,
        iterations: STANDARD_ITERATIONS,
        soak_seconds: 0,
        loopback_mtu: None,
        live_client_probe: None,
        elapsed_deadline_ms: 30_000,
        extended: false,
    },
    Profile {
        name: "partition",
        qdisc_args: &["loss", "100%"],
        qdisc_fragments: &["loss 100%"],
        behavior: Behavior::Partition,
        client_count: STANDARD_CLIENTS,
        iterations: STANDARD_ITERATIONS,
        soak_seconds: 5,
        loopback_mtu: None,
        live_client_probe: None,
        elapsed_deadline_ms: 30_000,
        extended: false,
    },
];

static EXTENDED_PROFILES: [Profile; 8] = [
    extended_profile("burst-loss", &["loss", "5%", "25%"], &["loss 5%", "25%"]),
    extended_profile(
        "reorder",
        &["reorder", "10%", "50%"],
        &["reorder 10%", "50%"],
    ),
    extended_profile("duplicate", &["duplicate", "1%"], &["duplicate 1%"]),
    extended_profile("corrupt", &["corrupt", "0.1%"], &["corrupt 0.1%"]),
    extended_profile(
        "asymmetric-rate",
        &["rate", "2mbit", "limit", "64"],
        &["rate 2mbit", "limit 64"],
    ),
    Profile {
        name: "mtu-1280",
        loopback_mtu: Some(1280),
        ..extended_profile("mtu-1280", &[], &[])
    },
    Profile {
        name: "higher-client-count",
        live_client_probe: Some(4),
        ..extended_profile("higher-client-count", &[], &[])
    },
    Profile {
        name: "long-soak",
        soak_seconds: 15,
        elapsed_deadline_ms: 45_000,
        ..extended_profile("long-soak", &[], &[])
    },
];

const fn extended_profile(
    name: &'static str,
    qdisc_args: &'static [&'static str],
    qdisc_fragments: &'static [&'static str],
) -> Profile {
    Profile {
        name,
        qdisc_args,
        qdisc_fragments,
        behavior: Behavior::Standard,
        client_count: STANDARD_CLIENTS,
        iterations: STANDARD_ITERATIONS,
        soak_seconds: 0,
        loopback_mtu: None,
        live_client_probe: None,
        elapsed_deadline_ms: 30_000,
        extended: true,
    }
}

pub(super) fn selected() -> Vec<&'static Profile> {
    let mut profiles: Vec<&Profile> = REQUIRED_PROFILES.iter().collect();
    if extended_enabled() {
        profiles.extend(EXTENDED_PROFILES.iter());
    }
    profiles
}

pub(super) fn required(name: &str) -> &'static Profile {
    let profile = REQUIRED_PROFILES
        .iter()
        .chain(EXTENDED_PROFILES.iter())
        .find(|profile| profile.name == name)
        .unwrap_or_else(|| panic!("unknown net impairment profile {name:?}"));
    assert!(
        !profile.extended || extended_enabled(),
        "profile {name:?} requires {EXTENDED_ENV}=1"
    );
    profile
}

pub(super) fn extended_enabled() -> bool {
    match env::var(EXTENDED_ENV) {
        Err(env::VarError::NotPresent) => false,
        Ok(value) if value == "1" => true,
        Ok(value) => panic!("{EXTENDED_ENV} must be exactly \"1\" when set, got {value:?}"),
        Err(env::VarError::NotUnicode(value)) => {
            panic!("{EXTENDED_ENV} is not Unicode: {value:?}")
        }
    }
}
