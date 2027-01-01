//! Note records and note classes.

use crate::reader::{u16_at, u32_at};
use crate::time::Timedate;
use crate::{Error, Result};

pub const NOTE_SIGNATURE: [u8; 2] = [0x04, 0x00];
pub const NOTE_HEADER_SHORT_LEN: usize = 64;
pub const NOTE_HEADER_LEN: usize = 100;
pub const LEGACY_NOTE_HEADER_LEN: usize = 84;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize)]
#[serde(transparent)]
pub struct NoteClass(pub u16);

impl NoteClass {
    pub const DOCUMENT: u16 = 0x0001;
    pub const INFO: u16 = 0x0002;
    pub const FORM: u16 = 0x0004;
    pub const VIEW: u16 = 0x0008;
    pub const ICON: u16 = 0x0010;
    pub const DESIGN: u16 = 0x0020;
    pub const ACL: u16 = 0x0040;
    pub const HELP_INDEX: u16 = 0x0080;
    pub const HELP: u16 = 0x0100;
    pub const FILTER: u16 = 0x0200;
    pub const FIELD: u16 = 0x0400;
    pub const REPLFORMULA: u16 = 0x0800;
    pub const PRIVATE: u16 = 0x1000;

    /// The class without the marks for a default element and for a private agent.
    pub fn of_element(self) -> u16 {
        match self.0 & 0x7FFF {
            class if class == Self::FILTER | Self::PRIVATE => Self::FILTER,
            class => class,
        }
    }

    pub fn is_document(self) -> bool {
        self.0 & Self::DOCUMENT != 0
    }

    pub fn is_design(self) -> bool {
        self.0
            & (Self::FORM
                | Self::VIEW
                | Self::ICON
                | Self::DESIGN
                | Self::HELP
                | Self::HELP_INDEX
                | Self::FILTER
                | Self::FIELD
                | Self::REPLFORMULA
                | Self::PRIVATE)
            != 0
    }

    pub fn name(self) -> &'static str {
        match self.0 {
            Self::DOCUMENT => "DOCUMENT",
            Self::INFO => "INFO",
            Self::FORM => "FORM",
            Self::VIEW => "VIEW",
            Self::ICON => "ICON",
            Self::DESIGN => "DESIGN",
            Self::ACL => "ACL",
            Self::HELP_INDEX => "HELP_INDEX",
            Self::HELP => "HELP",
            Self::FILTER => "FILTER",
            Self::FIELD => "FIELD",
            Self::REPLFORMULA => "REPLFORMULA",
            Self::PRIVATE => "PRIVATE",
            n if n & 0x8000 != 0 => "SPECIAL",
            _ => "OTHER",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct NoteHeader {
    pub size: u32,
    pub rrv_identifier: u32,
    pub file_identifier: Timedate,
    pub note_identifier: Timedate,
    pub sequence_number: u32,
    pub sequence_time: Timedate,
    pub status_flags: u16,
    pub note_class: NoteClass,
    pub modification_time: Timedate,
    pub number_of_note_items: u16,
    pub number_of_responses: u16,
    pub non_summary_data_identifier: u32,
    pub non_summary_data_size: u32,
    pub access_time: Option<Timedate>,
    /// When the note came into this file. For the creation of the document see
    /// [`crate::Database::created`].
    pub added_to_file: Option<Timedate>,
    pub parent_note_identifier: Option<u32>,
    pub folder_reference_count: Option<u32>,
    pub folder_note_identifier: Option<u32>,
    /// 64 for the compact header, 100 for the modern full header, 84 legacy.
    pub header_len: u16,
}

/// Flag of a deleted note.
const NOTE_DELETED: u16 = 0x0001;
const NOTE_IN_TRASH: u16 = 0x8000;
/// Set in the status of profile documents, which are in no view.
pub(crate) const HIDDEN: u16 = 0x0040;

impl NoteHeader {
    pub fn parse_modern(bytes: &[u8]) -> Result<Self> {
        if bytes.len() < NOTE_HEADER_SHORT_LEN {
            return Err(Error::TooShort {
                structure: "note header",
                offset: 0,
                needed: NOTE_HEADER_SHORT_LEN,
                available: bytes.len(),
            });
        }
        if bytes[0..2] != NOTE_SIGNATURE {
            return Err(Error::BadSignature {
                structure: "note header",
                offset: 0,
                expected: NOTE_SIGNATURE,
                found: [bytes[0], bytes[1]],
            });
        }
        // The logical record size decides whether the 64-byte compact header
        // or the full 100-byte header is present. A bucket slot can be padded
        // beyond the declared note size; trailing slot bytes must not turn a
        // compact deletion-stub header into a full header.
        let declared_size = u32_at(bytes, 2) as usize;
        let full = bytes.len() >= NOTE_HEADER_LEN && declared_size >= NOTE_HEADER_LEN;
        Ok(Self {
            size: declared_size as u32,
            rrv_identifier: u32_at(bytes, 6),
            file_identifier: Timedate::from_bytes(&bytes[10..18])?,
            note_identifier: Timedate::from_bytes(&bytes[18..26])?,
            sequence_number: u32_at(bytes, 26),
            sequence_time: Timedate::from_bytes(&bytes[30..38])?,
            status_flags: u16_at(bytes, 38),
            note_class: NoteClass(u16_at(bytes, 40)),
            modification_time: Timedate::from_bytes(&bytes[42..50])?,
            number_of_note_items: u16_at(bytes, 50),
            number_of_responses: u16_at(bytes, 54),
            non_summary_data_identifier: u32_at(bytes, 56),
            non_summary_data_size: u32_at(bytes, 60),
            access_time: full
                .then(|| Timedate::from_bytes(&bytes[64..72]))
                .transpose()?,
            added_to_file: full
                .then(|| Timedate::from_bytes(&bytes[72..80]))
                .transpose()?,
            parent_note_identifier: full.then(|| u32_at(bytes, 80)),
            folder_reference_count: if full { Some(u32_at(bytes, 86)) } else { None },
            folder_note_identifier: if full { Some(u32_at(bytes, 94)) } else { None },
            header_len: if full {
                NOTE_HEADER_LEN as u16
            } else {
                NOTE_HEADER_SHORT_LEN as u16
            },
        })
    }

    pub fn parse_legacy(bytes: &[u8]) -> Result<Self> {
        if bytes.len() < LEGACY_NOTE_HEADER_LEN {
            return Err(Error::TooShort {
                structure: "legacy note header",
                offset: 0,
                needed: LEGACY_NOTE_HEADER_LEN,
                available: bytes.len(),
            });
        }
        let mut h = Self::parse_modern(&bytes[..LEGACY_NOTE_HEADER_LEN])?;
        h.access_time = Some(Timedate::from_bytes(&bytes[64..72])?);
        h.added_to_file = Some(Timedate::from_bytes(&bytes[72..80])?);
        h.parent_note_identifier = Some(u32_at(bytes, 80));
        h.folder_reference_count = None;
        h.folder_note_identifier = None;
        h.header_len = LEGACY_NOTE_HEADER_LEN as u16;
        Ok(h)
    }

    pub fn unid_hex(&self) -> String {
        format!(
            "{}{}",
            self.file_identifier.notes_hex_id(),
            self.note_identifier.notes_hex_id()
        )
    }

    /// See [`crate::Database::created`]. `field` is the value of `$Created`.
    pub(crate) fn created(&self, field: Option<Timedate>) -> Option<Timedate> {
        let times = [field, Some(self.note_identifier), self.added_to_file];
        let mut times = times.into_iter().flatten();
        times.find(|t| t.as_clock().is_some())
    }

    /// See [`crate::ResolvedNote::in_trash`].
    pub(crate) fn has_trash_flag(&self) -> bool {
        let flags = NOTE_DELETED | NOTE_IN_TRASH;
        self.status_flags & flags == flags
    }

    /// A 64-byte DOCUMENT-class header with no items and no non-summary data
    /// is the shape Notes uses for a deletion stub. The stub of a document with
    /// responses keeps the full header and their list; there a flag tells that
    /// it is deleted. This is derived from files, not from documentation;
    /// callers should render it as "likely deletion stub", not as a live
    /// document. The stubs of design elements keep their class and have the flag.
    pub fn is_likely_deletion_stub(&self) -> bool {
        let short_document =
            self.note_class.is_document() && self.header_len == NOTE_HEADER_SHORT_LEN as u16;
        !self.has_trash_flag()
            && (short_document || self.status_flags & NOTE_DELETED != 0)
            && self.number_of_note_items == 0
            && self.non_summary_data_size == 0
            && self.non_summary_data_identifier == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn padded_compact_header_stays_short() {
        let mut buf = vec![0u8; 128];
        buf[0..2].copy_from_slice(&NOTE_SIGNATURE);
        buf[2..6].copy_from_slice(&64u32.to_le_bytes());
        buf[40..42].copy_from_slice(&1u16.to_le_bytes());
        let h = NoteHeader::parse_modern(&buf).unwrap();
        assert_eq!(h.header_len, 64);
        assert!(h.is_likely_deletion_stub());
        assert!(h.added_to_file.is_none());
    }

    #[test]
    fn full_header_uses_declared_size_not_slot_padding() {
        let mut buf = vec![0u8; 128];
        buf[0..2].copy_from_slice(&NOTE_SIGNATURE);
        buf[2..6].copy_from_slice(&100u32.to_le_bytes());
        let h = NoteHeader::parse_modern(&buf).unwrap();
        assert_eq!(h.header_len, 100);
        assert!(!h.is_likely_deletion_stub());
    }

    #[test]
    fn stub_of_a_design_element_has_the_flag() {
        let mut buf = vec![0u8; 64];
        buf[0..2].copy_from_slice(&NOTE_SIGNATURE);
        buf[2..6].copy_from_slice(&64u32.to_le_bytes());
        buf[40..42].copy_from_slice(&0x8008u16.to_le_bytes());
        for (flags, stub) in [(0x0003u16, true), (0x0002, false)] {
            buf[38..40].copy_from_slice(&flags.to_le_bytes());
            let header = NoteHeader::parse_modern(&buf).unwrap();
            assert_eq!(header.is_likely_deletion_stub(), stub);
        }
    }

    #[test]
    fn stub_of_a_document_with_responses_is_recognised() {
        let mut buf = vec![0u8; 104];
        buf[0..2].copy_from_slice(&NOTE_SIGNATURE);
        buf[2..6].copy_from_slice(&104u32.to_le_bytes());
        buf[38..40].copy_from_slice(&0x0043u16.to_le_bytes());
        buf[40..42].copy_from_slice(&1u16.to_le_bytes());
        buf[54..56].copy_from_slice(&1u16.to_le_bytes());
        assert!(NoteHeader::parse_modern(&buf)
            .unwrap()
            .is_likely_deletion_stub());
        buf[38] = 0x40;
        assert!(!NoteHeader::parse_modern(&buf)
            .unwrap()
            .is_likely_deletion_stub());
        for (flags, trash) in [(0xA027u16, true), (0x0043, false), (0x8026, false)] {
            buf[38..40].copy_from_slice(&flags.to_le_bytes());
            let header = NoteHeader::parse_modern(&buf).unwrap();
            assert_eq!(header.has_trash_flag(), trash);
            assert_eq!(header.is_likely_deletion_stub(), flags == 0x0043);
        }
    }

    #[test]
    fn creation_is_in_the_field_or_in_the_id() {
        let time = |t: &str| Timedate::from_iso8601(t);
        let mut buf = vec![0u8; 100];
        buf[0..2].copy_from_slice(&NOTE_SIGNATURE);
        buf[2..6].copy_from_slice(&100u32.to_le_bytes());
        let mut header = NoteHeader::parse_modern(&buf).unwrap();
        assert_eq!(header.created(None), None);
        header.added_to_file = time("2026-12-03T10:00Z");
        assert_eq!(header.created(None), header.added_to_file);
        header.note_identifier = time("2026-12-02T10:00Z").unwrap();
        assert_eq!(header.created(None), Some(header.note_identifier));
        let field = time("2001-02-03T04:05Z");
        assert_eq!(header.created(field), field);
        assert_eq!(
            header.created(time("2001-02-03")),
            Some(header.note_identifier)
        );
    }

    #[test]
    fn too_short_header_is_rejected() {
        let buf = vec![0u8; NOTE_HEADER_SHORT_LEN - 1];
        assert!(NoteHeader::parse_modern(&buf).is_err());
    }
}
