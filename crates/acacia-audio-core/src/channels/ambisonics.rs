use super::SpeakerInternal;
use super::SpeakerLayoutInternal;
use crate::{AudioError, ChannelMixMatrix, Speaker, SpeakerLayout};
use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};

/// Four-channel, first-order soundfields. Directions and rotations use the
/// Ambisonics axes: X forward, Y left, Z up.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum AmbisonicFormat {
    /// ACN channel order W,Y,Z,X with SN3D normalization.
    #[default]
    Ambix,
    /// W,X,Y,Z with FuMa normalization (W is SN3D W divided by sqrt(2)).
    Fuma,
}

impl AmbisonicFormat {
    pub fn from_id(id: u8) -> Result<Self, AudioError> {
        match id {
            0 => Ok(Self::Ambix),
            1 => Ok(Self::Fuma),
            _ => Err(invalid("unknown first-order ambisonic format")),
        }
    }

    /// Encode mono PCM at a finite, nonzero direction. Magnitude does not
    /// change gain; distance attenuation remains the caller's responsibility.
    pub fn encoding_matrix(self, direction: Vec3) -> Result<ChannelMixMatrix, AudioError> {
        if !direction.is_finite() {
            return Err(invalid("encoding direction must be finite and nonzero"));
        }
        let direction = direction
            .as_dvec3()
            .try_normalize()
            .ok_or_else(|| invalid("encoding direction must be finite and nonzero"))?
            .as_vec3();
        ChannelMixMatrix::new(1, 4, self.encode_frame(1.0, direction).to_vec())
    }

    /// Convert channel order and normalization without changing orientation.
    pub fn conversion_matrix(self, destination: Self) -> ChannelMixMatrix {
        self.transform_matrix(destination, Quat::IDENTITY)
    }

    /// Actively rotate the soundfield in Ambisonics axes. A finite, nonzero
    /// quaternion is normalized before constructing the matrix.
    pub fn rotation_matrix(self, rotation: Quat) -> Result<ChannelMixMatrix, AudioError> {
        let rotation = normalize_rotation(rotation)?;
        Ok(self.transform_matrix(self, rotation))
    }

    /// Decode to named speakers. Mono uses W; stereo uses the RFC 8486
    /// W/Y downmix. Other layouts use first-order in-phase cardioid sampling,
    /// divided by their full-range speaker count. LFE remains silent.
    pub fn decoding_matrix(self, layout: &SpeakerLayout) -> Result<ChannelMixMatrix, AudioError> {
        let speakers = layout
            .speakers()
            .ok_or_else(|| invalid("ambisonic decoding requires named speaker positions"))?;
        let full_range = speakers
            .iter()
            .filter(|speaker| **speaker != Speaker::LowFrequency)
            .count();
        if full_range == 0 {
            return Err(invalid("ambisonic decoding requires a full-range speaker"));
        }
        let mut gains = vec![0.0; speakers.len() * 4];
        let has_rears = speakers
            .iter()
            .any(|speaker| matches!(speaker, Speaker::BackLeft | Speaker::BackRight));
        for (row, speaker) in speakers.iter().enumerate() {
            let Some(position) = speaker.position(has_rears) else {
                continue;
            };
            let (omni, direction) = if full_range == 1 {
                (1.0, Vec3::ZERO)
            } else if layout.stereo_pair().is_some() {
                (
                    0.5,
                    Vec3::Y
                        * if *speaker == Speaker::FrontLeft {
                            0.5
                        } else {
                            -0.5
                        },
                )
            } else {
                let gain = 1.0 / full_range as f32;
                (gain, Vec3::new(position.z, -position.x, position.y) * gain)
            };
            for column in 0..4 {
                let mut basis = [0.0; 4];
                basis[column] = 1.0;
                let (w, vector) = self.components(basis);
                gains[row * 4 + column] = omni * w + direction.dot(vector);
            }
        }
        ChannelMixMatrix::new(4, speakers.len() as u16, gains)
    }

    fn transform_matrix(self, destination: Self, rotation: Quat) -> ChannelMixMatrix {
        let mut gains = vec![0.0; 16];
        gains[0] = match (self, destination) {
            (Self::Ambix, Self::Fuma) => std::f32::consts::FRAC_1_SQRT_2,
            (Self::Fuma, Self::Ambix) => std::f32::consts::SQRT_2,
            _ => 1.0,
        };
        for column in 1..4 {
            let mut basis = [0.0; 4];
            basis[column] = 1.0;
            let (w, vector) = self.components(basis);
            for (row, gain) in destination
                .encode_frame(w, rotation * vector)
                .into_iter()
                .enumerate()
            {
                gains[row * 4 + column] = gain;
            }
        }
        ChannelMixMatrix::new(4, 4, gains).expect("finite first-order transform")
    }

    fn encode_frame(self, w: f32, direction: Vec3) -> [f32; 4] {
        match self {
            Self::Ambix => [w, direction.y, direction.z, direction.x],
            Self::Fuma => [
                w * std::f32::consts::FRAC_1_SQRT_2,
                direction.x,
                direction.y,
                direction.z,
            ],
        }
    }
}

/// Channel operations shared by the internal audio crates.
pub trait AmbisonicFormatInternal {
    fn components(self, frame: [f32; 4]) -> (f32, Vec3);
}

impl AmbisonicFormatInternal for AmbisonicFormat {
    fn components(self, frame: [f32; 4]) -> (f32, Vec3) {
        match self {
            Self::Ambix => (frame[0], Vec3::new(frame[3], frame[1], frame[2])),
            Self::Fuma => (
                frame[0] * std::f32::consts::SQRT_2,
                Vec3::new(frame[1], frame[2], frame[3]),
            ),
        }
    }
}

fn invalid(reason: &'static str) -> AudioError {
    AudioError::InvalidParameter {
        name: "ambisonic soundfield",
        reason,
    }
}

pub fn normalize_rotation(rotation: Quat) -> Result<Quat, AudioError> {
    let components = glam::DVec4::from_array(rotation.to_array().map(f64::from));
    if !components.is_finite() || components.length_squared() == 0.0 {
        return Err(invalid("soundfield rotation must be finite and nonzero"));
    }
    let rotation = Quat::from_array(components.normalize().to_array().map(|value| value as f32));
    Ok(rotation)
}

#[cfg(test)]
#[path = "../tests/ambisonics.rs"]
mod tests;
