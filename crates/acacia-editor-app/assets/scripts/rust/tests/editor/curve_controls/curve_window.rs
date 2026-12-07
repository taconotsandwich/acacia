use acacia_curve::{Curve, CurveInterpolation, CurveKey};
use acacia_editor_rs::{
    CurveAxis, CurveDomain, CurveEdit, CurveEditor, CurvePoint, CurveSurface, EditorContext,
    EditorGui, EditorWindow, WindowHandle, bind_curve, editor_window, json,
    ui::{UiEventId, UiEventPhase},
};
use std::{path::PathBuf, time::Duration};

const DOCUMENT: &str = "assets/editor/curve.txt";
const SAMPLES: &str = "assets/editor/curve.samples.txt";
const SEED: &str = "Linear\n0 0\n2 0.25\n4 0\n";
const COLUMNS: usize = 200;

type Point = CurvePoint<CurveInterpolation>;

/// Four seconds of a value from -1 to 1, as the animation runtime evaluates it.
struct Track;

fn runtime(mode: CurveInterpolation, keys: impl Iterator<Item = (f64, f64)>) -> Curve<f32> {
    let keyframes = keys
        .map(|(x, y)| CurveKey::new(x as f32, y as f32))
        .collect();
    Curve::new(keyframes, mode)
}

impl CurveDomain for Track {
    type Interpolation = CurveInterpolation;

    fn x_axis(&self) -> CurveAxis {
        CurveAxis::new([0.0, 4.0], "s").with_snap(0.25)
    }

    fn y_axis(&self) -> CurveAxis {
        CurveAxis::new([-1.0, 1.0], "").with_snap(0.1)
    }

    fn interpolations(&self) -> &[CurveInterpolation] {
        &[
            CurveInterpolation::Linear,
            CurveInterpolation::Step,
            CurveInterpolation::CubicSpline,
        ]
    }

    fn sample(&self, points: &[Point], x: f64) -> f64 {
        let keys = points.iter().map(|point| (point.x, point.y));
        f64::from(runtime(points[0].interpolation, keys).sample(x as f32))
    }

    /// The runtime holds one interpolation for the whole curve.
    fn set_interpolation(&self, points: &mut [Point], _: usize, mode: CurveInterpolation) {
        points
            .iter_mut()
            .for_each(|point| point.interpolation = mode);
    }
}

fn project_file(path: &str) -> Result<PathBuf, String> {
    Ok(EditorContext::current()?
        .project_root()
        .ok_or("The window needs a project")?
        .join(path))
}

fn parse(text: &str) -> Result<Vec<Point>, String> {
    let mut lines = text.lines();
    let mode = match lines.next() {
        Some("Linear") => CurveInterpolation::Linear,
        Some("Step") => CurveInterpolation::Step,
        Some("CubicSpline") => CurveInterpolation::CubicSpline,
        Some("CubicHermite") => CurveInterpolation::CubicHermite,
        other => return Err(format!("Unknown curve mode {other:?}")),
    };
    lines
        .map(|line| {
            let (x, y) = line
                .split_once(' ')
                .ok_or("A curve key needs two numbers")?;
            let number = |word: &str| word.parse::<f64>().map_err(|error| error.to_string());
            Ok(CurvePoint::new(number(x)?, number(y)?, mode))
        })
        .collect()
}

fn format(points: &[Point]) -> String {
    let mode = match points[0].interpolation {
        CurveInterpolation::Linear => "Linear",
        CurveInterpolation::Step => "Step",
        CurveInterpolation::CubicSpline => "CubicSpline",
        CurveInterpolation::CubicHermite => "CubicHermite",
    };
    let mut text = format!("{mode}\n");
    for point in points {
        text += &format!("{} {}\n", point.x, point.y);
    }
    text
}

fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let word = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        for at in 0..4 {
            if at <= chunk.len() {
                text.push(char::from(ALPHABET[(word >> (18 - at * 6)) as usize & 63]));
            } else {
                text.push('=');
            }
        }
    }
    text
}

#[derive(Default)]
struct CurveWindow {
    gui: Option<EditorGui<Self>>,
    curve: Option<CurveEditor<Track>>,
    loaded: String,
}

fn curve(window: &mut CurveWindow) -> &mut CurveEditor<Track> {
    window
        .curve
        .as_mut()
        .expect("the control exists once the GUI does")
}

fn commit(window: &mut CurveWindow, edit: &CurveEdit<CurveInterpolation>) -> Result<(), String> {
    let text = format(&edit.points);
    EditorContext::current()?.invoke(
        "Acacia.Editor.Assets.EditorAssets.WriteBytes",
        json!({
            "path": DOCUMENT,
            "bytes": base64(text.as_bytes()),
            "undoLabel": edit.kind.label(),
        }),
    )?;
    window.loaded = text;
    Ok(())
}

fn longhand(name: &str) -> Result<acacia_editor_rs::ui::UiPropertyId, String> {
    acacia_ui_style::longhand_id(name).ok_or_else(|| format!("{name} is not a longhand"))
}

fn interpolation(
    window: &mut CurveWindow,
    gui: &EditorGui<CurveWindow>,
    what: (UiEventId, UiEventPhase),
    mode: CurveInterpolation,
) -> Result<(), String> {
    if what != (UiEventId::Click, UiEventPhase::End) {
        return Ok(());
    }
    if let Some(edit) = curve(window).set_interpolation(mode)? {
        commit(window, &edit)?;
    }
    let presentation = gui.presentation()?.ok_or("The editor UI canvas is not mounted")?;
    curve(window).present(&presentation)
}

#[editor_window(
    id = "fixture.curve",
    title = "Curve",
    category = "Tools",
    dock = "Right",
    instances = "Multiple"
)]
impl EditorWindow for CurveWindow {
    fn on_enable(&mut self, window: &WindowHandle) -> Result<(), String> {
        window
            .properties_mut()?
            .set_update_interval(Duration::from_millis(10))
    }

    fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), String> {
        gui.load("assets/editor/Curve.html")?;
        let path = project_file(DOCUMENT)?;
        if !path.exists() {
            std::fs::write(&path, SEED).map_err(|error| error.to_string())?;
        }
        self.loaded = std::fs::read_to_string(&path).map_err(|error| error.to_string())?;
        let surface = CurveSurface {
            id: "curve".into(),
            size: [400.0, 200.0],
            capacity: 6,
            handle: 10.0,
            left: longhand("left")?,
            top: longhand("top")?,
        };
        self.curve = Some(CurveEditor::new(
            surface.clone(),
            Track,
            parse(&self.loaded)?,
        )?);
        bind_curve(gui, &surface, curve, |window, _, edit| commit(window, edit))?;
        gui.on_action("curve-step", |window, gui, action| {
            interpolation(window, gui, action.event.what(), CurveInterpolation::Step)
        })?;
        gui.on_action("curve-cubic", |window, gui, action| {
            interpolation(
                window,
                gui,
                action.event.what(),
                CurveInterpolation::CubicSpline,
            )
        })?;
        // The runtime's curve, rebuilt from nothing but the written document.
        gui.on_action("curve-probe", |_, _, action| {
            if action.event.what() != (UiEventId::Click, UiEventPhase::End) {
                return Ok(());
            }
            let text = std::fs::read_to_string(project_file(DOCUMENT)?)
                .map_err(|error| error.to_string())?;
            let points = parse(&text)?;
            let keys = points.iter().map(|point| (point.x, point.y));
            let curve = runtime(points[0].interpolation, keys);
            let samples: String = (0..=COLUMNS)
                .map(|column| {
                    let x = 4.0 * column as f64 / COLUMNS as f64;
                    format!("{}\n", curve.sample(x as f32))
                })
                .collect();
            std::fs::write(project_file(SAMPLES)?, samples).map_err(|error| error.to_string())
        })?;
        self.gui = Some(gui.clone());
        Ok(())
    }

    fn on_update(&mut self, _: &WindowHandle) -> Result<(), String> {
        let Some(gui) = self.gui.clone() else {
            return Ok(());
        };
        let Some(ui) = gui.presentation()? else {
            return Ok(());
        };
        let text =
            std::fs::read_to_string(project_file(DOCUMENT)?).map_err(|error| error.to_string())?;
        if text != self.loaded {
            curve(self).set_points(parse(&text)?)?;
            self.loaded = text;
        }
        curve(self).present(&ui)
    }
}
