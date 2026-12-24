use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;

use super::*;
use acacia_asset::{ImportTarget, ImporterSettings};
use acacia_binary::Value;
use acacia_core::AssetId;
use acacia_text::engine::{FontState, font_from_bytes, font_text_attributes};
use acacia_text::{FontSystem, GlyphAtlas, PreparedText, TextShaper, populate_glyph_atlas, refresh_glyph_uvs};
use image::{ImageFormat, Rgba, RgbaImage};

fn make_temp_dir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("acacia-bmfont-test-{}", AssetId::new()));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir.canonicalize().expect("canonicalize temp dir")
}

fn write_png(path: &Path, img: &RgbaImage) {
    let mut bytes = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut bytes), ImageFormat::Png)
        .expect("encode png");
    fs::write(path, bytes).expect("write png");
}

#[test]
fn text_bmfont_imports_valid_sfnt_with_kerning_and_crisp_pixel_rasterization() {
    let dir = make_temp_dir();
    let cache = make_temp_dir();

    let mut page = RgbaImage::new(16, 8);
    for y in 0..6 {
        for x in 0..4 {
            page.put_pixel(x, y, Rgba([255, 255, 255, 255]));
        }
        page.put_pixel(4, y, Rgba([255, 255, 255, 255]));
        page.put_pixel(5, y, Rgba([255, 255, 255, 255]));
    }
    let png_path = dir.join("tiny_0.png");
    write_png(&png_path, &page);

    let fnt_text = "\
info face=\"TinyPixel\" size=-8 bold=0 italic=0
common lineHeight=8 base=6 scaleW=16 scaleH=8 pages=1 packed=0
page id=0 file=\"tiny_0.png\"
chars count=3
char id=32 x=0 y=0 width=0 height=0 xoffset=0 yoffset=0 xadvance=4 page=0 chnl=15
char id=65 x=0 y=0 width=4 height=6 xoffset=0 yoffset=0 xadvance=5 page=0 chnl=15
char id=66 x=4 y=0 width=4 height=6 xoffset=0 yoffset=0 xadvance=5 page=0 chnl=15
kernings count=1
kerning first=65 second=66 amount=-1
";
    let fnt_path = dir.join("tiny.fnt");
    fs::write(&fnt_path, fnt_text).expect("write fnt");

    let analyze_req = acacia_import_test_support::requests::analyze_request(
        fnt_path.to_string_lossy().to_string(),
        dir.to_string_lossy().to_string(),
    );
    let analysis = BmfontImporter.analyze(&analyze_req).expect("analyze fnt");
    assert_eq!(analysis.source_inputs(), &[png_path]);

    let exec_req = acacia_import_test_support::requests::execute_request_for(
        AssetId::new(),
        fnt_path.to_string_lossy().to_string(),
        cache.to_string_lossy().to_string(),
        dir.to_string_lossy().to_string(),
        ImporterSettings::empty(),
        ImportTarget::default(),
    );
    let result = BmfontImporter.execute(&exec_req, &mut ()).expect("execute bmfont");
    assert_eq!(result.outputs.len(), 1);
    assert_eq!(result.outputs[0].type_name, "acacia.text.font");

    let sfnt_bytes = fs::read(&result.outputs[0].output_path).expect("read baked font");
    let font = font_from_bytes(&sfnt_bytes).expect("load compiled font");
    assert_eq!(font.family(), "TinyPixel");
    assert_eq!(font.weight(), 400);

    let mut system = FontSystem::new();
    system.register_font_data(FontState::of(&font).bytes.clone());
    let mut shaper = TextShaper::new(&mut system, 8.0, 8.0);
    let mut shaped_ab = shaper.shape(
        &mut system,
        &PreparedText::verbatim("AB"),
        font_text_attributes(&font),
        f32::INFINITY,
    );
    assert_eq!(shaped_ab.lines[0].glyphs.len(), 2);
    assert!((shaped_ab.lines[0].glyphs[0].x - 0.0).abs() < 1e-3);
    assert!(
        (shaped_ab.lines[0].glyphs[1].x - 4.0).abs() < 1e-3,
        "expected kerned 'B' at x=4.0, got {}",
        shaped_ab.lines[0].glyphs[1].x
    );

    let mut atlas = GlyphAtlas::new();
    populate_glyph_atlas(&shaped_ab, &mut system, &mut atlas, 1.0);
    refresh_glyph_uvs(&mut shaped_ab, &atlas, 1.0);
    let quad_a = shaped_ab.lines[0].glyphs[0].fill();
    assert!(!quad_a.is_empty());
    assert_eq!((quad_a.size[0].round() as u32, quad_a.size[1].round() as u32), (4, 6));

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache).ok();
}

#[test]
fn xml_numeric_character_references_and_binary_v3_both_compile_and_load() {
    let dir = make_temp_dir();
    let cache = make_temp_dir();

    let mut page = RgbaImage::new(8, 8);
    page.put_pixel(0, 0, Rgba([255, 255, 255, 255]));
    page.put_pixel(1, 0, Rgba([255, 255, 255, 255]));
    write_png(&dir.join("p0.png"), &page);

    // Includes DOCTYPE and numeric character references (&#38; -> '&', &#x4E2D; -> '中', &#48; -> '0').
    let xml = "\
<?xml version=\"1.0\"?>
<!DOCTYPE font>
<font>
  <info face=\"Xml&#38;&#x4E2D;\" size=\"8\" bold=\"1\" italic=\"0\"/>
  <common lineHeight=\"8\" base=\"7\"/>
  <pages><page id=\"0\" file=\"p&#48;.png\"/></pages>
  <chars count=\"1\">
    <char id=\"128512\" x=\"0\" y=\"0\" width=\"2\" height=\"1\" \
      xoffset=\"0\" yoffset=\"0\" xadvance=\"3\" page=\"0\" chnl=\"15\"/>
  </chars>
</font>";
    let xml_path = dir.join("xml_font.fnt");
    fs::write(&xml_path, xml).expect("write xml fnt");

    let req_xml = acacia_import_test_support::requests::execute_request_for(
        AssetId::new(),
        xml_path.to_string_lossy().to_string(),
        cache.to_string_lossy().to_string(),
        dir.to_string_lossy().to_string(),
        ImporterSettings::empty(),
        ImportTarget::default(),
    );
    let res_xml = BmfontImporter.execute(&req_xml, &mut ()).expect("import xml fnt");
    let font_xml = font_from_bytes(&fs::read(&res_xml.outputs[0].output_path).unwrap()).expect("load xml font");
    assert_eq!(font_xml.family(), "Xml&中");
    assert_eq!(font_xml.weight(), 700);

    let mut bin = Vec::from(*b"BMF\x03");
    let mut b1 = vec![0u8; 14];
    b1[0..2].copy_from_slice(&8i16.to_le_bytes());
    b1.extend_from_slice(b"BinPix\0");
    bin.push(1);
    bin.extend_from_slice(&(b1.len() as u32).to_le_bytes());
    bin.extend_from_slice(&b1);

    let mut b2 = vec![0u8; 15];
    b2[0..2].copy_from_slice(&8u16.to_le_bytes());
    b2[2..4].copy_from_slice(&6u16.to_le_bytes());
    bin.push(2);
    bin.extend_from_slice(&(b2.len() as u32).to_le_bytes());
    bin.extend_from_slice(&b2);

    let b3 = b"p0.png\0";
    bin.push(3);
    bin.extend_from_slice(&(b3.len() as u32).to_le_bytes());
    bin.extend_from_slice(b3);

    let mut b4 = vec![0u8; 20];
    b4[0..4].copy_from_slice(&88u32.to_le_bytes());
    b4[8..10].copy_from_slice(&2u16.to_le_bytes());
    b4[10..12].copy_from_slice(&1u16.to_le_bytes());
    b4[16..18].copy_from_slice(&3i16.to_le_bytes());
    b4[19] = 15;
    bin.push(4);
    bin.extend_from_slice(&(b4.len() as u32).to_le_bytes());
    bin.extend_from_slice(&b4);

    let bin_path = dir.join("bin_font.fnt");
    fs::write(&bin_path, bin).expect("write bin fnt");
    let req_bin = acacia_import_test_support::requests::execute_request_for(
        AssetId::new(),
        bin_path.to_string_lossy().to_string(),
        cache.to_string_lossy().to_string(),
        dir.to_string_lossy().to_string(),
        ImporterSettings::empty(),
        ImportTarget::default(),
    );
    let res_bin = BmfontImporter.execute(&req_bin, &mut ()).expect("import bin fnt");
    let font_bin = font_from_bytes(&fs::read(&res_bin.outputs[0].output_path).unwrap()).expect("load bin font");
    assert_eq!(font_bin.family(), "BinPix");

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache).ok();
}

#[test]
fn rejects_parent_traversal_backslashes_directories_symlinks_and_unknown_settings() {
    let dir = make_temp_dir();
    let fonts_dir = dir.join("fonts");
    let pages_dir = fonts_dir.join("pages");
    fs::create_dir_all(&pages_dir).expect("create pages dir");
    let valid_png = pages_dir.join("ui_0.png");
    write_png(&valid_png, &RgbaImage::new(4, 4));
    let fnt = fonts_dir.join("ui.fnt");
    fs::write(&fnt, "info face=\"UI\" size=8\n").expect("write fnt");

    assert!(resolve_page_path(&fnt, &dir, "../ui.png").is_err());
    assert!(resolve_page_path(&fnt, &dir, "..\\ui.png").is_err());
    assert!(resolve_page_path(&fnt, &dir, "/etc/passwd").is_err());
    assert!(resolve_page_path(&fnt, &dir, "./ui.png").is_err());
    assert_eq!(resolve_page_path(&fnt, &dir, "pages/ui_0.png").unwrap(), valid_png);

    // Page path naming a directory inside asset_root must be rejected.
    let dir_err = resolve_page_path(&fnt, &dir, "pages").expect_err("directory page must fail");
    assert!(
        dir_err.to_string().contains("must be a regular file"),
        "unexpected error: {dir_err}"
    );

    #[cfg(unix)]
    {
        let outside = make_temp_dir();
        let outside_png = outside.join("secret.png");
        write_png(&outside_png, &RgbaImage::new(4, 4));
        let link_path = fonts_dir.join("escape.png");
        std::os::unix::fs::symlink(&outside_png, &link_path).expect("create symlink");
        let sym_err = resolve_page_path(&fnt, &dir, "escape.png").expect_err("symlink outside root must fail");
        assert!(
            sym_err.to_string().contains("is outside BMFont asset root"),
            "unexpected symlink error: {sym_err}"
        );
        fs::remove_dir_all(&outside).ok();
    }

    let bad_settings = ImporterSettings::new([("unknown_key", Value::Integer(1))]).unwrap();
    assert!(decode_alpha_threshold(&bad_settings).is_err());

    fs::remove_dir_all(&dir).ok();
}

#[test]
fn multi_subtable_kern_preserves_pairs_beyond_10920_and_overflowing_coords_fail() {
    let dir = make_temp_dir();
    let cache = make_temp_dir();

    let mut page = RgbaImage::new(4, 4);
    page.put_pixel(0, 0, Rgba([255, 255, 255, 255]));
    write_png(&dir.join("k.png"), &page);

    // 105 glyphs (U+0100..U+0169): 105 * 105 = 11,025 > 10,920 kerning pairs across 2 format-0 subtables!
    let mut fnt =
        String::from("info face=\"KernMulti\" size=8\ncommon lineHeight=8 base=6\npage id=0 file=\"k.png\"\n");
    let glyphs: Vec<u32> = (0x0100..0x0100 + 105).collect();
    for &cp in &glyphs {
        let _ = writeln!(
            fnt,
            "char id={cp} x=0 y=0 width=1 height=1 xoffset=0 yoffset=0 xadvance=5 page=0 chnl=15"
        );
    }
    let mut emitted = 0usize;
    'outer: for &first in &glyphs {
        for &second in &glyphs {
            let _ = writeln!(fnt, "kerning first={first} second={second} amount=-2");
            emitted += 1;
            if emitted == 10_921 {
                break 'outer;
            }
        }
    }
    let last_first = glyphs[10_920 / 105];
    let last_second = glyphs[10_920 % 105];

    let fnt_path = dir.join("kern10921.fnt");
    fs::write(&fnt_path, &fnt).expect("write kern10921.fnt");
    let req = acacia_import_test_support::requests::execute_request_for(
        AssetId::new(),
        fnt_path.to_string_lossy().to_string(),
        cache.to_string_lossy().to_string(),
        dir.to_string_lossy().to_string(),
        ImporterSettings::empty(),
        ImportTarget::default(),
    );
    let res = BmfontImporter
        .execute(&req, &mut ())
        .expect("10,921 kerning pairs must compile");
    let sfnt_bytes = fs::read(&res.outputs[0].output_path).expect("read sfnt");
    let font = font_from_bytes(&sfnt_bytes).expect("load multi-subtable kern font");

    // Verify pair #10,921 (located in the 2nd format-0 subtable) applies its -2px kerning (5 - 2 = 3.0)!
    let pair_str: String = [
        char::from_u32(last_first).unwrap(),
        char::from_u32(last_second).unwrap(),
    ]
    .into_iter()
    .collect();
    let mut system = FontSystem::new();
    system.register_font_data(FontState::of(&font).bytes.clone());
    let mut shaper = TextShaper::new(&mut system, 8.0, 8.0);
    let shaped = shaper.shape(
        &mut system,
        &PreparedText::verbatim(&pair_str),
        font_text_attributes(&font),
        f32::INFINITY,
    );
    assert_eq!(shaped.lines[0].glyphs.len(), 2);
    assert!(
        (shaped.lines[0].glyphs[1].x - 3.0).abs() < 1e-3,
        "expected pair #10,921 in 2nd kern subtable to kern second glyph to x=3.0, got {}",
        shaped.lines[0].glyphs[1].x
    );

    // At size=16, scale is 64 (units_per_em = 1024), so xoffset=600 scales to 38,400 > i16::MAX (32,767)
    // and must fail naming the glyph and value rather than clamping.
    let overflow_fnt = "\
info face=\"Overflow\" size=16
common lineHeight=16 base=12
page id=0 file=\"k.png\"
char id=65 x=0 y=0 width=1 height=1 xoffset=600 yoffset=0 xadvance=16 page=0 chnl=15
";
    let overflow_path = dir.join("overflow.fnt");
    fs::write(&overflow_path, overflow_fnt).expect("write overflow.fnt");
    let overflow_req = acacia_import_test_support::requests::execute_request_for(
        AssetId::new(),
        overflow_path.to_string_lossy().to_string(),
        cache.to_string_lossy().to_string(),
        dir.to_string_lossy().to_string(),
        ImporterSettings::empty(),
        ImportTarget::default(),
    );
    let err = BmfontImporter
        .execute(&overflow_req, &mut ())
        .expect_err("scaled glyph coordinate > i16::MAX must fail");
    let msg = err.to_string();
    assert!(
        msg.contains("glyph 65") && msg.contains("38400") && msg.contains("overflows i16"),
        "expected error naming glyph 65 and scaled value 38400, got: {msg}"
    );

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache).ok();
}

#[test]
fn opaque_grayscale_page_treats_black_as_background_and_bright_pixels_as_glyph() {
    let dir = make_temp_dir();
    let cache = make_temp_dir();

    // Opaque page (alpha = 255 everywhere): row 0..4 has x=0..2 dark [0,0,0,255] and [40,40,40,255],
    // x=2..4 bright [200,200,200,255]; second glyph 'Z' is pure opaque black [0,0,0,255].
    let mut page = RgbaImage::from_pixel(8, 4, Rgba([0, 0, 0, 255]));
    for y in 0..4 {
        page.put_pixel(1, y, Rgba([40, 40, 40, 255]));
        page.put_pixel(2, y, Rgba([200, 200, 200, 255]));
        page.put_pixel(3, y, Rgba([200, 200, 200, 255]));
    }
    write_png(&dir.join("dark.png"), &page);

    let fnt_text = "\
info face=\"OpaqueGray\" size=8
common lineHeight=8 base=6
page id=0 file=\"dark.png\"
char id=65 x=0 y=0 width=4 height=4 xoffset=0 yoffset=0 xadvance=5 page=0 chnl=15
char id=90 x=4 y=0 width=4 height=4 xoffset=0 yoffset=0 xadvance=5 page=0 chnl=15
";
    let fnt_path = dir.join("dark.fnt");
    fs::write(&fnt_path, fnt_text).expect("write dark.fnt");

    let req = acacia_import_test_support::requests::execute_request_for(
        AssetId::new(),
        fnt_path.to_string_lossy().to_string(),
        cache.to_string_lossy().to_string(),
        dir.to_string_lossy().to_string(),
        ImporterSettings::empty(),
        ImportTarget::default(),
    );
    let res = BmfontImporter.execute(&req, &mut ()).expect("import dark.fnt");
    let font = font_from_bytes(&fs::read(&res.outputs[0].output_path).unwrap()).expect("load dark font");

    let mut system = FontSystem::new();
    system.register_font_data(FontState::of(&font).bytes.clone());
    let mut shaper = TextShaper::new(&mut system, 8.0, 8.0);
    let mut shaped = shaper.shape(
        &mut system,
        &PreparedText::verbatim("AZ"),
        font_text_attributes(&font),
        f32::INFINITY,
    );
    let mut atlas = GlyphAtlas::new();
    populate_glyph_atlas(&shaped, &mut system, &mut atlas, 1.0);
    refresh_glyph_uvs(&mut shaped, &atlas, 1.0);

    let quad_a = shaped.lines[0].glyphs[0].fill();
    assert_eq!(
        (quad_a.size[0].round() as u32, quad_a.size[1].round() as u32),
        (2, 4),
        "only the 2x4 bright columns should rasterize"
    );
    assert!(
        shaped.lines[0].glyphs[1].fill().is_empty(),
        "opaque black glyph 'Z' must rasterize empty"
    );

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache).ok();
}

#[test]
fn rejects_oversized_page_header_dimensions_before_decoding_pixels() {
    let dir = make_temp_dir();
    let cache = make_temp_dir();

    let wide = RgbaImage::new(8_193, 1);
    write_png(&dir.join("wide.png"), &wide);

    let fnt_text = "\
info face=\"Wide\" size=8
common lineHeight=8 base=6
page id=0 file=\"wide.png\"
char id=65 x=0 y=0 width=1 height=1 xoffset=0 yoffset=0 xadvance=2 page=0 chnl=15
";
    let fnt_path = dir.join("wide.fnt");
    fs::write(&fnt_path, fnt_text).expect("write wide.fnt");

    let req = acacia_import_test_support::requests::execute_request_for(
        AssetId::new(),
        fnt_path.to_string_lossy().to_string(),
        cache.to_string_lossy().to_string(),
        dir.to_string_lossy().to_string(),
        ImporterSettings::empty(),
        ImportTarget::default(),
    );
    let err = BmfontImporter
        .execute(&req, &mut ())
        .expect_err("page wider than 8192 must be rejected");
    assert!(
        err.to_string().contains("must be within 1..=8192"),
        "unexpected error: {err}"
    );

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache).ok();
}

#[test]
fn rejects_out_of_bounds_glyph_rect_and_excessive_parser_bounds() {
    let dir = make_temp_dir();
    let cache = make_temp_dir();
    write_png(&dir.join("p.png"), &RgbaImage::new(4, 4));

    let oob_fnt = "\
info face=\"Oob\" size=8
common lineHeight=8 base=6
page id=0 file=\"p.png\"
char id=65 x=2 y=0 width=3 height=4 xoffset=0 yoffset=0 xadvance=4 page=0 chnl=15
";
    let oob_path = dir.join("oob.fnt");
    fs::write(&oob_path, oob_fnt).expect("write oob.fnt");
    let req = acacia_import_test_support::requests::execute_request_for(
        AssetId::new(),
        oob_path.to_string_lossy().to_string(),
        cache.to_string_lossy().to_string(),
        dir.to_string_lossy().to_string(),
        ImporterSettings::empty(),
        ImportTarget::default(),
    );
    let err = BmfontImporter.execute(&req, &mut ()).expect_err("out-of-bounds glyph");
    assert!(err.to_string().contains("exceeds page 0 bounds 4x4"));

    let mut area_bomb =
        String::from("info face=\"Bomb\" size=8\ncommon lineHeight=8 base=6\npage id=0 file=\"p.png\"\n");
    for cp in 0x4E00u32..(0x4E00 + 300) {
        let _ = writeln!(
            area_bomb,
            "char id={cp} x=0 y=0 width=400 height=400 xoffset=0 yoffset=0 xadvance=4 page=0 chnl=15"
        );
    }
    let area_err = parse_bmfont(area_bomb.as_bytes()).expect_err("total glyph area bomb must fail");
    assert!(area_err.contains("total glyph pixel area exceeds maximum"));

    let mut too_many_pages = String::from("info face=\"Pages\" size=8\ncommon lineHeight=8 base=6\n");
    for id in 0..65 {
        let _ = writeln!(too_many_pages, "page id={id} file=\"p.png\"");
    }
    too_many_pages.push_str("char id=65 x=0 y=0 width=1 height=1 xoffset=0 yoffset=0 xadvance=2 page=0 chnl=15\n");
    let page_err = parse_bmfont(too_many_pages.as_bytes()).expect_err("65 pages must fail");
    assert!(page_err.contains("page count exceeds maximum"));

    let bad_metric = "\
info face=\"Big\" size=5000
common lineHeight=8 base=6
page id=0 file=\"p.png\"
char id=65 x=0 y=0 width=1 height=1 xoffset=0 yoffset=0 xadvance=2 page=0
";
    assert!(parse_bmfont(bad_metric.as_bytes()).is_err());

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache).ok();
}

#[test]
fn rejects_conflicting_duplicate_kerning_pairs_and_scaled_kerning_overflow() {
    let dir = make_temp_dir();
    let cache = make_temp_dir();
    write_png(&dir.join("k.png"), &RgbaImage::new(4, 4));

    // Identical repeated kerning records for the same pair deduplicate cleanly.
    let same_pair_fnt = "\
info face=\"SameKern\" size=8
common lineHeight=8 base=6
page id=0 file=\"k.png\"
char id=65 x=0 y=0 width=1 height=1 xoffset=0 yoffset=0 xadvance=5 page=0 chnl=15
char id=66 x=1 y=0 width=1 height=1 xoffset=0 yoffset=0 xadvance=5 page=0 chnl=15
kerning first=65 second=66 amount=-2
kerning first=65 second=66 amount=-2
";
    let same_path = dir.join("same_kern.fnt");
    fs::write(&same_path, same_pair_fnt).expect("write same_kern.fnt");
    let same_req = acacia_import_test_support::requests::execute_request_for(
        AssetId::new(),
        same_path.to_string_lossy().to_string(),
        cache.to_string_lossy().to_string(),
        dir.to_string_lossy().to_string(),
        ImporterSettings::empty(),
        ImportTarget::default(),
    );
    BmfontImporter
        .execute(&same_req, &mut ())
        .expect("identical duplicate kerning records must succeed");

    // Repeated kerning records for the same pair with different amounts (including 0 vs non-zero)
    // must fail the import and name the pair.
    for (label, second_amount) in [("nonzero", -3), ("zero", 0)] {
        let conflict_fnt = format!(
            "\
info face=\"ConflictKern\" size=8
common lineHeight=8 base=6
page id=0 file=\"k.png\"
char id=65 x=0 y=0 width=1 height=1 xoffset=0 yoffset=0 xadvance=5 page=0 chnl=15
char id=66 x=1 y=0 width=1 height=1 xoffset=0 yoffset=0 xadvance=5 page=0 chnl=15
kerning first=65 second=66 amount=-2
kerning first=65 second=66 amount={second_amount}
"
        );
        let conflict_path = dir.join(format!("conflict_{label}.fnt"));
        fs::write(&conflict_path, conflict_fnt).expect("write conflict fnt");
        let conflict_req = acacia_import_test_support::requests::execute_request_for(
            AssetId::new(),
            conflict_path.to_string_lossy().to_string(),
            cache.to_string_lossy().to_string(),
            dir.to_string_lossy().to_string(),
            ImporterSettings::empty(),
            ImportTarget::default(),
        );
        let err = BmfontImporter
            .execute(&conflict_req, &mut ())
            .expect_err("conflicting repeated kerning pair must fail")
            .to_string();
        assert!(
            err.contains("(65, 66)"),
            "expected conflicting kerning error for {label} to name pair (65, 66), got: {err}"
        );
    }

    // Direct SFNT compilation with unfinalized BmfontData must also reject conflicting duplicate pairs.
    let mut raw_data = parse_bmfont(same_pair_fnt.as_bytes()).expect("parse base bmfont");
    raw_data.kernings.push(crate::bmfont::BmfontKerning {
        first: 65,
        second: 66,
        amount: -4,
    });
    let sfnt_err = crate::bmfont::sfnt::compile_bmfont_sfnt(&raw_data, 128, |_| Ok(RgbaImage::new(4, 4)))
        .expect_err("build_kern must also reject conflicting repeated kerning pairs");
    assert!(
        sfnt_err.contains("(65, 66)"),
        "expected build_kern error to name pair (65, 66), got: {sfnt_err}"
    );

    // At size=16, scale is 64 (units_per_em = 1024), so kerning amount=-600 scales to -38,400 < i16::MIN (-32,768)
    // and must fail naming the pair and scaled value.
    let kern_overflow_fnt = "\
info face=\"KernOverflow\" size=16
common lineHeight=16 base=12
page id=0 file=\"k.png\"
char id=65 x=0 y=0 width=1 height=1 xoffset=0 yoffset=0 xadvance=16 page=0 chnl=15
char id=66 x=1 y=0 width=1 height=1 xoffset=0 yoffset=0 xadvance=16 page=0 chnl=15
kerning first=65 second=66 amount=-600
";
    let kern_overflow_path = dir.join("kern_overflow.fnt");
    fs::write(&kern_overflow_path, kern_overflow_fnt).expect("write kern_overflow.fnt");
    let kern_overflow_req = acacia_import_test_support::requests::execute_request_for(
        AssetId::new(),
        kern_overflow_path.to_string_lossy().to_string(),
        cache.to_string_lossy().to_string(),
        dir.to_string_lossy().to_string(),
        ImporterSettings::empty(),
        ImportTarget::default(),
    );
    let overflow_err = BmfontImporter
        .execute(&kern_overflow_req, &mut ())
        .expect_err("scaled kerning amount outside i16 must fail")
        .to_string();
    assert!(
        overflow_err.contains("(65, 66)") && overflow_err.contains("-38400") && overflow_err.contains("overflows i16"),
        "expected kerning overflow error naming (65, 66) and -38400, got: {overflow_err}"
    );

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache).ok();
}
