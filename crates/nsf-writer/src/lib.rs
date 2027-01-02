//! Experimental copy-only NSF writer.
//!
//! Nothing in this crate touches an existing NSF in place. The basis is a
//! byte-exact roundtrip of the decoded in-memory image: the reader owns a
//! decoded copy; this crate re-encodes the bucket nibble layer into a fresh
//! buffer and verifies that it is identical to the original raw input.

use nsf_core::{Database, Error, FieldKind, Result};

pub mod acl;
mod action_lines;
mod agents;
pub mod attach;
pub mod author;
pub mod build;
mod check;
mod codes;
mod compiled;
pub mod container;
pub mod create;
mod database_notes;
pub mod delete;
pub mod design;
mod design_index;
pub mod edit;
mod element;
mod events;
pub mod files;
mod form_lines;
mod form_options;
mod frames;
mod head;
pub mod icon;
mod import;
mod include;
mod index;
mod item_codes;
mod javascript;
mod json;
mod links;
mod lotusscript;
pub mod mail;
mod map;
mod mime;
mod names;
mod new;
mod new_design;
mod outline;
mod pages;
mod properties;
mod record;
mod rename;
mod richtext;
mod script_check;
mod script_compiler;
mod scripts;
pub mod signing;
mod simple_actions;
pub mod template;
pub mod trash;
mod update;
mod view_formulas;
mod view_index;
pub use acl::set_access_control_list;
pub use action_lines::{change_actions, ActionChanges};
pub use agents::change_agents;
pub use attach::{attach_file, remove_file, NewFile};
pub use author::record_author;
pub use check::{check_element_file, check_new_element, TextProblem};
pub use codes::{design_text_changes, replace_design_codes, TextChanges};
pub use compiled::{compile_scripts, has_compiled_scripts, CompiledScripts, RefusedScript};
pub use create::{create_document, create_response, Created};
pub use delete::delete_document;
pub use design::{
    copy_design, delete_design, design_elements, obsolete_design, update_design, DesignAction,
    DesignElement, DesignUpdate,
};
pub use design_index::add_design_index;
pub use edit::{add_field, set_field, FieldValue};
pub use element::{replace_element_file, ReplacedFile};
pub use events::{add_events, NewEvent};
pub use files::{replace_compiled_source, replace_design_files, CompiledSource};
pub use form_lines::{
    change_forms, change_styles, change_tables, has_other_tables, ButtonChange, ButtonProperties,
    EmbeddedChange, EmbeddedProperties, FieldChange, FieldEditing, FieldFormula, FieldType,
    FormChanges, HeaderEnd, HotspotChange, HotspotProperties, ImageChange, ImageProperties,
    LinePart, NewButton, NewCell, NewField, NewLine, NewPiece, NewTable, PieceKind, SectionChange,
    SectionProperties, StyleChanges, StyledLine, TableChange,
};
pub use form_options::{change_form_options, NewOptions};
pub use frames::{change_framesets, FrameChanges};
pub use head::{change_heads, HeadNote};
pub use icon::{set_icon, set_large_icon, Icon, ICON_COLORS};
pub use import::{
    import_documents, DocumentInput, ImportState, Imported, ImportedDocument, InputValue,
};
pub use include::{include_path, IncludeFolders};
pub use index::NAME_INDEX;
pub use item_codes::{change_item_codes, ItemCodes};
pub use javascript::{
    check_design_javascript, check_file_javascript, check_javascript, check_xpage_javascript,
    ScriptPlace,
};
pub use json::documents_from_json;
pub use mail::import_mail;
pub use mime::{MimeImage, MimeMessage};
pub use new::create_database;
pub use new_design::{create_design, NewDesign, NewKind};
pub use nsf_core::{NameKind, TimeEntry, Timedate};
pub use outline::{change_outlines, EntryChanges};
pub use properties::change_properties;
pub use rename::{rename_source, Renamed};
pub use richtext::{
    Borders, CellColor, FrameStyle, GradientDirection, Highlight, Link, LinkTarget, MergedCells,
    Picture, RichTextPart, Section, Table, TableBorders, TableFrame, TextRun, TextStyle,
};
pub use script_check::items::FormField;
pub use script_check::java::{class_in, JavaPlace, JavaTypes, JavaValue};
pub use script_check::suggest::{
    CallForm, ScriptCall, ScriptName, ScriptNameKind, ScriptSpot, Suggestions,
};
pub use script_check::{Found, Problem as ScriptProblem, ScriptChecker, Severity, Sources};
pub use script_compiler::{
    compile_script, CompileError, ElementCompiler, ElementPart, References, AGENT_MODULE,
};
pub use scripts::{repair_imported_agents, replace_code};
pub use template::synthetic_minimal_database;
pub use trash::{move_to_trash, restore_document};
pub use update::{update_documents, Updated};
pub use view_formulas::{
    replace_view_formulas, views_with_shared_column, CalendarChange, ColumnChange, ColumnPlace,
    NewColumn, SharedColumnUse, ViewFormulas,
};
pub use view_index::{create_view_indexes, update_view_index, CreatedIndexes};

fn encode_buckets(decoded: &mut [u8], offsets: &[u64], forced_key: Option<u8>) -> Result<usize> {
    let mut changed = 0usize;
    for &off in offsets {
        let key = forced_key.unwrap_or_else(|| decoded[off as usize + 0x42] & 0x0F);
        changed += nsf_core::scramble_bucket_nibbles(decoded, off, key)?;
    }
    Ok(changed)
}

/// Re-encode the nibble layer of all buckets in a decoded database.
///
/// The decoded buffer kept by [`Database`] still carries the bucket key
/// nibble in the low half of byte `0x42` of every bucket's first block. It is
/// therefore the key that was present in the raw source. Passing `None` keeps
/// that key; `Some(n)` forces a nibble (for controlled compatibility tests).
pub fn reencode_nibble_layer(db: &Database, forced_key: Option<u8>) -> Result<Vec<u8>> {
    let mut out = db.bytes().to_vec();
    let offsets = db.nibble_bucket_offsets()?;
    encode_buckets(&mut out, &offsets, forced_key)?;
    Ok(out)
}

/// Size-preserving change: edit one unique text field in the
/// reader's decoded private copy and re-encode the bucket nibble layer.
///
/// Only complete ASCII text at the stored item data bytes is replaced; item
/// descriptors, lengths, checksums from higher layers and all other bytes are
/// left as in the decoded image. The returned buffer is a new in-memory image
/// and is never written to the source path.
pub fn edit_text_field_same_length(
    db: &Database,
    rrv_identifier: u32,
    field: &str,
    new_value: &str,
) -> Result<Vec<u8>> {
    let bdb = db
        .bucket_descriptor_block()?
        .ok_or_else(|| Error::BadField {
            structure: "text edit",
            offset: 0,
            field: "BDB",
            detail: "missing bucket descriptor block".into(),
        })?;
    let enumeration = db.enumerate_notes()?;
    let note = enumeration
        .notes
        .iter()
        .find(|n| n.rrv_identifier == rrv_identifier)
        .ok_or_else(|| Error::BadField {
            structure: "text edit",
            offset: u64::from(rrv_identifier),
            field: "note",
            detail: "RRV identifier not found".into(),
        })?;
    let base = db.bytes().as_ptr() as usize;
    let walk = db.note_items_walk(note);
    let mut target = None;
    let mut match_count = 0usize;
    for item in &walk.items {
        if bdb.name(item.name_id) != Some(field) {
            continue;
        }
        let kind = item.effective_kind(bdb.field_kind(item.name_id));
        if kind != FieldKind::Text {
            continue;
        }
        match_count += 1;
        let data = item.data();
        let offset = (data.as_ptr() as usize)
            .checked_sub(base)
            .ok_or_else(|| Error::BadField {
                structure: "text edit",
                offset: u64::from(rrv_identifier),
                field: "field",
                detail: "item data is outside the decoded image".into(),
            })?;
        target = Some((offset, data.len()));
    }
    if match_count != 1 {
        return Err(Error::BadField {
            structure: "text edit",
            offset: u64::from(rrv_identifier),
            field: "field",
            detail: format!("field '{field}': expected one text item, found {match_count}"),
        });
    }
    let (offset, len) = target.ok_or_else(|| Error::BadField {
        structure: "text edit",
        offset: u64::from(rrv_identifier),
        field: "field",
        detail: format!("unique text field '{field}' not found"),
    })?;
    if !new_value.is_ascii() || new_value.len() != len {
        return Err(Error::BadField {
            structure: "text edit",
            offset: offset as u64,
            field: "field",
            detail: format!(
                "field '{field}': only replaces same-length ASCII text: old {len} bytes, new {} bytes",
                new_value.len()
            ),
        });
    }
    let mut out = db.bytes().to_vec();
    out[offset..offset + len].copy_from_slice(new_value.as_bytes());
    let offsets = db.nibble_bucket_offsets()?;
    encode_buckets(&mut out, &offsets, None)?;
    Ok(out)
}

/// Replace one unique number item in the decoded copy.
/// The value is stored as eight little-endian IEEE-754 bytes; lengths and
/// descriptors stay unchanged before the bucket nibble layer is re-encoded.
pub fn edit_number_field(
    db: &Database,
    rrv_identifier: u32,
    field: &str,
    new_value: f64,
) -> Result<Vec<u8>> {
    if !new_value.is_finite() {
        return Err(Error::BadField {
            structure: "number edit",
            offset: 0,
            field: "value",
            detail: "number must be finite".into(),
        });
    }
    let bdb = db
        .bucket_descriptor_block()?
        .ok_or_else(|| Error::BadField {
            structure: "number edit",
            offset: 0,
            field: "BDB",
            detail: "missing bucket descriptor block".into(),
        })?;
    let enumeration = db.enumerate_notes()?;
    let note = enumeration
        .notes
        .iter()
        .find(|n| n.rrv_identifier == rrv_identifier)
        .ok_or_else(|| Error::BadField {
            structure: "number edit",
            offset: u64::from(rrv_identifier),
            field: "note",
            detail: "RRV identifier not found".into(),
        })?;
    let base = db.bytes().as_ptr() as usize;
    let walk = db.note_items_walk(note);
    let mut target = None;
    let mut match_count = 0usize;
    for item in &walk.items {
        if bdb.name(item.name_id) != Some(field) {
            continue;
        }
        let kind = item.effective_kind(bdb.field_kind(item.name_id));
        if kind != FieldKind::Number {
            continue;
        }
        match_count += 1;
        if item.as_number().is_none() {
            return Err(Error::BadField {
                structure: "number edit",
                offset: u64::from(rrv_identifier),
                field: "field",
                detail: format!("field '{field}' is not a valid number"),
            });
        }
        let data = item.data();
        if data.len() != 8 {
            return Err(Error::BadField {
                structure: "number edit",
                offset: u64::from(rrv_identifier),
                field: "field",
                detail: format!("field '{field}' has {} data bytes, expected 8", data.len()),
            });
        }
        let offset = (data.as_ptr() as usize)
            .checked_sub(base)
            .ok_or_else(|| Error::BadField {
                structure: "number edit",
                offset: u64::from(rrv_identifier),
                field: "field",
                detail: "item data is outside the decoded image".into(),
            })?;
        target = Some((offset, data.len()));
    }
    if match_count != 1 {
        return Err(Error::BadField {
            structure: "number edit",
            offset: u64::from(rrv_identifier),
            field: "field",
            detail: format!("field '{field}': expected one number item, found {match_count}"),
        });
    }
    let (offset, len) = target.ok_or_else(|| Error::BadField {
        structure: "number edit",
        offset: u64::from(rrv_identifier),
        field: "field",
        detail: format!("number field '{field}' not found"),
    })?;
    let mut out = db.bytes().to_vec();
    out[offset..offset + len].copy_from_slice(&new_value.to_le_bytes());
    let offsets = db.nibble_bucket_offsets()?;
    encode_buckets(&mut out, &offsets, None)?;
    Ok(out)
}
