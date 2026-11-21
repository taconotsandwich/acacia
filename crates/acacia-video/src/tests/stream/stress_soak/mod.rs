use std::io::Write;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use super::*;
use crate::decode::{DecodeInterrupt, VideoAudioMetadata, VideoDecoder};

mod large_fixture;
mod watchdog;

const CHILD_FILTER: &str = "stream::tests::stress_soak::resource_probe_child";
const CHILD_MODE: &str = "ACACIA_VIDEO_RESOURCE_PROBE";
const SEEK_BURST: usize = 256;
// Both probes normally finish in seconds; 30 seconds leaves CI headroom while bounding a hang.
const RESOURCE_PROBE_TIMEOUT: Duration = Duration::from_secs(30);

#[test]
#[ignore = "isolated child selected exactly by its resource-probe parent"]
fn resource_probe_child() {
    match std::env::var(CHILD_MODE).as_deref() {
        Ok("churn") => crate::workloads::resources::churn_probe(false),
        Ok("loop") => crate::workloads::resources::loop_probe(false),
        Ok(mode) => panic!("unknown resource probe mode {mode}"),
        Err(error) => panic!("resource probe mode missing: {error}"),
    }
}

fn forward_child_output(output: &std::process::Output) {
    std::io::stdout()
        .write_all(&output.stdout)
        .expect("forward child stdout");
    std::io::stderr()
        .write_all(&output.stderr)
        .expect("forward child stderr");
}

fn run_resource_probe(mode: &str) {
    let label = format!("isolated {mode} resource probe");
    let mut command = Command::new(std::env::current_exe().expect("current video test executable"));
    command
        .args([
            "--exact",
            CHILD_FILTER,
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(CHILD_MODE, mode);
    let output = watchdog::output(&mut command, &label, RESOURCE_PROBE_TIMEOUT)
        .unwrap_or_else(|error| panic!("{error}"));
    forward_child_output(&output);
    assert!(
        output.status.success(),
        "{label} failed with {}\nstdout:\n{}\nstderr:\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn create_destroy_churn_200_players_returns_process_resources() {
    run_resource_probe("churn");
}

#[test]
fn long_loop_memory_is_flat_across_500_wraps() {
    run_resource_probe("loop");
}

struct BurstDecoder {
    gate: Arc<Gate>,
    seek_calls: Arc<AtomicUsize>,
    first_frame: bool,
    position: f64,
}

impl VideoDecoder for BurstDecoder {
    fn next_frame(&mut self) -> Result<Option<VideoFrame>, VideoError> {
        if self.first_frame {
            self.first_frame = false;
            self.gate.block();
        }
        Ok(Some(frame(self.position)))
    }

    fn seek(&mut self, time: f64) -> Result<(), VideoError> {
        self.seek_calls.fetch_add(1, Ordering::SeqCst);
        self.position = time;
        Ok(())
    }

    fn dimensions(&self) -> (u32, u32) {
        (1, 1)
    }

    fn frame_rate(&self) -> f32 {
        25.0
    }

    fn duration(&self) -> f64 {
        10.0
    }

    fn frame_count(&self) -> Option<usize> {
        Some(250)
    }

    fn audio_metadata(&self) -> Option<VideoAudioMetadata> {
        None
    }

    fn codec(&self) -> crate::VideoCodec {
        crate::VideoCodec::Av1
    }

    fn container(&self) -> crate::VideoContainer {
        crate::VideoContainer::WebM
    }

    fn interrupt_handle(&self) -> Option<Arc<dyn DecodeInterrupt + Send + Sync>> {
        Some(Arc::clone(&self.gate) as Arc<dyn DecodeInterrupt + Send + Sync>)
    }
}

fn run_seek_burst(name: &str, targets: &[f64]) -> usize {
    let gate = Arc::new(Gate::default());
    let seek_calls = Arc::new(AtomicUsize::new(0));
    let decode_budget = budget();
    let lease = decode_budget
        .reserve()
        .expect("budget room for burst decoder");
    let decoder = BurstDecoder {
        gate: Arc::clone(&gate),
        seek_calls: Arc::clone(&seek_calls),
        first_frame: true,
        position: 0.0,
    };
    let mut stream = StreamState::over_decoder(
        clip(),
        lease,
        Box::new(decoder),
        Selection {
            chosen: BackendId::Av1Software,
            declined: Vec::new(),
        },
    )
    .expect("burst worker starts");
    stream.poll_frame(0.0).expect("enter blocked decode");
    gate.wait_until_entered();

    let mut final_sequence = 0;
    for &target in targets {
        final_sequence = stream.seek_frame(target).expect("queue hostile seek");
    }
    let final_target = *targets.last().expect("seek targets");
    assert_eq!(stream.generation, targets.len() as u64);
    let pending = stream.pending_request.expect("latest seek remains pending");
    assert_eq!(pending.sequence, final_sequence);
    assert_eq!(pending.generation, stream.generation);
    assert_eq!(pending.clock, final_target);

    gate.release();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        stream.flush_pending_request().expect("flush latest seek");
        stream.drain_responses().expect("drain burst responses");
        if stream.settled()
            && stream
                .current()
                .is_some_and(|current| (current.pts - final_target).abs() < 1e-9)
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "{name} seek burst did not settle"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    let serviced = seek_calls.load(Ordering::SeqCst);
    assert!(
        serviced <= 2,
        "{name} serviced {serviced} of {} seeks instead of collapsing them",
        targets.len()
    );
    drop(stream);
    wait_for_budget(&decode_budget);
    serviced
}

#[test]
fn hostile_seek_bursts_3_by_256_collapse_to_latest_generation() {
    let sequential: Vec<f64> = (0..SEEK_BURST)
        .map(|index| index as f64 * 9.0 / SEEK_BURST as f64)
        .collect();
    let alternating: Vec<f64> = (0..SEEK_BURST)
        .map(|index| if index % 2 == 0 { 0.01 } else { 9.91 })
        .collect();
    let mut random_state = 0x4d59_5df4_d0f3_3173u64;
    let random: Vec<f64> = (0..SEEK_BURST)
        .map(|_| {
            random_state = random_state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            (random_state >> 32) as f64 / u32::MAX as f64 * 9.9
        })
        .collect();

    let sequential_serviced = run_seek_burst("sequential", &sequential);
    let random_serviced = run_seek_burst("random", &random);
    let alternating_serviced = run_seek_burst("alternating", &alternating);
    println!(
        "seek_collapse issued={} serviced={} threshold=6",
        SEEK_BURST * 3,
        sequential_serviced + random_serviced + alternating_serviced
    );
}
