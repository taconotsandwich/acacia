use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use acacia_core::AssetId;
use acacia_loader::Handle;

use super::*;
use crate::clip::{VideoClip, VideoMetadata};
use crate::decode::budget::DecodeBudget;
use crate::decode::{DecodeInterrupt, VideoAudioMetadata, VideoDecoder};
use crate::events::VideoEventKind;
use crate::session::PlaybackSession;
use crate::source::{FileSource, VideoSource};

mod large_fixture;
mod resources;
mod watchdog;

const CHILD_FILTER: &str = "stream::tests::stress_soak::resource_probe_child";
const CHILD_MODE: &str = "ACACIA_VIDEO_RESOURCE_PROBE";
const CHURN_ITERATIONS: usize = 200;
const CHURN_WARMUP: usize = 16;
const THREADED_CHURN_ITERATIONS: usize = 8;
const LOOP_ITERATIONS: usize = 500;
const LOOP_WARMUP: usize = 16;
const LOOP_SAMPLE_INTERVAL: usize = 100;
const LIVE_GROWTH_LIMIT: usize = 0;
const FOOTPRINT_GROWTH_LIMIT: u64 = 1024 * 1024;
const SEEK_BURST: usize = 256;
// Both probes normally finish in seconds; 30 seconds leaves CI headroom while bounding a hang.
const RESOURCE_PROBE_TIMEOUT: Duration = Duration::from_secs(30);

#[cfg(feature = "audio")]
macro_rules! no_audio {
    () => {
        None
    };
}

#[cfg(not(feature = "audio"))]
macro_rules! no_audio {
    () => {
        ()
    };
}

fn loaded_file_player(
    path: &Path,
    metadata: &VideoMetadata,
    budget: &Arc<DecodeBudget>,
) -> PlaybackSession {
    let source: Arc<dyn VideoSource> = FileSource::open(path).expect("open player fixture");
    let clip = VideoClip::from_test_source(source, metadata.clone());
    let handle = Handle::new(AssetId::new());
    assert!(handle.set_loading(), "new handle enters loading");
    assert!(handle.set_loaded(clip), "loaded clip installs");
    PlaybackSession::new(handle, path.display().to_string(), Arc::clone(budget))
}

/// A budget that gives each decoder one thread, so rav1d decodes on the
/// stream's worker and starts no threads of its own.
///
/// A probe that compares live bytes exactly needs every allocation that stays
/// to be made at the same point of every run. rav1d's threads break that: its
/// debug build records each concurrent borrow of a shared buffer, and the
/// record keeps the capacity of the busiest moment so far, which with several
/// threads can come at any wrap.
///
/// Overlapping decoders do the same to what the whole process shares:
/// parking_lot grows its table of parked threads when more have parked at
/// once than ever before and never frees the one it replaced, and glibc gives
/// threads that allocate at once arenas of their own, which it keeps for reuse
/// rather than freeing.
fn single_thread_budget() -> Arc<DecodeBudget> {
    Arc::new(DecodeBudget::with_threads(1, 1))
}

fn settle_player(player: &mut PlaybackSession) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        player.tick(0.0, no_audio!());
        // Each tick is answered and drained before the next one asks, so at
        // most two requests -- the caller's tick and this one -- are ever in
        // flight against a response queue that holds two, and the worker's
        // send never waits on a full queue. The first send that ever waits
        // makes std allocate the channel's sender wait list, 160 bytes kept for
        // the stream's life, so ticks left to race the worker added it at
        // whichever wrap scheduling picked.
        if let Some(stream) = player.stream_mut() {
            stream
                .wait_for_latest_response()
                .expect("player's latest decode request completes");
            if stream.settled() && stream.current().is_some() {
                return;
            }
        }
        assert!(Instant::now() < deadline, "player did not settle");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn player_cycle(path: &Path, metadata: &VideoMetadata, budget: &Arc<DecodeBudget>) {
    let mut player = loaded_file_player(path, metadata, budget);
    player.play();
    settle_player(&mut player);
}

fn fixture_path(tag: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "acacia-video-{tag}-{}-{}.webm",
        std::process::id(),
        AssetId::new()
    ))
}

struct TemporaryFixtureFile {
    path: PathBuf,
}

impl TemporaryFixtureFile {
    fn create(tag: &str, bytes: &[u8]) -> Self {
        let fixture = Self {
            path: fixture_path(tag),
        };
        std::fs::write(&fixture.path, bytes).expect("write temporary video fixture");
        fixture
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TemporaryFixtureFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

fn wait_for_process(
    baseline: resources::ProcessMetrics,
    budget: &DecodeBudget,
) -> resources::ProcessMetrics {
    let timeout = Duration::from_secs(5);
    let deadline = Instant::now() + timeout;
    let mut current = resources::capture().expect("repeat process resource measurement");
    loop {
        let live_decoders = budget.live_decoders();
        if live_decoders == 0
            && current.threads <= baseline.threads
            && current.handles <= baseline.handles
        {
            return current;
        }
        assert!(
            Instant::now() < deadline,
            "process resources did not quiesce: threads baseline={} observed={}; handles baseline={} observed={}; footprint_bytes baseline={} observed={}; live_decoders expected=0 observed={live_decoders}; timeout_ms={}",
            baseline.threads,
            current.threads,
            baseline.handles,
            current.handles,
            baseline.footprint_bytes,
            current.footprint_bytes,
            timeout.as_millis(),
        );
        std::thread::sleep(Duration::from_millis(1));
        current = resources::capture().expect("repeat process resource measurement");
    }
}

/// Wait until the kernel counts no more threads than `idle` did.
///
/// A joined thread can stay in that count for a moment after the join returns,
/// and a baseline taken in that moment would excuse one leaked thread.
fn wait_for_threads(idle: resources::ProcessMetrics) -> resources::ProcessMetrics {
    let timeout = Duration::from_secs(5);
    let deadline = Instant::now() + timeout;
    loop {
        let current = resources::capture().expect("repeat process resource measurement");
        if current.threads <= idle.threads {
            return current;
        }
        assert!(
            Instant::now() < deadline,
            "threads did not return to idle: idle={} observed={}; timeout_ms={}",
            idle.threads,
            current.threads,
            timeout.as_millis(),
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn churn_probe() {
    let fixture = TemporaryFixtureFile::create("churn", WEBM);
    let path = fixture.path();
    let metadata = VideoClip::from_bytes(WEBM)
        .expect("inspect churn fixture")
        .metadata();
    let budget = single_thread_budget();
    let mut live_samples = Vec::with_capacity(5);
    let idle_process = resources::capture();

    for _ in 0..CHURN_WARMUP {
        player_cycle(path, &metadata, &budget);
    }
    // Teardown may have walked away from a worker that is still exiting, and
    // what it frees on the way out would land in whichever sample follows.
    // This process runs only this probe, whose workers all finish, so joining
    // every detached one cannot hang.
    wait_for_budget(&budget);
    crate::worker::join_detached();
    let baseline_process = match idle_process {
        Ok(idle) => Some(wait_for_threads(idle)),
        Err(reason) => {
            println!("process resource measurement unavailable: {reason}");
            None
        }
    };
    let baseline_live = crate::test_allocation::live_allocated_bytes();
    live_samples.push(baseline_live);

    for iteration in 1..=CHURN_ITERATIONS {
        player_cycle(path, &metadata, &budget);
        if iteration % 50 == 0 {
            live_samples.push(crate::test_allocation::live_allocated_bytes());
        }
    }
    wait_for_budget(&budget);
    crate::worker::join_detached();
    let after_process = baseline_process.map(|baseline| wait_for_process(baseline, &budget));
    let after_live = crate::test_allocation::live_allocated_bytes();
    let live_growth = after_live.saturating_sub(baseline_live);

    println!(
        "create_destroy iterations={CHURN_ITERATIONS} live_samples={live_samples:?} baseline={baseline_live} after={after_live} growth={live_growth} threshold={LIVE_GROWTH_LIMIT}"
    );
    assert_eq!(
        live_growth, LIVE_GROWTH_LIMIT,
        "live allocation grew {live_growth} bytes; threshold is {LIVE_GROWTH_LIMIT}"
    );
    if let (Some(baseline), Some(after)) = (baseline_process, after_process) {
        let footprint_growth = after
            .footprint_bytes
            .saturating_sub(baseline.footprint_bytes);
        println!(
            "create_destroy threads baseline={} after={} threshold=0; handles baseline={} after={} threshold=0; footprint_bytes baseline={} after={} growth={} threshold={FOOTPRINT_GROWTH_LIMIT}",
            baseline.threads,
            after.threads,
            baseline.handles,
            after.handles,
            baseline.footprint_bytes,
            after.footprint_bytes,
            footprint_growth
        );
        assert!(after.threads <= baseline.threads, "worker thread leaked");
        assert!(after.handles <= baseline.handles, "file handle leaked");
        assert!(
            footprint_growth <= FOOTPRINT_GROWTH_LIMIT,
            "memory footprint grew {footprint_growth} bytes; threshold is {FOOTPRINT_GROWTH_LIMIT}"
        );
    }

    // The checks above keep rav1d on one thread so what stays is allocated at
    // the same point of every run. Its own task threads must still exit with
    // their decoder, on every host, so a few cycles give each decoder four.
    let threaded = Arc::new(DecodeBudget::with_threads(4, 1));
    for _ in 0..THREADED_CHURN_ITERATIONS {
        player_cycle(path, &metadata, &threaded);
    }
    wait_for_budget(&threaded);
    crate::worker::join_detached();
    if let Some(baseline) = baseline_process {
        wait_for_process(baseline, &threaded);
    }
}

fn one_player_loop(player: &mut PlaybackSession) {
    let duration = player.duration();
    let tail = (duration - 0.01).max(0.0);
    let advance = (tail - player.position()).max(0.0);
    let before_wrap = player.tick(advance, no_audio!());
    assert!(!before_wrap.events.contains(&VideoEventKind::Looped));
    settle_player(player);
    let wrapped = player.tick(0.02, no_audio!());
    assert!(
        wrapped.events.contains(&VideoEventKind::Looped),
        "loop boundary was not reported"
    );
    settle_player(player);
}

fn loop_probe() {
    let fixture = TemporaryFixtureFile::create("loop", WEBM);
    let path = fixture.path();
    let metadata = VideoClip::from_bytes(WEBM)
        .expect("inspect loop fixture")
        .metadata();
    let budget = single_thread_budget();
    let mut player = loaded_file_player(path, &metadata, &budget);
    player.set_looping(true);
    player.play();
    settle_player(&mut player);
    for _ in 0..LOOP_WARMUP {
        one_player_loop(&mut player);
    }

    let sample_count = LOOP_ITERATIONS / LOOP_SAMPLE_INTERVAL + 1;
    let mut live_samples = Vec::with_capacity(sample_count);
    let mut footprint_samples = Vec::with_capacity(sample_count);
    let baseline_process = match resources::capture() {
        Ok(metrics) => {
            footprint_samples.push(metrics.footprint_bytes);
            Some(metrics)
        }
        Err(reason) => {
            println!("memory footprint measurement unavailable: {reason}");
            None
        }
    };
    live_samples.push(crate::test_allocation::live_allocated_bytes());

    for iteration in 1..=LOOP_ITERATIONS {
        one_player_loop(&mut player);
        if iteration % LOOP_SAMPLE_INTERVAL == 0 {
            live_samples.push(crate::test_allocation::live_allocated_bytes());
            if baseline_process.is_some() {
                footprint_samples.push(
                    resources::capture()
                        .expect("sample loop memory footprint")
                        .footprint_bytes,
                );
            }
        }
    }

    let live_min = *live_samples.iter().min().expect("live samples");
    let live_max = *live_samples.iter().max().expect("live samples");
    let live_range = live_max - live_min;
    let live_growth = live_samples
        .last()
        .expect("final live sample")
        .saturating_sub(live_samples[0]);
    println!(
        "long_loop iterations={LOOP_ITERATIONS} live_samples={live_samples:?} range={live_range} growth={live_growth} threshold={LIVE_GROWTH_LIMIT}"
    );
    assert_eq!(live_range, LIVE_GROWTH_LIMIT, "live allocation trended");
    assert_eq!(live_growth, LIVE_GROWTH_LIMIT, "live allocation grew");

    if let Some(baseline) = baseline_process {
        let footprint_min = *footprint_samples.iter().min().expect("footprint samples");
        let footprint_max = *footprint_samples.iter().max().expect("footprint samples");
        let footprint_range = footprint_max - footprint_min;
        let footprint_growth = footprint_samples
            .last()
            .expect("final footprint sample")
            .saturating_sub(footprint_samples[0]);
        let after = resources::capture().expect("final process resources");
        println!(
            "long_loop footprint_samples={footprint_samples:?} range={footprint_range} growth={footprint_growth} threshold={FOOTPRINT_GROWTH_LIMIT}"
        );
        println!(
            "long_loop threads baseline={} observed={} threshold=0; handles baseline={} observed={} threshold=0",
            baseline.threads, after.threads, baseline.handles, after.handles
        );
        assert!(
            footprint_range <= FOOTPRINT_GROWTH_LIMIT,
            "memory footprint trended"
        );
        assert!(
            footprint_growth <= FOOTPRINT_GROWTH_LIMIT,
            "memory footprint grew"
        );
        assert!(
            after.threads <= baseline.threads,
            "loop worker thread leaked"
        );
        assert!(after.handles <= baseline.handles, "loop file handle leaked");
    }
    drop(player);
    wait_for_budget(&budget);
}

#[test]
#[ignore = "isolated child selected exactly by its resource-probe parent"]
fn resource_probe_child() {
    match std::env::var(CHILD_MODE).as_deref() {
        Ok("churn") => churn_probe(),
        Ok("loop") => loop_probe(),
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
