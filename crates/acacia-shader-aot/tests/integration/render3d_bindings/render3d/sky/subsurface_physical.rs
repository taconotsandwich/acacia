//! Linear-HDR physical profile/support and edge controls through the real scene pass.
pub mod matrix;
mod probe;
pub mod quality;
mod scene;
pub mod transmission;

use acacia_gpu::GpuDevice;
use acacia_material::{DIFFUSION_PROFILE_ENERGY, burley_radius};
use half::f16;
pub(crate) use probe::SHADERS;
use probe::{Probe, RECORDS, SIZE};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Step,
    Uniform,
    ProfileEdge,
    DepthEdge,
    MaskEdge,
    Checker,
}

struct Frame {
    size: u32,
    bytes: Vec<u8>,
    irradiance_max: [f64; 3],
}
impl Frame {
    fn new(bytes: Vec<u8>, size: u32) -> Self {
        assert_eq!(bytes.len(), (size * RECORDS * size * 4) as usize);
        let mut frame = Self {
            size,
            bytes,
            irradiance_max: [0.0; 3],
        };
        assert_eq!(frame.value(0, 0, 32), f64::from(size));
        assert_eq!(frame.value(0, 0, 33), f64::from(size));
        assert_eq!(
            frame.value(0, 0, 27),
            0.0,
            "frontoparallel orthographic setup"
        );
        assert_eq!(frame.value(0, 0, 28), 1.0);
        assert_eq!(frame.value(0, 0, 29), 0.0, "non-TAA fixture has no jitter");
        assert_eq!(frame.value(0, 0, 30), 0.0);
        assert!(frame.value(0, 0, 31) > 0.0);
        for y in 0..size as usize {
            for x in 0..size as usize {
                let alpha = frame.value(x, y, 7);
                assert!((0.0..=1.0).contains(&alpha), "decoded source mask/coverage");
                if alpha == 0.0 {
                    continue;
                }
                assert!(alpha >= f64::from(f32::MIN_POSITIVE));
                assert_eq!(f16::from_f64(alpha).to_f64(), alpha);
                for c in 0..3 {
                    let weighted = frame.value(x, y, 4 + c);
                    assert!(weighted >= 0.0, "nonnegative decoded irradiance");
                    assert_eq!(f16::from_f64(weighted).to_f64(), weighted);
                    assert!(frame.value(x, y, c) >= 0.0, "nonnegative sharp radiance");
                    assert!(
                        (0.0..60_000.0).contains(&frame.value(x, y, 16 + c)),
                        "finite unsaturated published half for posterior inversion"
                    );
                    let incident = weighted / alpha;
                    assert!(incident.is_finite() && incident <= f64::from(f32::MAX));
                    frame.irradiance_max[c] = frame.irradiance_max[c].max(incident);
                    assert!(
                        (0.0..=1.0).contains(&frame.value(x, y, 8 + c)),
                        "unit destination albedo for the audited arithmetic bound"
                    );
                }
            }
        }
        frame
    }
    fn record(&self, x: usize, y: usize, record: usize) -> [u8; 4] {
        let at = ((y * self.size as usize + x) * RECORDS as usize + record) * 4;
        self.bytes[at..at + 4].try_into().unwrap()
    }
    fn value(&self, x: usize, y: usize, record: usize) -> f64 {
        let value = f32::from_bits(u32::from_le_bytes(self.record(x, y, record)));
        assert!(value.is_finite(), "finite physical diagnostic signal");
        f64::from(value)
    }
    fn header(&self, x: usize, y: usize) -> u8 {
        self.record(x, y, 21)[0]
    }
    fn expected(&self, x: usize, y: usize, c: usize) -> f64 {
        self.value(x, y, c) + self.value(x, y, 4 + c) * self.value(x, y, 8 + c)
    }
    fn residual(&self, x: usize, y: usize, c: usize) -> f64 {
        self.value(x, y, 16 + c) - self.expected(x, y, c)
    }
    fn arithmetic(&self, x: usize, y: usize, c: usize) -> f64 {
        // Supported finite-positive decoded expression: <=16 taps/channel.
        // <=67 literal basic operations/19 divides; ceilings also cover
        // flattened radial/composite factors and reciprocal
        // forms, not assumed source grouping. Address/gate selection is separate.
        let unit = f64::from(f32::EPSILON);
        let envelope = (1.0 + 2.5 * unit).powi(128) / (1.0 - 512.0 * unit) - 1.0;
        let eta = (1.0 + envelope) * (1.0 + 2.5 * unit) / (1.0 - envelope) - 1.0;
        assert!((0.0..1.0).contains(&eta));
        let [_, upper] = half_neighbors(self.value(x, y, 16 + c));
        // z >= (1-eta)T and z <= upper imply T <= upper/(1-eta).
        eta * upper / (1.0 - eta)
    }
    fn interval(&self, x: usize, y: usize, c: usize) -> [f64; 2] {
        storage_interval(self.expected(x, y, c), self.arithmetic(x, y, c))
    }
    fn identity_interval(&self, x: usize, y: usize, c: usize) -> [f64; 2] {
        let expected = self.expected(x, y, c);
        storage_interval(expected, 8.0 * f64::from(f32::EPSILON) * expected.abs())
    }
    fn preserves(&self, x: usize, y: usize, c: usize) -> bool {
        let [low, high] = self.interval(x, y, c);
        (low..=high).contains(&self.value(x, y, 16 + c))
    }
    fn bound(&self, x: usize, y: usize, c: usize) -> f64 {
        let output = self.value(x, y, 16 + c);
        let [previous, next] = half_neighbors(output);
        (output - previous).max(next - output) + self.arithmetic(x, y, c)
    }
    fn diffuse(&self, x: usize, y: usize, c: usize) -> f64 {
        (self.value(x, y, 16 + c) - self.value(x, y, c)) / self.value(x, y, 8 + c)
    }
    fn covered(&self, x: usize, y: usize) {
        assert!(
            self.value(x, y, 20) < 1.0,
            "visible physical control geometry"
        );
        assert!(self.header(x, y) >> 4 != 0, "actual linked profile header");
        assert_eq!(
            self.header(x, y) & 15,
            0,
            "ordinary Standard linked material"
        );
        for c in 0..3 {
            assert!(self.value(x, y, 8 + c) > 0.0);
            assert!(
                (0.0..60_000.0).contains(&self.value(x, y, 16 + c)),
                "unsaturated linear output"
            );
        }
    }
}

// Vulkan permits either adjacent finite endpoint when storing a float. Keep
// arithmetic uncertainty separate; captured inputs are not quantized again.
fn storage_interval(expected: f64, arithmetic: f64) -> [f64; 2] {
    assert!((0.0..60_000.0).contains(&expected));
    assert!(arithmetic.is_finite() && arithmetic >= 0.0);
    let low = (expected - arithmetic).max(0.0);
    let high = expected + arithmetic;
    assert!(high < 65_504.0);
    let lower = f16::from_f64(low);
    let upper = f16::from_f64(high);
    let floor = if lower.to_f64() > low {
        f16::from_bits(lower.to_bits() - 1)
    } else {
        lower
    };
    let ceil = if upper.to_f64() < high {
        f16::from_bits(upper.to_bits() + 1)
    } else {
        upper
    };
    [floor.to_f64(), ceil.to_f64()]
}

#[test]
fn floating_storage_brackets_endpoints() {
    for zero in [0.0_f64, -0.0_f64] {
        let neighbors = half_neighbors(zero);
        assert_eq!(neighbors, [0.0, 2.0_f64.powi(-24)]);
        assert!(
            neighbors
                .into_iter()
                .all(|value| value.is_finite() && value >= 0.0)
        );
    }
    assert_eq!(storage_interval(1.0, 0.0), [1.0, 1.0]);
    assert_eq!(
        storage_interval(1.0 - 2.0_f64.powi(-13), 0.0),
        [0.99951171875, 1.0]
    );
    assert_eq!(
        storage_interval(1.0 + 2.0_f64.powi(-12), 0.0),
        [1.0, 1.0009765625]
    );
    assert_eq!(
        storage_interval(1.0, 2.0_f64.powi(-24)),
        [0.99951171875, 1.0009765625]
    );
    let expected = 0.01318359375 + 1.2412109375 * 0.501960813999176;
    let arithmetic = 8.0 * f64::from(f32::EPSILON) * expected;
    let [low, high] = storage_interval(expected, arithmetic);
    assert_eq!([low, high], [0.6357421875, 0.63623046875]);
    for accepted in [0.6357421875, 0.63623046875] {
        assert!((low..=high).contains(&accepted));
    }
    for rejected in [0.63525390625, 0.63671875] {
        assert!(!(low..=high).contains(&rejected));
    }
    let mut frame = Frame {
        size: SIZE,
        bytes: vec![0; (SIZE * RECORDS * SIZE * 4) as usize],
        irradiance_max: [0.0; 3],
    };
    for (record, value) in [
        (0, f32::from_bits(0x3efa_e000)),
        (8, 1.0),
        (16, f32::from_bits(0x3f19_a000)),
    ] {
        frame.bytes[record * 4..record * 4 + 4].copy_from_slice(&value.to_le_bytes());
    }
    let arithmetic = frame.arithmetic(0, 0, 0);
    assert_eq!(frame.bound(0, 0, 0), 0.00048828125 + arithmetic);
    assert_eq!(
        half_neighbors(frame.value(0, 0, 16)),
        [0.599609375, 0.6005859375]
    );
    let [low, high] = frame.identity_interval(0, 0, 0);
    let expected = frame.expected(0, 0, 0);
    assert_eq!((expected - low).max(high - expected), 0.000244140625);
    assert!(!frame.preserves(0, 0, 0));
}

// A stored endpoint can represent a pre-store value anywhere between its
// neighbours. Use the captured output's binade for filtered-output budgets.
fn half_neighbors(value: f64) -> [f64; 2] {
    assert!((0.0..60_000.0).contains(&value));
    let canonical = if value == 0.0 { 0.0 } else { value };
    let h = f16::from_f64(canonical);
    assert_eq!(h.to_f64(), canonical, "captured finite half value");
    let bits = h.to_bits();
    let next = f64::from(f16::from_bits(bits + 1).to_f32());
    let previous = f64::from(f16::from_bits(bits.saturating_sub(1)).to_f32());
    [previous, next]
}

// This independent contrast precondition retains its original threshold.
fn half_bound(value: f64) -> f64 {
    let [previous, next] = half_neighbors(value);
    ((next - value).abs().max((value - previous).abs())) * 0.5
}

fn unchanged_inputs(a: &Frame, b: &Frame) {
    for y in 4..28 {
        for x in 2..30 {
            a.covered(x, y);
            b.covered(x, y);
            for record in 0..16 {
                assert_eq!(
                    a.record(x, y, record),
                    b.record(x, y, record),
                    "same sharp/incident/albedo/normal across profile distances"
                );
            }
            for record in 20..34 {
                assert_eq!(
                    a.record(x, y, record),
                    b.record(x, y, record),
                    "same actual geometry/header/camera"
                );
            }
            assert_eq!(a.value(x, y, 7), 1.0, "mask1 and full MSAA coverage");
        }
    }
}

fn subpixel(frame: &Frame) {
    let radius = burley_radius(DIFFUSION_PROFILE_ENERGY, 0.000001);
    assert!(f64::from(radius) < 1e-3 * 2.0 / f64::from(frame.size));
    for y in 4..28 {
        for x in 2..30 {
            for c in 0..3 {
                let rgba = |start| -> [f64; 4] {
                    std::array::from_fn(|lane| frame.value(x, y, start + lane))
                };
                assert!(
                    (frame.identity_interval(x, y, c)[0]..=frame.identity_interval(x, y, c)[1])
                        .contains(&frame.value(x, y, 16 + c)),
                    "subpixel centre x={x} y={y} channel={c}: sharp={:?}, irradiance={:?}, albedo={:?}, published={:?}, expected={}, residual={}, bound={}, depth={}, model={:?}",
                    rgba(0),
                    rgba(4),
                    rgba(8),
                    rgba(16),
                    frame.expected(x, y, c),
                    frame.residual(x, y, c),
                    frame.bound(x, y, c),
                    frame.value(x, y, 20),
                    frame.record(x, y, 21)
                );
            }
        }
    }
}

fn uniform(frame: &Frame) {
    let mut residual = [0.0; 3];
    let mut budget = [0.0; 3];
    for y in 4..28 {
        for x in 2..30 {
            frame.covered(x, y);
            assert_eq!(frame.value(x, y, 7), 1.0);
            for record in 4..8 {
                assert_eq!(
                    frame.record(x, y, record),
                    frame.record(16, 16, record),
                    "measured uniform incident irradiance and coverage"
                );
            }
            for record in 12..16 {
                assert_eq!(
                    frame.record(x, y, record),
                    frame.record(16, 16, record),
                    "measured uniform normal"
                );
            }
            assert_eq!(frame.record(x, y, 20), frame.record(16, 16, 20));
            assert_eq!(frame.header(x, y), frame.header(16, 16));
            for c in 0..3 {
                let difference = frame.residual(x, y, c);
                let error = frame.bound(x, y, c);
                assert!(
                    frame.preserves(x, y, c),
                    "constant solution must preserve irradiance: {difference} > {error}"
                );
                residual[c] += difference;
                budget[c] += error;
            }
        }
    }
    for c in 0..3 {
        assert!(residual[c].abs() <= budget[c]);
    }
    eprintln!("SSS uniform gain/loss residual={residual:?} storage/arithmetic={budget:?}");
}

fn edge(frame: &Frame, kind: Kind) {
    let mut witnesses = 0;
    let mut masked = 0;
    if kind == Kind::ProfileEdge {
        assert_ne!(
            frame.header(8, 16) >> 4,
            frame.header(24, 16) >> 4,
            "actual distinct profiles"
        );
    }
    if kind == Kind::DepthEdge {
        assert!(
            (frame.value(8, 16, 24) - frame.value(24, 16, 24)).abs() >= 0.5,
            "actual depth discontinuity"
        );
    }
    for y in 8..24 {
        for x in 2..30 {
            if (15..=16).contains(&x) {
                continue;
            }
            frame.covered(x, y);
            if frame.value(x, y, 7) == 0.0 {
                masked += 1;
                for c in 0..4 {
                    assert_eq!(
                        frame.record(x, y, c),
                        frame.record(x, y, 16 + c),
                        "mask0 sharp source stays exact"
                    );
                }
            } else {
                assert_eq!(frame.value(x, y, 7), 1.0);
                for c in 0..3 {
                    assert!(
                        frame.preserves(x, y, c),
                        "{kind:?} must not transfer incident light across its boundary"
                    );
                }
            }
            witnesses += 1;
        }
    }
    assert!(witnesses >= 300);
    if kind == Kind::MaskEdge {
        assert!(masked >= 100);
    }
    eprintln!("SSS {kind:?} measured edge witnesses={witnesses}, mask0={masked}");
}

fn albedo(reference: &Frame, checker: &Frame) {
    let mut min = f64::INFINITY;
    let mut max: f64 = 0.0;
    for y in 8..24 {
        for x in 2..30 {
            checker.covered(x, y);
            for record in 4..8 {
                assert_eq!(
                    reference.record(x, y, record),
                    checker.record(x, y, record),
                    "incident irradiance independent of destination albedo"
                );
            }
            for c in 0..3 {
                let a = checker.value(x, y, 8 + c);
                min = min.min(a);
                max = max.max(a);
                let error = reference.bound(x, y, c) / reference.value(x, y, 8 + c)
                    + checker.bound(x, y, c) / a;
                assert!(
                    (reference.diffuse(x, y, c) - checker.diffuse(x, y, c)).abs() <= error,
                    "gather incident irradiance before applying destination checker albedo"
                );
            }
        }
    }
    assert!(max - min > 0.1, "actual albedo checker has contrast");
    eprintln!("SSS albedo control captured range={min}..{max}");
}

fn spread(frame: &Frame, distance: f32, channel: usize) -> (f64, f64, bool) {
    let fraction = [1.0, 0.4, 0.15][channel];
    let radius = f64::from(burley_radius(DIFFUSION_PROFILE_ENERGY, distance * fraction));
    let mut boundary = 0;
    let mut contrast = 0.0;
    for x in 4..27 {
        let step = frame.value(x + 1, 16, 4 + channel) - frame.value(x, 16, 4 + channel);
        if step.abs() > contrast {
            contrast = step.abs();
            boundary = x;
        }
    }
    assert!((12..20).contains(&boundary), "actual normal-step boundary");
    assert!(
        frame.value(boundary, 16, 4 + channel) > 0.01
            && contrast > 64.0 * half_bound(frame.value(boundary, 16, 4 + channel)),
        "lit channel-specific normal-induced irradiance contrast"
    );
    let direction = (frame.value(boundary + 1, 16, 4 + channel)
        - frame.value(boundary, 16, 4 + channel))
    .signum();
    let origin = (frame.value(boundary, 16, 22) + frame.value(boundary + 1, 16, 22)) * 0.5;
    let h = (frame.value(boundary + 1, 16, 22) - frame.value(boundary, 16, 22)).abs();
    assert!(
        (h - 2.0 / f64::from(SIZE)).abs() < 1e-5,
        "actual projected metres per texel"
    );
    let mut signed = [0.0; 2];
    let mut bound = [0.0; 2];
    let mut far = 0;
    let mut near = 0;
    for y in 8..24 {
        for x in 0..32 {
            frame.covered(x, y);
            let metres = (frame.value(x, y, 22) - origin).abs();
            let change = frame.residual(x, y, channel);
            let error = frame.bound(x, y, channel);
            if metres > radius + 0.75 * h {
                assert!(
                    frame.preserves(x, y, channel),
                    "channel{channel} physical support exceeded: metres={metres}, radius={radius}, change={change}, bound={error}"
                );
                far += 1;
            } else {
                let side = usize::from(x > boundary);
                signed[side] += change * if side == 0 { direction } else { -direction };
                bound[side] += error;
                near += 1;
            }
        }
    }
    assert!(
        far >= 64 && near >= 32,
        "measured channel-specific near/far domains"
    );
    let positive = signed[0] > bound[0] && signed[1] > bound[1];
    eprintln!(
        "SSS channel{channel} distance={distance}m radius={radius}m h={h}m contrast={contrast} signed={signed:?}, storage/arithmetic={bound:?}, near={near}, far={far}, positive={positive}"
    );
    (signed.iter().sum(), bound.iter().sum(), positive)
}

pub fn qualify(gpu: &GpuDevice) {
    let shaders = super::physical::library(gpu);
    let probe = Probe::new(gpu);
    for samples in [1, 4] {
        let render = |distance, kind| scene::render(gpu, &shaders, &probe, samples, distance, kind);
        let narrow = render(0.000001, Kind::Step);
        let medium = render(0.025, Kind::Step);
        let wide = render(0.05, Kind::Step);
        let flat = render(0.05, Kind::Uniform);
        let mask = render(0.05, Kind::MaskEdge);
        let profile = render(0.05, Kind::ProfileEdge);
        let depth = render(0.05, Kind::DepthEdge);
        let checker = render(0.05, Kind::Checker);
        eprintln!("SSS physical reached8 real scene frames at{samples}x before feature assertions");
        eprintln!(
            "SSS physical captured per-channel Imax={:?}",
            [
                narrow.irradiance_max,
                medium.irradiance_max,
                wide.irradiance_max,
                flat.irradiance_max,
                mask.irradiance_max,
                profile.irradiance_max,
                depth.irradiance_max,
                checker.irradiance_max
            ]
        );
        unchanged_inputs(&narrow, &medium);
        unchanged_inputs(&narrow, &wide);
        subpixel(&narrow);
        uniform(&flat);
        edge(&mask, Kind::MaskEdge);
        edge(&profile, Kind::ProfileEdge);
        edge(&depth, Kind::DepthEdge);
        albedo(&wide, &checker);
        let mut failures = Vec::new();
        for channel in 0..3 {
            let (small, small_error, small_positive) = spread(&medium, 0.025, channel);
            let (large, large_error, large_positive) = spread(&wide, 0.05, channel);
            if !small_positive || !large_positive {
                failures.push(format!(
                    "channel{channel} lacks signed medium/wide transfer"
                ));
            }
            if large <= small + small_error + large_error {
                failures.push(format!("channel{channel} physical distance does not increase spatial transfer beyond storage error"));
            }
        }
        eprintln!("SSS physical{samples}x RGB results: {failures:?}");
        assert!(
            failures.is_empty(),
            "physical per-channel diffusion is missing or incorrect"
        );
    }
}

#[test]
fn physical_records_follow_the_captured_image_extent() {
    let mut frame = Frame {
        size: 120,
        bytes: vec![0; 4080 * 120 * 4],
        irradiance_max: [0.0; 3],
    };
    // Locations in the actual 4080-wide byte image, independently of Frame's decoder.
    for (image_x, image_y, source_x, source_y, record, value) in [
        (33, 0, 0, 0, 33, 120.0_f32),
        (4046, 1, 119, 1, 0, 0.5),
        (4079, 119, 119, 119, 33, 123.5),
    ] {
        let offset = (image_y * 4080 + image_x) * 4;
        frame.bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        assert_eq!(frame.value(source_x, source_y, record), f64::from(value));
    }
    assert_eq!(frame.value(0, 1, 0), 0.0);
}
