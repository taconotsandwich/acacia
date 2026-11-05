//! The light clusters list a light wherever it may light something and
//! leave it out where it cannot: rect and disc lights within their range
//! and in front of their face, and point lights behind the camera that
//! light what it sees.

use acacia_light3d::PointLight3D;
use glam::{Quat, Vec3};

use super::lamps::{FINISHES, lamps, placed, turned_away};
use super::probe::{ClusterGrid, Frame};
use super::scene::{Config, LitScene, configs, eye, shader_library, view_ray, wall_point};

/// How far inside a light's reach, as a fraction of its range, a point
/// must lie for the clusters to have to list the light, and how far
/// outside a cluster must lie for them to have to leave it out.
const SLACK: f32 = 1e-3;

/// Where a light may light something: within `range` of `centre`, and for
/// an area light only in front of the face it turns along `facing`.
struct Reach {
    name: &'static str,
    centre: Vec3,
    range: f32,
    facing: Option<Vec3>,
}

impl Reach {
    /// Whether the light surely reaches `point`.
    fn reaches(&self, point: Vec3) -> bool {
        let front = self
            .facing
            .is_none_or(|facing| (point - self.centre).dot(facing) > SLACK);
        front && point.distance(self.centre) < self.range * (1.0 - SLACK)
    }

    /// Whether the light surely reaches nothing in `cluster`: the cluster
    /// lies behind the light's face, or farther from the camera or nearer
    /// to it than the light's range takes it.
    fn misses(&self, cluster: &Cluster) -> bool {
        let behind = self.facing.is_some_and(|facing| {
            cluster
                .corners
                .iter()
                .all(|corner| (*corner - self.centre).dot(facing) < -SLACK)
        });
        let depth = eye().z - self.centre.z;
        let gap = (cluster.depths[0] - depth).max(depth - cluster.depths[1]);
        behind || gap > self.range * (1.0 + SLACK)
    }
}

/// One cluster of the grid, in world space: its corners, points spread
/// through it, and the depths in front of the camera it spans.
struct Cluster {
    tile: [u32; 2],
    slice: u32,
    corners: Vec<Vec3>,
    points: Vec<Vec3>,
    depths: [f32; 2],
}

/// Every cluster of `grid` over a `width` x `height` `hdr`.
fn clusters(grid: &ClusterGrid, width: u32, height: u32) -> Vec<Cluster> {
    const STEPS: u32 = 4;
    let fractions = (0..=STEPS)
        .map(|i| i as f32 / STEPS as f32)
        .collect::<Vec<_>>();
    let tile = grid.tile_size as f32;
    let span = (grid.far - grid.near) / grid.slices as f32;
    let mut clusters = Vec::new();
    for slice in 0..grid.slices {
        let depths = [
            grid.near + span * slice as f32,
            grid.near + span * (slice + 1) as f32,
        ];
        for y in 0..grid.tiles[1] {
            for x in 0..grid.tiles[0] {
                let point = |u: f32, v: f32, w: f32| {
                    let (origin, step) =
                        view_ray((x as f32 + u) * tile, (y as f32 + v) * tile, width, height);
                    origin + step * (depths[0] + (depths[1] - depths[0]) * w)
                };
                let mut corners = Vec::new();
                for w in [0.0, 1.0] {
                    for v in [0.0, 1.0] {
                        for u in [0.0, 1.0] {
                            corners.push(point(u, v, w));
                        }
                    }
                }
                let mut points = Vec::new();
                for &w in &fractions {
                    for &v in &fractions {
                        for &u in &fractions {
                            points.push(point(u, v, w));
                        }
                    }
                }
                clusters.push(Cluster {
                    tile: [x, y],
                    slice,
                    corners,
                    points,
                    depths,
                });
            }
        }
    }
    clusters
}

/// Checks the clusters `frame` built for the one light in its scene list
/// it wherever it surely lights something and nowhere it surely cannot,
/// and returns how many list it.
fn check(frame: &Frame, reach: &Reach, config: Config, failures: &mut Vec<String>) -> u32 {
    let grid = frame.clusters.as_ref().expect("a clustered frame");
    assert_eq!(
        grid.viewport,
        [frame.width, frame.height],
        "{config}: the clusters tile hdr"
    );
    assert_eq!(
        grid.tiles,
        [
            frame.width.div_ceil(grid.tile_size),
            frame.height.div_ceil(grid.tile_size)
        ],
        "{config}: the tiles cover hdr"
    );
    let mut listed = 0;
    for cluster in clusters(grid, frame.width, frame.height) {
        let [x, y] = cluster.tile;
        let count = grid.count(x, y, cluster.slice);
        let at = format!(
            "{}, {config}, tile ({x}, {y}) slice {} ({:.2} m to {:.2} m)",
            reach.name, cluster.slice, cluster.depths[0], cluster.depths[1]
        );
        if count > 1 {
            failures.push(format!("{at}: lists {count} lights of one"));
        }
        let reached = cluster.points.iter().any(|point| reach.reaches(*point));
        if reached && count == 0 {
            failures.push(format!("{at}: leaves out a light that reaches it"));
        }
        if reach.misses(&cluster) && count != 0 {
            failures.push(format!("{at}: lists a light that cannot reach it"));
        }
        listed += count;
    }
    listed
}

#[test]
fn light_clusters_list_area_lights_where_they_reach() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let shaders = shader_library(&gpu);
    let lamps = lamps();
    let away = turned_away();
    let mut failures = Vec::new();
    for config in configs() {
        let mut scene = LitScene::new(&gpu, &shaders, config);
        scene.paint(FINISHES[0].material());
        for lamp in lamps.iter().chain([&away]) {
            let light = lamp.spawn(&mut scene);
            let frame = scene.render();
            scene.despawn(light);
            let reach = Reach {
                name: lamp.name,
                centre: lamp.transform.position,
                range: lamp.range(),
                facing: Some(lamp.facing()),
            };
            let listed = check(&frame, &reach, config, &mut failures);
            if listed == 0 {
                failures.push(format!("{}, {config}: no cluster lists it", lamp.name));
            }
        }
    }
    let shown = failures.len().min(24);
    assert!(
        failures.is_empty(),
        "{} failures, the first {shown}:\n{}",
        failures.len(),
        failures[..shown].join("\n")
    );
}

/// A point light a metre behind the camera and half a metre above it.
fn behind_the_camera() -> (PointLight3D, Reach) {
    let light = PointLight3D {
        intensity: 300.0,
        range: 10.0,
        casts_shadows: false,
        ..Default::default()
    };
    let reach = Reach {
        name: "point light behind the camera",
        centre: Vec3::new(0.0, 0.5, 4.0),
        range: light.range,
        facing: None,
    };
    (light, reach)
}

/// The light `lit` shows that `unlit` does not at pixel (`x`, `y`), in
/// nits.
fn added(lit: &Frame, unlit: &Frame, x: u32, y: u32) -> Vec3 {
    (lit.pixel(x, y) - unlit.pixel(x, y)) / lit.pre_exposure
}

#[test]
fn light_clusters_list_point_lights_behind_the_camera() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let shaders = shader_library(&gpu);
    let (light, reach) = behind_the_camera();
    let transform = placed(reach.centre, Quat::IDENTITY);
    let mut failures = Vec::new();
    for config in configs() {
        // What the light adds to the wall with and without the clusters.
        let added_by = [true, false].map(|clustered| {
            let mut scene = LitScene::new(
                &gpu,
                &shaders,
                Config {
                    clustered,
                    ..config
                },
            );
            scene.paint(FINISHES[0].material());
            let unlit = scene.render();
            let entity = scene.spawn(light.clone(), transform);
            let lit = scene.render();
            scene.despawn(entity);
            (lit, unlit)
        });
        let [(clustered, clustered_unlit), (everywhere, everywhere_unlit)] = &added_by;
        check(clustered, &reach, config, &mut failures);
        let (width, height) = (clustered.width, clustered.height);
        let centre = added(clustered, clustered_unlit, width / 2, height / 2);
        // 300 lm from 4 m lights the wall's middle with about 1.5 lux.
        if centre.max_element() < 0.1 {
            failures.push(format!(
                "{config}: the wall's middle gets {centre} nits through the clusters"
            ));
        }
        for y in 0..height {
            for x in 0..width {
                let got = added(clustered, clustered_unlit, x, y);
                let want = added(everywhere, everywhere_unlit, x, y);
                let error = (got - want).abs().max_element();
                if error > 1e-3 * want.max_element() + 1e-3 && failures.len() < 24 {
                    failures.push(format!(
                        "{config}, pixel ({x}, {y}) at {}: got {got} nits through the \
                         clusters, {want} without",
                        wall_point(x, y, width, height)
                    ));
                }
            }
        }
    }
    let shown = failures.len().min(24);
    assert!(
        failures.is_empty(),
        "{} failures, the first {shown}:\n{}",
        failures.len(),
        failures[..shown].join("\n")
    );
}
