use serde::{Deserialize, Serialize};

use crate::Vector3;

/// A triangle in 3D, with corners `a`, `b` and `c`; its front face winds
/// `a`, `b`, `c` counterclockwise.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Triangle {
    pub a: Vector3,
    pub b: Vector3,
    pub c: Vector3,
}

impl Triangle {
    /// The triangle with corners `a`, `b` and `c`.
    pub const fn new(a: Vector3, b: Vector3, c: Vector3) -> Self {
        Self { a, b, c }
    }

    /// The unit normal of the front face; zero for a degenerate triangle.
    pub fn normal(&self) -> Vector3 {
        let normal = (self.b - self.a).cross(self.c - self.a).normalize();
        if normal.is_finite() { normal } else { Vector3::ZERO }
    }

    /// The area of the triangle.
    pub fn area(&self) -> f32 {
        (self.b - self.a).cross(self.c - self.a).length() * 0.5
    }

    /// The point of the triangle closest to `point`.
    pub fn closest_point(&self, point: Vector3) -> Vector3 {
        // Voronoi regions of the corners, then the edges, then the face.
        let [a, b, c] = [self.a, self.b, self.c];
        let ab = b - a;
        let ac = c - a;
        let ap = point - a;
        let d1 = ab.dot(ap);
        let d2 = ac.dot(ap);
        if d1 <= 0.0 && d2 <= 0.0 {
            return a;
        }
        let bp = point - b;
        let d3 = ab.dot(bp);
        let d4 = ac.dot(bp);
        if d3 >= 0.0 && d4 <= d3 {
            return b;
        }
        let vc = d1 * d4 - d3 * d2;
        if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
            return a + ab * (d1 / (d1 - d3));
        }
        let cp = point - c;
        let d5 = ab.dot(cp);
        let d6 = ac.dot(cp);
        if d6 >= 0.0 && d5 <= d6 {
            return c;
        }
        let vb = d5 * d2 - d1 * d6;
        if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
            return a + ac * (d2 / (d2 - d6));
        }
        let va = d3 * d6 - d5 * d4;
        if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
            return b + (c - b) * ((d4 - d3) / ((d4 - d3) + (d5 - d6)));
        }
        let denominator = va + vb + vc;
        if denominator <= 0.0 {
            // A zero-area triangle has no face region.
            return a;
        }
        a + ab * (vb / denominator) + ac * (vc / denominator)
    }
}

#[cfg(test)]
#[path = "tests/triangle.rs"]
mod tests;
