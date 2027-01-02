//! Forms, views, agents and other design elements as readable source.

use crate::actions::ActionBar;
use crate::agent_steps;
use crate::agents::AgentOptions;
use crate::button_looks::{self, button_name, ButtonLook, DesignButton, BUTTON};
use crate::cd::{image_ext, walk_cd, CdNesting, CdRecord};
use crate::code_items::CODE_ITEMS;
use crate::controls::{icon_with_ids, LINK_ICON, NUMBERED_LINK};
use crate::database::{Database, ResolvedNote};
use crate::database_properties::DatabaseProperties;
use crate::embedded::{self, DesignEmbedded, EmbeddedKind, EmbeddedLook};
use crate::field_looks::FieldLook;
use crate::form_options::FormOptions;
use crate::formula::Formula;
use crate::frames::{
    caption_data, frame_name, link_formulas, link_with_ids, read_frames, FrameRecord, FrameSet,
    FRAME, FRAMESET,
};
use crate::hotspots::{
    find_hotspots, hotspot_begin, hotspot_end, is_hotspot_name, DesignHotspot, HotspotLook,
    ADDRESS_KIND, LINK_KIND,
};
use crate::item::{FieldKind, NoteItem, ITEM_NO_TYPE_WORD};
use crate::lmbcs::decode_lmbcs;
use crate::outline::{read_outline, OutlineEntry};
use crate::pictures::{
    self, image_name, DesignImage, ImageKind, ImageLook, RuleLook, COMPUTED_IMAGE, EMBEDDED_IMAGE,
    IMAGE, RULE_TEXT,
};
use crate::reader::{u16_at, u32_at};
use crate::sections::{
    find_sections, section_begin, section_end, DesignSection, SectionLook, SECTION_TITLE,
};
use crate::table_looks::{self, html_lines, CellParts, DesignTable, RowText, TableLook};
use crate::text_styles::{
    font_faces, is_style_name, name_styles, Definitions, FontStyle, ParagraphStyle, PieceStyles,
    TextStyle, STYLE_NAMES,
};
use crate::{Locale, NoteClass};
use std::collections::{HashMap, HashSet};
use std::ops::Range;

// Records in the contents of forms, actions and agents.
const TEXT: u16 = 0xFF85;
const PARAGRAPH: u16 = 0x81;
/// The state of the text format, which the export writes into `index.json`. It gets
/// a higher number when the texts show more of an element than before. What a text
/// lacks is removed, so an older one must not replace a newer one.
pub const TEXT_FORMAT: u32 = 3;
/// The line of a form behind the last cell of a table.
pub const TABLE_END: &str = "[end of table]";
/// Ends the header area of a form, alone in its line.
pub const HEADER_END: &str = "[end of header area]";
/// Around the header area, and around the rest of such a form.
pub(crate) const REGIONS: [u16; 2] = [0xFFE6, 0xFFE7];
const TABLES: [u16; 2] = [0xA3, 0xCF];
const CELLS: [u16; 2] = [0xA4, 0xD0];
const TABLE_ENDS: [u16; 2] = [0xA5, 0xD1];
const FIELD: u16 = 0xFF8A;
/// The end of the records of a field, text and so on.
const END: u16 = 0xDE;
const BEGIN: u16 = 0xDD;
const COLOR: u16 = 0xD2;
const STYLE: u16 = 0x83;
const STYLE_DEFINITION: u16 = 0xFF82;
/// The ID of a field for HTML, in front of the field.
const FIELD_ID: u16 = 0xFFF7;
/// The IDs of the default elements in the header of the file.
const HEADER_DEFAULTS: usize = 0x14C;
const CLASS_DEFAULT: u16 = 0x8000;
/// More about the field in the next record of the kind above.
const FIELD_EXTENSION: u16 = 0xFFFE;
/// More flags of a field, and the formula for its HTML attributes.
const FIELD_MORE: u16 = 0xFFB0;
const FIELD_HINT: u16 = 0xFFE9;
const HTML: u16 = 0xFF7A;
const STYLE_FORMULA: u16 = 0xFFBB;
/// A paragraph style has the formula of another one.
const SHARED_FORMULA: u16 = 0xBC;
const HOTSPOTS: [u16; 2] = [0xFFA9, 0xFFAD];
const HOTSPOT_ENDS: [u16; 3] = [0xAA, 0xAE, 0x7F];
const LINK: u16 = 0xFF7E;
/// The target of a link, an image and the like.
const RESOURCES: [u16; 3] = [0xFFF6, 0xFF71, 0xFF78];
const TARGET_FRAME: u16 = 0xFFF2;
const EMBEDDED_VIEW: u16 = 0xFFED;
const ACTION: u16 = 0xFFBE;
const ACTION_EXTENSION: u16 = 0xFF5E;
const EVENT: u16 = 0xFFF9;
const EVENT_DATA: u16 = 0xFFDC;
/// The same for the JavaScript of the Notes client.
const CLIENT_EVENT: u16 = 0xFF66;
const CLIENT_EVENT_DATA: u16 = 0xFF65;
const FILE_HEADER: u16 = 0x61;
const FILE_SEGMENT: u16 = 0x60;
/// The colors of links in a form or page.
const LINK_COLORS: u16 = 0xFF77;
const IMAGE_HEADER: u16 = 0x7D;
const IMAGE_SEGMENT: u16 = 0x7C;
// Records of an agent. They have other meanings elsewhere.
const AGENT_HEADER: u16 = 0x81;
const AGENT_FORMULA: u16 = 0xFF84;
const AGENT_SCRIPT: u16 = 0xFF85;
const AGENT_JAVA: u16 = 0xFF93;

/// A layout region.
const LAYOUT: u16 = 0xB7;
const LAYOUT_END: u16 = 0xB9;

/// The event of a formula in a record with the name of a resource.
const RESOURCE_NAME: &str = "name of a resource";
const HOTSPOT_FORMULA: u32 = 0x10;
const HOTSPOT_SCRIPT: u32 = 0x100;
const HOTSPOT_ACTIONS: u32 = 0x80;
/// The kind of a hotspot that is a subform.
const SUBFORM: u16 = 14;
/// How the text begins those of a computed text and a computed subform, and their codes.
pub const COMPUTED: &str = "computed";
pub const COMPUTED_TEXT: &str = "computed text";
pub const COMPUTED_SUBFORM: &str = "computed subform";
/// The formula calculates the text.
const HOTSPOT_COMPUTED: u32 = 0x4_0000;

// Flags of a field.
const FIELD_EDITABLE: u16 = 2;
const FIELD_STORED: u16 = 8;
const FIELD_COMPUTED: u16 = 0x100;
const FIELD_KEYWORDS: u16 = 0x200;
const FIELD_SHARED: u16 = 0x800;

/// Between the parts of a script, in a line of its own.
const SCRIPT_MARK: &str = "'++LotusScript Development Environment:";

/// What a design element is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DesignKind {
    Form,
    Subform,
    Page,
    View,
    Folder,
    SharedColumn,
    SharedField,
    SharedActions,
    Agent,
    ScriptLibrary,
    DatabaseScript,
    Frameset,
    Outline,
    Image,
    StyleSheet,
    File,
    Applet,
    XPage,
    CustomControl,
    /// The source of a Java class, or another file next to it.
    Java,
    /// A theme for XPages.
    Theme,
    CompositeApplication,
    /// The documents "About" and "Using" of the database.
    Help,
    /// The properties of the database itself, in the note with its icon.
    Properties,
    Other,
}

/// The language of a piece of code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodeLanguage {
    Formula,
    LotusScript,
    JavaScript,
    /// JavaScript that runs on the server.
    ServerJavaScript,
    /// One of the actions that users select from a list, described in words.
    SimpleAction,
}

/// A formula or script and where it belongs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesignCode {
    /// Such as `field Subject` or `action Send`; empty for the element itself.
    pub place: String,
    /// When it runs or what it is for, such as `default value` or `click`.
    pub event: String,
    pub language: CodeLanguage,
    pub source: String,
    /// Where it is stored, if it is in one place that can be replaced.
    pub location: Option<CodeLocation>,
}

/// Where a formula or script is stored in its note. For JavaScript of an event,
/// this includes all of its records.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CodeLocation {
    /// The number of the item in [`Database::note_items`].
    pub item: usize,
    /// Where it begins in the data of the item.
    pub start: usize,
    pub len: usize,
}

impl CodeLocation {
    /// The place in memory, for [`DesignSource::locate`] to find the item.
    fn in_memory(data: &[u8]) -> Self {
        Self {
            item: 0,
            start: data.as_ptr() as usize,
            len: data.len(),
        }
    }
}

/// A place where paragraphs can be added to a form or page: before a paragraph or at the end
/// of the text, a section or a cell. It is in no hotspot, but can be in a cell or section.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextPlace {
    /// How many lines of [`DesignSource::text`] come before it.
    pub lines: usize,
    /// The number of the item in [`Database::note_items`].
    pub item: usize,
    pub start: usize,
    pub is_in_section: bool,
}

/// What a piece of [`DesignSource::text`] comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextPartKind {
    Text,
    Field,
    Button,
    /// A computed text, a subform or another embedded element with its kind and name, such as
    /// `[computed: c1]`.
    Piece,
    /// A horizontal rule, with all of its properties. It has no name.
    Rule,
    /// The mark of a cell, the text of a pop-up and so on.
    Other,
}

/// A piece of a line of [`DesignSource::text`] and the record it comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextPart {
    pub kind: TextPartKind,
    /// The number of the line.
    pub line: usize,
    /// Where it begins in the line, and its length, in bytes.
    pub start: usize,
    pub len: usize,
    /// Where it begins in all of the text of its record, in bytes.
    pub offset: usize,
    /// The number of the item in [`Database::note_items`].
    pub item: usize,
    /// Where its record begins in the item.
    pub record: usize,
    /// The numbers of its font and its paragraph style in [`DesignSource::styles`].
    pub font: Option<usize>,
    pub paragraph: Option<usize>,
    /// The number of the look of the cell whose mark this is.
    pub cell: Option<usize>,
}

/// A field of a form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesignField {
    pub name: String,
    pub description: String,
    /// Such as `text`, `names` or `rich text`.
    pub data_type: &'static str,
    /// Whether users can change it, such as `editable` or `computed`.
    pub editing: &'static str,
    /// Whether a form only refers to a shared field. Notes then uses that one, and
    /// not the copy of it in the form.
    pub is_shared: bool,
    /// The choices of a list, if a formula does not calculate them.
    pub choices: Vec<String>,
    /// The other properties.
    pub look: FieldLook,
}

/// A design element with its source.
#[derive(Debug, Clone)]
pub struct DesignSource {
    pub kind: DesignKind,
    pub title: String,
    pub aliases: Vec<String>,
    pub comment: String,
    /// Such as `de` or `de-AT`, as it is stored; empty for most elements. Several elements
    /// can have the same name in different languages.
    pub language: String,
    /// `$Flags`, which say what the element is.
    pub flags: String,
    /// Who may create documents with a form. Everybody if it is empty.
    pub creators: Vec<String>,
    /// Who may use the element, or read the documents that are created with a form.
    pub readers: Vec<String>,
    /// The template of the element alone.
    pub template: String,
    /// The replica ID of the database that the element is in.
    pub replica_id: Option<String>,
    pub codes: Vec<DesignCode>,
    pub fields: Vec<DesignField>,
    /// Those in the text, in this order.
    pub buttons: Vec<DesignButton>,
    /// Those in the text, in this order.
    pub images: Vec<DesignImage>,
    /// The views and outlines in the text.
    pub embedded: Vec<DesignEmbedded>,
    /// The action hotspots, pop-ups and links in the text, in this order.
    pub hotspots: Vec<DesignHotspot>,
    /// The sections in the text, in this order.
    pub sections: Vec<DesignSection>,
    pub tables: Vec<DesignTable>,
    /// The text of a form or page, with fields and buttons as `[name]`. A line with
    /// `[table name]` begins a table, and [`TABLE_END`] ends it. In it, `||` begins the
    /// first cell of a row and `|` the others.
    pub text: String,
    /// How many of its lines are in the header area, if the form has one.
    pub header_lines: Option<usize>,
    /// Where paragraphs can be added to it.
    pub places: Vec<TextPlace>,
    /// Where the pieces of its lines come from.
    pub parts: Vec<TextPart>,
    /// The properties of a form, subform or page.
    pub options: Option<FormOptions>,
    /// The fonts and paragraph styles of the text of a form or page.
    pub styles: Vec<TextStyle>,
    /// The actions of a form or view, or those that are shared, and their bar.
    pub actions: Option<ActionBar>,
    /// The numbers of the codes of each action in `codes`.
    pub action_codes: Vec<Range<usize>>,
    /// What starts an agent, and what it runs on.
    pub agent: Option<AgentOptions>,
    /// The arrangement of a frameset.
    pub frames: Option<FrameSet>,
    /// The entries of an outline.
    pub entries: Vec<OutlineEntry>,
    /// The properties of the database.
    pub database: Option<DatabaseProperties>,
    /// The contents of an image, a style sheet or another file. A custom control
    /// also has a file with its properties.
    pub files: Vec<(String, Vec<u8>)>,
    /// The compiled Java classes of an XPage or a Java file.
    pub classes: Vec<(String, Vec<u8>)>,
    /// What could not be read.
    pub problems: Vec<String>,
}

impl Database {
    /// Is this the default form or view of the database, or its other element of a
    /// class with a single one, such as the access control list?
    ///
    /// Only the header of the file tells it. Notes also marks such a note, but leaves
    /// the mark when another one becomes the default.
    pub fn is_default(&self, note: &ResolvedNote) -> bool {
        let class = note.header.note_class.0 & !CLASS_DEFAULT;
        // The first of them is for the class 2.
        let number = (class.trailing_zeros() as usize).checked_sub(1);
        let place = number.map(|n| HEADER_DEFAULTS + 4 * n);
        let place = place.filter(|_| class.is_power_of_two());
        let place = place.filter(|at| self.bytes().len() >= at + 4);
        let id = place.map(|at| u32_at(self.bytes(), at));
        id == Some(note.rrv_identifier)
    }

    /// The source of a design element, or `None` for other notes. Files that
    /// are attached to the element are in [`Database::file_objects`], columns
    /// of views in [`Database::view_design`].
    pub fn design_source(&self, note: &ResolvedNote) -> Option<DesignSource> {
        let names = self.cached_bdb()?;
        let items = self.note_items_walk(note).items.into_iter();
        let items = Items(
            items
                .map(|item| {
                    let kind = item.effective_kind(names.field_kind(item.name_id));
                    let name = names.name(item.name_id).unwrap_or_default();
                    (name, kind, item)
                })
                .collect(),
        );
        let flags = items.text("$Flags");
        let kind = kind(note.header.note_class.0, &flags)?;
        if kind == DesignKind::Properties {
            return self.is_default(note).then(|| self.properties_of(&items));
        }
        let mut titles = items.texts("$TITLE").into_iter();
        let mut title = titles.next().unwrap_or_default().trim().to_owned();
        if kind == DesignKind::Help && title.is_empty() {
            let is_about = note.header.note_class.0 & 0x7FFF == NoteClass::INFO;
            title = if is_about { "About" } else { "Using" }.to_owned();
        }
        let mut out = DesignSource {
            aliases: titles.map(|t| t.trim().to_owned()).collect(),
            comment: items.text("$Comment"),
            language: items.text("$LANGUAGE").trim().to_owned(),
            flags,
            creators: match kind {
                DesignKind::Form => items.texts("$FormUsers"),
                _ => Vec::new(),
            },
            readers: items.texts("$Readers"),
            template: items.text("$Class"),
            replica_id: self.replica_id(),
            options: items.form_options(kind),
            ..DesignSource::empty(kind, title)
        };
        if let Some(options) = &mut out.options {
            options.is_default = kind == DesignKind::Form && self.is_default(note);
        }
        out.read_items(&items);
        let selection = items.named("$Formula").next();
        if let Some((_, _, item)) = selection.filter(|_| !items.has("$ViewFormat")) {
            // A view without columns, as new databases have it.
            match Formula::from_compiled(item.data()) {
                Ok(formula) => {
                    let text = formula.selection_source(&Locale::us());
                    out.code("", "selection", CodeLanguage::Formula, text);
                }
                Err(e) => out.problem("", &format!("selection: {e}")),
            }
        }
        match kind {
            DesignKind::Agent => out.read_agent(&items),
            DesignKind::Image => out.read_image(&items),
            DesignKind::Outline => out.read_entries(&items),
            _ => out.read_file(&items),
        }
        let mut reader = Contents::new(&mut out);
        reader.faces = items.fonts();
        reader.read(&items, "$ServerJavaScriptLibrary");
        for code in &mut reader.out.codes {
            if code.language == CodeLanguage::JavaScript {
                code.language = CodeLanguage::ServerJavaScript;
            }
        }
        for name in [
            "$JavaScriptLibrary",
            "$HTMLCode",
            "$Body",
            "$BackgroundR5",
            "$FrameSet",
        ] {
            reader.read(&items, name);
        }
        if kind == DesignKind::Frameset {
            reader.out.frames = read_frames(&reader.frames, &reader.faces, &items.links());
            if reader.out.frames.is_none() {
                let problem = "the arrangement of the frames is not readable";
                reader.out.problems.push(problem.into());
            }
        }
        reader.finish_text(&items);
        let parts = items.named("$V5ACTIONS").map(|i| i.2.data());
        let parts: Vec<&[u8]> = parts.collect();
        reader.out.actions = (!parts.is_empty())
            .then(|| ActionBar::read(&parts))
            .flatten();
        // The older item has the same actions without what is new.
        match items.has("$V5ACTIONS") {
            true => {
                reader.read(&items, "$V5ACTIONS");
                reader.end_action();
                let ignored = reader.out.actions.as_ref();
                let ignored = ignored.map_or(0, ActionBar::ignored_actions);
                reader.out.action_codes.drain(..ignored);
            }
            false => reader.read(&items, "$ACTIONS"),
        }
        let known: Vec<String> = out.fields.iter().map(|f| f.name.clone()).collect();
        out.read_field_scripts(&items, &known);
        out.locate(&items);
        Some(out)
    }

    fn properties_of(&self, items: &Items<'_>) -> DesignSource {
        let text = |name: &str| items.has(name).then(|| items.text(name));
        let number = |name: &str| match items.named(name).next()? {
            (_, FieldKind::Number, item) => item.as_number(),
            _ => None,
        };
        let mut properties = DatabaseProperties::read(self.bytes(), text, number);
        properties.read_notes(self);
        let name = DatabaseProperties::NAME.to_owned();
        DesignSource {
            flags: items.text("$Flags"),
            database: Some(properties),
            ..DesignSource::empty(DesignKind::Properties, name)
        }
    }
}

/// The pieces of the text without the white space around it, for each line.
fn text_parts(
    text: &str,
    parts: Vec<Piece>,
    looks: &[PieceStyles],
    find: impl Fn(usize) -> Option<(usize, usize)>,
) -> Vec<TextPart> {
    let first = text.len() - text.trim_start().len();
    let end = text.trim_end().len();
    let mut out = Vec::new();
    // The number and start of the line, which only go on.
    let (mut line, mut line_start) = (0, first);
    for (piece, look) in parts.into_iter().zip(looks) {
        let (kind, range) = (piece.kind, piece.range);
        let Some((item, record)) = find(piece.record) else {
            continue;
        };
        let mut at = range.start.max(first);
        let range_end = range.end.min(end);
        while at < range_end {
            line += text[line_start..at].matches('\n').count();
            let before = text[line_start..at].rfind('\n');
            line_start += before.map_or(0, |i| i + 1);
            let rest = &text[at..range_end];
            let len = rest.find('\n').unwrap_or(rest.len());
            if len > 0 {
                out.push(TextPart {
                    kind,
                    line,
                    start: at - line_start,
                    len,
                    offset: at - range.start,
                    item,
                    record,
                    font: look.font,
                    paragraph: look.paragraph,
                    cell: look.cell,
                });
            }
            at += len + 1;
        }
    }
    out
}

fn kind(class: u16, flags: &str) -> Option<DesignKind> {
    use DesignKind::*;
    let has = |c: char| flags.contains(c);
    let class = NoteClass(class).of_element();
    let first = |kinds: &[(char, DesignKind)], other| {
        let found = kinds.iter().find(|k| has(k.0));
        found.map_or(other, |k| k.1)
    };
    Some(match class {
        NoteClass::FORM => first(
            &[
                ('#', Frameset),
                ('W', Page),
                ('i', Image),
                ('=', StyleSheet),
                ('@', Applet),
                ('y', SharedActions),
                ('^', SharedColumn),
                ('K', XPage),
                (';', CustomControl),
                ('[', Java),
                ('`', Theme),
                ('g', File),
                (':', CompositeApplication),
                ('|', CompositeApplication),
                ('U', Subform),
                ('%', Other),
            ],
            Form,
        ),
        NoteClass::VIEW => first(&[('^', SharedColumn), ('F', Folder)], View),
        NoteClass::FIELD => SharedField,
        NoteClass::FILTER if has('X') => return None,
        NoteClass::FILTER => first(
            &[
                ('s', ScriptLibrary),
                ('h', ScriptLibrary),
                ('.', ScriptLibrary),
                ('t', DatabaseScript),
                ('m', Outline),
                ('f', Agent),
            ],
            Other,
        ),
        NoteClass::INFO | NoteClass::HELP => Help,
        NoteClass::ICON => Properties,
        _ => return None,
    })
}

/// The items of a note with their names.
struct Items<'a>(Vec<(&'a str, FieldKind, NoteItem<'a>)>);

impl<'a> Items<'a> {
    fn named<'b>(
        &'b self,
        name: &'b str,
    ) -> impl Iterator<Item = &'b (&'a str, FieldKind, NoteItem<'a>)> {
        self.0
            .iter()
            .filter(move |i| i.0.eq_ignore_ascii_case(name))
    }

    fn has(&self, name: &str) -> bool {
        self.named(name).next().is_some()
    }

    /// The entries of a text, or none.
    fn texts(&self, name: &str) -> Vec<String> {
        match self.named(name).next() {
            Some((_, FieldKind::TextList, item)) => item.as_text_list().unwrap_or_default(),
            Some((_, FieldKind::Text, item)) => {
                item.as_text().split('|').map(str::to_owned).collect()
            }
            _ => Vec::new(),
        }
    }

    fn text(&self, name: &str) -> String {
        self.texts(name).join("|")
    }

    /// The IDs of links that only have a number. Designer keeps them in a field with another
    /// name than documents have.
    fn links(&self) -> Vec<u8> {
        let links = self.named("$FormLinks").next();
        let links = links.or_else(|| self.named("$Links").next());
        links.map_or(Vec::new(), |i| i.2.data().to_vec())
    }

    /// The names of styles. A long list is in several items.
    fn style_names(&self) -> Vec<String> {
        let lists = self.named(STYLE_NAMES);
        let lists = lists.filter(|i| i.1 == FieldKind::TextList);
        lists
            .flat_map(|i| i.2.as_text_list().unwrap_or_default())
            .collect()
    }

    /// The properties of a form, subform or page.
    fn form_options(&self, kind: DesignKind) -> Option<FormOptions> {
        let info = self.named("$Info").next()?;
        let mut out = FormOptions::new(kind, info.2.data())?;
        out.flags = self.text("$Flags");
        out.web_flags = self.text("$WebFlags");
        out.conflicts = self.text("$ConflictAction");
        out.repeat = self.text("$BackgroundRepeat");
        out.no_override = self.text("$NoBackgroundOverride") == "1";
        out.public_access = self.text("$PublicAccess") == "1";
        let data = |name: &str| -> Vec<u8> {
            // A field of the form can have the same name; its item has no value.
            let own = self.named(name).filter(|i| i.1 == FieldKind::RichText);
            own.flat_map(|i| i.2.data().to_vec()).collect()
        };
        out.image = data("$BackgroundR5");
        out.has_old_image = self.has("$Background");
        out.header_area = data("$RegionFrameset");
        out.launch = data("$AutoLaunch");
        out.printed = [data("$Header"), data("$Footer")];
        let own_text = |name: &str| {
            let mut own = self.named(name).filter(|i| i.1 == FieldKind::Text);
            own.next().map(|i| i.2.as_text()).unwrap_or_default()
        };
        out.print_flags = own_text("$HFFlags");
        out.keep_private = own_text("$KeepPrivate");
        out.frame = self.texts("$FrameInfo");
        let links = self.named("$HTMLCode").find_map(|item| {
            let records = walk_cd(item.2.data()).records;
            let links = records.iter().find(|r| r.signature == LINK_COLORS)?;
            Some(links.body.to_vec())
        });
        out.links = links.unwrap_or_default();
        Some(out)
    }

    /// The typefaces that the element lists.
    fn fonts(&self) -> HashMap<u8, String> {
        let fonts = self.named("$Fonts").next();
        fonts.map_or_else(HashMap::new, |i| font_faces(i.2.data()))
    }

    /// A long text can be in several items.
    fn long_text(&self, name: &str) -> Option<String> {
        let texts = self.named(name).filter(|i| i.1 == FieldKind::Text);
        let all: Vec<u8> = texts.flat_map(|i| i.2.data().to_vec()).collect();
        (!all.is_empty()).then(|| code_text(&all))
    }
}

/// The text of a script with `\n` at the end of the lines.
fn code_text(data: &[u8]) -> String {
    let text = decode_lmbcs(data).replace("\r\n", "\n");
    let text = text.replace(['\0', '\r'], "\n");
    text.trim_end().to_owned()
}

/// The text of LotusScript in a record. A zero byte ends it, and one more byte
/// with any value can fill up the record.
fn record_script(data: &[u8]) -> String {
    let end = data.iter().position(|b| *b == 0);
    script(&code_text(&data[..end.unwrap_or(data.len())]))
}

/// A script as in the designer: without the lines that separate its parts, and
/// without the declarations that the designer adds itself.
fn script(text: &str) -> String {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut generated = false;
    for line in text.lines() {
        // Such as `2:5:(Options):0:74`.
        if let Some(mark) = line.strip_prefix(SCRIPT_MARK) {
            parts.push(std::mem::take(&mut current));
            generated = mark.contains(":(Forward):");
        } else if !generated {
            current += line;
            current.push('\n');
        }
    }
    parts.push(current);
    let parts = parts.iter().map(|p| p.trim_matches('\n').trim_end());
    let parts: Vec<&str> = parts.filter(|p| !p.trim().is_empty()).collect();
    parts.join("\n\n")
}

fn source(formula: &[u8]) -> Result<String, String> {
    let formula = Formula::from_compiled(formula).map_err(|e| e.to_string())?;
    Ok(formula.source(&Locale::us()))
}

impl DesignSource {
    /// The text of a form whose items `$Body` have these contents, with its places. The
    /// number of an item in [`TextPlace::item`] is the one in this list.
    pub fn of_form(bodies: &[&[u8]]) -> Self {
        let item = |data| {
            (
                "$Body",
                FieldKind::RichText,
                NoteItem::new(0, ITEM_NO_TYPE_WORD, data),
            )
        };
        let items = Items(bodies.iter().map(|data| item(*data)).collect());
        let mut out = Self::empty(DesignKind::Form, String::new());
        let mut reader = Contents::new(&mut out);
        reader.read(&items, "$Body");
        reader.finish_text(&items);
        out
    }

    /// An element of which only the kind and the title are known.
    pub fn empty(kind: DesignKind, title: String) -> Self {
        Self {
            kind,
            title,
            aliases: Vec::new(),
            comment: String::new(),
            language: String::new(),
            flags: String::new(),
            creators: Vec::new(),
            readers: Vec::new(),
            template: String::new(),
            replica_id: None,
            codes: Vec::new(),
            fields: Vec::new(),
            buttons: Vec::new(),
            images: Vec::new(),
            embedded: Vec::new(),
            hotspots: Vec::new(),
            sections: Vec::new(),
            tables: Vec::new(),
            text: String::new(),
            header_lines: None,
            places: Vec::new(),
            parts: Vec::new(),
            agent: None,
            frames: None,
            entries: Vec::new(),
            database: None,
            files: Vec::new(),
            classes: Vec::new(),
            problems: Vec::new(),
            options: None,
            styles: Vec::new(),
            actions: None,
            action_codes: Vec::new(),
        }
    }

    fn read_items(&mut self, items: &Items<'_>) {
        for code in CODE_ITEMS {
            let (name, place, event) = (code.item, code.place, code.event);
            let Some((_, kind, item)) = items.named(name).next() else {
                continue;
            };
            if *kind == FieldKind::Formula {
                self.formula(place, event, item.data());
                continue;
            }
            let Some(text) = items.long_text(name) else {
                continue;
            };
            let text = script(&text);
            match items.named(name).count() {
                1 => self.stored(place, event, CodeLanguage::LotusScript, text, item.data()),
                _ => self.code(place, event, CodeLanguage::LotusScript, text),
            }
        }
    }

    fn read_field_scripts(&mut self, items: &Items<'_>, fields: &[String]) {
        for (name, kind, item) in &items.0 {
            let Some(field) = name.strip_prefix("$$") else {
                continue;
            };
            let same = |f: &&String| f.to_lowercase() == field.to_lowercase();
            let field = fields
                .iter()
                .find(|f| *f == field)
                .or(fields.iter().find(same));
            if let Some(field) = field.filter(|_| *kind == FieldKind::Text) {
                let text = code_text(item.data());
                if text.starts_with(SCRIPT_MARK) {
                    let place = format!("field {field}");
                    let text = script(&text);
                    self.stored(&place, "", CodeLanguage::LotusScript, text, item.data());
                }
            }
        }
    }

    /// Find the items of the codes, whose places in memory are known.
    fn locate(&mut self, items: &Items<'_>) {
        for code in &mut self.codes {
            code.location = code.location.and_then(|found| {
                items.0.iter().enumerate().find_map(|(item, i)| {
                    let data = i.2.data();
                    let start = found.start.checked_sub(data.as_ptr() as usize)?;
                    let len = found.len;
                    (start + len <= data.len()).then_some(CodeLocation { item, start, len })
                })
            });
        }
    }

    /// `data` is what is stored, for its location.
    fn stored(
        &mut self,
        place: &str,
        event: &str,
        language: CodeLanguage,
        source: String,
        data: &[u8],
    ) {
        let count = self.codes.len();
        self.code(place, event, language, source);
        if let Some(code) = self.codes.get_mut(count) {
            code.location = Some(CodeLocation::in_memory(data));
        }
    }

    fn code(&mut self, place: &str, event: &str, language: CodeLanguage, source: String) {
        if !source.trim().is_empty() {
            self.codes.push(DesignCode {
                place: place.to_owned(),
                event: event.to_owned(),
                language,
                source,
                location: None,
            });
        }
    }

    fn formula(&mut self, place: &str, event: &str, data: &[u8]) {
        match source(data) {
            Ok(source) => self.stored(place, event, CodeLanguage::Formula, source, data),
            Err(e) => self.problem(place, &format!("{event}: {e}")),
        }
    }

    fn read_entries(&mut self, items: &Items<'_>) {
        let values: Vec<_> = items.named("$SiteMapList").map(|i| i.2.data()).collect();
        let Some((entries, formulas)) = read_outline(&values) else {
            self.problems.push("the entries are not readable".into());
            return;
        };
        self.entries = entries;
        for formula in formulas {
            let label = &self.entries[formula.entry].label;
            let place = format!("entry {} {label}", formula.entry + 1);
            self.formula(place.trim_end(), formula.event, formula.data);
        }
    }

    fn read_agent(&mut self, items: &Items<'_>) {
        let data = |name: &str| {
            let values = items.named(name).map(|i| i.2.data());
            values.collect::<Vec<_>>().concat()
        };
        let text = |name: &str| {
            let item = items.named(name).next();
            item.map(|i| i.2.as_text().trim_end_matches('\0').to_owned())
        };
        let number = |name: &str| items.named(name).next()?.2.as_number();
        let agent = AgentOptions {
            info: data("$AssistInfo"),
            switches: text("$AssistFlags").unwrap_or_default(),
            flags: self.flags.clone(),
            more_flags: text("$FlagsExt").unwrap_or_default(),
            machine: text("$MachineName"),
            behalf: text("$OnBehalfOf"),
            restricted: number("$Restricted").map(|n| n as u8),
            public_access: text("$PublicAccess").is_some_and(|t| t == "1"),
            query: data("$AssistQuery"),
            actions: data("$AssistAction"),
        };
        if !agent.info.is_empty() && !agent.is_known() {
            self.problems.push("its settings are not readable".into());
        }
        if agent.has_simple_actions() {
            for step in agent
                .actions_text()
                .lines()
                .chain(agent.search_text().lines())
            {
                if step.starts_with("unknown ") {
                    self.problems.push(step.to_owned());
                }
            }
        } else {
            for (_, _, item) in items.named("$AssistAction") {
                self.agent_code(item.data());
            }
        }
        self.agent = Some(agent);
    }

    /// The formula or script of an agent.
    fn agent_code(&mut self, data: &[u8]) {
        for record in walk_cd(data).records {
            let body = record.body;
            match record.signature {
                AGENT_HEADER => {}
                AGENT_FORMULA if body.len() > 6 => match Formula::from_compiled(&body[6..]) {
                    Ok(formula) => {
                        // It runs on selected documents.
                        let text = formula.selection_source(&Locale::us());
                        self.code("", "action", CodeLanguage::Formula, text);
                    }
                    Err(e) => self.problem("", &format!("action: {e}")),
                },
                AGENT_SCRIPT if body.len() >= 8 => {
                    let len = u32_at(body, 4) as usize;
                    let text = &body[8..body.len().min(len.saturating_add(8))];
                    self.code("", "", CodeLanguage::LotusScript, record_script(text));
                }
                // Its source is in attached files.
                AGENT_JAVA => {}
                other => self.problem("", &format!("unknown action (record 0x{other:04X})")),
            }
        }
    }

    /// The simple actions of an action, button or hotspot.
    fn simple_actions(&mut self, place: &str, data: &[u8]) {
        let steps = agent_steps::click_actions(data);
        for step in steps.iter().filter(|s| s.starts_with("unknown ")) {
            self.problem(place, step);
        }
        let text = steps.join("\n");
        self.stored(place, "click", CodeLanguage::SimpleAction, text, data);
    }

    fn problem(&mut self, place: &str, problem: &str) {
        self.problems.push(match place {
            "" => problem.to_owned(),
            place => format!("{place}: {problem}"),
        });
    }

    fn read_file(&mut self, items: &Items<'_>) {
        if let Some(data) = self.file_data(items, "$FileData", "the file") {
            let name = items.texts("$FileNames").into_iter().next();
            // The title can have the path to the file.
            let name = name.filter(|n| !n.is_empty() && !self.title.ends_with(n.as_str()));
            self.files
                .push((name.unwrap_or_else(|| self.title.clone()), data));
        }
        if let Some(data) = self.file_data(items, "$ConfigData", "the configuration") {
            self.files.push((format!("{}-config", self.title), data));
        }
        // The names of the classes in the same order as the numbers of the items.
        for (number, name) in items.texts("$ClassIndexItem").into_iter().enumerate() {
            match self.file_data(items, &format!("$ClassData{number}"), &name) {
                Some(data) => self.classes.push((name, data)),
                None => self.problems.push(format!("{name} has no contents")),
            }
        }
    }

    /// The contents of a file, which can be in several items.
    fn file_data(&mut self, items: &Items<'_>, item: &str, what: &str) -> Option<Vec<u8>> {
        let mut data = Vec::new();
        let mut size = None;
        for (_, _, item) in items.named(item) {
            for record in walk_cd(item.data()).records {
                let body = record.body;
                match record.signature {
                    FILE_HEADER if body.len() >= 6 => size = Some(u32_at(body, 2) as usize),
                    FILE_SEGMENT if body.len() >= 12 => {
                        let len = usize::from(u16_at(body, 0));
                        data.extend_from_slice(&body[12..body.len().min(12 + len)]);
                    }
                    _ => {}
                }
            }
        }
        let size = size?;
        if size != data.len() {
            let found = data.len();
            let problem = format!("{what} has {found} instead of {size} bytes");
            self.problems.push(problem);
        }
        Some(data)
    }

    fn read_image(&mut self, items: &Items<'_>) {
        let mut data = Vec::new();
        let mut header = None;
        for (_, _, item) in items.named("$ImageData") {
            for record in walk_cd(item.data()).records {
                let body = record.body;
                match record.signature {
                    IMAGE_HEADER if body.len() >= 10 => {
                        header = Some((u16_at(body, 0), u32_at(body, 6) as usize));
                    }
                    IMAGE_SEGMENT if body.len() >= 4 => {
                        let len = usize::from(u16_at(body, 0));
                        data.extend_from_slice(&body[4..body.len().min(4 + len)]);
                    }
                    _ => {}
                }
            }
        }
        let Some((declared, size)) = header else {
            self.problems.push("the image has no contents".into());
            return;
        };
        if size != data.len() {
            let found = data.len();
            let problem = format!("the image has {found} instead of {size} bytes");
            self.problems.push(problem);
        }
        let ext = image_ext(declared, &data);
        let mut name = self.title.clone();
        let has_ending = name.rsplit_once('.').is_some_and(|n| {
            n.1.eq_ignore_ascii_case(ext) || (ext == "jpg" && n.1.eq_ignore_ascii_case("jpeg"))
        });
        if !has_ending {
            name = format!("{name}.{ext}");
        }
        self.files.push((name, data));
    }
}

/// The name of a field in its record.
fn field_name(body: &[u8]) -> String {
    let sizes = [18, 20, 24].map(|at| usize::from(u16_at(body, at)));
    let start = 32 + sizes.iter().sum::<usize>();
    decode_lmbcs(
        body.get(start..start + usize::from(u16_at(body, 26)))
            .unwrap_or_default(),
    )
}

/// A button or link that is still open.
struct Hotspot {
    /// Its first code and where its text begins.
    code: usize,
    text: usize,
    kind: u16,
    label: Option<String>,
    computed: Option<Computed>,
}

/// What a computed text has inside: an empty text with its font, and attributes for HTML.
struct Computed {
    /// The place of the record in memory.
    record: usize,
    font: Option<FontStyle>,
    style: u16,
    id: String,
}

/// Whether a computed text can have this name. Those of a `c` with a number are for texts
/// without a name of their own.
pub fn is_computed_name(name: &str) -> bool {
    let number = name.strip_prefix('c').unwrap_or_default();
    is_style_name(name) && (number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()))
}

/// Whether a line of a form begins or ends a table.
pub fn is_table_line(line: &str) -> bool {
    line == TABLE_END || line.starts_with("[table ") && line.ends_with(']')
}

/// Reads the records of a form, page or bar of actions.
struct Contents<'a, 'd> {
    out: &'a mut DesignSource,
    text: String,
    place: String,
    hotspots: Vec<Hotspot>,
    /// Codes of the next field, whose name is not known yet.
    pending: Vec<(&'static str, &'d [u8])>,
    /// An event whose script comes in the next records.
    event: Option<Event>,
    /// The records of a frameset.
    frames: Vec<FrameRecord<'d>>,
    /// Places for new paragraphs: the length of the text before them, a record,
    /// and whether they are after it.
    places: Vec<Place>,
    /// The length of the text in the header area of a form.
    header: Option<usize>,
    parts: Vec<Piece>,
    /// The number of the present paragraph style.
    style: u16,
    definitions: Definitions<'d>,
    /// Paragraph styles with the formula of another one, whose number comes first.
    shared_formulas: Vec<(u16, u16)>,
    faces: HashMap<u8, String>,
    /// How many pieces there were when the present enclosure began.
    enclosure: Option<usize>,
    /// The records of the field in the present enclosure.
    field_look: FieldLook,
    /// Whether the field itself is one of them already.
    has_field: bool,
    /// Whether there was a color.
    has_color: bool,
    /// The names of all fields in the text.
    field_names: Vec<String>,
    /// Whether the records belong to a button.
    has_button: bool,
    /// What comes in front of a table.
    table_look: TableLook,
    open_tables: Vec<OpenTable>,
    /// The cells with the number of the piece that begins them.
    cells: Vec<(usize, CellParts)>,
    /// Where the text of a cell begins that is empty until now.
    cell_start: Option<usize>,
    /// Whether the contents of the cell are over.
    is_cell_complete: bool,
    /// How many computed texts and subforms there were, and the names of the texts.
    computed: Vec<String>,
    subforms: usize,
    /// The last record ended this computed text, or began an embedded element.
    ended: Option<Computed>,
    is_embedded: bool,
    /// The embedded views and outlines as the text calls them, and the present one until all of
    /// its records are known, with what is in front of it.
    elements: Vec<String>,
    element: Option<EmbeddedLook>,
    element_link: &'d [u8],
    /// What the field `$FormLinks` has.
    links: Vec<u8>,
    /// The places of the links by their number that are only a part of a hotspot.
    hotspot_icons: HashSet<usize>,
    /// The image or rule whose records come now, and the contents of the record before this
    /// one if it begins an enclosure.
    picture: Option<Picture<'d>>,
    begun: &'d [u8],
    /// Whether it is in a layout region, whose images have a place of their own.
    is_layout: bool,
    /// The names of the hotspots that the text shows, by the places in memory of the records
    /// that begin and end them.
    hotspot_begins: HashMap<usize, String>,
    hotspot_ends: HashMap<usize, String>,
    /// The places of the first records at the ends of hotspots.
    hotspot_tails: HashSet<usize>,
    /// The same for sections.
    section_begins: HashMap<usize, String>,
    section_ends: HashMap<usize, String>,
    section_tails: HashSet<usize>,
    /// The section whose title comes now.
    section: Option<String>,
}

/// A place for new paragraphs.
struct Place {
    /// The length of the text before it.
    len: usize,
    record: CodeLocation,
    /// Whether it is after the record, or before it.
    is_after: bool,
    is_in_section: bool,
}

/// An image or a horizontal rule.
struct Picture<'d> {
    /// The place of its first record in memory.
    record: usize,
    /// Whether the records around it say that it ends.
    is_enclosed: bool,
    kind: PictureKind<'d>,
}

enum PictureKind<'d> {
    /// The look, and the record with the resource.
    Image(ImageLook, &'d [u8]),
    /// The rule and its color.
    Rule(&'d [u8], &'d [u8]),
}

/// A table that has not ended.
struct OpenTable {
    /// Its number, and that of the present cell.
    table: usize,
    cell: Option<usize>,
    /// The records of the cells in the first row.
    first: Vec<Vec<u8>>,
}

/// A piece of the text.
struct Piece {
    kind: TextPartKind,
    range: std::ops::Range<usize>,
    /// The place of its record in memory.
    record: usize,
    font: Option<FontStyle>,
    /// The number of its paragraph style, if the record is inside of a paragraph.
    style: Option<u16>,
}

struct Event {
    name: String,
    len: usize,
    data: Vec<u8>,
    location: CodeLocation,
}

/// The place of the formulas of a frame.
fn place_of_frame(body: &[u8]) -> String {
    match frame_name(body) {
        name if name.is_empty() => "frame".to_owned(),
        name => format!("frame {name}"),
    }
}

impl<'a, 'd> Contents<'a, 'd> {
    fn new(out: &'a mut DesignSource) -> Self {
        Self {
            out,
            text: String::new(),
            place: String::new(),
            hotspots: Vec::new(),
            pending: Vec::new(),
            event: None,
            frames: Vec::new(),
            places: Vec::new(),
            header: None,
            parts: Vec::new(),
            style: 0,
            definitions: Definitions::new(),
            shared_formulas: Vec::new(),
            faces: HashMap::new(),
            enclosure: None,
            field_look: FieldLook::default(),
            has_field: false,
            has_color: false,
            field_names: Vec::new(),
            has_button: false,
            table_look: TableLook::default(),
            open_tables: Vec::new(),
            cells: Vec::new(),
            cell_start: None,
            is_cell_complete: false,
            computed: Vec::new(),
            subforms: 0,
            ended: None,
            is_embedded: false,
            picture: None,
            begun: &[],
            is_layout: false,
            hotspot_begins: HashMap::new(),
            hotspot_ends: HashMap::new(),
            hotspot_tails: HashSet::new(),
            section_begins: HashMap::new(),
            section_ends: HashMap::new(),
            section_tails: HashSet::new(),
            section: None,
            elements: Vec::new(),
            element: None,
            element_link: &[],
            links: Vec::new(),
            hotspot_icons: HashSet::new(),
        }
    }

    fn read(&mut self, items: &'d Items<'_>, name: &'static str) {
        self.place = match name {
            "$BackgroundR5" => "background".to_owned(),
            // The actions that follow have places of their own.
            "$V5ACTIONS" => ActionBar::PLACE.to_owned(),
            _ => String::new(),
        };
        if name == "$Body" {
            let fields = items.named(name).flat_map(|i| walk_cd(i.2.data()).records);
            let fields = fields.filter(|r| r.signature == FIELD && r.body.len() >= 32);
            self.field_names = fields.map(|r| field_name(r.body)).collect();
            self.links = items.links();
            self.name_hotspots(items);
            self.name_sections(items);
        }
        let mut nesting = CdNesting::default();
        let mut last = None;
        for (_, _, item) in items.named(name).filter(|i| i.1 == FieldKind::RichText) {
            let walk = walk_cd(item.data());
            if walk.unread > 0 {
                let problem = format!("{} bytes of {name} are not readable", walk.unread);
                self.out.problems.push(problem);
            }
            for record in &walk.records {
                let is_own = name == "$Body" && self.picture_part(record);
                if name == "$Body" && REGIONS.contains(&record.signature) {
                    // The first one that ends is the header.
                    if record.signature == REGIONS[1] && self.header.is_none() {
                        self.header = Some(self.text.len());
                    }
                    continue;
                }
                let is_end = self
                    .section_tails
                    .contains(&(record.bytes.as_ptr() as usize));
                if is_end && nesting.is_in_section() {
                    self.add_place(record, false, true);
                }
                if name == "$Body" && nesting.is_in_cell() {
                    self.place_in_cell(record, nesting.is_in_section());
                }
                nesting.read(record);
                if is_own {
                    last = Some(CodeLocation::in_memory(record.bytes));
                    continue;
                }
                let is_paragraph = name == "$Body" && record.signature == PARAGRAPH;
                if is_paragraph && nesting.is_outside_or_in_section() {
                    self.new_line();
                    self.add_place(record, false, nesting.is_in_section());
                }
                let start = self.text.len();
                self.record(record);
                self.add_part(start, record);
                if name == "$Body" {
                    self.look(record);
                }
                last = Some(CodeLocation::in_memory(record.bytes));
            }
        }
        self.end_picture(None);
        if name == "$Body" && nesting.is_outside() {
            self.places.extend(last.map(|record| Place {
                len: self.text.len(),
                record,
                is_after: true,
                is_in_section: false,
            }));
        }
        self.end_event();
        while !self.hotspots.is_empty() {
            self.end_hotspot();
        }
        self.ended = None;
    }

    /// Find the action hotspots, pop-ups and links, and give them names.
    fn name_hotspots(&mut self, items: &'d Items<'_>) {
        let texts = items.named("$Body").filter(|i| i.1 == FieldKind::RichText);
        let records: Vec<CdRecord<'_>> = texts.flat_map(|i| walk_cd(i.2.data()).records).collect();
        let place = |at: usize| records[at].bytes.as_ptr() as usize;
        let parts: Vec<(u16, &[u8])> = records.iter().map(|r| (r.signature, r.body)).collect();
        let hotspots = &mut self.out.hotspots;
        let mut without_name = 0;
        for hotspot in find_hotspots(&parts) {
            let inside = &records[hotspot.begin.clone()];
            let inside = inside.iter().filter(|r| r.signature == NUMBERED_LINK);
            let inside = inside.map(|r| r.bytes.as_ptr() as usize);
            self.hotspot_icons.extend(inside);
            let mut look = HotspotLook::read(&parts, &hotspot);
            look.link = link_with_ids(&look.link, &self.links).into_owned();
            let id = html_lines(&look.html)
                .into_iter()
                .find(|l| l.0 == "HTML id");
            let id = id.map(|l| l.1).filter(|id| is_hotspot_name(id));
            let id = id.filter(|id| !hotspots.iter().any(|h| h.name == *id));
            let name = id.unwrap_or_else(|| {
                without_name += 1;
                format!("h{without_name}")
            });
            self.hotspot_begins
                .insert(place(hotspot.first()), name.clone());
            self.hotspot_ends.insert(place(hotspot.last), name.clone());
            self.hotspot_tails.insert(place(hotspot.end.start));
            hotspots.push(DesignHotspot { name, look });
        }
    }

    fn add_place(&mut self, record: &CdRecord<'_>, is_after: bool, is_in_section: bool) {
        self.places.push(Place {
            len: self.text.len(),
            record: CodeLocation::in_memory(record.bytes),
            is_after,
            is_in_section,
        });
    }

    /// Find the sections. Their names are only numbers.
    fn name_sections(&mut self, items: &'d Items<'_>) {
        let texts = items.named("$Body").filter(|i| i.1 == FieldKind::RichText);
        let records: Vec<CdRecord<'_>> = texts.flat_map(|i| walk_cd(i.2.data()).records).collect();
        let place = |at: usize| records[at].bytes.as_ptr() as usize;
        let parts: Vec<(u16, &[u8])> = records.iter().map(|r| (r.signature, r.body)).collect();
        for (number, section) in find_sections(&parts).into_iter().enumerate() {
            let look = SectionLook::read(&parts, &section);
            let name = format!("s{}", number + 1);
            self.section_begins
                .insert(place(section.first), name.clone());
            self.section_ends.insert(place(section.last), name.clone());
            self.section_tails.insert(place(section.end.start));
            self.out.sections.push(DesignSection {
                name,
                title_font: look.title_font(&self.faces),
                look,
            });
        }
    }

    /// The mark of a section in the text, which has a line of its own, except for the first
    /// one in a cell.
    fn section_mark(&mut self, mark: &str) {
        if self.cell_start != Some(self.text.len()) {
            self.new_line();
        }
        self.text += &format!("[{mark}]\n");
        self.is_embedded = true;
    }

    /// The mark of a hotspot in the text.
    fn hotspot_mark(&mut self, mark: &str) {
        self.text += &format!("[{mark}]");
        self.is_embedded = true;
    }

    /// Now all of the text is known.
    fn finish_text(&mut self, items: &Items<'_>) {
        let text = std::mem::take(&mut self.text);
        let leading = text.len() - text.trim_start().len();
        let find = |record: usize| {
            let mut found = items.0.iter().enumerate().filter_map(|(item, i)| {
                let start = record.checked_sub(i.2.data().as_ptr() as usize)?;
                (start < i.2.data().len()).then_some((item, start))
            });
            found.next()
        };
        let pieces = std::mem::take(&mut self.parts);
        let has_styles = matches!(
            self.out.kind,
            DesignKind::Form | DesignKind::Subform | DesignKind::Page | DesignKind::Help
        );
        let looks = match has_styles {
            true if !text.trim().is_empty() => {
                self.share_formulas();
                let looks = self.name_styles(&pieces, &text, &items.style_names());
                self.out.styles = looks.0;
                self.read_hide_formulas();
                looks.1
            }
            _ => {
                // Without styles, only the numbers are left as names.
                for (number, (_, formula)) in std::mem::take(&mut self.definitions) {
                    if !formula.is_empty() {
                        let place = format!("paragraph style {number}");
                        self.out.formula(&place, "hide when", formula);
                    }
                }
                vec![PieceStyles::default(); pieces.len()]
            }
        };
        self.out.parts = text_parts(&text, pieces, &looks, find);
        let lines = |len: usize| text.get(leading..len).unwrap_or_default().lines().count();
        self.out.header_lines = self.header.map(lines);
        for place in std::mem::take(&mut self.places) {
            let record = place.record;
            let place = find(record.start).map(|(item, start)| TextPlace {
                lines: lines(place.len),
                item,
                start: start + if place.is_after { record.len } else { 0 },
                is_in_section: place.is_in_section,
            });
            self.out.places.extend(place);
        }
        self.out.text = text.trim().to_owned();
    }

    /// Collect the records of an image or a horizontal rule. Returns whether this is one.
    fn picture_part(&mut self, record: &CdRecord<'d>) -> bool {
        let (signature, body) = (record.signature, record.body);
        // The attributes for HTML can also be those of the hotspot around it.
        let tail = record.bytes.as_ptr() as usize;
        let is_tail = self.hotspot_tails.contains(&tail);
        let is_part = match self.picture.as_mut().filter(|_| !is_tail) {
            Some(picture) => match &mut picture.kind {
                PictureKind::Image(look, resource) => {
                    let is_part = pictures::IMAGE_RECORDS.contains(&signature);
                    if signature == pictures::RESOURCE {
                        *resource = body;
                    }
                    if let Some(part) = look.part_mut(signature).filter(|_| is_part) {
                        *part = body.to_vec();
                    }
                    is_part
                }
                PictureKind::Rule(_, color) => {
                    let is_part = picture.is_enclosed && pictures::is_part_of_rule(signature, body);
                    if is_part && signature == pictures::RULE_COLOR {
                        *color = body;
                    }
                    is_part
                }
            },
            None => false,
        };
        if is_part {
            return true;
        }
        self.end_picture(Some(record));
        let around = std::mem::take(&mut self.begun);
        match signature {
            BEGIN => self.begun = body,
            LAYOUT => self.is_layout = true,
            LAYOUT_END => self.is_layout = false,
            _ => {}
        }
        let (kind, own) = match signature {
            pictures::GRAPHIC if !self.is_layout => {
                let look = ImageLook {
                    graphic: body.to_vec(),
                    ..ImageLook::default()
                };
                (PictureKind::Image(look, &[]), pictures::AROUND_IMAGE)
            }
            pictures::RULE => (PictureKind::Rule(body, &[]), pictures::AROUND_RULE),
            _ => return false,
        };
        self.end_event();
        self.picture = Some(Picture {
            record: record.bytes.as_ptr() as usize,
            is_enclosed: around == own,
            kind,
        });
        true
    }

    /// Now all of an image or rule is known, as this record follows.
    fn end_picture(&mut self, next: Option<&CdRecord<'_>>) {
        let Some(picture) = self.picture.take() else {
            return;
        };
        let start = self.text.len();
        let is_tail = next.is_some_and(|r| {
            let place = r.bytes.as_ptr() as usize;
            self.hotspot_tails.contains(&place)
        });
        let next = next.map(|r| (r.signature, r.body));
        // Others have something unknown in them, and stay as they are.
        let is_whole = |around: [u8; 4]| match picture.is_enclosed {
            true => next == Some((END, &around)),
            false => next.map(|n| n.0) != Some(HTML) || is_tail,
        };
        let kind = match picture.kind {
            PictureKind::Rule(rule, color) => {
                let look = RuleLook::read(rule, color);
                let look = look.filter(|_| is_whole(pictures::AROUND_RULE));
                let text = look.as_ref().map(RuleLook::to_string);
                self.text += &format!("[{}]", text.as_deref().unwrap_or(RULE_TEXT));
                look.map_or(TextPartKind::Other, |_| TextPartKind::Rule)
            }
            PictureKind::Image(look, resource) => {
                let is_whole = is_whole(pictures::AROUND_IMAGE);
                self.image(look, resource, is_whole);
                match is_whole {
                    true => TextPartKind::Piece,
                    false => TextPartKind::Other,
                }
            }
        };
        self.parts.push(Piece {
            kind,
            range: start..self.text.len(),
            record: picture.record,
            font: None,
            style: Some(self.style),
        });
    }

    fn image(&mut self, look: ImageLook, resource: &'d [u8], is_whole: bool) {
        let kind = look.kind();
        let images = &self.out.images;
        let is_taken = |name: &str| images.iter().any(|i| i.name == name);
        let number = |begin: char| {
            let first = 1 + images.iter().filter(|i| i.kind == kind).count();
            let mut names = (first..).map(|n| format!("{begin}{n}"));
            names.find(|n| !is_taken(n)).unwrap_or_default()
        };
        let name = match kind {
            ImageKind::Resource => image_name(&look.resource(), is_taken),
            ImageKind::Computed => number('i'),
            ImageKind::Embedded => number('e'),
        };
        self.text += &format!("[{}: {name}]", kind.text());
        if let [Some(formula), kind] = link_formulas(resource) {
            let place = std::mem::replace(&mut self.place, format!("{COMPUTED_IMAGE} {name}"));
            self.formula("value", formula);
            if let Some(kind) = kind {
                self.formula("kind of the resource", kind);
            }
            self.place = place;
        }
        if is_whole {
            self.out.images.push(DesignImage {
                kind,
                name,
                caption_font: look.caption_font(&self.faces),
                look,
            });
        }
    }

    /// Before a record in a cell, which can be the place for new paragraphs.
    fn place_in_cell(&mut self, record: &CdRecord<'_>, is_in_section: bool) {
        let Some(Some(_)) = self.open_tables.last().map(|t| t.cell) else {
            return;
        };
        if record.signature == PARAGRAPH {
            self.is_cell_complete = false;
            // The first text of a cell belongs to the line with its mark.
            if self.cell_start != Some(self.text.len()) {
                self.new_line();
                self.add_place(record, false, is_in_section);
            }
            return;
        }
        let ends = [&CELLS[..], &TABLE_ENDS, &table_looks::CELL_LOOKS].concat();
        if ends.contains(&record.signature) && !self.is_cell_complete {
            self.add_place(record, false, false);
            self.is_cell_complete = true;
        }
    }

    /// Remember what the record has added to the text.
    fn add_part(&mut self, start: usize, record: &CdRecord<'_>) {
        let kind = match record.signature {
            TEXT => TextPartKind::Text,
            FIELD => TextPartKind::Field,
            BUTTON if self.has_button => TextPartKind::Button,
            _ if self.is_embedded => TextPartKind::Piece,
            _ => TextPartKind::Other,
        };
        self.is_embedded = false;
        if let Some(computed) = self.ended.take() {
            self.parts.push(Piece {
                kind: TextPartKind::Piece,
                range: start..self.text.len(),
                record: computed.record,
                font: computed.font,
                style: Some(computed.style),
            });
            return;
        }
        if !self.text[start..].trim_matches('\n').is_empty() {
            let place = record.bytes.as_ptr() as usize;
            let body = record.body;
            let font = match kind {
                TextPartKind::Text => body.get(..4),
                TextPartKind::Field => body.get(14..18),
                _ => None,
            };
            let font: Option<[u8; 4]> = font.and_then(|f| f.try_into().ok());
            // The paragraph in front of these is not theirs.
            let ends = self.section_ends.contains_key(&place);
            let marks = [CELLS, TABLE_ENDS].concat();
            self.parts.push(Piece {
                kind,
                range: start..self.text.len(),
                record: place,
                font: font.map(|f| FontStyle::read(f, &self.faces)),
                style: (!ends && !marks.contains(&record.signature)).then_some(self.style),
            });
        }
    }

    /// Remember what a record says about the look of the text.
    fn look(&mut self, record: &CdRecord<'d>) {
        let body = record.body;
        match record.signature {
            STYLE if body.len() >= 2 => self.style = u16_at(body, 0),
            STYLE_DEFINITION if body.len() >= 2 => {
                let definition = self.definitions.entry(u16_at(body, 0)).or_default();
                definition.0 = body;
            }
            STYLE_FORMULA if body.len() > 10 => {
                let definition = self.definitions.entry(u16_at(body, 0)).or_default();
                definition.1 = &body[10..];
            }
            SHARED_FORMULA if body.len() >= 4 => {
                self.shared_formulas
                    .push((u16_at(body, 0), u16_at(body, 2)));
            }
            BEGIN => {
                self.enclosure = Some(self.parts.len());
                self.has_color = false;
            }
            END | PARAGRAPH => self.enclosure = None,
            COLOR => {
                let first = self.enclosure.unwrap_or(self.parts.len());
                // The second one is the background of a control.
                if self.enclosure.is_some() && self.has_color {
                    return;
                }
                self.has_color = true;
                let fonts = self.parts[first..].iter_mut();
                let fonts = fonts.filter_map(|p| p.font.as_mut());
                fonts.for_each(|font| font.read_color(body));
            }
            _ => {}
        }
    }

    /// Give the paragraph styles the formulas that they have together with others, and take
    /// away those that do not count.
    fn share_formulas(&mut self) {
        for (from, to) in std::mem::take(&mut self.shared_formulas) {
            let formula = self.definitions.get(&from).map_or(&[][..], |d| d.1);
            if let Some(to) = self.definitions.get_mut(&to).filter(|d| d.1.is_empty()) {
                to.1 = formula;
            }
        }
        for (look, formula) in self.definitions.values_mut() {
            if !ParagraphStyle::read(look).is_hidden_by_formula() {
                *formula = &[];
            }
        }
    }

    /// The formulas of the paragraph styles that have names now.
    fn read_hide_formulas(&mut self) {
        for style in &mut self.out.styles {
            let mut numbers = style.numbers.iter();
            let Some((_, formula)) = numbers.find_map(|n| self.definitions.get(n)) else {
                continue;
            };
            if formula.is_empty() {
                continue;
            }
            match source(formula) {
                Ok(text) => style.hide_when = Some(text),
                Err(e) => {
                    let name = &style.name;
                    let problem = format!("paragraph {name}: hide when: {e}");
                    self.out.problems.push(problem);
                }
            }
        }
    }

    /// The styles, and the numbers of the font and paragraph style of each piece.
    fn name_styles(
        &self,
        pieces: &[Piece],
        text: &str,
        stored: &[String],
    ) -> (Vec<TextStyle>, Vec<PieceStyles>) {
        let fonts = pieces.iter().map(|p| {
            // White space looks the same in many fonts.
            let count = text[p.range.clone()].chars();
            let count = count.filter(|c| !c.is_whitespace()).count();
            (p.font.clone().filter(|_| count > 0), count)
        });
        let fonts: Vec<_> = fonts.collect();
        let paragraphs: Vec<Option<u16>> = pieces.iter().map(|p| p.style).collect();
        let mut cells = vec![None; pieces.len()];
        for (piece, parts) in &self.cells {
            // Those that belong to another one do not show their own look.
            if let Some(cell) = cells.get_mut(*piece).filter(|_| !parts.is_covered()) {
                *cell = Some(parts.style());
            }
        }
        name_styles(&fonts, &paragraphs, &cells, &self.definitions, stored)
    }

    /// Reads what belongs to a table or to one of its cells.
    fn table_part(&mut self, record: &CdRecord<'d>) {
        let (signature, body) = (record.signature, record.body);
        let look = &mut self.table_look;
        let is_new = !look.prefix.is_empty();
        match signature {
            table_looks::PREFIX => {
                *look = TableLook {
                    prefix: body.to_vec(),
                    ..TableLook::default()
                };
            }
            table_looks::MORE if is_new => look.more = body.to_vec(),
            table_looks::FRAME if is_new => look.frame = body.to_vec(),
            table_looks::FRAME_IMAGE if is_new => look.has_frame_image = true,
            table_looks::TABLE_HTML if is_new => look.html = body.to_vec(),
            PARAGRAPH => *look = TableLook::default(),
            s if TABLES.contains(&s) => {
                let mut look = std::mem::take(look);
                look.begin = body.to_vec();
                self.begin_table(look);
            }
            s if TABLE_ENDS.contains(&s) => self.end_table(),
            s if CELLS.contains(&s) && body.len() >= 2 => self.begin_cell(body),
            _ => {}
        }
        let Some(open) = self.open_tables.last() else {
            return;
        };
        let table = &mut self.out.tables[open.table];
        match (signature, open.cell) {
            (table_looks::TIMER, None) => table.look.timer = body.to_vec(),
            (table_looks::ROW_TEXTS, Some(cell)) => {
                let row = self.cells[cell].1.cell[0];
                let text = RowText::read(body).filter(|t| !t.1.is_empty());
                table
                    .rows
                    .extend(text.map(|(kind, text)| (row, kind, text)));
            }
            (table_looks::CELL_HTML, Some(cell)) => {
                let cell = &self.cells[cell].1.cell;
                let lines = html_lines(body).into_iter();
                let place = [cell[0], cell[1]];
                (table.cells).extend(lines.map(|(key, text)| (place, key, text)));
            }
            (_, Some(cell)) => {
                if let Some(part) = self.cells[cell].1.part(signature) {
                    *part = body.to_vec();
                }
            }
            _ => {}
        }
    }

    fn begin_table(&mut self, look: TableLook) {
        let tables = &mut self.out.tables;
        let id = look.id();
        let has_name = is_style_name(&id)
            && !(id.starts_with('t') && id[1..].bytes().all(|b| b.is_ascii_digit()))
            && !tables.iter().any(|t| t.name == id);
        let name = match has_name {
            true => id,
            false => format!("t{}", tables.len() + 1),
        };
        self.open_tables.push(OpenTable {
            table: tables.len(),
            cell: None,
            first: Vec::new(),
        });
        tables.push(DesignTable {
            tab_font: look.tab_font(&self.faces),
            name: name.clone(),
            look,
            columns: Vec::new(),
            rows: Vec::new(),
            cells: Vec::new(),
        });
        self.cell_start = None;
        self.new_line();
        self.text += &format!("[table {name}]");
        self.new_line();
    }

    fn end_table(&mut self) {
        self.cell_start = None;
        self.is_cell_complete = false;
        self.new_line();
        if let Some(open) = self.open_tables.pop() {
            let table = &mut self.out.tables[open.table];
            table.columns = table.look.columns(&open.first);
            table.rows.sort_by_key(|r| (r.0, r.1));
            self.text += TABLE_END;
        }
    }

    fn begin_cell(&mut self, body: &[u8]) {
        self.cell_start = None;
        self.is_cell_complete = false;
        self.new_line();
        let first = if body[1] == 0 { "||" } else { "|" };
        let parts = CellParts {
            cell: body.to_vec(),
            ..CellParts::default()
        };
        self.text += &format!("{first}{} ", parts.merged());
        self.cell_start = Some(self.text.len());
        if let Some(open) = self.open_tables.last_mut() {
            open.cell = Some(self.cells.len());
            if body[0] == 0 {
                open.first.push(body.to_vec());
            }
        }
        self.cells.push((self.parts.len(), parts));
    }

    fn formula(&mut self, event: &str, data: &[u8]) {
        let place = self.place.clone();
        self.out.formula(&place, event, data);
    }

    fn record(&mut self, record: &CdRecord<'d>) {
        let body = record.body;
        if ![EVENT_DATA, CLIENT_EVENT_DATA].contains(&record.signature) {
            self.end_event();
        }
        self.field_part(record);
        self.table_part(record);
        if [BEGIN, END, PARAGRAPH].contains(&record.signature) {
            self.has_button = false;
        }
        self.computed_part(record);
        self.element_part(record);
        match record.signature {
            TEXT if body.len() >= 4 => {
                let text = decode_lmbcs(&body[4..]);
                self.text += &text.replace(['\0', '\r'], "\n");
            }
            // The first text of a cell is in the line with its mark.
            PARAGRAPH if self.cell_start != Some(self.text.len()) => self.new_line(),
            // What follows does not belong to the field.
            END if [FIELD, FIELD_ID]
                .iter()
                .any(|f| body.ends_with(&f.to_le_bytes())) =>
            {
                self.place.clear();
            }
            FIELD if body.len() >= 32 => self.field(body),
            FIELD_EXTENSION if body.len() >= 76 => self.field_extension(body),
            FIELD_MORE => {
                let formula = FieldLook::html_formula(body);
                self.pending.extend(formula.map(|f| ("HTML attributes", f)));
            }
            LINK if body.len() >= 6 => {
                let name = self.hotspot_begins.get(&(record.bytes.as_ptr() as usize));
                let mark = name.map(|n| hotspot_begin(n));
                self.place = mark.clone().unwrap_or("link".to_owned());
                if let Some(mark) = mark {
                    self.hotspot_mark(&mark);
                }
                self.hotspots.push(Hotspot {
                    code: self.out.codes.len(),
                    text: self.text.len(),
                    kind: u16_at(body, 0),
                    label: None,
                    computed: None,
                });
                if u16_at(body, 0) == SUBFORM && body.len() > 8 {
                    match u32_at(body, 2) & HOTSPOT_FORMULA {
                        0 => self.embedded(SUBFORM, &body[8..]),
                        _ => self.computed_subform(&body[8..]),
                    }
                }
            }
            // The address of the link that has begun, once more.
            0xFFAD if body.len() >= 8 && self.is_address(body) => {}
            s if self
                .section_begins
                .contains_key(&(record.bytes.as_ptr() as usize)) =>
            {
                debug_assert_eq!(s, 0xFFAD);
                let name = self.section_begins.get(&(record.bytes.as_ptr() as usize));
                let mark = section_begin(name.map_or("", |n| n));
                self.section_mark(&mark);
                self.begin_hotspot(body, None);
                self.section = Some(mark);
            }
            SECTION_TITLE => {
                let Some(mark) = self.section.take() else {
                    return;
                };
                self.place = mark;
                let look = SectionLook {
                    title: body.to_vec(),
                    ..SectionLook::default()
                };
                if let Some(formula) = look.formula() {
                    self.formula("title", &body[formula]);
                }
                self.place.clear();
            }
            s if HOTSPOTS.contains(&s) && body.len() >= 8 => {
                let name = self.hotspot_begins.get(&(record.bytes.as_ptr() as usize));
                let mark = name.map(|n| hotspot_begin(n));
                self.begin_hotspot(body, mark);
                self.begin_element(record);
            }
            NUMBERED_LINK | LINK_ICON if !self.is_layout => self.link_icon(record),
            s if HOTSPOT_ENDS.contains(&s) => {
                self.end_element();
                self.end_hotspot();
                let own = record.bytes.as_ptr() as usize;
                if let Some(name) = self.section_ends.get(&own) {
                    let mark = section_end(name);
                    self.section_mark(&mark);
                }
                let name = self.hotspot_ends.get(&own);
                if let Some(mark) = name.map(|n| hotspot_end(n)) {
                    self.hotspot_mark(&mark);
                }
            }
            BUTTON if body.len() >= 12 => self.button(body),
            s if self.has_button => self.button_part(s, body),
            s if RESOURCES.contains(&s) && body.len() > 22 => self.resource(s, body),
            TARGET_FRAME if body.len() > 8 && u16_at(body, 2) == 1 => {
                let len = usize::from(u16_at(body, 0));
                self.formula("target frame", &body[8..body.len().min(8 + len)]);
            }
            EMBEDDED_VIEW if body.len() > 28 => self.formula("single category", &body[28..]),
            FRAMESET => self.frames.push(FrameRecord::Set(body)),
            FRAME => self.frame(body),
            ACTION if body.len() >= 18 => {
                self.end_action();
                let count = self.out.codes.len();
                self.out.action_codes.push(count..count);
                self.action(body);
            }
            ACTION_EXTENSION if body.len() >= 24 => self.action_extension(body),
            EVENT | CLIENT_EVENT if body.len() >= 28 => self.begin_event(record),
            EVENT_DATA | CLIENT_EVENT_DATA if body.len() >= 14 => {
                if let Some(event) = &mut self.event {
                    let len = usize::from(u16_at(body, 2));
                    event.data.extend(&body[14..body.len().min(14 + len)]);
                    let end = record.bytes.as_ptr() as usize + record.bytes.len();
                    event.location.len = end - event.location.start;
                }
            }
            _ => {}
        }
    }

    /// Collect the records around a field that belong to it.
    fn field_part(&mut self, record: &CdRecord<'d>) {
        let look = &mut self.field_look;
        let part = match record.signature {
            BEGIN | END | PARAGRAPH => {
                *look = FieldLook::default();
                self.has_field = false;
                return;
            }
            COLOR => {
                look.colors.push(record.body.to_vec());
                None
            }
            FIELD_ID => Some(&mut look.control),
            FIELD_EXTENSION => Some(&mut look.format),
            FIELD_MORE => Some(&mut look.more),
            // Those of rich text can have another one, about what is possible.
            FIELD_HINT if FieldLook::is_hint(record.body) => Some(&mut look.hint),
            HTML => Some(&mut look.html),
            _ => return,
        };
        if let Some(part) = part {
            *part = record.body.to_vec();
        }
        if let Some(field) = self.out.fields.last_mut().filter(|_| self.has_field) {
            field.look = look.clone();
        }
    }

    fn button(&mut self, body: &[u8]) {
        let hotspot = self.hotspots.last_mut();
        let Some(hotspot) = hotspot.filter(|h| h.label.is_none()) else {
            return;
        };
        let look = ButtonLook {
            button: body.to_vec(),
            ..ButtonLook::default()
        };
        let (fields, buttons) = (&self.field_names, &self.out.buttons);
        let name = button_name(&look.label(), |name| {
            fields.iter().any(|f| f == name)
                || buttons.iter().any(|b| b.name == name)
                || is_table_line(&format!("[{name}]"))
        });
        self.text += &format!("[{name}]");
        hotspot.label = Some(name.clone());
        self.has_button = true;
        self.out.buttons.push(DesignButton {
            name,
            font: look.font(&self.faces),
            look,
        });
    }

    /// The records behind a button that say more about it.
    fn button_part(&mut self, signature: u16, body: &[u8]) {
        let Some(button) = self.out.buttons.last_mut() else {
            return;
        };
        let look = &mut button.look;
        let part = match signature {
            button_looks::FONT_COLOR => {
                button.font.read_color(body);
                &mut look.font_color
            }
            button_looks::BACKGROUND => &mut look.background,
            button_looks::PURPOSE => &mut look.purpose,
            HTML => &mut look.html,
            _ => return,
        };
        *part = body.to_vec();
    }

    fn new_line(&mut self) {
        if !self.text.is_empty() && !self.text.ends_with('\n') {
            self.text.push('\n');
        }
    }

    fn field(&mut self, body: &[u8]) {
        let len = |at: usize| usize::from(u16_at(body, at));
        let mut at = 32;
        let mut part = |len: usize| {
            let part = body.get(at..at + len).unwrap_or_default();
            at += len;
            part
        };
        let formulas = [18, 20, 24].map(|i| part(len(i)));
        let name = decode_lmbcs(part(len(26)));
        let description = decode_lmbcs(part(len(28)));
        let choices = part(len(30));
        let flags = u16_at(body, 0);
        self.place = format!("field {name}");
        self.text += &format!("[{name}]");
        let events = ["default value", "input translation", "input validation"];
        for (event, formula) in events.into_iter().zip(formulas) {
            if !formula.is_empty() {
                self.formula(event, formula);
            }
        }
        let mut list = Vec::new();
        if flags & FIELD_KEYWORDS != 0 && choices.len() > 2 {
            match u16_at(choices, 0) {
                0 => self.formula("choices", &choices[2..]),
                _ => list = text_list(choices).unwrap_or_default(),
            }
        }
        self.field_look.head = body[..32].to_vec();
        // The sizes of the texts are no properties.
        self.field_look.head[18..22].fill(0);
        self.field_look.head[24..].fill(0);
        self.has_field = true;
        let look = self.field_look.clone();
        self.out.fields.push(DesignField {
            name,
            description,
            data_type: look.data_type(),
            editing: match flags {
                // Notes has only these two for rich text.
                f if f & FIELD_EDITABLE == 0 && look.data_type() == "rich text" => "computed",
                f if f & FIELD_EDITABLE != 0 => "editable",
                f if f & FIELD_COMPUTED == 0 => "computed when composed",
                f if f & FIELD_STORED == 0 => "computed for display",
                _ => "computed",
            },
            is_shared: flags & FIELD_SHARED != 0 && self.out.kind != DesignKind::SharedField,
            choices: list,
            look,
        });
        for (event, formula) in std::mem::take(&mut self.pending) {
            self.formula(event, formula);
        }
    }

    fn field_extension(&mut self, body: &'d [u8]) {
        let lengths = [
            ("group label", usize::from(u16_at(body, 74))),
            ("online name", usize::from(u16_at(body, 41))),
            ("input enabled", usize::from(u16_at(body, 72))),
        ];
        let all: usize = lengths.iter().map(|l| l.1).sum();
        // The end can have a byte that fills up. A formula begins with its length.
        let first = lengths.iter().find(|l| l.1 > 0).map_or(0, |l| l.1);
        let end = body.len().saturating_sub(all);
        let starts = [end, end.saturating_sub(1)].into_iter();
        let mut starts = starts.filter(|&at| at >= 76 && at + 2 <= body.len());
        let Some(mut at) = starts.find(|&at| usize::from(u16_at(body, at)) == first) else {
            return;
        };
        for (event, len) in lengths.into_iter().filter(|l| l.1 > 0) {
            self.pending.push((event, &body[at..at + len]));
            at += len;
        }
    }

    fn is_address(&self, body: &[u8]) -> bool {
        let link = self.hotspots.last().filter(|h| h.kind == LINK_KIND);
        let is_first = link.is_some_and(|link| link.text == self.text.len());
        is_first && u16_at(body, 0) == ADDRESS_KIND
    }

    /// `mark` is the one that the text gets, if it shows the hotspot.
    fn begin_hotspot(&mut self, body: &[u8], mark: Option<String>) {
        let kind = u16_at(body, 0);
        let flags = u32_at(body, 2);
        let code = self.out.codes.len();
        self.place = mark
            .clone()
            .unwrap_or_else(|| hotspot_name(kind, flags).to_owned());
        if let Some(mark) = &mark {
            self.hotspot_mark(mark);
        }
        self.hotspots.push(Hotspot {
            code,
            text: self.text.len(),
            kind,
            label: None,
            computed: None,
        });
        let len = usize::from(u16_at(body, 6));
        let data = &body[8..body.len().min(8 + len)];
        // Old buttons do not say that they have a formula.
        let is_formula = flags & HOTSPOT_FORMULA != 0 || matches!(kind, 2 | 3);
        if flags & HOTSPOT_SCRIPT != 0 {
            if EmbeddedKind::of(kind) == Some(EmbeddedKind::Scheduler) {
                self.name_element(EmbeddedKind::Scheduler, &[], false);
            }
            let text = record_script(data);
            let place = self.place.clone();
            self.out
                .stored(&place, "", CodeLanguage::LotusScript, text, data);
        } else if flags & HOTSPOT_ACTIONS != 0 && matches!(kind, 2 | 3) {
            let place = self.place.clone();
            self.out.simple_actions(&place, data);
        } else if is_formula && !data.is_empty() && kind == SUBFORM {
            self.computed_subform(data);
        } else if let Some(kind) = EmbeddedKind::of(kind) {
            self.name_element(kind, data, is_formula);
        } else if is_formula && !data.is_empty() {
            let event = match kind {
                2 | 3 => "click",
                _ => "value",
            };
            self.formula(event, data);
        } else if mark.is_none() {
            self.embedded(kind, data);
        }
    }

    /// The name of an element inside, or the text of a pop-up.
    fn embedded(&mut self, kind: u16, data: &[u8]) {
        let what = match kind {
            1 | 22 => "pop-up",
            SUBFORM => "subform",
            _ => return,
        };
        let name = until_nul(data).replace("\r\n", "\n");
        if !name.is_empty() {
            self.text += &format!("[{what}: {name}]");
            self.is_embedded = what != "pop-up" && !name.contains(['[', ']', '\n']);
        }
    }

    /// An embedded view or outline. If its name is computed, it has no name of its own.
    fn name_element(&mut self, kind: EmbeddedKind, data: &[u8], is_formula: bool) {
        let is_taken = |name: &str| self.elements.iter().any(|e| e == name);
        let (what, begin) = (kind.text(), format!("{}: ", kind.text()));
        let piece = match is_formula {
            _ if !kind.has_name() => {
                let mut names = (1..).map(|n| format!("{what}: {}{n}", &begin[..1]));
                names.find(|n| !is_taken(n)).unwrap_or_default()
            }
            true => {
                let what = kind.computed();
                let mut names = (1..).map(|n| format!("{what}: {}{n}", &begin[..1]));
                names.find(|n| !is_taken(n)).unwrap_or_default()
            }
            false => {
                let name = until_nul(data);
                if data.is_empty() || name.trim().is_empty() {
                    return;
                }
                let name = image_name(&name, |n| is_taken(&format!("{what}: {n}")));
                format!("{what}: {name}")
            }
        };
        self.text += &format!("[{piece}]");
        self.is_embedded = true;
        self.place = piece.replacen(": ", " ", 1);
        self.elements.push(piece);
        if is_formula && kind.has_name() {
            // The record in front of it has the same formula.
            let twin = self.element_link.get(22 + 8..).unwrap_or_default();
            let is_twin = self
                .out
                .codes
                .last()
                .is_some_and(|c| c.event == RESOURCE_NAME);
            if is_twin && twin == data {
                self.out.codes.pop();
                if let Some(hotspot) = self.hotspots.last_mut() {
                    hotspot.code = hotspot.code.min(self.out.codes.len());
                }
            }
            self.formula("value", data);
        }
    }

    /// Now its other records follow, as far as it is known.
    fn begin_element(&mut self, record: &CdRecord<'d>) {
        self.element = None;
        let kind = EmbeddedKind::of(u16_at(record.body, 0));
        let is_element = record.signature == embedded::ELEMENT && self.is_embedded;
        if let Some(kind) = kind.filter(|_| is_element && !self.is_layout) {
            let mut look = EmbeddedLook::empty(kind);
            look.body = record.body.to_vec();
            look.link = std::mem::take(&mut self.element_link).to_vec();
            self.element = Some(look);
        }
    }

    /// The icon of a link that is not one of the other records of a hotspot.
    fn link_icon(&mut self, record: &CdRecord<'d>) {
        let is_part = self
            .hotspot_icons
            .contains(&(record.bytes.as_ptr() as usize));
        let is_link = |h: &Hotspot| [LINK_KIND, ADDRESS_KIND].contains(&h.kind);
        if is_part || self.hotspots.last().is_some_and(is_link) {
            return;
        }
        let place = std::mem::take(&mut self.place);
        self.name_element(EmbeddedKind::LinkIcon, &[], false);
        self.place = place;
        let mut look = EmbeddedLook::new(EmbeddedKind::LinkIcon);
        if record.signature == LINK_ICON {
            look.body = record.body.to_vec();
        } else {
            look.body = icon_with_ids(record.body, &self.links);
        }
        self.element = Some(look);
    }

    /// Collect the records of an embedded view or outline.
    fn element_part(&mut self, record: &CdRecord<'d>) {
        let signature = record.signature;
        let link = std::mem::take(&mut self.element_link);
        if signature == embedded::ELEMENT_LINK {
            self.element_link = record.body;
        } else if HOTSPOTS.contains(&signature) {
            self.element_link = link;
        }
        let is_icon = |l: &EmbeddedLook| l.kind == EmbeddedKind::LinkIcon;
        if self.element.as_ref().is_some_and(is_icon) && signature != embedded::TARGET {
            self.end_element();
            return;
        }
        if [BEGIN, END].contains(&signature) || HOTSPOT_ENDS.contains(&signature) {
            return;
        }
        let Some(look) = &mut self.element else {
            return;
        };
        let is_scheduler = look.kind == EmbeddedKind::Scheduler;
        match look.part_mut(signature).filter(|part| part.is_empty()) {
            Some(part) => *part = record.body.to_vec(),
            // Its own properties can only be changed in Designer.
            None if is_scheduler => {}
            // It has something that is not known.
            None => self.element = None,
        }
    }

    fn end_element(&mut self) {
        let look = self.element.take().filter(EmbeddedLook::is_complete);
        if let (Some(look), Some(piece)) = (look, self.elements.last()) {
            self.out.embedded.push(DesignEmbedded {
                piece: piece.clone(),
                fonts: look.fonts(&self.faces),
                look,
            });
        }
    }

    /// A subform whose name is computed. It has no name of its own.
    fn computed_subform(&mut self, formula: &[u8]) {
        self.subforms += 1;
        let name = format!("s{}", self.subforms);
        self.text += &format!("[{COMPUTED_SUBFORM}: {name}]");
        self.is_embedded = true;
        self.place = format!("{COMPUTED_SUBFORM} {name}");
        self.formula("value", formula);
    }

    /// Collect the records inside of a computed text.
    fn computed_part(&mut self, record: &CdRecord<'d>) {
        let is_computed = self.place == COMPUTED_TEXT;
        let Some(hotspot) = self.hotspots.last_mut().filter(|_| is_computed) else {
            return;
        };
        let body = record.body;
        match (record.signature, &mut hotspot.computed) {
            (TEXT, None) => {
                let font = body.get(..4).and_then(|f| <[u8; 4]>::try_from(f).ok());
                hotspot.computed = Some(Computed {
                    record: record.bytes.as_ptr() as usize,
                    font: font.map(|f| FontStyle::read(f, &self.faces)),
                    style: self.style,
                    id: String::new(),
                });
            }
            (COLOR, Some(computed)) => {
                if let Some(font) = &mut computed.font {
                    font.read_color(body);
                }
            }
            (HTML, Some(computed)) => {
                let id = html_lines(body).into_iter().find(|l| l.0 == "HTML id");
                computed.id = id.map(|l| l.1).unwrap_or_default();
            }
            _ => {}
        }
    }

    /// Now all of a computed text is known. Without an ID for HTML, its name is a number.
    fn end_computed(&mut self, hotspot: &Hotspot, computed: Computed) {
        let is_shown = self.text.len() > hotspot.text;
        let place = COMPUTED_TEXT;
        let codes = &mut self.out.codes[hotspot.code..];
        let Some(code) = codes.iter_mut().find(|c| c.place == place && !is_shown) else {
            return;
        };
        let id = &computed.id;
        let has_name = is_computed_name(id) && !self.computed.contains(id);
        let name = match has_name {
            true => id.clone(),
            false => format!("c{}", self.computed.len() + 1),
        };
        code.place = format!("{place} {name}");
        self.text += &format!("[{COMPUTED}: {name}]");
        self.computed.push(name);
        self.ended = Some(computed);
    }

    /// The text from this place on. A link does not get its name from its images, as they
    /// can have a number that changes with others.
    fn text_without_pictures(&self, start: usize) -> String {
        let images = [IMAGE, COMPUTED_IMAGE, EMBEDDED_IMAGE];
        let is_picture = |p: &&Piece| {
            let text = self.text[p.range.clone()].trim_start_matches('[');
            let kind = text.split_once(": ").map_or("", |t| t.0);
            p.kind == TextPartKind::Rule || images.contains(&kind) && p.kind != TextPartKind::Text
        };
        let mut out = String::new();
        let mut at = start;
        let parts = self.parts.iter().filter(|p| p.range.start >= start);
        for part in parts.filter(is_picture) {
            out += &self.text[at..part.range.start];
            at = part.range.end;
        }
        out + self.text.get(at..).unwrap_or_default()
    }

    /// Now the label is known.
    fn end_hotspot(&mut self) {
        self.has_button = false;
        let Some(mut hotspot) = self.hotspots.pop() else {
            return;
        };
        if let Some(computed) = hotspot.computed.take() {
            self.end_computed(&hotspot, computed);
        }
        if matches!(hotspot.kind, 2 | 3) {
            let text = self.text_without_pictures(hotspot.text);
            let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
            let label = hotspot.label.unwrap_or(text);
            for code in &mut self.out.codes[hotspot.code..] {
                if ["button", "hotspot"].contains(&code.place.as_str()) && !label.is_empty() {
                    code.place += &format!(" {label}");
                }
            }
        }
        self.place.clear();
    }

    /// All codes since the last action began are part of it.
    fn end_action(&mut self) {
        if let Some(last) = self.out.action_codes.last_mut() {
            last.end = self.out.codes.len();
        }
    }

    fn action(&mut self, body: &[u8]) {
        let title_len = usize::from(u16_at(body, 10));
        let hide_len = usize::from(u16_at(body, 12));
        let Some(title) = body.get(18..18 + title_len) else {
            return;
        };
        self.place = format!("action {}", decode_lmbcs(title));
        let data = &body[(18 + title_len.next_multiple_of(2)).min(body.len())..];
        match u16_at(body, 2) {
            1 => {
                let len = data.len().saturating_sub(hide_len);
                if len > 1 {
                    self.formula("click", &data[..len]);
                }
                self.hide_when(Some(&data[len..]));
            }
            2 => {
                let len = data.len().saturating_sub(hide_len);
                let text = record_script(&data[..len]);
                let place = self.place.clone();
                self.out
                    .stored(&place, "", CodeLanguage::LotusScript, text, &data[..len]);
                self.hide_when(Some(&data[len..]));
            }
            // The others are commands of Notes, or JavaScript that follows.
            kind => {
                let len = data.len().saturating_sub(hide_len);
                if kind == 3 && len > 2 {
                    let place = self.place.clone();
                    self.out.simple_actions(&place, &data[..len]);
                }
                self.hide_when(Some(&data[len..]));
            }
        }
    }

    fn hide_when(&mut self, formula: Option<&[u8]>) {
        if let Some(formula) = formula.filter(|f| !f.is_empty()) {
            self.formula("hide when", formula);
        }
    }

    /// The formula that calculates the name of an image, a page and so on.
    fn resource(&mut self, signature: u16, body: &'d [u8]) {
        if let Some(FrameRecord::Frame(_, contents @ None)) = self.frames.last_mut() {
            *contents = Some(body);
        }
        let [name, kind] = link_formulas(body);
        let [name_event, kind_event] = match self.frames.last() {
            Some(FrameRecord::Frame(frame, _)) => {
                self.place = place_of_frame(frame);
                ["name of the element", "kind of the element"]
            }
            _ if self.place.starts_with("hotspot ") => ["value", "kind of the element"],
            _ if self.place == ActionBar::PLACE => {
                [ActionBar::image_event(signature), "kind of a resource"]
            }
            _ => [RESOURCE_NAME, "kind of a resource"],
        };
        if let Some(formula) = name {
            self.formula(name_event, formula);
        }
        if let Some(formula) = kind {
            self.formula(kind_event, formula);
        }
    }

    fn frame(&mut self, body: &'d [u8]) {
        self.frames.push(FrameRecord::Frame(body, None));
        if let Some(caption) = caption_data(body) {
            self.place = place_of_frame(body);
            let end = caption.len().min(2 + usize::from(u16_at(caption, 0)));
            if end > 2 {
                self.formula("caption", &caption[2..end]);
            }
        }
    }

    fn action_extension(&mut self, body: &[u8]) {
        let mut at = 24;
        for (event, i) in [("value", 6), ("label", 8), ("parent label", 10)] {
            let len = usize::from(u16_at(body, i));
            if len > 0 {
                let formula = body.get(at..at + len).unwrap_or_default();
                self.formula(event, formula);
            }
            at += len;
        }
    }

    fn begin_event(&mut self, record: &CdRecord<'_>) {
        let body = record.body;
        let (number, action) = (u16_at(body, 4), u16_at(body, 6));
        let mut name = event_name(number);
        if record.signature == CLIENT_EVENT {
            name += " (client)";
        }
        let len = u32_at(body, 8) as usize;
        let data = &body[28..];
        match action {
            1 if !data.is_empty() => self.formula(&name, data),
            3 if !data.is_empty() => {
                let text = record_script(data);
                let place = self.place.clone();
                // Without a place, it would have the same name as the script of the form.
                let event = if place.is_empty() { &name[..] } else { "" };
                self.out
                    .stored(&place, event, CodeLanguage::LotusScript, text, data);
            }
            _ => {
                self.event = Some(Event {
                    name,
                    len,
                    data: data.to_vec(),
                    location: CodeLocation::in_memory(record.bytes),
                });
            }
        }
    }

    fn end_event(&mut self) {
        if let Some(mut event) = self.event.take() {
            event.data.truncate(event.len);
            let count = self.out.codes.len();
            let place = self.place.clone();
            let text = code_text(&event.data);
            self.out
                .code(&place, &event.name, CodeLanguage::JavaScript, text);
            if let Some(code) = self.out.codes.get_mut(count) {
                code.location = Some(event.location);
            }
        }
    }
}

/// A number, the lengths and then the texts.
fn text_list(data: &[u8]) -> Option<Vec<String>> {
    let count = usize::from(u16_at(data, 0));
    let mut at = 2 + 2 * count;
    let mut list = Vec::new();
    for length in data.get(2..at)?.chunks_exact(2) {
        let end = at + usize::from(u16_at(length, 0));
        list.push(decode_lmbcs(data.get(at..end)?));
        at = end;
    }
    Some(list)
}

fn hotspot_name(kind: u16, flags: u32) -> &'static str {
    match kind {
        1 | 22 if flags & HOTSPOT_COMPUTED != 0 => COMPUTED_TEXT,
        1 | 22 => "pop-up",
        2 => "hotspot",
        3 => "button",
        SUBFORM => "subform",
        _ => "embedded element",
    }
}

fn event_name(number: u16) -> String {
    const NAMES: [&str; 22] = [
        "onClick",
        "onDblClick",
        "onMouseDown",
        "onMouseUp",
        "onMouseOver",
        "onMouseMove",
        "onMouseOut",
        "onKeyPress",
        "onKeyDown",
        "onKeyUp",
        "onFocus",
        "onBlur",
        "onLoad",
        "onUnload",
        "JS header",
        "onSubmit",
        "onReset",
        "onChange",
        "onError",
        "onHelp",
        "onSelect",
        // All of a library.
        "",
    ];
    let name = usize::from(number)
        .checked_sub(1)
        .and_then(|i| NAMES.get(i));
    name.map_or_else(|| format!("event {number}"), |n| (*n).to_owned())
}

fn until_nul(data: &[u8]) -> String {
    decode_lmbcs(data.split(|&b| b == 0).next().unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item::ITEM_NO_TYPE_WORD;

    /// The formula `"From"`.
    const FORMULA: &[u8] = b"\x10\0\0\0\x0e\0\x01\0\x04\0From\x03\0";

    fn word(signature: u16, body: &[u8]) -> Vec<u8> {
        let mut record = signature.to_le_bytes().to_vec();
        record.extend(((body.len() + 4) as u16).to_le_bytes());
        record.extend(body);
        if record.len() % 2 == 1 {
            record.push(0);
        }
        record
    }

    fn with_words(len: usize, words: &[(usize, usize)]) -> Vec<u8> {
        let mut body = vec![0; len];
        for &(at, value) in words {
            body[at..at + 2].copy_from_slice(&(value as u16).to_le_bytes());
        }
        body
    }

    fn read(records: &[Vec<u8>]) -> DesignSource {
        let mut out = DesignSource::empty(DesignKind::Form, String::new());
        let records = records.concat();
        let mut reader = Contents::new(&mut out);
        for record in walk_cd(&records).records {
            if !reader.picture_part(&record) {
                reader.record(&record);
            }
        }
        reader.end_picture(None);
        reader.end_event();
        reader.out.text = std::mem::take(&mut reader.text);
        out
    }

    fn codes(element: &DesignSource) -> Vec<(&str, &str, &str)> {
        let codes = element.codes.iter();
        codes
            .map(|c| (c.place.as_str(), c.event.as_str(), c.source.as_str()))
            .collect()
    }

    #[test]
    fn fields() {
        let mut extension = with_words(76, &[(72, FORMULA.len())]);
        extension.extend(b".,$");
        extension.extend(FORMULA);
        let mut attributes = with_words(20, &[(4, 2), (16, FORMULA.len())]);
        attributes.extend(FORMULA);
        let mut event = with_words(28, &[(4, 1), (6, 1), (8, FORMULA.len())]);
        event.extend(FORMULA);
        let flags = usize::from(FIELD_EDITABLE | FIELD_KEYWORDS | FIELD_SHARED);
        let lengths = [(18, FORMULA.len()), (26, 4), (28, 4), (30, 9)];
        let mut field = with_words(32, &[&[(0, flags), (2, 0x500)][..], &lengths].concat());
        field.extend(FORMULA);
        field.extend(b"NameHelp\x02\0\x01\0\x02\0abb");
        let out = read(&[
            word(TEXT, b"\0\0\0\0Your name: "),
            word(FIELD_EXTENSION, &extension),
            word(FIELD_MORE, &attributes),
            word(FIELD, &field),
            // What comes after the field does not belong to it.
            vec![0xDE, 6, 0, 0, 0x8A, 0xFF],
            word(EVENT, &event),
        ]);
        assert_eq!(out.problems, [""; 0]);
        assert_eq!(out.text, "Your name: [Name]");
        assert!(out
            .text(None)
            .contains("\nName: choices, editable, shared\n    desc"));
        let expected = [
            ("field Name", "default value", "\"From\""),
            ("field Name", "input enabled", "\"From\""),
            ("field Name", "HTML attributes", "\"From\""),
            ("", "onClick", "\"From\""),
        ];
        assert_eq!(codes(&out), expected);
        let expected = DesignField {
            name: "Name".into(),
            description: "Help".into(),
            data_type: "choices",
            editing: "editable",
            is_shared: true,
            choices: vec!["a".into(), "bb".into()],
            look: out.fields[0].look.clone(),
        };
        assert_eq!(out.fields, [expected]);
    }

    #[test]
    fn buttons_and_events() {
        let mut button = with_words(8, &[(0, 3), (2, 0x10), (6, FORMULA.len())]);
        button.extend(FORMULA);
        // `onClick` with a script of 6 bytes in two records, then padding.
        let event = with_words(28, &[(4, 1), (6, 4), (8, 6)]);
        let part = |text: &[u8]| {
            let mut body = with_words(14, &[(2, text.len())]);
            body.extend(text);
            word(EVENT_DATA, &body)
        };
        let mut label = vec![0; 12];
        label.extend(b"Send\0");
        let out = read(&[
            word(0xFFA9, &button),
            word(EVENT, &event),
            part(b"go(1"),
            part(b");\0x"),
            word(BUTTON, &label),
            vec![0xAA, 2],
        ]);
        assert_eq!(out.text, "[Send]");
        let expected = [
            ("button Send", "click", "\"From\""),
            ("button Send", "onClick", "go(1);"),
        ];
        assert_eq!(codes(&out), expected);

        // The script of an image is not that of the form.
        let mut event = with_words(28, &[(4, 1), (6, 3), (8, 4)]);
        event.extend(b"Go\0\0");
        let out = read(&[word(EVENT, &event)]);
        assert_eq!(codes(&out), [("", "onClick", "Go")]);
    }

    #[test]
    fn group_schedulers_have_a_place_and_a_script() {
        let script = b"Sub A\nEnd Sub\0";
        let mut element = with_words(8, &[(0, 31), (2, 0x108), (6, script.len())]);
        element.extend(script);
        let out = read(&[
            word(TEXT, b"\0\0\0\0A "),
            word(0xFFAD, &element),
            word(0xFFEA, &[0; 58]),
            vec![0xAE, 2],
            word(0xFFAD, &element),
            word(0xFFEA, &[0; 58]),
            vec![0xAE, 2],
        ]);
        assert_eq!(out.text, "A [group scheduler: g1][group scheduler: g2]");
        let places: Vec<String> = out.codes.iter().map(DesignCode::heading).collect();
        let expected = ["g1", "g2"].map(|n| format!("group scheduler {n} (LotusScript)"));
        assert_eq!(places, expected);
        assert_eq!(out.embedded.len(), 2);
    }

    #[test]
    fn computed_texts_and_subforms() {
        let hotspot = |signature: u16, kind: usize, flags: usize, data: &[u8]| {
            let mut body = with_words(8, &[(0, kind), (2, flags & 0xFFFF), (4, flags >> 16)]);
            body[6..8].copy_from_slice(&(data.len() as u16).to_le_bytes());
            body.extend(data);
            word(signature, &body)
        };
        let begin = hotspot(0xFFA9, 1, 0x4_0018, FORMULA);
        let font = |text: &[u8]| word(TEXT, &[&[2, 1, 0, 9], text].concat());
        let html = |id: &[u8]| {
            let mut body = with_words(22, &[(0, id.len())]);
            body.extend(id);
            word(HTML, &body)
        };
        let end = vec![0xAA, 2];
        let out = read(&[
            font(b"A "),
            [&begin[..], &font(b""), &end].concat(),
            [&begin[..], &font(b""), &html(b"total"), &end].concat(),
            // The same ID again, and one like the names of others.
            [&begin[..], &font(b""), &html(b"total"), &end].concat(),
            [&begin[..], &font(b""), &html(b"c1"), &end].concat(),
            // This is a pop-up.
            [&begin[..], &font(b" shown "), &end].concat(),
            hotspot(0xFFAD, 14, 8, b"Address\0"),
            hotspot(0xFFAD, 14, 0x18, FORMULA),
            vec![0xAE, 2],
            hotspot(0xFF7E, 14, 0x18, FORMULA),
        ]);
        let text = "A [computed: c1][computed: total][computed: c3][computed: c4] shown \
                    [subform: Address][computed subform: s1][computed subform: s2]";
        assert_eq!(out.text, text);
        let places: Vec<&str> = out.codes.iter().map(|c| &c.place[..]).collect();
        let expected = [
            "computed text c1",
            "computed text total",
            "computed text c3",
            "computed text c4",
            "computed text",
            "computed subform s1",
            "computed subform s2",
        ];
        assert_eq!(places, expected);
        assert!(out.codes.iter().all(|c| c.event == "value"));
    }

    #[test]
    fn images_and_rules() {
        use crate::pictures::{AROUND_IMAGE, AROUND_RULE, GRAPHIC, IMAGE_HEADER, RULE, RULE_COLOR};
        let record = |signature: u16, body: &[u8]| match signature {
            GRAPHIC | IMAGE_HEADER => {
                let len = body.len() as u32 + 6;
                [&[signature as u8, 0], &len.to_le_bytes()[..], body].concat()
            }
            0x100.. => word(signature, body),
            _ => [&[signature as u8, body.len() as u8 + 2], body].concat(),
        };
        let image = |look: &ImageLook| -> Vec<u8> {
            let parts = look.parts().into_iter().filter(|p| !p.1.is_empty());
            let parts = parts.map(|(signature, body)| record(signature, body));
            let around = |signature: u8| [&[signature, 6][..], &AROUND_IMAGE].concat();
            [
                around(0xDD),
                parts.collect::<Vec<_>>().concat(),
                around(0xDE),
            ]
            .concat()
        };
        let named = |name: &str| ImageLook::new(name).unwrap();
        let mut computed = named("");
        computed.set_formula(FORMULA).unwrap();
        let mut embedded = named("");
        embedded.resource.clear();
        let rule = |text: &str| {
            let (rule, color) = RuleLook::parse(text).unwrap().records();
            let around = |signature: u8| [&[signature, 6][..], &AROUND_RULE].concat();
            let own = [record(RULE, &rule), record(RULE_COLOR, &color)];
            [around(0xDD), own.concat(), around(0xDE)].concat()
        };
        let mut wide = named("a.gif");
        wide.set_words("5.08cm wide, 2.54cm high, right").unwrap();
        let out = read(&[
            word(TEXT, &[&[2, 1, 0, 9][..], b"A "].concat()),
            image(&named("a.gif")),
            image(&computed),
            word(TEXT, &[&[2, 1, 0, 9][..], b" B"].concat()),
            image(&wide),
            image(&embedded),
            vec![0x81, 2],
            record(
                RULE,
                &RuleLook::parse("horizontal rule").unwrap().records().0,
            ),
            rule("horizontal rule: 5.08cm wide, 1.27cm high, #010203, flat"),
        ]);
        let text = "A [image: a.gif][computed image: i1] B[image: a.gif (2)][embedded image: e1]\n\
                    [horizontal rule][horizontal rule: 5.08cm wide, 1.27cm high, #010203, flat]";
        assert_eq!(out.text.trim_end(), text);
        let found: Vec<_> = out.images.iter().collect();
        let names: Vec<&str> = found.iter().map(|i| &*i.name).collect();
        assert_eq!(names, ["a.gif", "i1", "a.gif (2)", "e1"]);
        assert_eq!(found[2].look.words(), "5.08cm wide, 2.54cm high, right");
        let codes: Vec<_> = out.codes.iter().map(|c| (&*c.place, &*c.source)).collect();
        assert_eq!(codes, [("computed image i1", "\"From\"")]);
    }

    #[test]
    fn actions() {
        let action = |kind: usize, title: &[u8], data: &[u8], hide: &[u8]| {
            let mut body = with_words(18, &[(2, kind), (10, title.len()), (12, hide.len())]);
            body.extend(title);
            body.resize(body.len().next_multiple_of(2), 0);
            body.extend(data);
            body.extend(hide);
            word(ACTION, &body)
        };
        let out = read(&[
            action(1, b"New", FORMULA, FORMULA),
            action(2, b"Go", b"Sub Click\nEnd Sub\0K", &[]),
            action(3, b"Clean", b"\x08\0\x81\x02\x88\x06\0\0\0\0", FORMULA),
        ]);
        assert_eq!(out.problems, [""; 0]);
        let expected = [
            ("action New", "click", "\"From\""),
            ("action New", "hide when", "\"From\""),
            ("action Go", "", "Sub Click\nEnd Sub"),
            ("action Clean", "click", "delete from database"),
            ("action Clean", "hide when", "\"From\""),
        ];
        assert_eq!(codes(&out), expected);
    }

    #[test]
    fn scripts_without_marks() {
        let mark = |name: &str| format!("{SCRIPT_MARK}2:5:{name}:0:74\n");
        let text = [
            &mark("(Options)"),
            "Option Public\n\n",
            &mark("(Forward)"),
            "Declare Sub A\n",
            &mark("(Declarations)"),
            &mark("A"),
            "Sub A\n\tPrint 1\n\nEnd Sub\n",
        ];
        let expected = "Option Public\n\nSub A\n\tPrint 1\n\nEnd Sub";
        assert_eq!(script(&text.concat()), expected);
    }

    #[test]
    fn source_properties_and_classes() {
        // Two segments, the first one with a byte that fills up.
        let file = |size: usize| {
            let mut records = word(FILE_HEADER, &with_words(24, &[(2, size)]));
            for part in [&b"abc"[..], b"de"] {
                let mut body = with_words(12, &[(0, part.len())]);
                body.extend(part);
                records.extend(word(FILE_SEGMENT, &body));
            }
            // These two have a long length: `sig 00 u32`.
            let mut long = Vec::new();
            for record in walk_words(&records) {
                long.extend([record[0], 0]);
                long.extend(((record.len() + 2) as u32).to_le_bytes());
                long.extend(&record[4..]);
                long.resize(long.len().next_multiple_of(2), 0);
            }
            long
        };
        let (good, bad) = (file(5), file(6));
        let class = b"WEB-INF/classes/xsp/A.class";
        let raw = |name, kind, data| (name, kind, NoteItem::new(0, ITEM_NO_TYPE_WORD, data));
        let items = Items(vec![
            raw("$FileData", FieldKind::RichText, &good),
            raw("$FileNames", FieldKind::Text, b"a.xsp"),
            raw("$ConfigData", FieldKind::RichText, &bad),
            raw("$ClassIndexItem", FieldKind::Text, class),
            raw("$ClassData0", FieldKind::RichText, &good),
        ]);
        let mut out = read(&[]);
        out.title = "a.xsp".into();
        out.read_file(&items);
        let data = b"abcde".to_vec();
        let expected = [
            ("a.xsp".into(), data.clone()),
            ("a.xsp-config".into(), data.clone()),
        ];
        assert_eq!(out.files, expected);
        assert_eq!(out.classes, [("WEB-INF/classes/xsp/A.class".into(), data)]);
        assert_eq!(out.problems, ["the configuration has 5 instead of 6 bytes"]);
    }

    /// The records that [`word`] made.
    fn walk_words(records: &[u8]) -> Vec<&[u8]> {
        let mut out = Vec::new();
        let mut at = 0;
        while at < records.len() {
            let len = usize::from(u16_at(records, at + 2));
            out.push(&records[at..at + len]);
            at += len.next_multiple_of(2);
        }
        out
    }

    #[test]
    fn kinds() {
        let form = NoteClass::FORM;
        assert_eq!(kind(form, "C34Q"), Some(DesignKind::Form));
        assert_eq!(kind(form | 0x8000, "U34Q"), Some(DesignKind::Subform));
        assert_eq!(kind(form, "gC~4K"), Some(DesignKind::XPage));
        assert_eq!(kind(form, "34CgQ"), Some(DesignKind::File));
        assert_eq!(kind(form, "34567Cg~["), Some(DesignKind::Java));
        assert_eq!(kind(form, "34567Cg~`"), Some(DesignKind::Theme));
        assert_eq!(kind(NoteClass::VIEW, "3FY"), Some(DesignKind::Folder));
        let agent = NoteClass::FILTER;
        assert_eq!(kind(agent, "fL3"), Some(DesignKind::Agent));
        assert_eq!(kind(agent, "34Qh5"), Some(DesignKind::ScriptLibrary));
        assert_eq!(kind(agent, "X"), None);
        assert_eq!(kind(NoteClass::DOCUMENT, ""), None);
    }

    #[test]
    fn damaged_records_do_not_panic() {
        let signatures = (0xFF00..=0xFFFF).chain([PARAGRAPH, 0xA4, 0xA5, 0xAA, 0xD0]);
        for signature in signatures {
            for len in 0..100 {
                for fill in [0, 1, 0xFF] {
                    read(&[word(signature, &vec![fill; len])]);
                }
            }
        }
        for signature in [0x99, 0x7D, 0xDF, 0xE0, 0xD2, 0x7C] {
            for len in 0..40 {
                let size = [(len + 2) as u8, 0, 0, 0];
                let long = [&[signature, 0][..], &size, &vec![0xFF; len]].concat();
                let short = [&[signature, len as u8 + 2][..], &vec![0xFF; len]].concat();
                read(&[vec![0x99, 0, 28, 0, 0, 0], vec![0; 22], long.clone(), short]);
                read(&[long]);
            }
        }
        for kind in (0x80..0x98).chain(0xFF80..0xFF98) {
            for len in 0..70 {
                for fill in [0, 1, 0xFF] {
                    agent_steps::action(kind, &vec![fill; len]);
                    let query = [vec![0x81, 6, 0, 0, 0, 0], word(kind, &vec![fill; len])];
                    agent_steps::conditions(&query.concat());
                }
            }
        }
    }
}
