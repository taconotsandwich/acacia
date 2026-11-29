// The 2D renderer's editor registers the 2D view, sprites and picking of the World View.
use acacia_rendering2d_editor as _;
// The UI editor registers the canvas stages, guides and picking of the World View.
use acacia_ui_editor as _;

mod canvas_picking;
mod display_and_camera;
mod import_catalog;
mod pipeline_order;
mod scene_view_2d;
mod stages;
mod ui_selection;

mod app;
