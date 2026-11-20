use super::*;
use wave::Wave;

pub(super) fn read(
    bytes: &[u8],
    count: u32,
    cues: &[u32],
    waves: &[Wave],
    limits: MidiBankOptions,
    storage: &mut Storage,
) -> Result<Vec<MidiInstrument>, AudioError> {
    let mut instruments = Vec::with_capacity(count as usize);
    let mut regions_left = limits.max_regions;
    for chunk in Chunks::new(bytes) {
        if let Some((b"ins ", data)) = chunk?.list()? {
            if instruments.len() >= count as usize {
                return Err(invalid("more DLS instruments than declared"));
            }
            instruments.push(instrument(data, cues, waves, &mut regions_left, storage)?);
        }
    }
    if instruments.len() != count as usize {
        return Err(invalid("fewer DLS instruments than declared"));
    }
    Ok(instruments)
}

fn instrument(
    bytes: &[u8],
    cues: &[u32],
    waves: &[Wave],
    regions_left: &mut u32,
    storage: &mut Storage,
) -> Result<MidiInstrument, AudioError> {
    let (mut header, mut regions, mut art, mut info) = (None, None, None, None);
    for chunk in Chunks::new(bytes) {
        let chunk = chunk?;
        if chunk.kind == b"insh" {
            set_once(&mut header, chunk.data)?;
        }
        match chunk.list()? {
            Some((b"lrgn", data)) => set_once(&mut regions, data)?,
            Some((b"lart", data)) => set_once(&mut art, data)?,
            Some((b"INFO", data)) => set_once(&mut info, data)?,
            _ => {}
        }
    }
    let header = required(header)?;
    let count = u32_at(header, 0)?;
    if count == 0 || count > *regions_left {
        return Err(invalid("DLS region count is empty or exceeds its budget"));
    }
    *regions_left -= count;
    let bank = u32_at(header, 4)?;
    let program = u32_at(header, 8)?;
    if bank & !0x8000_7f7f != 0 || program > 127 {
        return Err(invalid("invalid DLS instrument locale"));
    }
    storage.admit(u64::from(count) * size_of::<MidiRegion>() as u64)?;
    let mut parsed = Vec::with_capacity(count as usize);
    let mut region_count = 0;
    for chunk in Chunks::new(required(regions)?) {
        match chunk?.list()? {
            Some((b"rgn ", data)) => {
                region_count += 1;
                if region_count > count {
                    return Err(invalid("more DLS regions than declared"));
                }
                parsed.push(region(data, cues, waves)?);
            }
            Some((b"rgn2", _)) => {
                region_count += 1;
                if region_count > count {
                    return Err(invalid("more DLS regions than declared"));
                }
            }
            _ => {}
        }
    }
    if region_count != count {
        return Err(invalid("fewer DLS regions than declared"));
    }
    if parsed.is_empty() {
        return Err(unsupported("DLS instrument has no Level 1 regions"));
    }
    Ok(MidiInstrument {
        bank: (((bank >> 8) & 127) * 128 + (bank & 127)) as u16,
        program: program as u8,
        drums: bank & 0x8000_0000 != 0,
        name: info
            .map(|bytes| name(bytes, storage))
            .transpose()?
            .unwrap_or_default(),
        regions: parsed,
        articulation: art.map(articulation::read).transpose()?.unwrap_or_default(),
    })
}

fn name(bytes: &[u8], storage: &mut Storage) -> Result<String, AudioError> {
    let mut name = None;
    for chunk in Chunks::new(bytes) {
        let chunk = chunk?;
        if chunk.kind == b"INAM" {
            set_once(&mut name, chunk.data)?;
        }
    }
    let bytes = name.unwrap_or_default();
    let bytes = &bytes[..bytes
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(bytes.len())];
    if bytes.len() > 4096 {
        return Err(invalid("DLS instrument name is too long"));
    }
    let length = bytes
        .utf8_chunks()
        .map(|chunk| chunk.valid().len() + if chunk.invalid().is_empty() { 0 } else { 3 })
        .sum::<usize>();
    if length > 4096 {
        return Err(invalid("DLS instrument name is too long"));
    }
    storage.admit(length as u64)?;
    let mut name = String::with_capacity(length);
    for chunk in bytes.utf8_chunks() {
        name.push_str(chunk.valid());
        if !chunk.invalid().is_empty() {
            name.push('\u{fffd}');
        }
    }
    Ok(name)
}

fn region(bytes: &[u8], cues: &[u32], waves: &[Wave]) -> Result<MidiRegion, AudioError> {
    let (mut header, mut link, mut options, mut art) = (None, None, None, None);
    for chunk in Chunks::new(bytes) {
        let chunk = chunk?;
        match chunk.kind {
            b"rgnh" => set_once(&mut header, chunk.data)?,
            b"wlnk" => set_once(&mut link, chunk.data)?,
            b"wsmp" => set_once(&mut options, chunk.data)?,
            _ => {
                if let Some((b"lart", data)) = chunk.list()? {
                    set_once(&mut art, data)?;
                }
            }
        }
    }
    let header = required(header)?;
    let key_group = u16_at(header, 10)?;
    let flags = u16_at(header, 8)?;
    if key_group > 15 || flags & !1 != 0 {
        return Err(unsupported(
            "DLS region exclusivity options are unsupported",
        ));
    }
    let link = required(link)?;
    if u16_at(link, 0)? != 0 || u16_at(link, 2)? != 0 || u32_at(link, 4)? != 1 {
        return Err(unsupported(
            "DLS phase-linked or multichannel wave links are unsupported",
        ));
    }
    let cue = cues
        .get(u32_at(link, 8)? as usize)
        .ok_or_else(|| invalid("DLS wave link is outside the pool table"))?;
    let index = waves
        .binary_search_by_key(cue, |wave| wave.offset)
        .map_err(|_| invalid("DLS pool cue is not a wave"))?;
    let sample_options = options
        .map(wave::read_options)
        .transpose()?
        .unwrap_or(waves[index].options);
    sample_options.validate(waves[index].clip.frames)?;
    Ok(MidiRegion {
        keys: range(header, 0)?,
        velocities: range(header, 4)?,
        sample: index as u32,
        sample_options,
        key_group,
        self_non_exclusive: flags & 1 != 0,
        articulation: art.map(articulation::read).transpose()?,
    })
}

fn range(bytes: &[u8], offset: usize) -> Result<MidiKeyRange, AudioError> {
    let low =
        u8::try_from(u16_at(bytes, offset)?).map_err(|_| invalid("DLS range exceeds MIDI keys"))?;
    let high = u8::try_from(u16_at(bytes, offset + 2)?)
        .map_err(|_| invalid("DLS range exceeds MIDI keys"))?;
    let range = MidiKeyRange { low, high };
    range.validate()?;
    Ok(range)
}
