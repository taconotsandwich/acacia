//! The scene a bake traces: triangles with Lambertian materials, the
//! analytic lights and a uniform environment.

use std::fmt;

use glam::{Affine3A, Vec3};

use crate::light::BakeLight;

/// A material slot of one [`BakeScene`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MaterialId(u32);

/// A Lambertian surface.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BakeMaterial {
    /// Diffuse reflectance per linear channel, each in `[0, 1]`.
    pub albedo: Vec3,
    /// Emitted radiance in cd/m², from the front face, or from both faces
    /// when the surface is two-sided.
    pub emission: Vec3,
    /// Whether the back face reflects and emits like the front. A
    /// single-sided surface is black from behind.
    pub two_sided: bool,
}

impl BakeMaterial {
    /// A single-sided, non-emissive surface.
    pub fn diffuse(albedo: Vec3) -> Self {
        Self {
            albedo,
            emission: Vec3::ZERO,
            two_sided: false,
        }
    }
}

/// Why a scene rejected a material or a mesh.
#[derive(Debug, Clone, PartialEq)]
pub enum BakeSceneError {
    /// The albedo is outside `[0, 1]`, the emission is negative, or either
    /// is not finite.
    InvalidMaterial,
    /// The material does not belong to this scene.
    UnknownMaterial(MaterialId),
    /// The index count is not a multiple of three.
    PartialTriangle { index_count: usize },
    /// An index points past the vertices.
    IndexOutOfRange { index: u32, vertex_count: usize },
    /// A position or the transform is not finite.
    NonFinitePosition,
}

impl fmt::Display for BakeSceneError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidMaterial => write!(
                f,
                "bake material needs a finite albedo in [0, 1] and a finite, non-negative emission"
            ),
            Self::UnknownMaterial(id) => write!(f, "bake material {} is not in this scene", id.0),
            Self::PartialTriangle { index_count } => {
                write!(f, "{index_count} indices do not form whole triangles")
            }
            Self::IndexOutOfRange {
                index,
                vertex_count,
            } => write!(
                f,
                "index {index} is past the mesh's {vertex_count} vertices"
            ),
            Self::NonFinitePosition => write!(f, "mesh positions must be finite"),
        }
    }
}

impl std::error::Error for BakeSceneError {}

/// One world-space triangle. Its front face winds counter-clockwise.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Triangle {
    pub(crate) vertices: [Vec3; 3],
    /// The unit front-face normal.
    pub(crate) normal: Vec3,
    pub(crate) material: u32,
}

/// Everything a bake sees.
#[derive(Debug, Clone, Default)]
pub struct BakeScene {
    triangles: Vec<Triangle>,
    materials: Vec<BakeMaterial>,
    /// The analytic lights. Probes see them only through a surface they
    /// light, never directly.
    pub lights: Vec<BakeLight>,
    /// Radiance in cd/m² of every ray that leaves the scene.
    pub environment: Vec3,
}

impl BakeScene {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_material(&mut self, material: BakeMaterial) -> Result<MaterialId, BakeSceneError> {
        let albedo_valid = material.albedo.is_finite()
            && material.albedo.min_element() >= 0.0
            && material.albedo.max_element() <= 1.0;
        let emission_valid =
            material.emission.is_finite() && material.emission.min_element() >= 0.0;
        if !albedo_valid || !emission_valid {
            return Err(BakeSceneError::InvalidMaterial);
        }
        let id = MaterialId(self.materials.len() as u32);
        self.materials.push(material);
        Ok(id)
    }

    /// Add an indexed triangle mesh, placed by `transform`. Degenerate
    /// triangles are skipped; returns how many triangles were added.
    pub fn add_mesh(
        &mut self,
        positions: &[Vec3],
        indices: &[u32],
        transform: Affine3A,
        material: MaterialId,
    ) -> Result<usize, BakeSceneError> {
        if material.0 as usize >= self.materials.len() {
            return Err(BakeSceneError::UnknownMaterial(material));
        }
        if !indices.len().is_multiple_of(3) {
            return Err(BakeSceneError::PartialTriangle {
                index_count: indices.len(),
            });
        }
        if let Some(&index) = indices
            .iter()
            .find(|&&index| index as usize >= positions.len())
        {
            return Err(BakeSceneError::IndexOutOfRange {
                index,
                vertex_count: positions.len(),
            });
        }
        let world: Vec<Vec3> = positions
            .iter()
            .map(|&p| transform.transform_point3(p))
            .collect();
        if world.iter().any(|p| !p.is_finite()) {
            return Err(BakeSceneError::NonFinitePosition);
        }
        let before = self.triangles.len();
        for triangle in indices.as_chunks::<3>().0 {
            let vertices = [
                world[triangle[0] as usize],
                world[triangle[1] as usize],
                world[triangle[2] as usize],
            ];
            let cross = (vertices[1] - vertices[0]).cross(vertices[2] - vertices[0]);
            let Some(normal) = cross.try_normalize() else {
                continue;
            };
            self.triangles.push(Triangle {
                vertices,
                normal,
                material: material.0,
            });
        }
        Ok(self.triangles.len() - before)
    }

    pub fn triangle_count(&self) -> usize {
        self.triangles.len()
    }

    pub(crate) fn triangles(&self) -> &[Triangle] {
        &self.triangles
    }

    pub(crate) fn material(&self, index: u32) -> &BakeMaterial {
        &self.materials[index as usize]
    }
}

#[cfg(test)]
#[path = "tests/scene/mod.rs"]
mod tests;
