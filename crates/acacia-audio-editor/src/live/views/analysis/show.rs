//! Readings as the document shows them. Each text has a fixed most rows and each
//! graph a fixed most points, whatever the analyzer was asked for.

use std::fmt::Write;

use acacia_audio::{BusMeterSnapshot, LoudnessInspection, SpectrumInspection};

/// The most rows of the spectrum's text.
pub const MAX_ROWS: usize = 24;
/// The graph's size in the document's pixels, as `live/analysis.html` lays it out.
pub const GRAPH_SIZE: [f32; 2] = [480.0, 160.0];
/// The most points of the graph's line.
pub const GRAPH_COLUMNS: usize = 120;
/// The level at the graph's foot.
const FLOOR_DB: f32 = -96.0;
/// The frequency at the graph's left edge, and the first row's lower edge.
const LOWEST_HZ: f32 = 20.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Units {
    #[default]
    Decibels,
    Linear,
}

impl Units {
    pub fn toggled(self) -> Self {
        match self {
            Self::Decibels => Self::Linear,
            Self::Linear => Self::Decibels,
        }
    }

    /// A linear level, in these units.
    pub fn level(self, value: f32) -> String {
        match self {
            Self::Linear => format!("{value:.4}"),
            Self::Decibels if value <= 0.0 => "-inf dB".to_owned(),
            Self::Decibels => format!("{:.1} dB", 20.0 * value.log10()),
        }
    }
}

/// Peak and RMS, per channel of the bus.
pub fn levels_text(meter: &BusMeterSnapshot, units: Units) -> String {
    let channels = (meter.channels as usize).min(meter.peak.len());
    let mut text = String::new();
    for channel in 0..channels {
        let _ = writeln!(
            text,
            "Channel {}: peak {}, RMS {}",
            channel + 1,
            units.level(meter.peak[channel]),
            units.level(meter.rms[channel]),
        );
    }
    text.truncate(text.trim_end().len());
    text
}

/// LUFS and dBTP stay in their own units: they are not linear levels.
pub fn loudness_text(loudness: &LoudnessInspection) -> String {
    let lufs = |value: Option<f32>, unit: &str| {
        value.map_or_else(
            || "not measured".to_owned(),
            |value| format!("{value:.1} {unit}"),
        )
    };
    format!(
        "Momentary {}, loudest {}\nShort term {}, loudest {}\nIntegrated {}\nRange {:.1} LU\nTrue peak {}",
        lufs(loudness.momentary_lufs, "LUFS"),
        lufs(loudness.max_momentary_lufs, "LUFS"),
        lufs(loudness.short_term_lufs, "LUFS"),
        lufs(loudness.max_short_term_lufs, "LUFS"),
        lufs(loudness.integrated_lufs, "LUFS"),
        loudness.loudness_range_lu,
        lufs(loudness.true_peak_dbtp, "dBTP"),
    )
}

/// The middle of a band.
fn band_center(spectrum: &SpectrumInspection, band: usize) -> f32 {
    let [low, high] = spectrum.band_hz(band);
    (low + high) / 2.0
}

/// The strongest band and the window's RMS, over rows of the strongest band in
/// each stretch of a logarithmic scale.
pub fn spectrum_text(spectrum: &SpectrumInspection, units: Units) -> String {
    let mut text = String::new();
    if let Some((band, magnitude)) = spectrum.strongest() {
        let _ = writeln!(
            text,
            "Strongest {:.0} Hz at {}, RMS {}",
            band_center(spectrum, band),
            units.level(magnitude),
            units.level(spectrum.rms),
        );
    }
    for (hz, magnitude) in log_columns(spectrum, MAX_ROWS) {
        let _ = writeln!(text, "{hz:.0} Hz: {}", units.level(magnitude));
    }
    text.truncate(text.trim_end().len());
    text
}

/// The graph's line, left to right. With no reading it lies along the foot.
pub fn graph_path(spectrum: &SpectrumInspection) -> String {
    let [width, height] = GRAPH_SIZE;
    let (low, high) = hz_range(spectrum);
    let span = (high / low).ln();
    let mut path = String::new();
    for (hz, magnitude) in log_columns(spectrum, GRAPH_COLUMNS) {
        let x = width * (hz.max(low) / low).ln() / span;
        let db = if magnitude > 0.0 {
            20.0 * magnitude.log10()
        } else {
            FLOOR_DB
        };
        let y = height * (1.0 - (1.0 - db / FLOOR_DB).clamp(0.0, 1.0));
        let verb = if path.is_empty() { 'M' } else { 'L' };
        let _ = write!(path, "{verb} {x:.1} {y:.1} ");
    }
    if path.is_empty() {
        return format!("M 0 {height:.1} L {width:.1} {height:.1}");
    }
    path.truncate(path.trim_end().len());
    path
}

/// The scale's ends: at least a decade, and never below [`LOWEST_HZ`].
fn hz_range(spectrum: &SpectrumInspection) -> (f32, f32) {
    let top = spectrum
        .bands
        .len()
        .checked_sub(1)
        .map_or(0.0, |last| spectrum.band_hz(last)[1]);
    let first = spectrum
        .bands
        .first()
        .map_or(LOWEST_HZ, |_| spectrum.band_hz(0)[0]);
    let low = first.max(LOWEST_HZ);
    (low, top.max(low * 10.0))
}

/// The bands gathered into at most `columns` even steps of a logarithmic scale,
/// each with the strongest band in it and that band's frequency. A step holding
/// no band is left out.
fn log_columns(spectrum: &SpectrumInspection, columns: usize) -> Vec<(f32, f32)> {
    let (low, high) = hz_range(spectrum);
    let span = (high / low).ln();
    let mut gathered: Vec<Option<(f32, f32)>> = vec![None; columns];
    for (band, magnitude) in spectrum.bands.iter().copied().enumerate() {
        let hz = band_center(spectrum, band);
        let at = ((hz.max(low) / low).ln() / span * columns as f32) as usize;
        let slot = &mut gathered[at.min(columns - 1)];
        if slot.is_none_or(|(_, held)| magnitude > held) {
            *slot = Some((hz, magnitude));
        }
    }
    gathered.into_iter().flatten().collect()
}
