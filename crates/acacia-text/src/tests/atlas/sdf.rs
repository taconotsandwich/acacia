//! The distance field a supersampled coverage mask becomes.

use crate::atlas::sdf::{SDF_SUPERSAMPLE, mask_to_sdf};

/// A square coverage mask `side` supersampled pixels across, covered all over.
fn square(side: u32) -> Vec<u8> {
    vec![u8::MAX; (side * side) as usize]
}

/// A square four texels across lands in the middle of its field, with the
/// same spread on every side, and the field crosses the midpoint on its
/// outline: the texels either side of an edge sit as far above the midpoint
/// as below it.
#[test]
fn a_square_mask_becomes_a_field_centred_on_its_outline() {
    let side = 4 * SDF_SUPERSAMPLE;
    let field = mask_to_sdf(&square(side), side, side, 0, side as i32, None);
    let (w, h) = (field.width as usize, field.height as usize);
    assert_eq!((w, h), (18, 18), "four texels of glyph and seven of spread each side");
    let at = |x: usize, y: usize| field.data[y * w + x];

    for y in 0..h {
        for x in 0..w {
            assert_eq!(at(x, y), at(w - 1 - x, y), "left against right at ({x}, {y})");
            assert_eq!(at(x, y), at(x, h - 1 - y), "top against bottom at ({x}, {y})");
        }
    }
    let row = h / 2;
    let (outside, inside) = (at(6, row), at(7, row));
    assert!(
        inside > 128 && outside < 128,
        "the outline runs between {outside} and {inside}"
    );
    assert_eq!(
        u16::from(outside) + u16::from(inside),
        255,
        "half a texel either side of the outline is as far out as in"
    );
    assert_eq!(at(0, row), 0, "the border lies past the spread");
}
