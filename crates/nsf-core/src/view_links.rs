//! What a view points to: image resources for its background and its twisties, and other
//! views that a click on the title of a column opens.

use crate::form_items::{quoted, unquoted, NONE};
use crate::pictures::{ImageKind, ImageLook};
use crate::{Database, DesignKind, Formula, Locale, NoteClass, Result, ViewOptions};

/// The record with the name of an image resource, or a formula for it.
const RESOURCE: [u8; 2] = [0xF6, 0xFF];
const HEAD: usize = 4;
const UNID: usize = 16;

/// What the text says about such a record, which is not empty: a name between quotes, or
/// a formula whose lines are behind an empty one.
pub(crate) fn image_text(record: &[u8]) -> String {
    let unknown = || ViewOptions::UNKNOWN.to_owned();
    let size = record
        .get(2..HEAD)
        .map_or(0, |s| usize::from(u16::from_le_bytes([s[0], s[1]])));
    let look = ImageLook {
        resource: record.get(HEAD..size).unwrap_or_default().to_vec(),
        ..ImageLook::default()
    };
    match look.kind() {
        ImageKind::Resource => quoted(&look.resource()),
        ImageKind::Computed => match look.formula().map(Formula::from_compiled) {
            Some(Ok(formula)) => {
                let text = formula.source(&Locale::us());
                let is_strange = |c: char| c.is_control() && !"\n\t".contains(c);
                match text.contains(is_strange) {
                    true => unknown(),
                    false => format!("\n{text}"),
                }
            }
            _ => unknown(),
        },
        ImageKind::Embedded => unknown(),
    }
}

/// The record for a name between quotes, or nothing for `none`.
pub(crate) fn image_record(value: &str) -> std::result::Result<Vec<u8>, String> {
    if value == NONE || value.is_empty() {
        return Ok(Vec::new());
    }
    let name = unquoted(value).ok_or_else(|| {
        format!(
            "'{value}' is not the name of an image resource between quotes, as in \"logo.gif\"; a \
             formula for it is in the lines below, which start with 4 spaces"
        )
    })?;
    Ok(record(&ImageLook::new(name)?))
}

/// The same with a compiled formula that has the name as its result.
pub(crate) fn computed_image_record(formula: &[u8]) -> std::result::Result<Vec<u8>, String> {
    let mut look = ImageLook::new("")?;
    look.set_formula(formula)?;
    if look.resource.len() + HEAD >= usize::from(u16::MAX) {
        return Err("the formula for the image is too long".into());
    }
    Ok(record(&look))
}

fn record(look: &ImageLook) -> Vec<u8> {
    let size = (look.resource.len() + HEAD) as u16;
    let mut out = [&RESOURCE[..], &size.to_le_bytes(), &look.resource].concat();
    out.resize(out.len().next_multiple_of(2), 0);
    out
}

/// A universal ID as it is stored, from the form that Notes shows. `None` if this is none.
pub fn stored_unid(text: &str) -> Option<[u8; UNID]> {
    if text.len() != 2 * UNID || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut out = [0; UNID];
    for (i, byte) in out.iter_mut().enumerate() {
        // Both halves are stored with the last byte first.
        let at = 2 * (i / 8 * 8 + 7 - i % 8);
        *byte = u8::from_str_radix(&text[at..at + 2], 16).ok()?;
    }
    Some(out)
}

impl Database {
    /// The universal IDs of all views and folders, with their titles and aliases.
    pub fn view_names(&self) -> Result<Vec<(String, Vec<String>)>> {
        let mut all = Vec::new();
        for note in self.enumerate_notes()?.notes {
            let is_view = note.header.note_class.0 & NoteClass::VIEW != 0;
            if !is_view || note.in_trash || note.header.is_likely_deletion_stub() {
                continue;
            }
            let source = self.design_source(&note);
            let kinds = [DesignKind::View, DesignKind::Folder];
            if let Some(source) = source.filter(|s| kinds.contains(&s.kind)) {
                let names = std::iter::once(source.title).chain(source.aliases);
                let names = names.filter(|n| !n.is_empty()).collect();
                all.push((note.header.unid_hex(), names));
            }
        }
        Ok(all)
    }

    /// Give the views that others open their names in place of the universal IDs, if they
    /// have one that no other view has.
    pub(crate) fn name_views(&self, ids: Vec<&mut String>) -> Result<()> {
        if ids.is_empty() {
            return Ok(());
        }
        let all = self.view_names()?;
        for id in ids {
            let view = all.iter().find(|v| v.0 == *id);
            let name = view.and_then(|v| v.1.first());
            let is_good = |name: &&String| {
                let same = all.iter().filter(|v| v.1.iter().any(|n| n == *name));
                name.trim() == *name
                    && !name.contains(char::is_control)
                    && stored_unid(name).is_none()
                    && same.count() == 1
            };
            if let Some(name) = name.filter(is_good) {
                id.clone_from(name);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::unid;

    #[test]
    fn images_are_read_and_written() {
        let name = image_record("\"a.gif\"").unwrap();
        // As Notes stores it, apart from the byte that fills it up.
        let mut expected = vec![0xF6, 0xFF, 0x27, 0, 0, 0, 0, 0, 3, 0, 0x13, 0, 5];
        expected.resize(34, 0);
        expected.extend(b"a.gif\0");
        assert_eq!(name, expected);
        assert_eq!(image_text(&name), "\"a.gif\"");
        assert_eq!(image_record("none").unwrap(), []);
        assert!(image_record("a.gif").is_err());

        let compiled = [
            0x12, 0, 0, 0, 0x10, 0, 1, 0, 5, 0, b'a', b'.', b'g', b'i', b'f', 0, 3, 0,
        ];
        let formula = computed_image_record(&compiled).unwrap();
        assert_eq!(formula[..8], [0xF6, 0xFF, 0x34, 0, 1, 0, 0, 0]);
        assert_eq!(formula[34..], compiled);
        assert_eq!(image_text(&formula), "\n\"a.gif\"");
    }

    #[test]
    fn universal_ids_are_written() {
        let text = "0123456789ABCDEF1122334455667788";
        let id = stored_unid(text).unwrap();
        assert_eq!(id[..8], [0xEF, 0xCD, 0xAB, 0x89, 0x67, 0x45, 0x23, 0x01]);
        assert_eq!(unid(&id).unwrap(), text);
        assert_eq!(stored_unid("All"), None);
    }
}
