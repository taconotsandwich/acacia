//! Cell coordinates for every tilemap layout, shared by `Tilemap2D`'s
//! projections and `Tilemap3D`'s horizontal plane: a cell's centre in
//! tilemap-local space and the cell that holds a local point, the cells
//! around a cell, and its outline.
//!
//! Local space is +Y up. Square cells put cell `(0, 0)`'s min corner at the
//! origin and grow rows up. Every other layout puts cell `(0, 0)`'s centre at
//! the origin and grows rows down-screen, the way Tiled stores them:
//! isometric diamonds through [`iso_grid_to_local`], and staggered diamonds
//! and hexagons in offset coordinates, where every other row (stagger axis
//! Y) or column (stagger axis X) sits half a cell over.
//!
//! Each layout's cell is a convex polygon, described by its edges as
//! outward normals `n` and offsets `k` (the cell holds `d` from its centre
//! when `n . d <= k` for every edge). The edges run in the order of the
//! side neighbours [`GridKind::neighbors`] lists, so edge `i` faces
//! neighbour `i`.

use glam::{IVec2, Vec2};

mod fields;

/// The axis along which a staggered or hexagonal grid shifts every other
/// line by half a cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TilemapStaggerAxis {
    /// Columns alternate: the columns [`TilemapStaggerIndex`] names sit half
    /// a cell lower than the others. Hexagons are flat-topped.
    X,
    /// Rows alternate: the rows [`TilemapStaggerIndex`] names sit half a cell
    /// right of the others. Hexagons are pointy-topped.
    #[default]
    Y,
}

/// Which lines of a staggered or hexagonal grid sit shifted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TilemapStaggerIndex {
    /// Odd rows or columns shift.
    #[default]
    Odd,
    /// Even rows or columns shift.
    Even,
}

/// How a staggered or hexagonal grid offsets every other line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Stagger {
    pub(crate) axis: TilemapStaggerAxis,
    pub(crate) index: TilemapStaggerIndex,
}

impl Stagger {
    /// Whether line `line` (a row for stagger axis Y, a column for X) sits
    /// shifted.
    pub(crate) fn shifts(self, line: i32) -> bool {
        (line & 1 == 1) != (self.index == TilemapStaggerIndex::Even)
    }

    /// The line of `cell` that alternates.
    pub(crate) fn line(self, cell: IVec2) -> i32 {
        match self.axis {
            TilemapStaggerAxis::X => cell.x,
            TilemapStaggerAxis::Y => cell.y,
        }
    }
}

/// The cell shape and arrangement of a layout. Without `tilemap2d` only
/// `Tilemap3D`'s hexagons build one, so the other kinds go unbuilt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(feature = "tilemap2d"), allow(dead_code))]
pub(crate) enum GridKind {
    /// Axis-aligned rectangles, rows up.
    Square,
    /// Diamonds on the isometric map of the square grid.
    Isometric,
    /// Diamonds in offset coordinates.
    Staggered(Stagger),
    /// Hexagons in offset coordinates.
    Hexagonal(Stagger),
}

/// At most this many cells surround one cell in any layout.
pub(crate) const MAX_NEIGHBORS: usize = 8;

impl GridKind {
    /// The cells around `cell`: first those that share an edge with it, then
    /// those that share only a corner, each group counter-clockwise from the
    /// +X direction in local space. Square, isometric and staggered cells have
    /// four of each; hexagons have six sides and no corner neighbours.
    pub(crate) fn neighbors(self, cell: IVec2) -> ([IVec2; MAX_NEIGHBORS], usize) {
        let at = |dx: i32, dy: i32| cell.wrapping_add(IVec2::new(dx, dy));
        match self {
            GridKind::Square => (
                [
                    at(1, 0),
                    at(0, 1),
                    at(-1, 0),
                    at(0, -1),
                    at(1, 1),
                    at(-1, 1),
                    at(-1, -1),
                    at(1, -1),
                ],
                8,
            ),
            GridKind::Isometric => (
                [
                    at(0, -1),
                    at(-1, 0),
                    at(0, 1),
                    at(1, 0),
                    at(1, -1),
                    at(-1, -1),
                    at(-1, 1),
                    at(1, 1),
                ],
                8,
            ),
            GridKind::Staggered(stagger) => {
                let near = if stagger.shifts(stagger.line(cell)) { 0 } else { -1 };
                let cells = match stagger.axis {
                    TilemapStaggerAxis::Y => [
                        at(near + 1, -1),
                        at(near, -1),
                        at(near, 1),
                        at(near + 1, 1),
                        at(1, 0),
                        at(0, -2),
                        at(-1, 0),
                        at(0, 2),
                    ],
                    TilemapStaggerAxis::X => [
                        at(1, near),
                        at(-1, near),
                        at(-1, near + 1),
                        at(1, near + 1),
                        at(2, 0),
                        at(0, -1),
                        at(-2, 0),
                        at(0, 1),
                    ],
                };
                (cells, 8)
            }
            GridKind::Hexagonal(stagger) => {
                let near = if stagger.shifts(stagger.line(cell)) { 0 } else { -1 };
                let sides = match stagger.axis {
                    TilemapStaggerAxis::Y => [
                        at(1, 0),
                        at(near + 1, -1),
                        at(near, -1),
                        at(-1, 0),
                        at(near, 1),
                        at(near + 1, 1),
                    ],
                    TilemapStaggerAxis::X => [
                        at(1, near),
                        at(0, -1),
                        at(-1, near),
                        at(-1, near + 1),
                        at(0, 1),
                        at(1, near + 1),
                    ],
                };
                let mut cells = [cell; MAX_NEIGHBORS];
                cells[..6].copy_from_slice(&sides);
                (cells, 6)
            }
        }
    }
}

/// The edges of one cell, as `(outward normal, offset)` pairs in side
/// order; only the first `len` are used.
#[derive(Debug, Clone, Copy)]
pub(crate) struct CellEdges {
    pub(crate) edges: [(Vec2, f32); 6],
    pub(crate) len: usize,
}

impl CellEdges {
    pub(crate) fn iter(&self) -> impl Iterator<Item = (Vec2, f32)> + '_ {
        self.edges[..self.len].iter().copied()
    }

    /// How far `offset` from the cell centre lies, as a multiple of the
    /// cell's own size: at most 1 inside the cell, exactly 1 on its outline.
    fn gauge(&self, offset: Vec2) -> f32 {
        self.iter()
            .map(|(normal, k)| normal.dot(offset) / k)
            .fold(f32::NEG_INFINITY, f32::max)
    }
}

/// A layout with its cell size: everything the cell to local maps need.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct GridLayout {
    kind: GridKind,
    size: Vec2,
    /// A hexagon's side along the stagger axis, in `[0, size]` on that
    /// axis; zero for every other kind.
    side: f32,
}

impl GridLayout {
    /// The layout of `kind` with cells `size` wide and tall. `side` is a
    /// hexagon's side length along the stagger axis; a length past the cell's
    /// size on that axis counts as that size, and other kinds ignore it.
    pub(crate) fn new(kind: GridKind, size: Vec2, side: f32) -> Self {
        let side = match kind {
            GridKind::Hexagonal(stagger) => side.max(0.0).min(along(stagger.axis, size)),
            _ => 0.0,
        };
        Self { kind, size, side }
    }

    #[cfg(any(feature = "render", feature = "physics-2d", feature = "navigation-2d", test))]
    pub(crate) fn kind(&self) -> GridKind {
        self.kind
    }

    /// The stagger of a staggered or hexagonal layout.
    #[cfg(any(feature = "render", test))]
    pub(crate) fn stagger(&self) -> Option<Stagger> {
        match self.kind {
            GridKind::Staggered(stagger) | GridKind::Hexagonal(stagger) => Some(stagger),
            GridKind::Square | GridKind::Isometric => None,
        }
    }

    /// The width and height of one cell's bounding box.
    #[cfg(any(feature = "render", feature = "physics-2d", feature = "navigation-2d", test))]
    pub(crate) fn size(&self) -> Vec2 {
        self.size
    }

    /// The hexagon side length along the stagger axis, zero for every kind
    /// but hexagons.
    #[cfg(any(feature = "render", test))]
    pub(crate) fn side(&self) -> f32 {
        self.side
    }

    /// The tilemap-local centre of `cell`. Pure math: any cell maps.
    pub(crate) fn center(&self, cell: IVec2) -> Vec2 {
        match self.kind {
            GridKind::Square => (cell.as_vec2() + Vec2::splat(0.5)) * self.size,
            GridKind::Isometric => iso_grid_to_local(cell.as_vec2(), self.size),
            GridKind::Staggered(stagger) | GridKind::Hexagonal(stagger) => {
                let (start, shifted) = self.line_start(stagger, cell);
                if shifted { start + self.shift(stagger) } else { start }
            }
        }
    }

    /// The offset from cell `(0, 0)`'s centre to `cell`'s: the cell times
    /// the cell size on the square grid; every other layout centres cell
    /// `(0, 0)` on the origin.
    #[cfg(any(feature = "render", feature = "physics-2d", test))]
    pub(crate) fn offset(&self, cell: IVec2) -> Vec2 {
        match self.kind {
            GridKind::Square => cell.as_vec2() * self.size,
            _ => self.center(cell),
        }
    }

    /// The min corner of `cell`'s bounding box.
    #[cfg(any(feature = "physics-2d", feature = "navigation-2d", test))]
    pub(crate) fn corner(&self, cell: IVec2) -> Vec2 {
        match self.kind {
            GridKind::Square => cell.as_vec2() * self.size,
            _ => self.center(cell) - self.size * 0.5,
        }
    }

    /// The cell that holds the tilemap-local point `local`. A cell's centre
    /// maps back to that cell. Square cells own their min edges; isometric
    /// diamonds resolve a point on an edge half away from zero; staggered and
    /// hexagonal cells take the nearest of the candidate cells, measured in
    /// each cell's own outline, so the cell whose outline holds the point
    /// wins. Pure math: the result may lie outside any bounds.
    pub(crate) fn cell_at(&self, local: Vec2) -> IVec2 {
        match self.kind {
            GridKind::Square => (local / self.size).floor().as_ivec2(),
            GridKind::Isometric => iso_local_to_grid(local, self.size).round().as_ivec2(),
            GridKind::Staggered(stagger) | GridKind::Hexagonal(stagger) => self.nearest(stagger, local),
        }
    }

    /// The tilemap-local corners of `cell`'s outline, counter-clockwise.
    #[cfg(any(feature = "tilemap2d", test))]
    pub(crate) fn outline(&self, cell: IVec2) -> Vec<Vec2> {
        let center = self.center(cell);
        let half = self.size * 0.5;
        let rectangle = [
            Vec2::new(-half.x, -half.y),
            Vec2::new(half.x, -half.y),
            Vec2::new(half.x, half.y),
            Vec2::new(-half.x, half.y),
        ];
        let diamond = [
            Vec2::new(half.x, 0.0),
            Vec2::new(0.0, half.y),
            Vec2::new(-half.x, 0.0),
            Vec2::new(0.0, -half.y),
        ];
        let corners: Vec<Vec2> = match self.kind {
            GridKind::Square => rectangle.to_vec(),
            GridKind::Isometric | GridKind::Staggered(_) => diamond.to_vec(),
            GridKind::Hexagonal(stagger) => {
                let side = self.side * 0.5;
                if self.side <= 0.0 {
                    diamond.to_vec()
                } else if self.side >= along(stagger.axis, self.size) {
                    rectangle.to_vec()
                } else {
                    match stagger.axis {
                        TilemapStaggerAxis::Y => vec![
                            Vec2::new(half.x, -side),
                            Vec2::new(half.x, side),
                            Vec2::new(0.0, half.y),
                            Vec2::new(-half.x, side),
                            Vec2::new(-half.x, -side),
                            Vec2::new(0.0, -half.y),
                        ],
                        TilemapStaggerAxis::X => vec![
                            Vec2::new(half.x, 0.0),
                            Vec2::new(side, half.y),
                            Vec2::new(-side, half.y),
                            Vec2::new(-half.x, 0.0),
                            Vec2::new(-side, -half.y),
                            Vec2::new(side, -half.y),
                        ],
                    }
                }
            }
        };
        corners.into_iter().map(|corner| center + corner).collect()
    }

    /// The edges of every cell, in the side order of [`GridKind::neighbors`].
    pub(crate) fn edges(&self) -> CellEdges {
        let Vec2 { x: w, y: h } = self.size;
        let half = self.size * 0.5;
        let quarter = w * h * 0.25;
        let edges = |list: &[(Vec2, f32)]| {
            let mut edges = [(Vec2::ZERO, 1.0); 6];
            edges[..list.len()].copy_from_slice(list);
            CellEdges { edges, len: list.len() }
        };
        match self.kind {
            GridKind::Square => edges(&[
                (Vec2::X, half.x),
                (Vec2::Y, half.y),
                (Vec2::NEG_X, half.x),
                (Vec2::NEG_Y, half.y),
            ]),
            GridKind::Isometric | GridKind::Staggered(_) => edges(&[
                (Vec2::new(half.y, half.x), quarter),
                (Vec2::new(-half.y, half.x), quarter),
                (Vec2::new(-half.y, -half.x), quarter),
                (Vec2::new(half.y, -half.x), quarter),
            ]),
            GridKind::Hexagonal(Stagger {
                axis: TilemapStaggerAxis::Y,
                ..
            }) => {
                let slope = (h - self.side) * 0.5;
                edges(&[
                    (Vec2::X, half.x),
                    (Vec2::new(slope, half.x), quarter),
                    (Vec2::new(-slope, half.x), quarter),
                    (Vec2::NEG_X, half.x),
                    (Vec2::new(-slope, -half.x), quarter),
                    (Vec2::new(slope, -half.x), quarter),
                ])
            }
            GridKind::Hexagonal(Stagger {
                axis: TilemapStaggerAxis::X,
                ..
            }) => {
                let slope = (w - self.side) * 0.5;
                edges(&[
                    (Vec2::new(half.y, slope), quarter),
                    (Vec2::Y, half.y),
                    (Vec2::new(-half.y, slope), quarter),
                    (Vec2::new(-half.y, -slope), quarter),
                    (Vec2::NEG_Y, half.y),
                    (Vec2::new(half.y, -slope), quarter),
                ])
            }
        }
    }

    /// The distance between neighbouring cells along a line, and between
    /// neighbouring lines.
    pub(crate) fn pitch(&self, stagger: Stagger) -> Vec2 {
        match stagger.axis {
            TilemapStaggerAxis::Y => Vec2::new(self.size.x, (self.size.y + self.side) * 0.5),
            TilemapStaggerAxis::X => Vec2::new((self.size.x + self.side) * 0.5, self.size.y),
        }
    }

    /// How far a shifted line sits from where it would sit unshifted.
    pub(crate) fn shift(&self, stagger: Stagger) -> Vec2 {
        match stagger.axis {
            TilemapStaggerAxis::Y => Vec2::new(self.size.x * 0.5, 0.0),
            TilemapStaggerAxis::X => Vec2::new(0.0, -self.size.y * 0.5),
        }
    }

    /// Where `cell`'s centre would sit if its line were not shifted, and
    /// whether it is. The renderer places a bounds' cells from its min
    /// cell's start and shift alone.
    pub(crate) fn line_start(&self, stagger: Stagger, cell: IVec2) -> (Vec2, bool) {
        let pitch = self.pitch(stagger);
        let mut start = Vec2::new(cell.x as f32 * pitch.x, -(cell.y as f32) * pitch.y);
        if stagger.shifts(0) {
            start -= self.shift(stagger);
        }
        (start, stagger.shifts(stagger.line(cell)))
    }

    /// The candidate cell nearest `local` by each cell's own outline: the
    /// three lines around the point, one cell each.
    fn nearest(&self, stagger: Stagger, local: Vec2) -> IVec2 {
        let pitch = self.pitch(stagger);
        let shift = self.shift(stagger);
        let base = if stagger.shifts(0) { shift } else { Vec2::ZERO };
        let edges = self.edges();
        let line = match stagger.axis {
            TilemapStaggerAxis::Y => (-local.y / pitch.y).floor() as i32,
            TilemapStaggerAxis::X => (local.x / pitch.x).floor() as i32,
        };
        let candidate = |line: i32| {
            let offset = if stagger.shifts(line) { shift } else { Vec2::ZERO } - base;
            match stagger.axis {
                TilemapStaggerAxis::Y => IVec2::new(((local.x - offset.x) / pitch.x).round() as i32, line),
                TilemapStaggerAxis::X => IVec2::new(line, ((offset.y - local.y) / pitch.y).round() as i32),
            }
        };
        let mut best = candidate(line);
        let mut best_gauge = edges.gauge(local - self.center(best));
        for other in [line.saturating_sub(1), line.saturating_add(1)] {
            let cell = candidate(other);
            let gauge = edges.gauge(local - self.center(cell));
            if gauge < best_gauge {
                best = cell;
                best_gauge = gauge;
            }
        }
        best
    }
}

/// `size`'s extent along `axis`.
fn along(axis: TilemapStaggerAxis, size: Vec2) -> f32 {
    match axis {
        TilemapStaggerAxis::X => size.x,
        TilemapStaggerAxis::Y => size.y,
    }
}

/// Map continuous grid coordinates to tilemap-local world units for an
/// isometric layer. Cell `(gx, gy)`'s diamond is the image of the centred
/// unit square `[gx-½, gx+½] × [gy-½, gy+½]` under this map; matches the
/// shader's quad-placement formula (rows grow toward the viewer, down-screen
/// in a +Y-up world).
pub fn iso_grid_to_local(g: Vec2, tile_world_size: Vec2) -> Vec2 {
    Vec2::new(
        (g.x - g.y) * tile_world_size.x * 0.5,
        -(g.x + g.y) * tile_world_size.y * 0.5,
    )
}

/// Inverse of [`iso_grid_to_local`]: continuous grid coordinates of a
/// tilemap-local point. `tile_world_size` must be non-zero on both axes.
pub fn iso_local_to_grid(local: Vec2, tile_world_size: Vec2) -> Vec2 {
    Vec2::new(
        local.x / tile_world_size.x - local.y / tile_world_size.y,
        -local.y / tile_world_size.y - local.x / tile_world_size.x,
    )
}

#[cfg(test)]
#[path = "tests/grid/mod.rs"]
mod tests;
