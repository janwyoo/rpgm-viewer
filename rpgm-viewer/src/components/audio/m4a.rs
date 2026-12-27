//! Small, dependency-free helper for a decoder limitation in upstream audio
//! playback.
//!
//! Some M4A files in this game store `mdat` before `moov` (the audio index is
//! at the end, not "faststart"). The decrypted bytes are valid AAC/MP4, but
//! rodio/symphonia's in-memory probe does not recognise that layout. Moving
//! the `moov` atom in front of `mdat` fixes probing; because media data moves
//! later by exactly `moov.len()`, absolute sample offsets in `stco`/`co64`
//! are adjusted by the same amount.
//!
//! This is only an in-memory layout change for playback. It never changes the
//! encrypted source file. Files that already start with `moov` are returned
//! untouched.

#[derive(Clone, Copy)]
struct Atom {
    start: usize,
    size: usize,
    kind: [u8; 4],
}

fn atom_at(data: &[u8], start: usize, end: usize) -> Option<Atom> {
    if end.checked_sub(start)? < 8 {
        return None;
    }
    let kind = data[start + 4..start + 8].try_into().ok()?;
    let size32 = u32::from_be_bytes(data[start..start + 4].try_into().ok()?) as u64;
    let (header, size64) = match size32 {
        0 => (8u64, (end - start) as u64),
        1 => {
            if end - start < 16 {
                return None;
            }
            (16u64, u64::from_be_bytes(data[start + 8..start + 16].try_into().ok()?))
        }
        value => (8u64, value),
    };
    let available = (end - start) as u64;
    if size64 < header || size64 > available {
        return None;
    }
    Some(Atom {
        start,
        size: usize::try_from(size64).ok()?,
        kind,
    })
}

fn top_level_atoms(data: &[u8]) -> Option<Vec<Atom>> {
    let mut atoms = Vec::new();
    let mut pos = 0usize;
    while pos < data.len() {
        let atom = atom_at(data, pos, data.len())?;
        pos += atom.size;
        atoms.push(atom);
    }
    (pos == data.len() && !atoms.is_empty()).then_some(atoms)
}

fn children<'a>(data: &'a [u8], atom: Atom) -> Option<impl Iterator<Item = Atom> + 'a> {
    let header = if u32::from_be_bytes(data[atom.start..atom.start + 4].try_into().ok()?) == 1 {
        16
    } else {
        8
    };
    let mut atoms = Vec::new();
    let mut pos = atom.start + header;
    let end = atom.start + atom.size;
    while pos < end {
        let child = atom_at(data, pos, end)?;
        pos += child.size;
        atoms.push(child);
    }
    (pos == end).then_some(atoms.into_iter())
}

/// Find byte ranges of `stco`/`co64` boxes inside `moov`. Only the standard
/// sample-table container chain is descended; unrelated metadata is ignored.
fn collect_chunk_tables(
    data: &[u8],
    parent: Atom,
    tables: &mut Vec<(Atom, bool)>,
) -> Option<()> {
    for child in children(data, parent)? {
        match &child.kind {
            b"stco" => tables.push((child, false)),
            b"co64" => tables.push((child, true)),
            b"trak" | b"mdia" | b"minf" | b"stbl" => {
                collect_chunk_tables(data, child, tables)?;
            }
            _ => {}
        }
    }
    Some(())
}

fn add_to_chunk_offsets(
    moov: &mut [u8],
    insertion: u64,
    delta: u64,
) -> Option<()> {
    let header_size = |data: &[u8], atom: Atom| -> Option<usize> {
        if u32::from_be_bytes(data[atom.start..atom.start + 4].try_into().ok()?) == 1 {
            Some(16)
        } else {
            Some(8)
        }
    };

    // Children offsets are relative to `moov[..]`; the outer Atom only
    // describes the whole buffer.
    let outer = atom_at(moov, 0, moov.len())?;
    let mut tables = Vec::new();
    collect_chunk_tables(moov, outer, &mut tables)?;
    let mut adjusted_any = false;

    for (atom, is_64) in tables {
        let header = header_size(moov, atom)?;
        let payload = atom.start + header;
        let end = atom.start + atom.size;
        // FullBox version/flags (4), entry_count (4), then fixed-width offsets.
        if payload + 8 > end {
            return None;
        }
        let count = u32::from_be_bytes(moov[payload + 4..payload + 8].try_into().ok()?) as usize;
        let width = if is_64 { 8 } else { 4 };
        let start = payload + 8;
        let needed = count.checked_mul(width)?;
        if start.checked_add(needed)? > end {
            return None;
        }
        for index in 0..count {
            let p = start + index * width;
            let old = if is_64 {
                u64::from_be_bytes(moov[p..p + 8].try_into().ok()?)
            } else {
                u32::from_be_bytes(moov[p..p + 4].try_into().ok()?) as u64
            };
            // Only media bytes that were after the insertion point shift.
            if old < insertion {
                continue;
            }
            let new = old.checked_add(delta)?;
            if is_64 {
                moov[p..p + 8].copy_from_slice(&new.to_be_bytes());
            } else {
                let new32 = u32::try_from(new).ok()?;
                moov[p..p + 4].copy_from_slice(&new32.to_be_bytes());
            }
            adjusted_any = true;
        }
    }
    adjusted_any.then_some(())
}

/// Return a faststart-style copy when the decrypted MP4 has `mdat` before
/// `moov`, otherwise return the original buffer. Any unexpected/unsupported
/// structure is left completely untouched (the decoder then reports its
/// normal error instead of receiving a damaged buffer).
pub fn normalize_for_rodio(mut data: Vec<u8>) -> Vec<u8> {
    let Some(atoms) = top_level_atoms(&data) else {
        return data;
    };
    let Some(ftyp) = atoms.first().filter(|atom| &atom.kind == b"ftyp") else {
        return data;
    };
    let Some(moov_index) = atoms.iter().position(|atom| &atom.kind == b"moov") else {
        return data;
    };
    let Some(mdat_index) = atoms.iter().position(|atom| &atom.kind == b"mdat") else {
        return data;
    };
    if moov_index < mdat_index {
        return data;
    }

    let moov = atoms[moov_index];
    let insertion = ftyp.start + ftyp.size;
    let Ok(delta) = u64::try_from(moov.size) else {
        return data;
    };
    if add_to_chunk_offsets(
        &mut data[moov.start..moov.start + moov.size],
        insertion as u64,
        delta,
    )
    .is_none()
    {
        return data;
    }

    let mut normalized = Vec::with_capacity(data.len());
    normalized.extend_from_slice(&data[..insertion]);
    normalized.extend_from_slice(&data[moov.start..moov.start + moov.size]);
    normalized.extend_from_slice(&data[insertion..moov.start]);
    normalized.extend_from_slice(&data[moov.start + moov.size..]);
    normalized
}

#[cfg(test)]
mod tests {
    use super::*;

    fn atom(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(8 + payload.len());
        out.extend_from_slice(&(8u32 + payload.len() as u32).to_be_bytes());
        out.extend_from_slice(kind);
        out.extend_from_slice(payload);
        out
    }

    fn table_container(kind: &[u8; 4], child: Vec<u8>) -> Vec<u8> {
        atom(kind, &child)
    }

    fn chunk_table(kind: &[u8; 4], values: &[u64]) -> Vec<u8> {
        let mut payload = vec![0u8; 4]; // version + flags
        payload.extend_from_slice(&(values.len() as u32).to_be_bytes());
        for &value in values {
            if kind == b"stco" {
                payload.extend_from_slice(&(value as u32).to_be_bytes());
            } else {
                payload.extend_from_slice(&value.to_be_bytes());
            }
        }
        atom(kind, &payload)
    }

    fn synthetic_non_faststart(co64: bool) -> Vec<u8> {
        let table = if co64 {
            chunk_table(b"co64", &[40, 48])
        } else {
            chunk_table(b"stco", &[40, 48])
        };
        let stbl = table_container(b"stbl", table);
        let minf = table_container(b"minf", stbl);
        let mdia = table_container(b"mdia", minf);
        let trak = table_container(b"trak", mdia);
        let moov = atom(b"moov", &trak);
        let ftyp = atom(b"ftyp", b"isom\0\0\0\0isom");
        let mdat = atom(b"mdat", &[0xAA; 32]);
        let mut out = Vec::new();
        out.extend_from_slice(&ftyp);
        out.extend_from_slice(&mdat);
        out.extend_from_slice(&moov);
        out
    }

    #[test]
    fn moves_moov_before_mdat_and_adjusts_stco() {
        let original = synthetic_non_faststart(false);
        let moov_len = original.len() - 60;
        let normalized = normalize_for_rodio(original.clone());
        let atoms = top_level_atoms(&normalized).unwrap();
        let kinds: Vec<_> = atoms.iter().map(|a| a.kind).collect();
        assert_eq!(kinds, [*b"ftyp", *b"moov", *b"mdat"]);
        assert_eq!(normalized.len(), original.len());
        assert_eq!(normalized[normalized.len() - 32..], [0xAA; 32]);
        // Locate stco and check both 32-bit chunk offsets were moved forward.
        let p = normalized.windows(4).position(|w| w == b"stco").unwrap();
        let entries = p + 4 + 8;
        assert_eq!(u32::from_be_bytes(normalized[entries..entries + 4].try_into().unwrap()), 40 + moov_len as u32);
        assert_eq!(u32::from_be_bytes(normalized[entries + 4..entries + 8].try_into().unwrap()), 48 + moov_len as u32);
    }

    #[test]
    fn moves_moov_before_mdat_and_adjusts_co64() {
        let original = synthetic_non_faststart(true);
        let moov_len = original.len() - 60;
        let normalized = normalize_for_rodio(original.clone());
        let p = normalized.windows(4).position(|w| w == b"co64").unwrap();
        let entries = p + 4 + 8;
        assert_eq!(u64::from_be_bytes(normalized[entries..entries + 8].try_into().unwrap()), 40 + moov_len as u64);
        assert_eq!(u64::from_be_bytes(normalized[entries + 8..entries + 16].try_into().unwrap()), 48 + moov_len as u64);
    }

    #[test]
    fn already_faststart_or_unrelated_data_is_untouched() {
        let ftyp = atom(b"ftyp", b"isom\0\0\0\0isom");
        let moov = atom(b"moov", b"not parsed here");
        let mdat = atom(b"mdat", b"payload");
        let mut fast = ftyp.clone();
        fast.extend_from_slice(&moov);
        fast.extend_from_slice(&mdat);
        assert_eq!(normalize_for_rodio(fast.clone()), fast);
        assert_eq!(normalize_for_rodio(b"RIFF....WAVE".to_vec()), b"RIFF....WAVE");
        let mut broken = ftyp;
        broken.extend_from_slice(&mdat);
        broken.extend_from_slice(&moov);
        assert_eq!(normalize_for_rodio(broken.clone()), broken, "unknown moov layout left untouched");
    }
}

