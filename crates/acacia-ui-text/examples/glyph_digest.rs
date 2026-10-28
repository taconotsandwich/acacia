//! Prints a digest of the glyph masks the UI text atlas draws from the
//! repository's fonts: one line per face, raster size, weight and rasterizer
//! flag set, then one for the whole run. Every glyph of every face goes through
//! `GlyphAtlas::get_or_insert` the way shaped text sends it, at the pixel-grid
//! origin, so two builds that print the same lines draw the same pixels. Run it
//! before and after a font crate update to see whether the update moves any.

use acacia_ui_text::{FontSystem, GlyphAtlas, GlyphKey};
use cosmic_text::fontdb::{Weight, ID};
use cosmic_text::{CacheKey, CacheKeyFlags};

/// The faces the crate's tests read, beside the embedded one `FontSystem::new`
/// loads.
const FACES: [&[u8]; 2] = [
    include_bytes!("../src/tests/fixtures/font-face/NotoSerif-Regular.ttf"),
    include_bytes!("../src/tests/fixtures/font-face/NotoSerif-BoldItalic.ttf"),
];
/// Raster sizes in physical pixels, 13.5 among them for the fractional sizes a
/// 1.5x window asks for.
const SIZES: [f32; 7] = [9.0, 12.0, 13.5, 16.0, 24.0, 32.0, 48.0];
/// Bold on a regular face that cannot be instanced to it is synthesized.
const WEIGHTS: [Weight; 2] = [Weight::NORMAL, Weight::BOLD];
const FLAGS: [(&str, CacheKeyFlags); 3] = [
    ("hinted", CacheKeyFlags::empty()),
    ("unhinted", CacheKeyFlags::DISABLE_HINTING),
    ("slanted", CacheKeyFlags::FAKE_ITALIC),
];

/// 64-bit FNV-1a.
struct Digest(u64);

impl Digest {
    fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }

    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.0 = (self.0 ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
}

struct Setting {
    size: f32,
    weight: Weight,
    flags: CacheKeyFlags,
}

/// Draws every glyph of one face at one setting into a fresh atlas and returns
/// the digest of each glyph's placement and mask, with the number of glyphs
/// that fell back to a missing-glyph symbol and the number that failed.
fn digest_face(
    fonts: &mut FontSystem,
    font_id: ID,
    glyphs: u16,
    setting: &Setting,
) -> (u64, usize, usize) {
    let mut atlas = GlyphAtlas::new();
    let mut digest = Digest::new();
    let (mut fallbacks, mut errors) = (0, 0);
    for glyph_id in 0..glyphs {
        let key = GlyphKey::new(
            font_id,
            glyph_id,
            setting.size,
            1.0,
            setting.weight,
            setting.flags,
        );
        let (cache_key, _, _) = CacheKey::new(
            font_id,
            glyph_id,
            key.raster_size(),
            (0.0, 0.0),
            setting.weight,
            setting.flags,
        );
        let region = match atlas.get_or_insert(fonts, key, cache_key) {
            Ok(region) => region,
            Err(error) => {
                errors += 1;
                digest.write(format!("{glyph_id} {error}").as_bytes());
                continue;
            }
        };
        fallbacks += usize::from(region.fallback.is_some());
        let placement = format!(
            "{glyph_id} {} {} {} {} {:?}",
            region.width, region.height, region.left, region.top, region.fallback
        );
        digest.write(placement.as_bytes());
        let stride = atlas.width() as usize;
        let (x, y, width) = (
            usize::from(region.x),
            usize::from(region.y),
            usize::from(region.width),
        );
        for row in y..y + usize::from(region.height) {
            digest.write(&atlas.data()[row * stride + x..row * stride + x + width]);
        }
    }
    (digest.0, fallbacks, errors)
}

fn main() {
    let mut fonts = FontSystem::new();
    for data in FACES {
        fonts.register_font_data(data.to_vec());
    }
    let mut faces: Vec<(String, ID)> = fonts
        .inner()
        .db()
        .faces()
        .map(|face| (face.post_script_name.clone(), face.id))
        .collect();
    faces.sort();
    let mut total = Digest::new();
    for (name, font_id) in faces {
        let glyphs = fonts
            .inner_mut()
            .get_font(font_id, Weight::NORMAL)
            .map_or(0, |font| font.as_swash().metrics(&[]).glyph_count);
        for size in SIZES {
            for weight in WEIGHTS {
                for (flags_name, flags) in FLAGS {
                    let setting = Setting {
                        size,
                        weight,
                        flags,
                    };
                    let (digest, fallbacks, errors) =
                        digest_face(&mut fonts, font_id, glyphs, &setting);
                    total.write(&digest.to_le_bytes());
                    println!(
                        "{name} size={size} weight={} {flags_name} glyphs={glyphs} \
                         fallbacks={fallbacks} errors={errors} digest={digest:016x}",
                        weight.0
                    );
                }
            }
        }
    }
    println!("total digest={:016x}", total.0);
}
