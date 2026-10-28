#[derive(Debug, Clone, Copy)]
pub(in super::super) enum Pixel {
    /// The 3D clear goes through tone mapping, so red stays only mostly red.
    Reddish,
    /// So does a blue 3D mesh.
    Bluish,
    /// And anything drawn green before the 3D image is anti-aliased.
    Greenish,
    /// A white sprite a Camera3D sees: tone mapping takes it below 255, to an
    /// opaque light grey.
    ToneMappedWhite,
    Is([u8; 4]),
}

impl Pixel {
    pub(in super::super) fn matches(self, got: [u8; 4]) -> bool {
        // An opaque pixel whose `main` channel is bright and well above the
        // other colors.
        let mostly = |main: usize| {
            got[3] == 255
                && got[main] >= 96
                && (0..3)
                    .filter(|&other| other != main)
                    .all(|other| u16::from(got[main]) >= u16::from(got[other]) + 64)
        };
        match self {
            Pixel::Reddish => mostly(0),
            Pixel::Bluish => mostly(2),
            Pixel::Greenish => mostly(1),
            Pixel::ToneMappedWhite => {
                got[3] == 255
                    && (192..=250).contains(&got[0])
                    && got[..3].iter().all(|channel| channel.abs_diff(got[0]) <= 1)
            }
            Pixel::Is(want) => got
                .iter()
                .zip(want)
                .all(|(got, want)| got.abs_diff(want) <= 1),
        }
    }
}
