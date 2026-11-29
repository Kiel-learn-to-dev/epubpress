use super::{invalid, number, slice, word, IngestError};

pub(super) fn sections(
    records: &[&[u8]],
    section: usize,
    header: &[u8],
    text: &[u8],
) -> Result<Vec<Vec<u8>>, IngestError> {
    let record = |offset| {
        number(header, offset)
            .filter(|&index| index != 0 && index != u32::MAX as usize)
            .and_then(|index| section.checked_add(index))
    };
    let mut flow = text;
    let fdst = record(192)
        .and_then(|index| records.get(index))
        .filter(|data| data.starts_with(b"FDST"));
    if let Some(fdst) = fdst {
        let bounds = number(fdst, 12)
            .zip(number(fdst, 16))
            .and_then(|(start, end)| text.get(start..end));
        flow = bounds.ok_or_else(|| invalid("phạm vi FDST không hợp lệ"))?;
    } else if number(header, 196).unwrap_or_default() > 1 {
        return Err(invalid("thiếu record FDST"));
    }
    let Some(skeleton_index) = record(252) else {
        return Ok(vec![flow.to_vec()]);
    };
    let mut documents = Vec::new();
    let skeletons = index_entries(records, skeleton_index)
        .ok_or_else(|| invalid("chỉ mục skeleton KF8 không hợp lệ"))?;
    let fragments = record(248)
        .map_or(Some(Vec::new()), |index| index_entries(records, index))
        .ok_or_else(|| invalid("chỉ mục fragment KF8 không hợp lệ"))?;
    let mut fragments = fragments.iter();
    for skeleton in skeletons {
        let parsed = (|| {
            let count = *skeleton.values(1)?.first()?;
            let [start, length, ..] = *skeleton.values(6)? else {
                return None;
            };
            let mut doc = slice(flow, start, length)?.to_vec();
            let mut payload = start.checked_add(length)?;
            for _ in 0..count {
                let frag = fragments.next()?;
                let [_, length, ..] = *frag.values(6)? else {
                    return None;
                };
                let insert = frag.name.parse::<usize>().ok()?.checked_sub(start)?;
                let data = slice(flow, payload, length)?;
                if insert > doc.len() {
                    return None;
                }
                doc.splice(insert..insert, data.iter().copied());
                payload = payload.checked_add(length)?;
            }
            Some(doc)
        })();
        documents
            .push(parsed.ok_or_else(|| invalid("phạm vi skeleton/fragment KF8 không hợp lệ"))?);
    }
    if fragments.next().is_some() {
        return Err(invalid("fragment KF8 không có skeleton tương ứng"));
    }
    Ok(documents)
}

struct Entry<'a> {
    name: &'a str,
    tags: Vec<(u8, Vec<usize>)>,
}

impl Entry<'_> {
    fn values(&self, tag: u8) -> Option<&[usize]> {
        self.tags
            .iter()
            .find(|(id, _)| *id == tag)
            .map(|(_, values)| values.as_slice())
    }
}

fn varint(data: &mut &[u8]) -> Option<usize> {
    let mut value = 0usize;
    for _ in 0..5 {
        let (byte, rest) = data.split_first()?;
        *data = rest;
        value = value
            .checked_mul(128)?
            .checked_add(usize::from(byte & 0x7f))?;
        if byte & 0x80 != 0 {
            return Some(value);
        }
    }
    None
}

fn index_entries<'a>(records: &[&'a [u8]], index: usize) -> Option<Vec<Entry<'a>>> {
    let header = records.get(index)?;
    let tagx = header.get(number(header, 4)?..)?;
    if !header.starts_with(b"INDX") || !tagx.starts_with(b"TAGX") {
        return None;
    }
    let tag_defs = tagx.get(12..number(tagx, 4)?)?;
    let control_count = number(tagx, 8)?;
    let end = (index + 1).checked_add(number(header, 24)?)?;
    let mut entries = Vec::new();
    for record in records.get(index + 1..end)? {
        let idxt = number(record, 20)?;
        let count = number(record, 24)?;
        if !record.starts_with(b"INDX") || slice(record, idxt, 4)? != b"IDXT" {
            return None;
        }
        let offsets = slice(record, idxt + 4, count.checked_mul(2)?)?;
        let mut starts = offsets
            .chunks_exact(2)
            .map(|data| word(data, 0).unwrap())
            .chain(std::iter::once(idxt))
            .peekable();
        while let Some(start) = starts.next() {
            let Some(&end) = starts.peek() else { break };
            let entry = record.get(start..end)?;
            entries.push(parse_entry(entry, tag_defs, control_count)?);
        }
    }
    Some(entries)
}

fn parse_entry<'a>(entry: &'a [u8], defs: &[u8], control_count: usize) -> Option<Entry<'a>> {
    let (&name_len, entry) = entry.split_first()?;
    let (name, entry) = entry.split_at_checked(usize::from(name_len))?;
    let (control, mut payload) = entry.split_at_checked(control_count)?;
    let mut control_index = 0;
    let mut pending = Vec::new();
    for def in defs.chunks_exact(4) {
        let [tag, arity, mask, end] = [def[0], def[1], def[2], def[3]];
        if end & 1 != 0 {
            control_index += 1;
            continue;
        }
        let bits = *control.get(control_index)? & mask;
        if bits != 0 {
            let variable = bits == mask && mask.count_ones() > 1;
            let count = if variable {
                varint(&mut payload)?
            } else {
                ((bits >> mask.trailing_zeros()) as usize).checked_mul(usize::from(arity))?
            };
            pending.push((tag, variable, count));
        }
    }
    let mut tags = Vec::new();
    for (tag, variable, count) in pending {
        let values = if variable {
            let (mut bytes, rest) = payload.split_at_checked(count)?;
            payload = rest;
            let mut values = Vec::new();
            while !bytes.is_empty() {
                values.push(varint(&mut bytes)?);
            }
            values
        } else {
            (0..count)
                .map(|_| varint(&mut payload))
                .collect::<Option<Vec<_>>>()?
        };
        tags.push((tag, values));
    }
    Some(Entry {
        name: str::from_utf8(name).ok()?,
        tags,
    })
}
