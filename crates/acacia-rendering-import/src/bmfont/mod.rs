//! AngelCode BMFont (`.fnt`) parser supporting Text, XML (`quick-xml`),
//! and Binary v3 (`BMF\x03`) formats with strict structural and work bounds.

use std::collections::BTreeMap;

use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, XmlVersion};

pub(crate) const MAX_BMFONT_FILE_BYTES: u64 = 16 * 1024 * 1024;
pub(crate) const MAX_BMFONT_PAGES: usize = 64;
pub(crate) const MAX_BMFONT_CHARS: usize = 65_534;
pub(crate) const MAX_BMFONT_KERNINGS: usize = 65_535;
pub(crate) const MAX_BMFONT_METRIC_PX: u16 = 4_096;
pub(crate) const MAX_BMFONT_FACE_BYTES: usize = 256;
pub(crate) const MAX_BMFONT_TOTAL_GLYPH_PIXELS: u64 = 32 * 1024 * 1024;

#[derive(Debug, Clone)]
pub(crate) struct BmfontData {
    pub face: String,
    pub size_px: u16,
    pub bold: bool,
    pub italic: bool,
    pub line_height: u16,
    pub base: u16,
    pub pages: BTreeMap<u16, String>,
    pub chars: Vec<BmfontChar>,
    pub kernings: Vec<BmfontKerning>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct BmfontChar {
    pub id: u32,
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub height: u16,
    pub xoffset: i16,
    pub yoffset: i16,
    pub xadvance: i16,
    pub page: u16,
    pub chnl: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct BmfontKerning {
    pub first: u32,
    pub second: u32,
    pub amount: i16,
}

pub(crate) fn parse_bmfont(bytes: &[u8]) -> Result<BmfontData, String> {
    if bytes.is_empty() {
        return Err("BMFont file is empty".to_string());
    }
    if (bytes.len() as u64) > MAX_BMFONT_FILE_BYTES {
        return Err(format!(
            "BMFont file size {} exceeds maximum {MAX_BMFONT_FILE_BYTES} bytes",
            bytes.len()
        ));
    }
    if bytes.starts_with(b"BMF") {
        return parse_binary_bmfont(bytes);
    }
    let text = std::str::from_utf8(bytes).map_err(|err| format!("BMFont text is not valid UTF-8: {err}"))?;
    let trimmed = text.trim_start_matches('\u{FEFF}').trim_start();
    if trimmed.starts_with('<') {
        parse_xml_bmfont(trimmed)
    } else {
        parse_text_bmfont(trimmed)
    }
}

fn finalize_bmfont(mut data: BmfontData) -> Result<BmfontData, String> {
    if data.face.trim().is_empty() {
        data.face = "BMFont".to_string();
    }
    if data.face.len() > MAX_BMFONT_FACE_BYTES {
        return Err(format!(
            "BMFont face name length {} exceeds maximum {MAX_BMFONT_FACE_BYTES} bytes",
            data.face.len()
        ));
    }
    if data.line_height == 0 {
        if data.size_px == 0 {
            return Err("BMFont must declare a positive lineHeight or size".to_string());
        }
        data.line_height = data.size_px;
    }
    if data.size_px == 0 {
        data.size_px = data.line_height;
    }
    if data.base == 0 {
        data.base = data.line_height;
    }
    if data.size_px > MAX_BMFONT_METRIC_PX
        || data.line_height > MAX_BMFONT_METRIC_PX
        || data.base > MAX_BMFONT_METRIC_PX
    {
        return Err(format!(
            "BMFont metrics (size={}, lineHeight={}, base={}) exceed maximum {MAX_BMFONT_METRIC_PX}",
            data.size_px, data.line_height, data.base
        ));
    }
    if data.pages.is_empty() {
        return Err("BMFont declares no texture pages".to_string());
    }
    if data.chars.is_empty() {
        return Err("BMFont declares no glyphs".to_string());
    }
    let mut total_glyph_pixels = 0u64;
    for ch in &data.chars {
        if char::from_u32(ch.id).is_none() {
            return Err(format!("BMFont glyph id {} is not a valid Unicode scalar value", ch.id));
        }
        if !data.pages.contains_key(&ch.page) {
            return Err(format!("BMFont glyph {} references undeclared page {}", ch.id, ch.page));
        }
        let area = u64::from(ch.width) * u64::from(ch.height);
        total_glyph_pixels = total_glyph_pixels.saturating_add(area);
        if total_glyph_pixels > MAX_BMFONT_TOTAL_GLYPH_PIXELS {
            return Err(format!(
                "BMFont total glyph pixel area exceeds maximum {MAX_BMFONT_TOTAL_GLYPH_PIXELS}"
            ));
        }
    }
    data.chars.sort_by_key(|c| c.id);
    for pair in data.chars.windows(2) {
        if pair[0].id == pair[1].id {
            return Err(format!("BMFont defines duplicate glyph id {}", pair[0].id));
        }
    }
    data.kernings.sort_by_key(|k| (k.first, k.second));
    for pair in data.kernings.windows(2) {
        if pair[0].first == pair[1].first && pair[0].second == pair[1].second && pair[0].amount != pair[1].amount {
            return Err(format!(
                "BMFont defines conflicting kerning amounts ({} vs {}) for pair ({}, {})",
                pair[0].amount, pair[1].amount, pair[0].first, pair[0].second
            ));
        }
    }
    data.kernings.dedup_by_key(|k| (k.first, k.second));
    data.kernings.retain(|k| k.amount != 0);
    Ok(data)
}

fn insert_bounded_page(pages: &mut BTreeMap<u16, String>, id: u16, file: String) -> Result<(), String> {
    if pages.contains_key(&id) {
        return Err(format!("BMFont defines duplicate page id {id}"));
    }
    if pages.len() >= MAX_BMFONT_PAGES {
        return Err(format!("BMFont page count exceeds maximum {MAX_BMFONT_PAGES}"));
    }
    pages.insert(id, file);
    Ok(())
}

fn push_bounded_char(chars: &mut Vec<BmfontChar>, ch: BmfontChar) -> Result<(), String> {
    if chars.len() >= MAX_BMFONT_CHARS {
        return Err(format!("BMFont glyph count exceeds maximum {MAX_BMFONT_CHARS}"));
    }
    chars.push(ch);
    Ok(())
}

fn push_bounded_kerning(kernings: &mut Vec<BmfontKerning>, kerning: BmfontKerning) -> Result<(), String> {
    if kernings.len() >= MAX_BMFONT_KERNINGS {
        return Err(format!("BMFont kerning count exceeds maximum {MAX_BMFONT_KERNINGS}"));
    }
    kernings.push(kerning);
    Ok(())
}

fn parse_size_px(raw: &str) -> Result<u16, String> {
    let parsed = parse_i32(raw, "info.size")?;
    let abs = parsed.unsigned_abs();
    if abs > u32::from(MAX_BMFONT_METRIC_PX) {
        return Err(format!(
            "BMFont info.size {parsed} exceeds maximum {MAX_BMFONT_METRIC_PX}"
        ));
    }
    Ok(abs as u16)
}

fn apply_record_attrs(tag: &str, attrs: &BTreeMap<String, String>, data: &mut BmfontData) -> Result<(), String> {
    match tag {
        "info" => {
            if let Some(face) = attrs.get("face") {
                data.face = face.clone();
            }
            if let Some(size) = attrs.get("size") {
                data.size_px = parse_size_px(size)?;
            }
            if let Some(bold) = attrs.get("bold") {
                data.bold = parse_i32(bold, "info.bold")? != 0;
            }
            if let Some(italic) = attrs.get("italic") {
                data.italic = parse_i32(italic, "info.italic")? != 0;
            }
        }
        "common" => {
            if let Some(lh) = attrs.get("lineHeight") {
                data.line_height = parse_u16(lh, "common.lineHeight")?;
            }
            if let Some(base) = attrs.get("base") {
                data.base = parse_u16(base, "common.base")?;
            }
        }
        "page" => {
            let id = parse_u16(req(attrs, "id", "page")?, "page.id")?;
            let file = req(attrs, "file", "page")?.clone();
            insert_bounded_page(&mut data.pages, id, file)?;
        }
        "char" => {
            push_bounded_char(&mut data.chars, parse_char_attrs(attrs)?)?;
        }
        "kerning" => {
            let first = parse_u32(req(attrs, "first", "kerning")?, "kerning.first")?;
            let second = parse_u32(req(attrs, "second", "kerning")?, "kerning.second")?;
            let amount = parse_i16(req(attrs, "amount", "kerning")?, "kerning.amount")?;
            push_bounded_kerning(&mut data.kernings, BmfontKerning { first, second, amount })?;
        }
        _ => {}
    }
    Ok(())
}

fn parse_text_bmfont(text: &str) -> Result<BmfontData, String> {
    let mut data = BmfontData {
        face: String::new(),
        size_px: 0,
        bold: false,
        italic: false,
        line_height: 0,
        base: 0,
        pages: BTreeMap::new(),
        chars: Vec::new(),
        kernings: Vec::new(),
    };
    let mut saw_header = false;

    for (line_no, raw_line) in text.lines().enumerate() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let (tag, rest) = split_first_token(line);
        match tag {
            "info" | "common" => {
                saw_header = true;
                let attrs = parse_kv_pairs(rest, line_no + 1)?;
                apply_record_attrs(tag, &attrs, &mut data)?;
            }
            "page" | "char" | "kerning" => {
                let attrs = parse_kv_pairs(rest, line_no + 1)?;
                apply_record_attrs(tag, &attrs, &mut data)?;
            }
            "chars" | "kernings" => {}
            other => {
                return Err(format!("unknown BMFont record '{other}' on line {}", line_no + 1));
            }
        }
    }

    if !saw_header {
        return Err("BMFont text file is missing 'info' and 'common' records".to_string());
    }
    finalize_bmfont(data)
}

fn parse_xml_bmfont(xml: &str) -> Result<BmfontData, String> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);

    let mut data = BmfontData {
        face: String::new(),
        size_px: 0,
        bold: false,
        italic: false,
        line_height: 0,
        base: 0,
        pages: BTreeMap::new(),
        chars: Vec::new(),
        kernings: Vec::new(),
    };
    let mut saw_font = false;

    loop {
        match reader.read_event() {
            Ok(Event::Start(ref elem) | Event::Empty(ref elem)) => {
                handle_xml_element(elem, &mut saw_font, &mut data)?;
            }
            Ok(Event::Eof) => break,
            Err(err) => return Err(format!("invalid BMFont XML: {err}")),
            _ => {}
        }
    }

    if !saw_font {
        return Err("BMFont XML file is missing '<font>' root element".to_string());
    }
    finalize_bmfont(data)
}

fn handle_xml_element(elem: &BytesStart<'_>, saw_font: &mut bool, data: &mut BmfontData) -> Result<(), String> {
    match elem.name().as_ref() {
        "font" => *saw_font = true,
        "pages" | "chars" | "kernings" => {}
        tag @ ("info" | "common" | "page" | "char" | "kerning") => {
            let attrs = read_xml_attrs(elem)?;
            apply_record_attrs(tag, &attrs, data)?;
        }
        other => {
            return Err(format!("unknown BMFont XML element '<{other}>'"));
        }
    }
    Ok(())
}

fn read_xml_attrs(elem: &BytesStart<'_>) -> Result<BTreeMap<String, String>, String> {
    let mut map = BTreeMap::new();
    for attr in elem.attributes() {
        let attr = attr.map_err(|err| format!("invalid BMFont XML attribute: {err}"))?;
        let key = attr.key.as_ref();
        let val = attr
            .normalized_value(XmlVersion::Implicit1_0)
            .map_err(|err| format!("invalid BMFont XML attribute '{key}': {err}"))?;
        map.insert(key.to_string(), val.into_owned());
    }
    Ok(map)
}

fn parse_binary_bmfont(bytes: &[u8]) -> Result<BmfontData, String> {
    if bytes.len() < 4 || &bytes[0..3] != b"BMF" {
        return Err("invalid binary BMFont magic".to_string());
    }
    let version = bytes[3];
    if version != 3 {
        return Err(format!("unsupported binary BMFont version {version}; expected 3"));
    }
    let mut data = BmfontData {
        face: String::new(),
        size_px: 0,
        bold: false,
        italic: false,
        line_height: 0,
        base: 0,
        pages: BTreeMap::new(),
        chars: Vec::new(),
        kernings: Vec::new(),
    };
    let mut pos = 4usize;
    while pos < bytes.len() {
        if pos + 5 > bytes.len() {
            return Err("truncated binary BMFont block header".to_string());
        }
        let block_type = bytes[pos];
        let block_size = usize::try_from(u32::from_le_bytes([
            bytes[pos + 1],
            bytes[pos + 2],
            bytes[pos + 3],
            bytes[pos + 4],
        ]))
        .map_err(|_| "binary BMFont block size overflows usize".to_string())?;
        pos += 5;
        let block_end = pos
            .checked_add(block_size)
            .filter(|&end| end <= bytes.len())
            .ok_or_else(|| format!("truncated binary BMFont block {block_type}"))?;
        let block = &bytes[pos..block_end];
        pos = block_end;

        match block_type {
            1 => {
                if block.len() < 15 {
                    return Err("binary BMFont info block is shorter than 15 bytes".to_string());
                }
                let font_size = i16::from_le_bytes([block[0], block[1]]);
                let size_abs = font_size.unsigned_abs();
                if size_abs > MAX_BMFONT_METRIC_PX {
                    return Err(format!(
                        "binary BMFont font size {size_abs} exceeds maximum {MAX_BMFONT_METRIC_PX}"
                    ));
                }
                data.size_px = size_abs;
                let bit_field = block[2];
                data.italic = (bit_field & 0x20) != 0;
                data.bold = (bit_field & 0x10) != 0;
                let name_bytes = &block[14..];
                let nul = name_bytes.iter().position(|&b| b == 0).unwrap_or(name_bytes.len());
                data.face = std::str::from_utf8(&name_bytes[..nul])
                    .map_err(|e| format!("invalid UTF-8 face name in binary BMFont: {e}"))?
                    .to_string();
            }
            2 => {
                if block.len() < 15 {
                    return Err("binary BMFont common block is shorter than 15 bytes".to_string());
                }
                data.line_height = u16::from_le_bytes([block[0], block[1]]);
                data.base = u16::from_le_bytes([block[2], block[3]]);
            }
            3 => {
                for (idx, raw) in block.split(|&b| b == 0).enumerate() {
                    if raw.is_empty() {
                        continue;
                    }
                    let page_id = u16::try_from(idx).map_err(|_| "too many BMFont pages".to_string())?;
                    let name = std::str::from_utf8(raw)
                        .map_err(|e| format!("invalid UTF-8 page name in binary BMFont: {e}"))?
                        .to_string();
                    insert_bounded_page(&mut data.pages, page_id, name)?;
                }
            }
            4 => {
                if !block.len().is_multiple_of(20) {
                    return Err("binary BMFont chars block size is not a multiple of 20".to_string());
                }
                let record_count = block.len() / 20;
                if record_count > MAX_BMFONT_CHARS.saturating_sub(data.chars.len()) {
                    return Err(format!("BMFont glyph count exceeds maximum {MAX_BMFONT_CHARS}"));
                }
                data.chars
                    .try_reserve(record_count)
                    .map_err(|err| format!("BMFont glyph table allocation failed: {err}"))?;
                for rec in block.as_chunks::<20>().0 {
                    push_bounded_char(
                        &mut data.chars,
                        BmfontChar {
                            id: u32::from_le_bytes([rec[0], rec[1], rec[2], rec[3]]),
                            x: u16::from_le_bytes([rec[4], rec[5]]),
                            y: u16::from_le_bytes([rec[6], rec[7]]),
                            width: u16::from_le_bytes([rec[8], rec[9]]),
                            height: u16::from_le_bytes([rec[10], rec[11]]),
                            xoffset: i16::from_le_bytes([rec[12], rec[13]]),
                            yoffset: i16::from_le_bytes([rec[14], rec[15]]),
                            xadvance: i16::from_le_bytes([rec[16], rec[17]]),
                            page: u16::from(rec[18]),
                            chnl: rec[19],
                        },
                    )?;
                }
            }
            5 => {
                if !block.len().is_multiple_of(10) {
                    return Err("binary BMFont kerning block size is not a multiple of 10".to_string());
                }
                let record_count = block.len() / 10;
                if record_count > MAX_BMFONT_KERNINGS.saturating_sub(data.kernings.len()) {
                    return Err(format!("BMFont kerning count exceeds maximum {MAX_BMFONT_KERNINGS}"));
                }
                for rec in block.as_chunks::<10>().0 {
                    let first = u32::from_le_bytes([rec[0], rec[1], rec[2], rec[3]]);
                    let second = u32::from_le_bytes([rec[4], rec[5], rec[6], rec[7]]);
                    let amount = i16::from_le_bytes([rec[8], rec[9]]);
                    push_bounded_kerning(&mut data.kernings, BmfontKerning { first, second, amount })?;
                }
            }
            other => {
                return Err(format!("unknown binary BMFont block type {other}"));
            }
        }
    }
    finalize_bmfont(data)
}

fn parse_char_attrs(attrs: &BTreeMap<String, String>) -> Result<BmfontChar, String> {
    Ok(BmfontChar {
        id: parse_u32(req(attrs, "id", "char")?, "char.id")?,
        x: parse_u16(req(attrs, "x", "char")?, "char.x")?,
        y: parse_u16(req(attrs, "y", "char")?, "char.y")?,
        width: parse_u16(req(attrs, "width", "char")?, "char.width")?,
        height: parse_u16(req(attrs, "height", "char")?, "char.height")?,
        xoffset: parse_i16(req(attrs, "xoffset", "char")?, "char.xoffset")?,
        yoffset: parse_i16(req(attrs, "yoffset", "char")?, "char.yoffset")?,
        xadvance: parse_i16(req(attrs, "xadvance", "char")?, "char.xadvance")?,
        page: attrs
            .get("page")
            .map(|v| parse_u16(v, "char.page"))
            .transpose()?
            .unwrap_or(0),
        chnl: attrs
            .get("chnl")
            .map(|v| parse_u8(v, "char.chnl"))
            .transpose()?
            .unwrap_or(15),
    })
}

fn split_first_token(s: &str) -> (&str, &str) {
    let bytes = s.as_bytes();
    let mut end = 0;
    while end < bytes.len() && !bytes[end].is_ascii_whitespace() {
        end += 1;
    }
    (&s[..end], s[end..].trim_start())
}

fn parse_kv_pairs(input: &str, line_no: usize) -> Result<BTreeMap<String, String>, String> {
    let mut map = BTreeMap::new();
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let key_start = i;
        while i < bytes.len() && bytes[i] != b'=' && !bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let key = &input[key_start..i];
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'=' {
            return Err(format!("expected '=' after '{key}' in BMFont (line {line_no})"));
        }
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            return Err(format!("missing value for '{key}' in BMFont (line {line_no})"));
        }
        let value = if bytes[i] == b'"' || bytes[i] == b'\'' {
            let quote = bytes[i];
            i += 1;
            let val_start = i;
            while i < bytes.len() && bytes[i] != quote {
                i += 1;
            }
            if i >= bytes.len() {
                return Err(format!("unterminated quoted value for '{key}' in BMFont"));
            }
            let v = &input[val_start..i];
            i += 1;
            v.to_string()
        } else {
            let val_start = i;
            while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            input[val_start..i].to_string()
        };
        map.insert(key.to_string(), value);
    }
    Ok(map)
}

fn req<'a>(attrs: &'a BTreeMap<String, String>, key: &str, section: &str) -> Result<&'a String, String> {
    attrs
        .get(key)
        .ok_or_else(|| format!("BMFont '{section}' record is missing required field '{key}'"))
}

fn parse_i32(raw: &str, field: &str) -> Result<i32, String> {
    raw.parse::<i32>()
        .map_err(|e| format!("invalid BMFont {field} '{raw}': {e}"))
}

fn parse_u32(raw: &str, field: &str) -> Result<u32, String> {
    raw.parse::<u32>()
        .map_err(|e| format!("invalid BMFont {field} '{raw}': {e}"))
}

fn parse_u16(raw: &str, field: &str) -> Result<u16, String> {
    raw.parse::<u16>()
        .map_err(|e| format!("invalid BMFont {field} '{raw}': {e}"))
}

fn parse_i16(raw: &str, field: &str) -> Result<i16, String> {
    raw.parse::<i16>()
        .map_err(|e| format!("invalid BMFont {field} '{raw}': {e}"))
}

fn parse_u8(raw: &str, field: &str) -> Result<u8, String> {
    raw.parse::<u8>()
        .map_err(|e| format!("invalid BMFont {field} '{raw}': {e}"))
}

pub(crate) mod sfnt;
