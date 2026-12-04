use glam::Vec3;

pub const HIGHER_ORDERS: [u8; 4] = [2, 3, 4, 5];

pub fn ambisonic_direction(position: Option<Vec3>) -> Option<Vec3> {
    position.map(|p| Vec3::new(p.z, -p.x, p.y))
}

pub fn loudest(energy: &[f32]) -> usize {
    energy.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).unwrap().0
}

#[cfg(test)]
#[path = "tests/soundfield_fixture.rs"]
mod tests;
