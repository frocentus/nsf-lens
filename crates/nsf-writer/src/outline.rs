//! Change the formulas in the entries of an outline.

use crate::edit::u16_of;

const HEADER: usize = 74;
const PART_COUNT: usize = 4;
const ENTRY: usize = 72;
const ENTRY_EXTRA: usize = 2;
/// Where an entry has the lengths of its parts, in the order of the parts.
const PARTS: [usize; 10] = [16, 20, 24, 28, 32, 36, 56, 58, 18, 22];

// The first word of a part is its type.
const TYPE_RECORD: usize = 1;
const TYPE_FORMULA: usize = 0x600;
/// Behind the type: the length of a record, and that of its formula.
const RECORD_SIZE: usize = 4;
const RECORD_NAME_SIZE: usize = 14;

/// Put a formula into an item of an outline, in the place of the one from
/// `start` on. All lengths that contain it are adjusted. Returns `None`
/// if the item is not as expected.
pub(crate) fn replace_formula(
    data: &mut Vec<u8>,
    is_first: bool,
    start: usize,
    len: usize,
    formula: &[u8],
) -> Option<()> {
    let word = |at: usize| Some(u16_of(data.get(at..at + 2)?, 0));
    let mut entry = 0;
    if is_first {
        entry = HEADER + 2 * word(PART_COUNT)?;
    }
    // The entry with the formula, then the part of it.
    loop {
        let end = entry + ENTRY + word(entry + ENTRY_EXTRA)?;
        if start < end {
            break;
        }
        entry = end;
    }
    let mut part = entry + ENTRY;
    let mut sizes = PARTS.iter().map(|at| entry + at);
    let size = loop {
        let size = sizes.next()?;
        let end = part + word(size)?;
        if (part..end).contains(&start) && start + len <= end {
            break size;
        }
        part = end;
    };
    let mut lengths = vec![entry + ENTRY_EXTRA, size];
    match word(part)? {
        TYPE_FORMULA if start == part + 2 && word(size)? == len + 2 => {}
        TYPE_RECORD => lengths.extend([part + RECORD_SIZE, part + RECORD_NAME_SIZE]),
        _ => return None,
    }
    let mut new_lengths = Vec::new();
    for at in lengths {
        let new = word(at)?.checked_sub(len)? + formula.len();
        new_lengths.push((at, u16::try_from(new).ok()?));
    }
    for (at, new) in new_lengths {
        data[at..at + 2].copy_from_slice(&new.to_le_bytes());
    }
    data.splice(start..start + len, formula.iter().copied());
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(data: &mut [u8], at: usize, value: usize) {
        data[at..at + 2].copy_from_slice(&(value as u16).to_le_bytes());
    }

    /// Two entries, each with a formula for the label and one in a record.
    fn outline(label: &[u8], click: &[u8]) -> Vec<u8> {
        let mut record = vec![0; 28];
        put(&mut record, 0, TYPE_RECORD);
        put(&mut record, RECORD_SIZE, 26 + click.len());
        put(&mut record, RECORD_NAME_SIZE, click.len());
        record.extend(click);
        let mut entry = vec![0; ENTRY];
        put(&mut entry, 0, ENTRY);
        put(&mut entry, ENTRY_EXTRA, 2 + label.len() + record.len());
        put(&mut entry, 16, 2 + label.len());
        put(&mut entry, 20, record.len());
        entry.extend([0, 6]);
        entry.extend(label);
        entry.extend(record);
        let mut out = vec![0; HEADER + 2];
        put(&mut out, PART_COUNT, 1);
        [out, entry.clone(), entry].concat()
    }

    #[test]
    fn lengths_follow_the_formulas() {
        let old = outline(b"label.", b"click");
        let new = outline(b"a longer label", b"c");
        let places = |text: &[u8]| -> Vec<usize> {
            let at = |i: &usize| old[*i..].starts_with(text);
            (0..old.len()).filter(at).collect()
        };
        let mut changes = Vec::new();
        for place in places(b"label.") {
            changes.push((place, 6, &b"a longer label"[..]));
        }
        for place in places(b"click") {
            changes.push((place, 5, b"c"));
        }
        assert_eq!(changes.len(), 4);
        changes.sort_unstable();
        let mut data = old.clone();
        for (start, len, formula) in changes.into_iter().rev() {
            replace_formula(&mut data, true, start, len, formula).unwrap();
        }
        assert!(data == new);

        // Nothing that is not a formula, and nothing too long.
        let mut data = old.clone();
        let label = places(b"label.")[0];
        assert!(replace_formula(&mut data, true, label - 1, 6, b"x").is_none());
        assert!(replace_formula(&mut data, true, label, 5, b"x").is_none());
        assert!(replace_formula(&mut data, true, label, 6, &[0; 70_000]).is_none());
        assert!(replace_formula(&mut data, true, old.len(), 1, b"x").is_none());
        assert!(data == old);
    }
}
