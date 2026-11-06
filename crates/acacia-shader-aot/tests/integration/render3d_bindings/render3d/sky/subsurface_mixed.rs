//! Ordinary extension data must retain legacy MSAA semantics in an SSS output.
pub(super) mod probe;
mod scene;

use acacia_gpu::GpuDevice;
use half::f16;

pub(crate) use probe::SHADERS;
use probe::{Probe, RECORDS, SIZE};

#[derive(Clone, Copy, Debug)]
enum Ordinary {
    Hair,
    Coat,
    Sheen,
}
impl Ordinary {
    fn header(self) -> u8 {
        match self {
            Self::Hair => 1,
            Self::Coat => 4,
            Self::Sheen => 8,
        }
    }
    fn t(self) -> f32 {
        match self {
            Self::Hair | Self::Coat => 0.25,
            Self::Sheen => 0.5,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Row {
    ordinary: Ordinary,
    eye: bool,
    linked_near: bool,
    clear: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Sample {
    model: [u8; 4],
    t: u16,
    depth: u32,
    covered: bool,
}
impl Sample {
    fn ordinary(self, kind: Ordinary) -> bool {
        self.covered && self.model[0] & 15 == kind.header()
    }
}

#[derive(Debug)]
struct Pixel {
    samples: [Sample; 4],
    model: [u8; 4],
    t: u16,
}
impl Pixel {
    fn nearest(&self) -> Sample {
        let mut nearest = self.samples[0];
        for &sample in &self.samples[1..] {
            if f32::from_bits(sample.depth) < f32::from_bits(nearest.depth) {
                nearest = sample;
            }
        }
        nearest
    }
    fn legacy_t(&self, kind: Ordinary) -> u16 {
        let total = self
            .samples
            .iter()
            .map(|sample| {
                if !sample.covered || sample.ordinary(kind) {
                    f16::from_bits(sample.t).to_f32()
                } else {
                    // Linked Standard/Eye used noT before the payload existed.
                    0.0
                }
            })
            .fold(0.0, |sum, t| sum + t);
        f16::from_f32(total / 4.0).to_bits()
    }
}

struct Frame {
    rgb: Vec<[u8; 4]>,
    pixels: Vec<Pixel>,
}
impl Frame {
    fn decode(rgb: Vec<u8>, records: Vec<u8>) -> Self {
        assert_eq!(rgb.len(), (SIZE * SIZE * 4) as usize);
        assert_eq!(records.len(), (SIZE * SIZE * RECORDS * 4) as usize);
        let pixels = records
            .as_chunks::<{ (RECORDS * 4) as usize }>()
            .0
            .iter()
            .map(|bytes| {
                let records = bytes.as_chunks::<4>().0;
                Pixel {
                    samples: std::array::from_fn(|sample| Sample {
                        model: records[sample],
                        t: u16::from_le_bytes(records[sample + 4][..2].try_into().unwrap()),
                        depth: u32::from_le_bytes(records[sample + 8]),
                        covered: records[sample + 4][2] != 0,
                    }),
                    model: records[12],
                    t: u16::from_le_bytes(records[13][..2].try_into().unwrap()),
                }
            })
            .collect();
        Self {
            rgb: rgb.as_chunks::<4>().0.to_vec(),
            pixels,
        }
    }
}

#[derive(Default, Debug)]
struct Evidence {
    mixed: usize,
    ordinary: usize,
    linked: usize,
    linked_samples: usize,
    lit_ordinary: usize,
    ordinary_linked: usize,
    linked_ordinary: usize,
    metadata_errors: usize,
    rgb_errors: usize,
}

fn inspect(row: Row, frames: &[Frame; 3]) -> Evidence {
    let mut evidence = Evidence::default();
    let mut first = None;
    for (index, baseline) in frames[0].pixels.iter().enumerate() {
        let nearest = baseline.nearest();
        assert_eq!(
            baseline.model, nearest.model,
            "legacy nearest-model setup pixel{index}"
        );
        assert_eq!(
            baseline.t,
            baseline.legacy_t(row.ordinary),
            "legacy averaged-T setup pixel{index}"
        );
        for (state, frame) in frames.iter().enumerate() {
            let pixel = &frame.pixels[index];
            let selected = pixel.nearest();
            assert_eq!(
                pixel.model, selected.model,
                "full nearest-model setup row{row:?} state{state} pixel{index}"
            );
            for (sample, control) in pixel.samples.iter().zip(&baseline.samples) {
                assert_eq!(
                    (sample.depth, sample.covered),
                    (control.depth, control.covered),
                    "geometry setup row{row:?} state{state} pixel{index}"
                );
                assert_eq!(
                    [
                        sample.model[0] & 15,
                        sample.model[1],
                        sample.model[2],
                        sample.model[3]
                    ],
                    [
                        control.model[0] & 15,
                        control.model[1],
                        control.model[2],
                        control.model[3]
                    ],
                    "model layout setup"
                );
                if !sample.covered {
                    assert_eq!(sample.t, 0x3c00, "canonical legacy emissive clear is1");
                    assert_eq!(sample, control, "raw clear records must match all controls");
                } else if sample.ordinary(row.ordinary) {
                    assert_eq!(
                        sample.t,
                        f16::from_f32(row.ordinary.t()).to_bits(),
                        "authored ordinary-T setup"
                    );
                } else if sample.covered {
                    let profile = sample.model[0] >> 4;
                    if state == 0 {
                        assert_eq!(profile, 0, "legacy control must declare no linked profile");
                    }
                    if state == 2 {
                        assert_ne!(profile, 0, "active feature needs an eligible linked sample");
                        evidence.linked_samples += 1;
                    }
                    assert_eq!(
                        sample.model[0] & 15,
                        if row.eye { 2 } else { 0 },
                        "linked model setup"
                    );
                    // Independent authored mask0.5/thickness1 mapping:128*128+127 +1024.
                    assert_eq!(
                        sample.t,
                        if sample.model[0] >> 4 != 0 { 0x447f } else { 0 },
                        "authored linked payload setup"
                    );
                }
            }
            if state == 0 {
                continue;
            }
            let mixed = baseline
                .samples
                .iter()
                .any(|sample| sample.ordinary(row.ordinary))
                && baseline
                    .samples
                    .iter()
                    .any(|sample| !sample.ordinary(row.ordinary));
            if !mixed {
                continue;
            }
            evidence.mixed += 1;
            let bad = if selected.ordinary(row.ordinary) {
                evidence.ordinary += 1;
                let expected = pixel.legacy_t(row.ordinary);
                let rgb_bad = frame.rgb[index][..3] != frames[0].rgb[index][..3];
                evidence.rgb_errors += usize::from(rgb_bad);
                evidence.lit_ordinary +=
                    usize::from(frames[0].rgb[index][..3].iter().any(|&channel| channel > 5));
                pixel.t != expected
            } else if selected.covered && selected.model[0] >> 4 != 0 {
                evidence.linked += 1;
                pixel.t != selected.t
            } else {
                false
            };
            evidence.metadata_errors += usize::from(bad);
            if (bad || frame.rgb[index][..3] != frames[0].rgb[index][..3]) && first.is_none() {
                first = Some(format!(
                    "pixel{index} state{state} samples={:?} resolved={:#06x} legacy={:#06x} RGB={:?}/control{:?}",
                    pixel.samples,
                    pixel.t,
                    pixel.legacy_t(row.ordinary),
                    frame.rgb[index],
                    frames[0].rgb[index]
                ));
            }
        }
        if !row.clear {
            if nearest.ordinary(row.ordinary)
                && baseline
                    .samples
                    .iter()
                    .any(|sample| sample.covered && !sample.ordinary(row.ordinary))
            {
                evidence.ordinary_linked += 1;
            }
            if nearest.covered
                && !nearest.ordinary(row.ordinary)
                && baseline
                    .samples
                    .iter()
                    .any(|sample| sample.ordinary(row.ordinary))
            {
                evidence.linked_ordinary += 1;
            }
        }
    }
    eprintln!("mixed-T {row:?}: {evidence:?}; first={first:?}");
    assert!(evidence.mixed > 0, "mixed coverage setup row{row:?}");
    assert!(
        evidence.linked_samples > 0,
        "linked surface must have covered samples row{row:?}"
    );
    assert!(
        evidence.lit_ordinary > 0,
        "ordinary mixed witnesses must include lit geometry row{row:?}"
    );
    if !row.clear {
        assert!(
            if row.linked_near {
                evidence.linked_ordinary > 0
            } else {
                evidence.ordinary_linked > 0
            },
            "covered ordinary/linked boundary setup row{row:?}"
        );
    }
    if row.linked_near {
        assert!(
            evidence.ordinary_linked > 0,
            "explicit ordinary foreground patch needs ordinary-nearest/linked-covered samples row{row:?}"
        );
        assert!(
            evidence.linked > 0,
            "linked-nearest packed witness setup row{row:?}"
        );
    } else {
        assert!(
            evidence.ordinary > 0,
            "ordinary-nearest witness setup row{row:?}"
        );
    }
    evidence
}

pub fn qualify(gpu: &GpuDevice) {
    let shaders = super::physical::library(gpu);
    let probe = Probe::new(gpu);
    let mut failures = Vec::new();
    let mut reached = 0;
    for ordinary in [Ordinary::Hair, Ordinary::Coat, Ordinary::Sheen] {
        for (clear, eye, linked_near) in [
            (true, false, false),
            (false, false, false),
            (false, false, true),
            (false, true, false),
            (false, true, true),
        ] {
            let row = Row {
                ordinary,
                eye,
                linked_near,
                clear,
            };
            let frames = std::array::from_fn(|state| {
                scene::render(gpu, &shaders, &probe, row, state as u32)
            });
            let evidence = inspect(row, &frames);
            reached += 1;
            if evidence.metadata_errors > 0 || evidence.rgb_errors > 0 {
                failures.push((row, evidence));
            }
        }
    }
    eprintln!("mixed-T reached{reached}/15 rows,45 actual4x scene frames; failures={failures:?}");
    assert_eq!(reached, 15);
    assert!(
        failures.is_empty(),
        "SSS output must preserve ordinary legacy average/RGB and exact linked-nearest payload: {failures:?}"
    );
}
