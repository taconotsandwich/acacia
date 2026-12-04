//! A font whose missing-glyph symbol is a line along the baseline: it has a
//! width and no height, so it draws nothing, and the atlas draws its own box.

use super::*;

/// Big-endian table bytes.
#[derive(Default)]
struct Table(Vec<u8>);

impl Table {
    fn u16(mut self, value: u16) -> Self {
        self.0.extend_from_slice(&value.to_be_bytes());
        self
    }

    fn i16(mut self, value: i16) -> Self {
        self.0.extend_from_slice(&value.to_be_bytes());
        self
    }

    fn u32(mut self, value: u32) -> Self {
        self.0.extend_from_slice(&value.to_be_bytes());
        self
    }

    fn bytes(mut self, value: &[u8]) -> Self {
        self.0.extend_from_slice(value);
        self
    }
}

fn utf16(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_be_bytes).collect()
}

/// An sfnt of `tables`, which are sorted by tag.
fn sfnt(tables: [(&[u8; 4], Table); 7]) -> Vec<u8> {
    let count = tables.len() as u16;
    let selector = count.ilog2() as u16;
    let range = 16 << selector;
    let mut directory = Table::default()
        .u32(0x0001_0000)
        .u16(count)
        .u16(range)
        .u16(selector)
        .u16(count * 16 - range);
    let mut data = Vec::new();
    let mut offset = 12 + 16 * tables.len();
    for (tag, Table(mut body)) in tables {
        let length = body.len();
        body.resize(length.next_multiple_of(4), 0);
        let checksum = body
            .chunks(4)
            .map(|word| u32::from_be_bytes(word.try_into().unwrap()))
            .fold(0_u32, u32::wrapping_add);
        directory = directory.bytes(tag).u32(checksum).u32(offset as u32).u32(length as u32);
        offset += body.len();
        data.extend(body);
    }
    directory.0.extend(data);
    directory.0
}

/// One glyph, the .notdef: three points along the baseline, 500 units wide.
fn baseline_notdef_font() -> Vec<u8> {
    let glyph = Table::default()
        .i16(1)
        .i16(0)
        .i16(0)
        .i16(500)
        .i16(0)
        .u16(2)
        .u16(0)
        .bytes(&[1, 1, 1])
        .i16(0)
        .i16(250)
        .i16(250)
        .i16(0)
        .i16(0)
        .i16(0)
        .bytes(&[0, 0, 0]);
    let glyph_words = (glyph.0.len() / 2) as u16;
    let head = Table::default()
        .u16(1)
        .u16(0)
        .u32(0x0001_0000)
        .u32(0)
        .u32(0x5F0F_3CF5)
        .u16(0b11)
        .u16(1000)
        .bytes(&[0; 16])
        .i16(0)
        .i16(0)
        .i16(500)
        .i16(0)
        .u16(0)
        .u16(8)
        .i16(2)
        .i16(0)
        .i16(0);
    let hhea = Table::default()
        .u16(1)
        .u16(0)
        .i16(800)
        .i16(-200)
        .i16(0)
        .u16(500)
        .bytes(&[0; 4])
        .i16(500)
        .i16(1)
        .bytes(&[0; 14])
        .u16(1);
    let maxp = Table::default()
        .u32(0x0001_0000)
        .u16(1)
        .u16(3)
        .u16(1)
        .u16(0)
        .u16(0)
        .u16(2)
        .bytes(&[0; 16]);
    let family = utf16("Baseline Notdef");
    let postscript = utf16("BaselineNotdef");
    let name = Table::default()
        .u16(0)
        .u16(2)
        .u16(6 + 12 * 2)
        .u16(3)
        .u16(1)
        .u16(0x0409)
        .u16(1)
        .u16(family.len() as u16)
        .u16(0)
        .u16(3)
        .u16(1)
        .u16(0x0409)
        .u16(6)
        .u16(postscript.len() as u16)
        .u16(family.len() as u16)
        .bytes(&family)
        .bytes(&postscript);
    sfnt([
        (b"glyf", glyph),
        (b"head", head),
        (b"hhea", hhea),
        (b"hmtx", Table::default().u16(500).i16(0)),
        (b"loca", Table::default().u16(0).u16(glyph_words)),
        (b"maxp", maxp),
        (b"name", name),
    ])
}

#[test]
fn a_notdef_with_no_height_falls_back_to_the_built_in_box() {
    let mut font_system = FontSystem::new();
    let before: Vec<_> = font_system.inner_mut().db().faces().map(|face| face.id).collect();
    assert!(font_system.register_font_data(baseline_notdef_font()));
    let font_id = font_system
        .inner_mut()
        .db()
        .faces()
        .map(|face| face.id)
        .find(|id| !before.contains(id))
        .unwrap();
    // The font has no glyph 1, so the atlas turns to its .notdef.
    let key = upright(font_id, 1, 16.0, 1.0);
    let (cache_key, _, _) = cosmic_text::CacheKey::new(
        font_id,
        1,
        16.0,
        (0.0, 0.0),
        cosmic_text::fontdb::Weight::NORMAL,
        cosmic_text::CacheKeyFlags::empty(),
    );
    let mut atlas = GlyphAtlas::new();

    let region = atlas.get_or_insert(&mut font_system, key, cache_key).unwrap();
    assert_eq!(region.fallback, Some(GlyphFallback::Synthetic));
    assert!(region.width > 0 && region.height > 0);
}
