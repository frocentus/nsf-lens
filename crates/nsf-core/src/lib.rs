//! Read-only NSF container reader.
//!
//! The crate deliberately separates *structure* from *interpretation*:
//! container parsing (headers, buckets, RRV, BDB, notes) never trusts a length
//! or an indirect address without checking it against the file and, for notes,
//! against the RRV identifier.
//!
//! Written against the public NSF documentation and the observable structures
//! of a local HCL Notes 14.5 installation. The parser is read-only: it only
//! borrows the bytes supplied by the caller.

mod acl;
mod actions;
mod address_book;
mod agent_steps;
mod agents;
mod archiving;
mod attachment;
mod bdb;
mod bitmap;
mod bucket;
mod button_looks;
mod calculated_view;
mod calendar;
mod cd;
mod code_items;
mod colors;
mod controls;
mod cx;
mod database;
mod database_properties;
mod design;
mod design_text;
pub mod embedded;
mod eml;
mod error;
mod field_looks;
mod formula;
mod frames;
mod text_styles;
pub use frames::{
    ElementLink, Frame, FrameArea, FrameCaption, FrameSet, FrameSize, USER_DATABASES,
};
mod head;
mod header;
mod header_area;
mod hotspots;
mod html;
mod item;
mod lmbcs;
mod lmbcs_tables;
mod lz1;
mod mime;
mod note;
mod outline;
pub mod pictures;
pub use outline::{OutlineContents, OutlineEntry};
mod plain;
pub use plain::PlainValue;
mod profile;
pub use profile::{profile_key, ProfileDocument};
mod reader;
mod replication;
mod row_codes;
mod rrv;
mod search;
mod sections;
pub use search::DocumentUpdate;
mod form_items;
mod form_options;
mod superblock;
mod table_looks;
mod time;
mod value_formats;
mod view;
mod view_columns;
mod view_links;
mod view_options;

pub use acl::{AccessControlList, AccessLevel, AclEntry, EntryKind};
pub use actions::{Action, ActionBar, ActionClick};
pub use address_book::AddressBook;
pub use agent_steps::with_simple_actions;
pub use agents::AgentOptions;
pub use archiving::{ArchiveCriteria, ArchiveField, ArchiveSettings};
pub use attachment::{AttachmentError, FileCompression, FileObject};
pub use bdb::{Bdb, RrvBucketDescriptor, RrvBucketKind};
pub use bucket::{scramble_bucket_nibbles, Bucket, BucketHeader, BucketSlot};
pub use button_looks::{ButtonLook, DesignButton};
pub use calculated_view::{
    CalculatedView, IndexCategory, IndexDocument, IndexGroup, IndexRow, IndexSorting, IndexValues,
    ViewContents,
};
pub use calendar::Calendar;
pub use cd::{
    parse_link_list, parse_rich_text, walk_cd, Attachment, AttachmentKind, CdNesting, CdRecord,
    CdWalk, Link, LinkTarget, RichText,
};
pub use code_items::CodeItem;
pub use colors::{color_by_number, nearest_color};
pub use controls::{LINK_ICON, LINK_IDS, NUMBERED_LINK, USUAL_SIZE};
pub use cx::{
    compress_cx, compress_cx_chain, compress_cx_chain_literals, compress_cx_literals,
    decompress_cx, decompress_cx_chain,
};
pub use database::{
    ContainerStatus, Database, Enumeration, Inspection, ResolvedNote, WithheldEntry,
    WithheldLocation, WithheldReason, MAX_WITHHELD_DETAIL,
};
pub use database_properties::DatabaseProperties;
pub use design::{
    is_computed_name, is_table_line, CodeLanguage, DesignCode, DesignField, DesignKind,
    DesignSource, TextPart, TextPartKind, TextPlace, COMPUTED, COMPUTED_SUBFORM, COMPUTED_TEXT,
    HEADER_END, TABLE_END, TEXT_FORMAT,
};
pub use embedded::{DesignEmbedded, EmbeddedKind, EmbeddedLook};
pub use eml::Mail;
pub use error::{Error, Result};
pub use field_looks::FieldLook;
pub use form_options::FormOptions;
pub use formula::{
    DateOrder, Evaluation, EvaluationError, Expr, Formula, FormulaDocument, FormulaError, Function,
    Keyword, Locale, NoteDocument, Operator, Settings, Statement, StatementKind, SummerTime,
    SyntaxError, Target, Unary, Value, Zone,
};
pub use head::DesignHead;
pub use header::{BdbSlot, DbHeader, FileHeader, Info2, SuperblockSlot};
pub use hotspots::{
    find_hotspots, hotspot_begin, hotspot_end, is_hotspot_name, DesignHotspot, HotspotLook,
    HotspotRecords, ACTION, HIGHLIGHTED, LINK_TO, OTHER_LINK, POP_UPS, WITH_BORDER,
};
pub use html::{base64, escape_html, picture_url, Reference, RichTextHtml, RICH_TEXT_CSS};
pub use item::{
    declared_item_bytes, field_kind, parse_items, walk_items_adaptive, walk_items_at, FieldKind,
    ItemWalk, ItemWalkStop, NameKind, NoteItem, Rfc822Value, UnreachedReason, ITEM_COMPRESSED,
    ITEM_NO_TYPE_WORD, ITEM_PLACEHOLDER, ITEM_SEAL, ITEM_SEALED, ITEM_SUMMARY,
};
pub use lmbcs::{decode_lmbcs, encode_lmbcs, try_decode_lmbcs};
pub use lz1::compress_lz1;
pub use mime::{
    decode_header_value, decode_transfer, read_mime_part, MimeContent, MimeEntity, MimeError,
    MimeKind, MimeSource,
};
pub use note::{NoteClass, NoteHeader, NOTE_SIGNATURE};
pub use pictures::{
    resource_name, DesignImage, ImageKind, ImageLook, RuleLook, COMPUTED_IMAGE, EMBEDDED_IMAGE,
    IMAGE, RULE_TEXT,
};
pub use replication::ReplicationRule;
pub use row_codes::replace_row_codes;
pub use rrv::{RrvBucketHeader, RrvEntry, RrvIter, RrvLocation, RRV_HEADER_LEN, RRV_SIGNATURE};
pub use sections::{
    find_sections, section_begin, section_end, DesignSection, SectionLook, SectionRecords,
    AROUND_SECTION_END, CONTROLLED, CONTROLLED_KIND, SECTION_END, SECTION_TITLE,
};
pub use superblock::{
    swap_map_page_nibbles, AllocationMap, SummaryBucketDescriptor, Superblock, SuperblockCopy,
    SuperblockFooter, SuperblockLayout, SUMMARY_MAP_PAGE_LEN, SUPERBLOCK_SIGNATURE,
    TRASH_ENTRY_LEN, TRASH_HEADER_LEN,
};
pub use table_looks::{
    html_lines, set_html, CellColor, CellImage, CellParts, CellStyle, DesignTable, Fill, RowText,
    TableColumn, TableLook, CELL_COLOR, CELL_HEADER, CELL_HTML, CELL_IMAGE, CELL_LOOKS, FRAME,
    FRAME_IMAGE, HEIGHT, HTML_ID, IMAGE_REPEAT, MORE, PREFIX, ROW_TEXTS, TABLE_HTML, TIMER,
    TRANSITION, WHOLE,
};
pub use text_styles::{
    cell_mark, color_number, font_faces, hide_formulas, is_style_name, parse_color, read_marks,
    stored_column_styles, stored_styles, styles_of_hide_heading, FontStyle, Margin, ParagraphStyle,
    StyleKind, StyleLook, TextStyle, DEFAULT_STYLE, STYLE_NAMES, TITLE_STYLE,
};
pub use time::{DecodedTimedate, TimeEntry, Timedate};
pub use view::{
    ColumnAlignment, ColumnSort, SharedUse, ViewColumn, ViewDesign, ViewEntry, ViewIndex, ViewRow,
    ViewTotal, ViewValue,
};
pub use view_columns::ColumnLook;
pub use view_links::stored_unid;
pub use view_options::ViewOptions;
