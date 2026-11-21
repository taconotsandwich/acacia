use crate::stream::shutdown_workload::wait_for_budget;
use crate::{
    clip::{VideoClip, VideoMetadata},
    decode::budget::DecodeBudget,
    events::VideoEventKind,
    session::PlaybackSession,
    source::{FileSource, VideoSource},
};
use acacia_core::AssetId;
use acacia_loader::Handle;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
#[path = "../tests/stream/stress_soak/resources.rs"]
mod process_metrics;
const WEBM: &[u8] = include_bytes!("../decode/fixtures/stereo_audio.webm");
const CHURN_ITERATIONS: usize = 200;
const CHURN_WARMUP: usize = 16;
const THREADED_CHURN_ITERATIONS: usize = 8;
const LOOP_ITERATIONS: usize = 500;
const LOOP_WARMUP: usize = 16;
const LOOP_SAMPLE_INTERVAL: usize = 100;
const LIVE_GROWTH_LIMIT: usize = 0;
const FOOTPRINT_GROWTH_LIMIT: u64 = 1024 * 1024;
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
fn emit(case: &str, metric: &str, value: f64) {
    acacia_benchmark_support::set_case(case);
    acacia_benchmark_support::record_measurement(metric, value);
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
    owned: bool,
}

impl TemporaryFixtureFile {
    fn create(tag: &str, bytes: &[u8]) -> Self {
        if let Some(directory) = std::env::var_os("ACACIA_BENCH_FIXTURE") {
            let path = PathBuf::from(directory).join("resource.webm");
            assert!(path.is_file(), "video resource fixture is not prepared");
            return Self { path, owned: false };
        }
        let fixture = Self {
            path: fixture_path(tag),
            owned: true,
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
        if self.owned {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

fn wait_for_process(
    baseline: process_metrics::ProcessMetrics,
    budget: &DecodeBudget,
) -> process_metrics::ProcessMetrics {
    let timeout = Duration::from_secs(5);
    let deadline = Instant::now() + timeout;
    let mut current = process_metrics::capture().expect("repeat process resource measurement");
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
        current = process_metrics::capture().expect("repeat process resource measurement");
    }
}

/// Wait until the kernel counts no more threads than `idle` did.
///
/// A joined thread can stay in that count for a moment after the join returns,
/// and a baseline taken in that moment would excuse one leaked thread.
fn wait_for_threads(idle: process_metrics::ProcessMetrics) -> process_metrics::ProcessMetrics {
    let timeout = Duration::from_secs(5);
    let deadline = Instant::now() + timeout;
    loop {
        let current = process_metrics::capture().expect("repeat process resource measurement");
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

pub fn churn_probe(measured: bool) {
    assert!(
        !measured || std::env::var_os("ACACIA_BENCH_FIXTURE").is_some(),
        "prepare resource fixtures first"
    );
    let fixture = TemporaryFixtureFile::create("churn", WEBM);
    let path = fixture.path();
    let metadata = VideoClip::from_bytes(WEBM)
        .expect("inspect churn fixture")
        .metadata();
    let budget = single_thread_budget();
    if !measured {
        for _ in 0..4 {
            player_cycle(path, &metadata, &budget);
        }
        wait_for_budget(&budget);
        crate::worker::join_detached();
        return;
    }
    let mut live_samples = Vec::with_capacity(5);
    let idle_process = process_metrics::capture();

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
            panic!("ACACIA_BENCH_UNAVAILABLE:process-metrics: {reason}")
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
    emit(
        "video.resources.churn.live-growth",
        "bytes",
        live_growth as f64,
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
        emit(
            "video.resources.churn.thread-growth",
            "count",
            after.threads.saturating_sub(baseline.threads) as f64,
        );
        emit(
            "video.resources.churn.handle-growth",
            "count",
            after.handles.saturating_sub(baseline.handles) as f64,
        );
        emit(
            "video.resources.churn.footprint-growth",
            "bytes",
            footprint_growth as f64,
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

pub fn loop_probe(measured: bool) {
    assert!(
        !measured || std::env::var_os("ACACIA_BENCH_FIXTURE").is_some(),
        "prepare resource fixtures first"
    );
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
    if !measured {
        for _ in 0..4 {
            one_player_loop(&mut player);
        }
        drop(player);
        wait_for_budget(&budget);
        return;
    }
    for _ in 0..LOOP_WARMUP {
        one_player_loop(&mut player);
    }

    let sample_count = LOOP_ITERATIONS / LOOP_SAMPLE_INTERVAL + 1;
    let mut live_samples = Vec::with_capacity(sample_count);
    let mut footprint_samples = Vec::with_capacity(sample_count);
    let baseline_process = match process_metrics::capture() {
        Ok(metrics) => {
            footprint_samples.push(metrics.footprint_bytes);
            Some(metrics)
        }
        Err(reason) => {
            panic!("ACACIA_BENCH_UNAVAILABLE:process-metrics: {reason}")
        }
    };
    live_samples.push(crate::test_allocation::live_allocated_bytes());

    for iteration in 1..=LOOP_ITERATIONS {
        one_player_loop(&mut player);
        if iteration % LOOP_SAMPLE_INTERVAL == 0 {
            live_samples.push(crate::test_allocation::live_allocated_bytes());
            if baseline_process.is_some() {
                footprint_samples.push(
                    process_metrics::capture()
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
    emit(
        "video.resources.loop.live-range",
        "bytes",
        live_range as f64,
    );
    emit(
        "video.resources.loop.live-growth",
        "bytes",
        live_growth as f64,
    );

    if let Some(baseline) = baseline_process {
        let footprint_min = *footprint_samples.iter().min().expect("footprint samples");
        let footprint_max = *footprint_samples.iter().max().expect("footprint samples");
        let footprint_range = footprint_max - footprint_min;
        let footprint_growth = footprint_samples
            .last()
            .expect("final footprint sample")
            .saturating_sub(footprint_samples[0]);
        let after = process_metrics::capture().expect("final process resources");
        println!(
            "long_loop footprint_samples={footprint_samples:?} range={footprint_range} growth={footprint_growth} threshold={FOOTPRINT_GROWTH_LIMIT}"
        );
        println!(
            "long_loop threads baseline={} observed={} threshold=0; handles baseline={} observed={} threshold=0",
            baseline.threads, after.threads, baseline.handles, after.handles
        );
        emit(
            "video.resources.loop.footprint-range",
            "bytes",
            footprint_range as f64,
        );
        emit(
            "video.resources.loop.footprint-growth",
            "bytes",
            footprint_growth as f64,
        );
        emit(
            "video.resources.loop.thread-growth",
            "count",
            after.threads.saturating_sub(baseline.threads) as f64,
        );
        emit(
            "video.resources.loop.handle-growth",
            "count",
            after.handles.saturating_sub(baseline.handles) as f64,
        );
    }
    drop(player);
    wait_for_budget(&budget);
}
