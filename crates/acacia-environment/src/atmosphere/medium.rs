use acacia_core::Vector3;

/// The gases and aerosols of a planet's atmosphere, layered by altitude.
///
/// Three constituents make up the medium. Air molecules scatter by Rayleigh's
/// law and thin out exponentially with altitude. Aerosols scatter forward by
/// the Mie phase function, absorb a little, and thin out much faster. Ozone
/// only absorbs, in a layer whose density rises linearly to a peak and falls
/// linearly back to zero. Coefficients are the values at full density, per
/// kilometre, for the red, green and blue primaries.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct AtmosphereMedium {
    /// Distance from the planet's centre to the ground, km.
    pub bottom_radius: f32,
    /// Distance from the planet's centre to the top of the atmosphere, km.
    pub top_radius: f32,
    /// Rayleigh scattering at the ground, per km.
    pub rayleigh_scattering: Vector3,
    /// Altitude over which the molecular density falls by 1/e, km.
    pub rayleigh_scale_height: f32,
    /// Mie scattering at the ground, per km.
    pub mie_scattering: Vector3,
    /// Mie absorption at the ground, per km.
    pub mie_absorption: Vector3,
    /// Altitude over which the aerosol density falls by 1/e, km.
    pub mie_scale_height: f32,
    /// Cornette-Shanks asymmetry of Mie scattering, in (-1, 1); positive
    /// values scatter forward.
    pub mie_anisotropy: f32,
    /// Ozone absorption at the layer's peak, per km.
    pub ozone_absorption: Vector3,
    /// Altitude of the ozone layer's peak density, km.
    pub ozone_peak_altitude: f32,
    /// Full width of the ozone layer, km. The density falls linearly from the
    /// peak to zero half this width above and below it.
    pub ozone_width: f32,
    /// Diffuse reflectance of the ground under the atmosphere.
    pub ground_albedo: Vector3,
}

/// What the medium does to light at one altitude.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct MediumSample {
    /// Rayleigh scattering, per km.
    pub rayleigh_scattering: Vector3,
    /// Mie scattering, per km.
    pub mie_scattering: Vector3,
    /// Total extinction: both scatterings plus Mie and ozone absorption, per
    /// km.
    pub extinction: Vector3,
}

impl AtmosphereMedium {
    /// Earth's clear-sky atmosphere, with the coefficients Bruneton (2017) and
    /// Hillaire (2020) fit to measurements.
    pub const EARTH: Self = Self {
        bottom_radius: 6360.0,
        top_radius: 6460.0,
        rayleigh_scattering: Vector3::new(5.802e-3, 13.558e-3, 33.1e-3),
        rayleigh_scale_height: 8.0,
        mie_scattering: Vector3::splat(3.996e-3),
        mie_absorption: Vector3::splat(0.444e-3),
        mie_scale_height: 1.2,
        mie_anisotropy: 0.8,
        ozone_absorption: Vector3::new(0.650e-3, 1.881e-3, 0.085e-3),
        ozone_peak_altitude: 25.0,
        ozone_width: 30.0,
        ground_albedo: Vector3::splat(0.3),
    };

    #[must_use]
    pub const fn with_bottom_radius(mut self, bottom_radius: f32) -> Self {
        self.bottom_radius = bottom_radius;
        self
    }

    #[must_use]
    pub const fn with_top_radius(mut self, top_radius: f32) -> Self {
        self.top_radius = top_radius;
        self
    }

    #[must_use]
    pub const fn with_rayleigh_scattering(mut self, rayleigh_scattering: Vector3) -> Self {
        self.rayleigh_scattering = rayleigh_scattering;
        self
    }

    #[must_use]
    pub const fn with_rayleigh_scale_height(mut self, rayleigh_scale_height: f32) -> Self {
        self.rayleigh_scale_height = rayleigh_scale_height;
        self
    }

    #[must_use]
    pub const fn with_mie_scattering(mut self, mie_scattering: Vector3) -> Self {
        self.mie_scattering = mie_scattering;
        self
    }

    #[must_use]
    pub const fn with_mie_absorption(mut self, mie_absorption: Vector3) -> Self {
        self.mie_absorption = mie_absorption;
        self
    }

    #[must_use]
    pub const fn with_mie_scale_height(mut self, mie_scale_height: f32) -> Self {
        self.mie_scale_height = mie_scale_height;
        self
    }

    #[must_use]
    pub const fn with_mie_anisotropy(mut self, mie_anisotropy: f32) -> Self {
        self.mie_anisotropy = mie_anisotropy;
        self
    }

    #[must_use]
    pub const fn with_ozone_absorption(mut self, ozone_absorption: Vector3) -> Self {
        self.ozone_absorption = ozone_absorption;
        self
    }

    #[must_use]
    pub const fn with_ozone_peak_altitude(mut self, ozone_peak_altitude: f32) -> Self {
        self.ozone_peak_altitude = ozone_peak_altitude;
        self
    }

    #[must_use]
    pub const fn with_ozone_width(mut self, ozone_width: f32) -> Self {
        self.ozone_width = ozone_width;
        self
    }

    #[must_use]
    pub const fn with_ground_albedo(mut self, ground_albedo: Vector3) -> Self {
        self.ground_albedo = ground_albedo;
        self
    }

    /// Height of the atmosphere above the ground, km.
    pub fn thickness(&self) -> f32 {
        self.top_radius - self.bottom_radius
    }

    /// Relative molecular density at `altitude` km above the ground.
    pub fn rayleigh_density(&self, altitude: f32) -> f32 {
        (-altitude.max(0.0) / self.rayleigh_scale_height).exp()
    }

    /// Relative aerosol density at `altitude` km above the ground.
    pub fn mie_density(&self, altitude: f32) -> f32 {
        (-altitude.max(0.0) / self.mie_scale_height).exp()
    }

    /// Relative ozone density at `altitude` km above the ground.
    pub fn ozone_density(&self, altitude: f32) -> f32 {
        let half_width = 0.5 * self.ozone_width;
        if half_width <= 0.0 {
            return 0.0;
        }
        (1.0 - (altitude - self.ozone_peak_altitude).abs() / half_width).max(0.0)
    }

    /// Scattering and extinction at `altitude` km above the ground. Altitudes
    /// below the ground read as the ground.
    pub fn sample(&self, altitude: f32) -> MediumSample {
        let rayleigh_scattering = self.rayleigh_scattering * self.rayleigh_density(altitude);
        let mie_density = self.mie_density(altitude);
        let mie_scattering = self.mie_scattering * mie_density;
        let absorption = self.mie_absorption * mie_density + self.ozone_absorption * self.ozone_density(altitude);
        MediumSample {
            rayleigh_scattering,
            mie_scattering,
            extinction: rayleigh_scattering + mie_scattering + absorption,
        }
    }
}

impl Default for AtmosphereMedium {
    fn default() -> Self {
        Self::EARTH
    }
}

#[cfg(test)]
#[path = "../tests/atmosphere/medium/mod.rs"]
mod tests;
