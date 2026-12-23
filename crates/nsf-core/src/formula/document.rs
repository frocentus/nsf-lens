//! Formulas for the documents of a database.

use std::collections::HashMap;

use super::value::Value;
use super::{FormulaDocument, FormulaError, Function};
use crate::{
    Database, FieldKind, FileObject, NoteItem, ResolvedNote, Rfc822Value, TimeEntry, Timedate,
    ITEM_NO_TYPE_WORD,
};

/// A note as formulas see it.
pub struct NoteDocument<'a> {
    database: &'a Database,
    note: &'a ResolvedNote,
    /// The names of all items in the order of the note.
    names: Vec<String>,
    /// By name in lower case, with the kind of the field. Formulas see only the
    /// first item of a name.
    items: HashMap<String, (NoteItem<'a>, FieldKind)>,
}

impl Database {
    /// Prepares a note for [`crate::Formula::evaluate`].
    pub fn formula_document<'a>(&'a self, note: &'a ResolvedNote) -> NoteDocument<'a> {
        let mut names = Vec::new();
        let mut items = HashMap::new();
        if let Some(bdb) = self.cached_bdb() {
            for item in self.note_fields_walk(note).items {
                let Some(name) = bdb.name(item.name_id) else {
                    continue;
                };
                names.push(name.to_string());
                let kind = bdb.field_kind(item.name_id);
                items.entry(name.to_lowercase()).or_insert((item, kind));
            }
        }
        NoteDocument {
            database: self,
            note,
            names,
            items,
        }
    }
}

impl NoteDocument<'_> {
    pub(crate) fn is_empty(&self) -> bool {
        self.names.is_empty()
    }
}

/// The value of an item for formulas.
pub(crate) fn item_value(item: &NoteItem<'_>, kind: FieldKind) -> Option<Value> {
    // A formula that failed left the type for errors and its number.
    if let (0, [0x00, 0x01, low, high]) = (item.type_flags & ITEM_NO_TYPE_WORD, item.value) {
        return Some(Value::Error(FormulaError(u16::from_le_bytes([
            *low, *high,
        ]))));
    }
    let data = item.data();
    let kind = item.effective_kind(kind);
    Some(match kind {
        FieldKind::Text => Value::text(item.as_text()),
        // A list without elements is an empty text.
        FieldKind::TextList => Value::Text(match data {
            [0, 0] => Vec::new(),
            _ => item.as_text_list()?,
        })
        .settle(),
        FieldKind::Number => Value::number(f64::from_le_bytes(data.get(..8)?.try_into().ok()?)),
        FieldKind::NumberRange => {
            let singles = usize::from(u16::from_le_bytes(data.get(..2)?.try_into().ok()?));
            let ranges = u16::from_le_bytes(data.get(2..4)?.try_into().ok()?);
            let values = data[4..].chunks_exact(8);
            let values = values.filter_map(|b| Some(f64::from_le_bytes(b.try_into().ok()?)));
            let values: Vec<f64> = values.collect();
            if ranges != 0 || values.len() != singles {
                return None;
            }
            Value::Number(values).settle()
        }
        FieldKind::Time => Value::time(Timedate::from_bytes(data.get(..8)?).ok()?),
        FieldKind::TimeRange => Value::Time(item.as_time_list()?).settle(),
        FieldKind::Rfc822Text => match item.as_rfc822()? {
            Rfc822Value::Text(text) => Value::text(text),
            Rfc822Value::List(list) => Value::Text(list).settle(),
            Rfc822Value::Time(time) => Value::time(time),
        },
        FieldKind::NoteRefList | FieldKind::RichText | FieldKind::Object => {
            Value::Other(kind, data.to_vec())
        }
        _ => return None,
    })
}

impl FormulaDocument for NoteDocument<'_> {
    fn item(&self, name: &str) -> Option<Value> {
        let (item, kind) = self.items.get(&name.to_lowercase())?;
        // Damaged values and types that formulas have no use for.
        let unknown = || Value::Other(FieldKind::Unknown, Vec::new());
        Some(item_value(item, *kind).unwrap_or_else(unknown))
    }

    fn function(&self, function: Function, arguments: &[Value]) -> Option<Value> {
        let header = &self.note.header;
        let files = |value: fn(&[FileObject]) -> Value| {
            value(&self.database.file_objects(self.note)).settle()
        };
        Some(match (function.name()?, arguments) {
            ("Created", []) => Value::time(self.database.created(self.note)?),
            ("Modified", []) => Value::time(header.sequence_time),
            ("Accessed", []) => Value::time(header.access_time?),
            ("AddedToThisFile", []) => Value::time(header.added_to_file?),
            ("NoteID", []) => Value::text(format!("NT{:08X}", header.rrv_identifier)),
            ("IsResponseDoc", []) => Value::truth(self.database.parent_unid(self.note).is_some()),
            ("IsNewDoc", []) => Value::truth(false),
            ("DocFields", []) => Value::Text(self.names.clone()).settle(),
            ("DocumentUniqueID" | "InheritedDocumentUniqueID", []) => {
                Value::universal_id(&header.unid_hex())?
            }
            (
                "IsDocBeingEdited"
                | "IsDocBeingLoaded"
                | "IsDocBeingMailed"
                | "IsDocBeingRecalculated"
                | "IsDocBeingSaved",
                [],
            ) => Value::truth(false),
            ("Attachments", []) => files(|f| Value::number(f.len() as f64)),
            ("AttachmentNames", []) => {
                files(|f| Value::Text(f.iter().map(|f| f.name.clone()).collect()))
            }
            ("AttachmentLengths", []) => {
                files(|f| Value::Number(f.iter().map(|f| f.size.into()).collect()))
            }
            ("AttachmentModifiedTimes", []) => {
                files(|f| Value::Time(f.iter().map(|f| TimeEntry::One(f.modified)).collect()))
            }
            _ => return None,
        })
    }
}
