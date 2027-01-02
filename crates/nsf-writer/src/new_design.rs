//! Add design elements: images, style sheets, themes and other files, script libraries,
//! agents, forms, subforms, pages, views, folders, shared columns, shared fields,
//! framesets, outlines, help documents and the database script.

use nsf_core::{
    ActionBar, Database, DesignKind, Formula, Locale, NoteClass, Result, Timedate, ViewOptions,
    ITEM_SUMMARY, TABLE_END,
};

use crate::action_lines::shared_actions;
use crate::agents::NewAgent;
use crate::attach::{object_header, put_object, OBJECT_HEADER, OBJECT_KIND};
use crate::build::TEXTS;
use crate::codes::rich_text;
use crate::create::new_universal_id;
use crate::design::{
    check_defaults, clear_marks, design_changed, has_default, insert_known_note, OwnItem,
};
use crate::edit::{check_version, find_note, next_time, refuse, store_in, tick, Image};
use crate::element::replace_element_file;
use crate::files::{
    encode_file, size, with_escapes, CONFIG_DATA, CONFIG_SIZE, FILE_DATA, FILE_SIZE, FILE_TIME,
    IMAGE_DATA, IMAGE_TYPE,
};
use crate::form_lines::{compile_text, parse_shared_field, shared_field_items};
use crate::frames::{new_frames, title_item, FrameChanges, FRAMES};
use crate::head::{
    add_head, check_first_lines, check_lines, new_head, no_language, only_names, shift_line,
    TakenNames,
};
use crate::index::IdIndex;
use crate::item_codes::object_of;
use crate::links::{self, with_own_database, Sections};
use crate::lotusscript::{designer_source, designer_source_of};
use crate::outline::{new_entries, EntryChanges, ENTRIES};
use crate::properties::create_properties;
use crate::record::Record;
use crate::reencode_nibble_layer;
use crate::richtext::encode_image_resource;
use crate::scripts::{
    agent_formula, agent_script, encode_lotusscript, encode_script, ACTION, ACTION_COMPILED,
    ACTION_START, CLIENT_LIBRARY, LINE_END, SCRIPT_LIBRARY, SERVER_LIBRARY, TYPE_ACTION,
    TYPE_ACTION_COMPILED,
};
use crate::view_formulas::{NewView, SharedColumns};

const TYPE_RICH_TEXT: u16 = 0x0001;
const TYPE_NUMBER: u16 = 0x0300;
const TYPE_OBJECT: u16 = 0x0003;
const TYPE_TIME: u16 = 0x0400;
const TYPE_TEXT: u16 = 0x0500;
const TYPE_TEXT_LIST: u16 = 0x0501;
const TYPE_OUTLINE: u16 = 0x001A;
const TYPE_AGENT_QUERY: u16 = 0x000F;
const TYPE_AGENT_INFO: u16 = 0x0011;
const ITEM_SIGN: u16 = 0x0001;
/// As Designer has them for frames and entries: signed, and one more bit.
const DESIGN_DATA: u16 = 0x0009;

/// The name of the element with the shared actions.
pub(crate) const SHARED_ACTIONS: &str = "$ACTIONS";
/// The ending of XPages and custom controls.
pub(crate) const XSP: &str = ".xsp";

/// The rich text of a form without any text: a paragraph, how it looks, and its beginning.
const EMPTY_BODY: [u8; 96] = [
    0x81, 2, 0x82, 0xFF, 0x5A, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xA0, 5, 0, 0, 0xA0, 5, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0x94, 0x87, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0,
    4, 0, 0, 0, 0x83, 4, 1, 0,
];
const PARAGRAPH: [u8; 2] = [0x81, 2];
const PARAGRAPH_LOOK: [u8; 2] = [0x83, 4];
/// The records for the web, with nothing in them.
const NO_HTML: [u8; 16] = [0x5F, 0xFF, 0x10, 0, 2, 0, 0x0F, 0, 7, 0, 0, 0, 0, 0, 0, 0];
/// A form with a white background and nothing else.
const USUAL_INFO: [u8; 24] = [
    0x86, 0x18, 1, 0, 0x80, 0, 0, 0, 0, 0x80, 0, 0, 1, 0, 1, 0, 0xFF, 0xFF, 0xFF, 0, 0, 0, 0, 0,
];

/// The data of the last run is an object, which Notes needs to run an agent.
const RUN_INFO: usize = OBJECT_HEADER + 16;
const RUN_INFO_VERSION: usize = OBJECT_HEADER + 4;
const OBJECT_RUN_INFO: u8 = 8;

const AGENT_FORMULA: f64 = 65_426.0;
const AGENT_SCRIPT: f64 = 65_413.0;
/// What starts an agent, and the documents that it gets.
const STARTED_BY_USER: u8 = 4;
const SELECTED_DOCUMENTS: u8 = 4;
const NO_DOCUMENTS: u8 = 8;

/// What a new design element is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewKind {
    Image,
    StyleSheet,
    Theme,
    File,
    LotusScriptLibrary,
    JavaScriptLibrary,
    ServerJavaScriptLibrary,
    /// The user starts it in the menu "Actions", without documents.
    LotusScriptAgent,
    /// The user starts it in the menu "Actions", for the selected documents.
    FormulaAgent,
    /// An agent with simple actions. Its contents are a text with the section `simple
    /// actions`, and `agent` and `search` if they are needed.
    SimpleAgent,
    /// Its contents are a text as `nsf-lens design` writes it, with the title,
    /// aliases, comment, selection and columns.
    View,
    Folder,
    /// The same with a single column and without a selection.
    SharedColumn,
    /// Its contents are a text as well, with one line in the section `fields`.
    SharedField,
    /// All shared actions of a database, which has them only once. Its contents are a text with
    /// the section `actions`.
    SharedActions,
    /// Its contents are a text with the section `frames`.
    Frameset,
    /// Its contents are a text with the section `entries`.
    Outline,
    /// Its contents are a text as well. What it does not name is as in a new form of
    /// Designer.
    Form,
    Subform,
    Page,
    /// The document "About This Database". A database has it only once.
    AboutDocument,
    /// The document "Using This Database".
    UsingDocument,
    /// The LotusScript of the database script. A database has it only once.
    DatabaseScript,
    /// A database script from a text with its formulas, and a section with LotusScript.
    DatabaseFormulas,
    /// The properties of a database that has no note for them. Its contents are a text with
    /// the section `properties`.
    Properties,
    /// It has no classes yet, as they are built afterwards: see
    /// [`build`](crate::build).
    XPage,
    /// The same, with the properties that a new one has in Designer.
    CustomControl,
    /// A Java file, also without its classes.
    Java,
    /// The texts of an XPage in a language, such as `home_de.properties`.
    XPageTexts,
    /// The same for a custom control.
    CustomControlTexts,
}

impl NewKind {
    fn design_kind(self) -> DesignKind {
        match self {
            NewKind::Image => DesignKind::Image,
            NewKind::StyleSheet => DesignKind::StyleSheet,
            NewKind::Theme => DesignKind::Theme,
            NewKind::File => DesignKind::File,
            NewKind::LotusScriptLibrary
            | NewKind::JavaScriptLibrary
            | NewKind::ServerJavaScriptLibrary => DesignKind::ScriptLibrary,
            NewKind::LotusScriptAgent | NewKind::FormulaAgent | NewKind::SimpleAgent => {
                DesignKind::Agent
            }
            NewKind::View => DesignKind::View,
            NewKind::Folder => DesignKind::Folder,
            NewKind::SharedColumn => DesignKind::SharedColumn,
            NewKind::SharedField => DesignKind::SharedField,
            NewKind::SharedActions => DesignKind::SharedActions,
            NewKind::Frameset => DesignKind::Frameset,
            NewKind::Outline => DesignKind::Outline,
            NewKind::Form => DesignKind::Form,
            NewKind::Subform => DesignKind::Subform,
            NewKind::Page => DesignKind::Page,
            NewKind::AboutDocument | NewKind::UsingDocument => DesignKind::Help,
            NewKind::DatabaseScript | NewKind::DatabaseFormulas => DesignKind::DatabaseScript,
            NewKind::Properties => DesignKind::Properties,
            NewKind::XPage | NewKind::XPageTexts => DesignKind::XPage,
            NewKind::CustomControl | NewKind::CustomControlTexts => DesignKind::CustomControl,
            NewKind::Java => DesignKind::Java,
        }
    }

    /// Whether an empty element is made first, which then gets the text as an edited one.
    fn starts_empty(self) -> bool {
        matches!(
            self,
            NewKind::Form
                | NewKind::Subform
                | NewKind::Page
                | NewKind::SharedActions
                | NewKind::AboutDocument
                | NewKind::UsingDocument
                | NewKind::DatabaseFormulas
        )
    }

    /// Whether the contents are a text that begins with the names of the element.
    fn is_text(self) -> bool {
        !matches!(
            self,
            NewKind::Image
                | NewKind::StyleSheet
                | NewKind::Theme
                | NewKind::File
                | NewKind::LotusScriptLibrary
                | NewKind::JavaScriptLibrary
                | NewKind::ServerJavaScriptLibrary
                | NewKind::LotusScriptAgent
                | NewKind::FormulaAgent
                | NewKind::DatabaseScript
                | NewKind::Properties
                | NewKind::XPage
                | NewKind::CustomControl
                | NewKind::Java
                | NewKind::XPageTexts
                | NewKind::CustomControlTexts
        )
    }

    /// `$Flags`, as Designer writes them.
    fn flags(self) -> &'static str {
        match self {
            NewKind::Image => "34CiQ",
            NewKind::StyleSheet => "34C=Q",
            NewKind::Theme => "34567Cg~`",
            NewKind::File => "345CgQ",
            NewKind::LotusScriptLibrary => "s34Q",
            NewKind::JavaScriptLibrary => "h534Q",
            NewKind::ServerJavaScriptLibrary => ".5834Q",
            NewKind::LotusScriptAgent => "fL3",
            NewKind::FormulaAgent | NewKind::SimpleAgent => "f3",
            NewKind::View => "Y",
            NewKind::Folder => "F3Y",
            NewKind::SharedColumn => "^Y",
            NewKind::SharedField
            | NewKind::Properties
            | NewKind::Form
            | NewKind::AboutDocument
            | NewKind::UsingDocument => "",
            NewKind::Subform => "CU3xA",
            NewKind::Page => "C34WQ",
            NewKind::SharedActions => "34yQC",
            NewKind::DatabaseScript | NewKind::DatabaseFormulas => "t34Q",
            NewKind::Frameset => "#34CQ",
            NewKind::Outline => "m34",
            NewKind::XPage => "gC~4K",
            NewKind::CustomControl => "gC~4;",
            NewKind::Java => "34567Cg~[",
            NewKind::XPageTexts => "gC~4K2",
            NewKind::CustomControlTexts => "gC~4;2",
        }
    }
}

/// A new design element with its contents: a file, or the source of a script.
#[derive(Debug, Clone, Copy)]
pub struct NewDesign<'a> {
    pub kind: NewKind,
    /// For files, images and themes with the extension. The text of a view can
    /// have another title.
    pub title: &'a str,
    pub contents: &'a [u8],
}

/// Add design elements. Also returns their note IDs.
///
/// New views can have shared columns, also new ones. Numbers and dates in formulas follow
/// `locale`. LotusScript is not compiled:
/// [`compile_scripts`](crate::compile_scripts) does that afterwards. The elements are
/// not signed.
///
/// Returns an error, and never a partial result, if there is already an element
/// of this kind, name and language, or if the contents do not fit the kind. Only ODS 55 can
/// be written.
pub fn create_design(
    db: &Database,
    elements: &[NewDesign<'_>],
    locale: &Locale,
    created: Timedate,
) -> Result<(Vec<u8>, Vec<u32>)> {
    check_version(db, "design element")?;
    let is_properties = |e: &NewDesign<'_>| e.kind == NewKind::Properties;
    if let Some(at) = elements.iter().position(is_properties) {
        // The note for them is of a kind of its own.
        let others = [&elements[..at], &elements[at + 1..]].concat();
        let (bytes, mut ids) = create_design(db, &others, locale, created)?;
        let text = source(&elements[at])?;
        let (bytes, id) = create_properties(&Database::open(&bytes)?, &text, created)?;
        ids.insert(at, id);
        return Ok((bytes, ids));
    }
    let own = db.replica_id();
    let contents = elements.iter().map(|e| {
        let text = std::str::from_utf8(e.contents);
        let text = text.ok().filter(|_| e.kind.is_text());
        text.map(|text| with_own_database(text, String::new, own.as_deref()))
    });
    let contents: Vec<Option<String>> = contents.collect();
    let elements = elements.iter().zip(&contents).map(|(e, text)| NewDesign {
        contents: text.as_ref().map_or(e.contents, |text| text.as_bytes()),
        ..*e
    });
    let elements = &elements.collect::<Vec<_>>()[..];
    let notes = db.enumerate_notes()?.notes;
    let present = TakenNames::read(db, |_| false)?;
    let mut new_names = TakenNames::default();
    let shared = shared_actions(db)?;
    let mut views = Vec::new();
    let mut texts = Vec::new();
    // The first lines of those that are texts.
    let mut heads = Vec::new();
    for element in elements {
        let kind = element.kind.design_kind();
        let head = match element.kind.is_text() {
            true => {
                let text = source(element)?;
                let head = match element.kind.starts_empty() {
                    true => check_first_lines(&text),
                    false => Ok(()),
                };
                let head = head.and_then(|()| new_head(kind, element.title, &text));
                Some(head.map_err(|detail| refuse(element.title, detail))?)
            }
            false => None,
        };
        let view = match kind {
            DesignKind::View | DesignKind::Folder | DesignKind::SharedColumn => {
                let text = source(element)?;
                Some(NewView::parse(kind, element.title, &text)?)
            }
            _ => None,
        };
        let text = match kind {
            DesignKind::Frameset | DesignKind::Outline => Some(NewText::parse(element)?),
            _ if element.kind == NewKind::SimpleAgent => Some(NewText::parse(element)?),
            _ => None,
        };
        let title = head.as_ref().map_or(element.title, |h| &h.title);
        let aliases = head.iter().flat_map(|h| &h.aliases);
        let all: Vec<String> = [title]
            .into_iter()
            .chain(aliases.map(|a| &a[..]))
            .map(str::to_owned)
            .collect();
        let language = head.as_ref().map_or("", |h| &h.language);
        for name in &all {
            let name = &name[..];
            if name.trim().is_empty() || name.contains(['|', '\n', '\r', '\0']) {
                return Err(refuse(name, "is no name for a design element"));
            }
            check_source_name(element.kind, name).map_err(|e| refuse(name, e))?;
            let is_new = !present.has(kind, language, name) && !new_names.has(kind, language, name);
            if kind == DesignKind::DatabaseScript && !is_new {
                let detail = "is there already; if it has no LotusScript yet, its text can have a \
                              section 'LotusScript'";
                return Err(refuse(name, detail));
            }
            if !is_new {
                let detail = match language {
                    "" => "there is such an element already".to_owned(),
                    _ => format!("there is such an element in the language {language} already"),
                };
                return Err(refuse(name, detail));
            }
            if let Some(other) = present.unclear(kind, language, name) {
                return Err(refuse(name, no_language(name, other)));
            }
        }
        // An alias can be the same as the title.
        new_names.add(kind, language, all.iter());
        views.push(view);
        texts.push(text);
        heads.push(head);
    }
    if elements.is_empty() {
        return Ok((reencode_nibble_layer(db, None)?, Vec::new()));
    }

    let options = views.iter().flatten().map(NewView::options);
    check_defaults(ViewOptions::DEFAULT, options)?;

    // Views can use shared columns that are new, too.
    let mut columns = SharedColumns::default();
    if views.iter().flatten().any(NewView::needs_shared) {
        columns = SharedColumns::read(db, &notes)?;
    }
    let mut created = next_time(db, created)?;
    let mut image = Image::new(db, Some(created))?;
    // A click can also open a view that is new.
    let index = IdIndex::locate(&image)?;
    let times = std::iter::successors(Some(created), |time| Some(tick(*time)));
    let unids = times.take(elements.len());
    let unids = unids.map(|time| new_universal_id(&image, &index, time));
    let unids = unids.collect::<Result<Vec<_>>>()?;
    let mut opened = views.iter().flatten().flat_map(NewView::opened_views);
    if opened.next().is_some() {
        let new = elements.iter().zip(&heads).zip(&unids);
        let new = new.filter(|((e, _), _)| matches!(e.kind, NewKind::View | NewKind::Folder));
        let new = new.filter_map(|((_, head), unid)| {
            let head = head.as_ref()?;
            let names = std::iter::once(&head.title).chain(&head.aliases);
            Some((*unid, names.cloned().collect()))
        });
        columns.add_views(db, new.collect())?;
    }
    if views.iter().flatten().any(NewView::needs_shared) {
        for (element, view) in elements.iter().zip(&views) {
            if let (NewKind::SharedColumn, Some(view)) = (element.kind, view) {
                columns.add(view, locale, created)?;
            }
        }
    }

    let mut ids = Vec::new();
    for (n, ((element, view), text_of)) in elements.iter().zip(&views).zip(&texts).enumerate() {
        if n > 0 {
            created = image.tick().unwrap_or(created);
        }
        let class = match element.kind.design_kind() {
            DesignKind::ScriptLibrary
            | DesignKind::Agent
            | DesignKind::Outline
            | DesignKind::DatabaseScript => NoteClass::FILTER,
            DesignKind::Help if element.kind == NewKind::AboutDocument => NoteClass::INFO,
            DesignKind::Help => NoteClass::HELP,
            DesignKind::View | DesignKind::Folder | DesignKind::SharedColumn => NoteClass::VIEW,
            DesignKind::SharedField => NoteClass::FIELD,
            _ => NoteClass::FORM,
        };
        let mut items = match (view, text_of) {
            (_, Some(text)) => text.items(element.kind, locale, created)?,
            (Some(view), _) => {
                let kind = element.kind.design_kind();
                view.items(kind, &shared, &columns, locale, created)?
            }
            (None, None) => items(element, locale, created)?,
        };
        if let Some(head) = &heads[n] {
            add_head(element.kind.design_kind(), head, &mut items)?;
        }
        if element.kind.design_kind() == DesignKind::Agent {
            let object = run_info(&mut image)?;
            let mut value = vec![OBJECT_RUN_INFO, 0];
            value.extend(object.to_le_bytes());
            value.extend([0; 2]);
            items.push(("$AssistRunInfo", TYPE_OBJECT, ITEM_SUMMARY, value));
        }
        let options = view.as_ref().map(NewView::options);
        let is_default = options.is_some_and(|o| has_default(ViewOptions::DEFAULT, o));
        let is_default = is_default || element.kind.design_kind() == DesignKind::Help;
        // A new agent with simple actions can be private from the beginning.
        let is_private = |i: &OwnItem<'_>| i.0 == "$AssistFlags" && i.3.contains(&b'P');
        let private = match items.iter().any(is_private) {
            true => NoteClass::PRIVATE,
            false => 0,
        };
        let class = (class | private, is_default);
        let id = insert_known_note(&mut image, class, &items, created, &unids[n])?;
        ids.push(id);
    }
    design_changed(&mut image, created)?;
    let mut bytes = image.finish()?;
    let mut options = views.iter().flatten().map(NewView::options);
    if options.any(|o| has_default(ViewOptions::DEFAULT, o)) {
        bytes = clear_marks(bytes, NoteClass::VIEW)?;
    }
    for (element, id) in elements.iter().zip(&ids) {
        if element.kind.starts_empty() {
            let mut text = source(element)?;
            let mut head = text.lines().take_while(|l| !l.starts_with("----"));
            let has_title = head.any(|l| l.starts_with("title:"));
            if !has_title {
                text.insert_str(0, &format!("title: {}\n", element.title));
            }
            let empty = Database::open(&bytes)?;
            let new = replace_element_file(&empty, *id, 0, text.as_bytes(), locale, created);
            let new = new.map_err(|e| shift_line(e, if has_title { 0 } else { -1 }))?;
            bytes = new.bytes.unwrap_or(bytes);
            bytes = without_empty_end(&bytes, *id)?.unwrap_or(bytes);
        }
    }
    Ok((bytes, ids))
}

/// A new frameset, outline or agent with simple actions.
struct NewText {
    title: String,
    contents: NewContents,
}

enum NewContents {
    Frames(FrameChanges),
    Entries(EntryChanges),
    /// The text.
    Agent(NewAgent),
}

impl NewText {
    fn parse(element: &NewDesign<'_>) -> Result<Self> {
        let text = source(element)?;
        let read = || -> links::Outcome<Self> {
            if element.kind == NewKind::SimpleAgent {
                return Ok(Self {
                    title: element.title.to_owned(),
                    contents: NewContents::Agent(NewAgent::parse(&only_names(&text))?),
                });
            }
            let is_frameset = element.kind == NewKind::Frameset;
            let section = if is_frameset { "frames" } else { "entries" };
            let text = only_names(&text);
            let sections = Sections::read(&text, section)?;
            check_lines(&sections.head)?;
            Ok(Self {
                title: element.title.to_owned(),
                contents: match is_frameset {
                    true => NewContents::Frames(new_frames(&sections)?),
                    false => NewContents::Entries(new_entries(&sections)?),
                },
            })
        };
        read().map_err(|detail| refuse(element.title, detail))
    }

    /// The items, as Designer has them.
    fn items(
        &self,
        kind: NewKind,
        locale: &Locale,
        created: Timedate,
    ) -> Result<Vec<OwnItem<'static>>> {
        let error = |detail: String| refuse(&self.title, detail);
        let compile = |text: &str| compile_text(text, locale, created);
        let mut out = Vec::new();
        if kind != NewKind::SimpleAgent {
            out.push(text("$Flags", kind.flags()));
        }
        match &self.contents {
            NewContents::Frames(frames) => {
                let data = frames.rich_text(&[], &compile).map_err(error)?;
                let data = rich_text(&self.title, &data, &[])?.into_iter();
                out.extend(data.map(|d| (FRAMES, TYPE_RICH_TEXT, DESIGN_DATA, d)));
                if let Some(Some(formula)) = frames.title() {
                    out.push(title_item(formula, &compile).map_err(error)?);
                }
            }
            NewContents::Entries(entries) => {
                let data = entries.items(&[], &compile).map_err(error)?.into_iter();
                out.extend(data.map(|d| (ENTRIES, TYPE_OUTLINE, DESIGN_DATA, d)));
            }
            NewContents::Agent(agent) => out.extend(agent.items(locale, created).map_err(error)?),
        }
        Ok(out)
    }
}

/// Take away the empty line that a new form had before it got its text. In a subform, it
/// would be a gap in the form. Behind tables and subforms, Notes needs it.
fn without_empty_end(bytes: &[u8], id: u32) -> Result<Option<Vec<u8>>> {
    let db = Database::open(bytes)?;
    let note = find_note(&db, id, "design")?;
    let Some(source) = db.design_source(&note) else {
        return Ok(None);
    };
    let count = source.text.lines().count();
    let last = source.text.lines().last().map_or("", str::trim);
    let needs_it = last.is_empty()
        || last == TABLE_END
        || ["[subform: ", "[computed subform: "]
            .iter()
            .any(|s| last.contains(s))
        || source.header_lines.is_some_and(|lines| lines >= count);
    let mut record = Record::read(&db, &note, &source.title)?;
    let Some(at) = record.positions("$Body").pop().filter(|_| !needs_it) else {
        return Ok(None);
    };
    let items = db.note_items(&note);
    let body = items[at].data();
    // A paragraph with nothing but its look, which can be defined there.
    let is_end = |size: usize| {
        let end = body.len().checked_sub(size).map(|at| &body[at..]);
        end.is_some_and(|end| {
            end.starts_with(&PARAGRAPH) && end[size - 4..].starts_with(&PARAGRAPH_LOOK)
        })
    };
    let looks = EMPTY_BODY.len();
    let size = match (is_end(PARAGRAPH.len() + 4), is_end(looks)) {
        (true, _) => PARAGRAPH.len() + 4,
        (_, true) if body[body.len() - looks + 2..].starts_with(&EMPTY_BODY[2..6]) => looks,
        _ => return Ok(None),
    };
    let new = body[..body.len() - size].to_vec();
    if new.is_empty() {
        return Ok(None);
    }
    // This is no other version of it.
    let mut image = Image::new(&db, None)?;
    record.replace_at(at, &source.title, vec![new])?;
    store_in(&mut image, &note, record)?;
    image.finish().map(Some)
}

/// Store the data of an agent that never ran, as Notes does.
fn run_info(image: &mut Image<'_>) -> Result<u32> {
    let mut object = object_header(NoteClass::FILTER, RUN_INFO).to_vec();
    object[OBJECT_KIND] = 1;
    object.resize(RUN_INFO, 0);
    object[RUN_INFO_VERSION] = 1;
    put_object(image, &object, &[])
}

fn text<'a>(name: &'a str, value: &str) -> OwnItem<'a> {
    let value = nsf_core::encode_lmbcs(value);
    (name, TYPE_TEXT, ITEM_SUMMARY | ITEM_SIGN, value)
}

/// The properties of a custom control that Designer gives to a new one.
fn usual_config(name: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>
<faces-config>
  <faces-config-extension>
    <namespace-uri>http://www.ibm.com/xsp/custom</namespace-uri>
    <default-prefix>xc</default-prefix>
  </faces-config-extension>
  <composite-component>
    <component-type>{name}</component-type>
    <composite-name>{name}</composite-name>
    <composite-file>/{name}.xsp</composite-file>
    <composite-extension>
      <designer-extension>
        <in-palette>true</in-palette>
      </designer-extension>
    </composite-extension>
  </composite-component>
</faces-config>
"
    )
}

/// Files of the project behind an application, and not of the application itself.
pub(crate) fn is_hidden(title: &str) -> bool {
    let folders = ["WEB-INF/", "AppProperties/", ".settings/"];
    let files = [".classpath", ".project", "build.properties", "plugin.xml"];
    folders.iter().any(|f| title.starts_with(f)) || files.contains(&title)
}

/// The names of sources are those of Java classes, too.
pub(crate) fn check_source_name(
    kind: NewKind,
    name: &str,
) -> std::result::Result<(), &'static str> {
    let is_plain = |name: &str| {
        let is_letter = |c: char| c.is_ascii_alphanumeric() || c == '_';
        name.starts_with(|c: char| c.is_ascii_alphabetic()) && name.chars().all(is_letter)
    };
    match kind {
        NewKind::XPageTexts | NewKind::CustomControlTexts => {
            let is_right = name.strip_suffix(TEXTS).is_some_and(is_plain);
            is_right.then_some(()).ok_or(
                "the name has to be the one of the page with a language, such as \
                 home_de.properties for home.xsp",
            )
        }
        NewKind::XPage | NewKind::CustomControl => {
            let is_right = name.strip_suffix(XSP).is_some_and(is_plain);
            is_right.then_some(()).ok_or(
                "the name has to end with .xsp, begin with a letter, and have only letters, \
                 digits and '_' without accents",
            )
        }
        NewKind::Java => {
            let parts = name.strip_suffix(".java").map(|n| n.split('/'));
            let is_part = |part: &str| {
                let is_letter = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
                let is_first = |c: char| is_letter(c) && !c.is_numeric();
                part.starts_with(is_first) && part.chars().all(is_letter)
            };
            let is_right = parts.is_some_and(|mut parts| parts.all(is_part));
            is_right
                .then_some(())
                .ok_or("the name has to be the one of a class with its package, such as org/example/Demo.java")
        }
        _ => Ok(()),
    }
}

/// The contents as text.
fn source(element: &NewDesign<'_>) -> Result<String> {
    let title = element.title;
    let text = std::str::from_utf8(element.contents);
    let text = text.map_err(|_| refuse(title, "is no text in UTF-8"))?;
    let text = text.trim_start_matches('\u{FEFF}').replace("\r\n", "\n");
    match text.trim().is_empty() {
        true => Err(refuse(title, "has no code")),
        false => Ok(text.trim_end().to_owned()),
    }
}

fn items<'a>(
    element: &NewDesign<'a>,
    locale: &Locale,
    created: Timedate,
) -> Result<Vec<OwnItem<'a>>> {
    let NewDesign {
        kind,
        title,
        contents,
    } = *element;
    let signed = ITEM_SUMMARY | ITEM_SIGN;
    let number = |name, value: f64| (name, TYPE_NUMBER, signed, value.to_le_bytes().to_vec());
    let mut out = vec![text("$TITLE", title), text("$Flags", kind.flags())];
    let mut add = |name, word, parts: Vec<Vec<u8>>| {
        out.extend(parts.into_iter().map(|part| (name, word, ITEM_SIGN, part)));
    };
    if kind == NewKind::SharedField {
        let text = source(element)?;
        let head = new_head(kind.design_kind(), title, &text).map_err(|e| refuse(title, e))?;
        // The files of several languages cannot all be called like the field.
        let name = match head.language.is_empty() {
            true => title,
            false => &head.title,
        };
        let field = parse_shared_field(name, &only_names(&text))?;
        return shared_field_items(&field, locale, created);
    }
    if kind == NewKind::SharedActions {
        if title != SHARED_ACTIONS {
            return Err(refuse(
                title,
                format!("its name has to be {SHARED_ACTIONS}"),
            ));
        }
        out.push(text("$$ScriptName", SHARED_ACTIONS));
        let bar = ActionBar::plain().pieces().concat();
        out.push(("$V5ACTIONS", TYPE_RICH_TEXT, DESIGN_DATA, bar));
        out.push(("$Body", TYPE_RICH_TEXT, DESIGN_DATA, EMPTY_BODY.to_vec()));
        return Ok(out);
    }
    if kind.starts_empty() || kind == NewKind::DatabaseScript {
        if kind.design_kind() == DesignKind::DatabaseScript {
            out.push(text("$PublicAccess", "1"));
        } else {
            out.retain(|i| i.0 != "$TITLE");
            let mut add = |name, data: &[u8]| {
                out.push((name, TYPE_RICH_TEXT, DESIGN_DATA, data.to_vec()));
            };
            add("$Body", &EMPTY_BODY);
            add("$HTMLCode", &NO_HTML);
            add("$Info", &USUAL_INFO);
            if matches!(kind, NewKind::Form | NewKind::Subform) {
                out.push((
                    "$Fields",
                    TYPE_TEXT_LIST,
                    ITEM_SUMMARY | DESIGN_DATA,
                    vec![0; 2],
                ));
            }
        }
        if kind == NewKind::DatabaseScript {
            let object = object_of(DesignKind::DatabaseScript, "");
            let script = designer_source_of(&source(element)?, object);
            let parts = encode_lotusscript(&script.map_err(|e| refuse(title, e))?).into_iter();
            out.extend(parts.map(|part| ("$DBScript", TYPE_TEXT, DESIGN_DATA, part)));
        }
        return Ok(out);
    }
    let source = || source(element);
    let script = || designer_source(&source()?).map_err(|e| refuse(title, e));
    match kind {
        NewKind::Image => {
            let (data, picture) = encode_image_resource(title, contents)?;
            add(IMAGE_DATA, TYPE_RICH_TEXT, data);
            out.push(text(IMAGE_TYPE, picture));
            out.push(text("$ImageNames", title));
            // One state, which is not colored.
            out.push(number("$ImagesWide", 1.0));
            out.push(number("$ImagesHigh", 1.0));
            out.push(number("$ImagesColorize", 0.0));
        }
        NewKind::StyleSheet | NewKind::Theme | NewKind::File => {
            add(
                FILE_DATA,
                TYPE_RICH_TEXT,
                encode_file(title, contents, &[])?,
            );
            out.push(text("$FileNames", title));
            if kind == NewKind::StyleSheet {
                out.push(text(IMAGE_TYPE, "text/css"));
                out.push(text("$MimeCharSet", "UTF-8"));
            }
            if kind == NewKind::File && is_hidden(title) {
                // Designer does not list them among the files.
                out.retain(|i| i.0 != "$Flags");
                out.push(text("$Flags", "~C4g"));
                if title.starts_with("WEB-INF/") {
                    out.push(text("$FlagsExt", "w"));
                }
            }
        }
        NewKind::XPageTexts | NewKind::CustomControlTexts => {
            let contents = &with_escapes(contents);
            let data = encode_file(title, contents, &[])?;
            add(FILE_DATA, TYPE_RICH_TEXT, data);
            out.push(text("$FileNames", title));
            out.push(size(FILE_SIZE, contents));
        }
        NewKind::XPage | NewKind::CustomControl | NewKind::Java => {
            let data = encode_file(title, contents, &[])?;
            add(FILE_DATA, TYPE_RICH_TEXT, data);
            out.push(text("$FileNames", title));
            out.push(size(FILE_SIZE, contents));
            let is_java = kind == NewKind::Java;
            // As the present Designer has them.
            out.push(text(
                "$DesignerVersion",
                if is_java { "8.5.3" } else { "9.0.1" },
            ));
            if kind == NewKind::CustomControl {
                let config = usual_config(title.trim_end_matches(XSP));
                let data = encode_file(title, config.as_bytes(), &[])?.into_iter();
                out.extend(data.map(|d| (CONFIG_DATA, TYPE_RICH_TEXT, ITEM_SIGN, d)));
                out.push(size(CONFIG_SIZE, config.as_bytes()));
            }
        }
        NewKind::LotusScriptLibrary => {
            add(SCRIPT_LIBRARY, TYPE_TEXT, encode_lotusscript(&script()?));
        }
        NewKind::JavaScriptLibrary => {
            add(
                CLIENT_LIBRARY,
                TYPE_RICH_TEXT,
                encode_script(&source()?, LINE_END),
            );
        }
        NewKind::ServerJavaScriptLibrary => {
            add(
                SERVER_LIBRARY,
                TYPE_RICH_TEXT,
                encode_script(&source()?, LINE_END),
            );
        }
        NewKind::LotusScriptAgent | NewKind::FormulaAgent => {
            let (number_of_kind, documents, action) = if kind == NewKind::FormulaAgent {
                let formula = Formula::parse(&source()?, locale);
                let formula = formula.map_err(|e| refuse(title, e.to_string()))?;
                let action = agent_formula(title, &formula.compile(locale, created)?)?;
                (AGENT_FORMULA, SELECTED_DOCUMENTS, action)
            } else {
                (AGENT_SCRIPT, NO_DOCUMENTS, agent_script(title, &script()?)?)
            };
            let mut info = vec![0; 102];
            info[..6].copy_from_slice(&[1, 0, STARTED_BY_USER, 0, documents, 0]);
            // A search without conditions.
            let query = vec![0x81, 0x06, 0, 0, 0, 0];
            add(ACTION, TYPE_ACTION, vec![action]);
            add(
                ACTION_COMPILED,
                TYPE_ACTION_COMPILED,
                vec![ACTION_START.to_vec()],
            );
            add("$AssistInfo", TYPE_AGENT_INFO, vec![info]);
            add("$AssistQuery", TYPE_AGENT_QUERY, vec![query]);
            let time = [created.inner_0, created.inner_1].map(u32::to_le_bytes);
            out.push(("$AssistVersion", TYPE_TIME, signed, time.concat()));
            out.push(("$AssistLastRun", TYPE_TIME, ITEM_SUMMARY, vec![0; 8]));
            out.push(text("$AssistTrigger", &STARTED_BY_USER.to_string()));
            // Switched on.
            out.push(text("$AssistFlags", "sE"));
            out.push(number("$AssistType", number_of_kind));
            out.push(number("$AssistDocCount", 0.0));
            out.push(number("$Restricted", 1.0));
            out.push(text("$FlagsExt", ""));
        }
        NewKind::View
        | NewKind::Folder
        | NewKind::SharedColumn
        | NewKind::SharedField
        | NewKind::SharedActions
        | NewKind::Frameset
        | NewKind::SimpleAgent
        | NewKind::Outline
        | NewKind::Form
        | NewKind::Subform
        | NewKind::Page
        | NewKind::AboutDocument
        | NewKind::UsingDocument
        | NewKind::DatabaseScript
        | NewKind::DatabaseFormulas
        | NewKind::Properties => {}
    }
    match kind.design_kind() {
        DesignKind::Agent | DesignKind::XPage | DesignKind::CustomControl | DesignKind::Java => {}
        // Users with little access can use it, too.
        DesignKind::ScriptLibrary => out.push(text("$PublicAccess", "1")),
        _ => {
            let time = [created.inner_0, created.inner_1].map(u32::to_le_bytes);
            out.push((FILE_TIME, TYPE_TIME, signed, time.concat()));
            out.push(size(FILE_SIZE, contents));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FORM: &str = "\
title: Order
alias: order
comment: One order
who may read documents: [Admin]

---- form ----
type: response
background: #ffffcc

---- styles ----
font Big: sans-serif 14, bold

---- text ----
{Big}Order [Number]
[Send]
Notes: [Remark]

---- fields ----
Number: text, editable
Remark: rich text, editable

---- buttons ----
Send: at most 5cm wide, 1 line, rounded

---- window title (formula) ----
\"Order \" + Number

---- query save (formula) ----
@Success

---- LotusScript ----
Sub Queryclose(Source As Notesuidocument, Continue As Variant)
End Sub

---- field Number, default value (formula) ----
\"1\"

---- field Number (LotusScript) ----
Sub Exiting(Source As Field)
End Sub

---- button Send, click (formula) ----
@Command([FileSave])
";

    /// The elements with their text, in the order of their kinds.
    fn texts_of(raw: &[u8]) -> Vec<(DesignKind, String)> {
        let db = Database::open(raw).unwrap();
        let notes = db.enumerate_notes().unwrap().notes;
        let all = notes.iter().filter_map(|n| db.design_source(n));
        all.map(|s| (s.kind, s.text(None))).collect()
    }

    fn create_one(kind: NewKind, title: &str, text: &str) -> Result<(Vec<u8>, u32)> {
        let raw = crate::create_database("Test", TIME).unwrap();
        create_in(&raw, kind, title, text)
    }

    fn create_in(raw: &[u8], kind: NewKind, title: &str, text: &str) -> Result<(Vec<u8>, u32)> {
        let new = NewDesign {
            kind,
            title,
            contents: text.as_bytes(),
        };
        let db = Database::open(raw).unwrap();
        let (raw, ids) = create_design(&db, &[new], &Locale::us(), TIME)?;
        Ok((raw, ids[0]))
    }

    fn text_in(raw: &[u8], id: u32) -> String {
        let db = Database::open(raw).unwrap();
        let notes = db.enumerate_notes().unwrap().notes;
        let note = notes.iter().find(|n| n.rrv_identifier == id).unwrap();
        db.design_source(note).unwrap().text(None)
    }

    #[test]
    fn forms_are_made_from_their_text() {
        let (raw, id) = create_one(NewKind::Form, "Order", FORM).unwrap();
        let text = text_in(&raw, id);
        for line in FORM.lines().filter(|l| !l.starts_with("Send: ")) {
            assert!(text.lines().any(|l| l == line), "{line}\n{text}");
        }
        assert!(
            text.contains("Static Source As NOTESUIDOCUMENT") && text.contains("Source As FIELD")
        );
        // It is the same again, and the same name is not possible twice.
        let db = Database::open(&raw).unwrap();
        let new = replace_element_file(&db, id, 0, text.as_bytes(), &Locale::us(), TIME).unwrap();
        assert!(new.bytes.is_none());
        assert!(create_in(&raw, NewKind::Form, "order", "title: order\n").is_err());
        assert!(create_in(&raw, NewKind::Subform, "order", "title: order\n").is_ok());

        for (kind, wrong) in [
            (
                NewKind::Page,
                "title: A\n\n---- fields ----\nB: text, editable\n",
            ),
            (
                NewKind::Page,
                "title: A\n\n---- query save (formula) ----\n@Success\n",
            ),
            (
                NewKind::Form,
                "title: A\n\n---- form ----\nbackgruond: red\n",
            ),
            (
                NewKind::Subform,
                "title: A\n\n---- window title (formula) ----\n1\n",
            ),
        ] {
            assert!(create_one(kind, "A", wrong).is_err(), "{wrong}");
        }
        for kind in [NewKind::Form, NewKind::Subform, NewKind::Page] {
            let (raw, id) = create_one(kind, "A", "title: A\n").unwrap();
            assert!(text_in(&raw, id).starts_with("title: A\n"));
        }
    }

    #[test]
    fn new_forms_can_have_tables() {
        let table = "---- text ----\n[table t1]\n|| {f}[X]\n| b\n[end of table]\n\n";
        let fields = "---- fields ----\nX: text, editable\n\n";
        let look = "---- tables ----\nt1: between the margins\n    columns: 40%, 60%\n";
        for (kind, fields) in [
            (NewKind::Form, fields),
            (NewKind::Subform, fields),
            (NewKind::Page, ""),
            (NewKind::AboutDocument, ""),
        ] {
            // Without a title, it has the name of the file.
            let table = match fields {
                "" => table.replace("{f}[X]", "a"),
                _ => table.replace("{f}", ""),
            };
            let contents = [&table[..], fields, look].concat();
            let new = NewDesign {
                kind,
                title: "About",
                contents: contents.as_bytes(),
            };
            let raw = create_database("Test", TIME).unwrap();
            let db = Database::open(&raw).unwrap();
            let (raw, ids) = create_design(&db, &[new], &Locale::us(), TIME).unwrap();
            let db = Database::open(&raw).unwrap();
            let note = find_note(&db, ids[0], "").unwrap();
            let source = db.design_source(&note).unwrap();
            assert_eq!(source.tables.len(), 1, "{kind:?}");
            assert_eq!(source.title, "About");
            assert!(source.text(None).contains(&table), "{}", source.text(None));
        }
    }

    #[test]
    fn help_documents_and_the_database_script_are_there_once() {
        let about = "title: About\n\n---- text ----\nHello\n[Rule]\n";
        let about = about.replace("[Rule]\n", "");
        let (raw, id) = create_one(NewKind::AboutDocument, "About", &about).unwrap();
        assert!(text_in(&raw, id).contains("\nHello\n"));
        assert!(create_in(&raw, NewKind::AboutDocument, "About", &about).is_err());
        let using = about.replace("About", "Using");
        let (raw, id) = create_in(&raw, NewKind::UsingDocument, "Using", &using).unwrap();
        let db = Database::open(&raw).unwrap();
        let notes = db.enumerate_notes().unwrap().notes;
        let note = notes.iter().find(|n| n.rrv_identifier == id).unwrap();
        assert_eq!(note.header.note_class.0, 0x8100);
        assert!(db.is_default(note));

        let script = "Sub Postopen(Source As Notesuidatabase)\nEnd Sub";
        let name = "Database Script";
        let (raw, id) = create_in(&raw, NewKind::DatabaseScript, name, script).unwrap();
        let text = "title: Database Script\n\n---- query close (formula) ----\n@Success\n";
        let db = Database::open(&raw).unwrap();
        let new = replace_element_file(&db, id, 1, text.as_bytes(), &Locale::us(), TIME).unwrap();
        let raw = new.bytes.unwrap();
        assert!(text_in(&raw, id).ends_with("---- query close (formula) ----\n@Success\n"));
        let db = Database::open(&raw).unwrap();
        let other = script.replace("End Sub", "\tBeep\nEnd Sub");
        let new = replace_element_file(&db, id, 0, other.as_bytes(), &Locale::us(), TIME).unwrap();
        let db = Database::open(new.bytes.as_ref().unwrap()).unwrap();
        let notes = db.enumerate_notes().unwrap().notes;
        let note = notes.iter().find(|n| n.rrv_identifier == id).unwrap();
        let codes = db.design_source(note).unwrap().codes;
        assert!(codes.iter().any(|c| c.source.contains("\tBeep\n")));
        // The same event twice.
        let twice = text.replace("query close", "post open");
        assert!(replace_element_file(&db, id, 1, twice.as_bytes(), &Locale::us(), TIME).is_err());

        let both = format!("{text}\n---- LotusScript ----\n{script}\n");
        let (raw, id) = create_one(NewKind::DatabaseFormulas, name, &both).unwrap();
        assert_eq!(text_in(&raw, id), text);
        assert_eq!(
            texts_of(&raw)
                .iter()
                .filter(|t| t.0 == DesignKind::DatabaseScript)
                .count(),
            1
        );
    }
    use crate::create_database;

    const TIME: Timedate = Timedate {
        inner_0: 6_000_000,
        inner_1: 2_470_000,
    };
    const GIF: &[u8] = b"GIF89a\x01\0\x01\0\0\0\0;";

    fn new<'a>(kind: NewKind, title: &'a str, contents: &'a [u8]) -> NewDesign<'a> {
        NewDesign {
            kind,
            title,
            contents,
        }
    }

    fn create(elements: &[NewDesign<'_>]) -> Result<(Vec<u8>, Vec<u32>)> {
        let empty = create_database("Test", TIME).unwrap();
        create_design(
            &Database::open(&empty).unwrap(),
            elements,
            &Locale::us(),
            TIME,
        )
    }

    #[test]
    fn new_elements_can_be_read() {
        let script = b"Sub Initialize\n\tPrint \"\xC3\xA4\"\nEnd Sub";
        let elements = [
            new(NewKind::Image, "a.gif", GIF),
            new(NewKind::StyleSheet, "a.css", b"p {}"),
            new(NewKind::Theme, "a.theme", b"<theme/>"),
            new(NewKind::File, "a/b.txt", b""),
            new(NewKind::LotusScriptLibrary, "a", script),
            new(NewKind::JavaScriptLibrary, "b", b"go();\r\n"),
            new(NewKind::ServerJavaScriptLibrary, "c", b"go();"),
            new(NewKind::XPage, "home.xsp", b"<xp:view/>"),
            new(NewKind::CustomControl, "home.xsp", b"<xp:view/>"),
            new(NewKind::Java, "org/example/A.java", b"class A {}"),
            // Agents have names of their own.
            new(NewKind::LotusScriptAgent, "a", script),
            new(NewKind::FormulaAgent, "b", b"SELECT 1.5 = 1.5"),
        ];
        let (image, ids) = create(&elements).unwrap();
        let db = Database::open(&image).unwrap();
        let notes = db.enumerate_notes().unwrap().notes;
        for (element, id) in elements.iter().zip(ids) {
            let note = notes.iter().find(|n| n.rrv_identifier == id).unwrap();
            let source = db.design_source(note).unwrap();
            assert_eq!(source.kind, element.kind.design_kind());
            assert_eq!(source.title, element.title);
            assert_eq!(source.problems, [""; 0]);
            match &source.codes[..] {
                [] => {
                    assert_eq!(source.files[0].1, element.contents);
                    let is_control = source.kind == DesignKind::CustomControl;
                    assert_eq!(source.files.len(), if is_control { 2 } else { 1 });
                }
                [code] => {
                    let old = std::str::from_utf8(element.contents).unwrap().trim_end();
                    assert!(code.source.contains(old), "{}", code.source);
                }
                _ => panic!("{} has several codes", source.title),
            }
            if let Some(agent) = source.agent {
                assert!(agent.is_enabled());
                assert_eq!(agent.trigger(), Some("action menu selection"));
            }
        }
    }

    #[test]
    fn sources_have_names_of_classes() {
        for (kind, name, is_right) in [
            (NewKind::XPage, "home2_A.xsp", true),
            (NewKind::XPage, "2home.xsp", false),
            (NewKind::XPage, "a/home.xsp", false),
            (NewKind::CustomControl, "my-control.xsp", false),
            (NewKind::CustomControl, "home", false),
            (NewKind::Java, "A.java", true),
            (NewKind::Java, "org/\u{e4}rger/A$B.java", true),
            (NewKind::Java, "org//A.java", false),
            (NewKind::Java, "../A.java", false),
            (NewKind::Java, "org/2/A.java", false),
        ] {
            let found = create(&[new(kind, name, b"x")]);
            assert_eq!(found.is_ok(), is_right, "{name}");
        }
    }

    #[test]
    fn files_of_the_project_are_hidden() {
        let names = ["WEB-INF/xsp.properties", "plugin.xml", "a.xml"];
        let elements = names.map(|name| new(NewKind::File, name, b"a=b"));
        let (image, ids) = create(&elements).unwrap();
        let db = Database::open(&image).unwrap();
        let flags = ids.iter().map(|id| {
            let note = find_note(&db, *id, "").unwrap();
            db.design_source(&note).unwrap().flags
        });
        assert_eq!(flags.collect::<Vec<_>>(), ["~C4g", "~C4g", "345CgQ"]);
    }

    #[test]
    fn views_are_made_from_their_text() {
        let view = "title: Expensive\nalias: x\ncomment: Some\n\n---- view ----\n\
                    responses in a hierarchy: yes\nbackground: #fffff0\nalternate rows: light gray\n\
                    grid: solid, red\nheadings: simple\nlines per row: 3\nunread marks: standard\n\
                    margin: 1px 2px\npublic access: yes\nunique keys: yes\nindex refresh: manual\n\n\
                    ---- styles ----\nfont default: sans-serif 10\nfont titles: Arial 9, bold, dark blue\n\
                    font sum: Georgia 11, bold\n\n\
                    ---- columns ----\nselection:\n    SELECT Total > 5\n\
                    column 1: Area \"Area\" (width 12.5, ascending, category)\n\
                    column 2: $1 \"Name\" (width 20, click descending)\n    @UpperCase(Name)\n\
                    \x20 hidden when:\n    Area = \"a\"\n\
                    column 3: Total \"Total\" (width 9, right, sum, fixed width, title right)\n\
                    \x20 font: sum\n  numbers: fixed, 2 decimals, thousands separators\n\
                    column 4: Due \"Due\" (width 9, click ascending, then by Total descending, \
                    accent sensitive, hidden title)\n\
                    \x20 title font: sum\n  dates: day, format \"www DD.MM.YYYY hh:mm\"\n";
        let folder = "title: Marked\n\n---- view ----\nresponses in a hierarchy: yes\n\
                      background: white\nalternate rows: none\ngrid: none\nheadings: beveled\n\
                      lines per row: 1\nunread marks: none\n\n---- styles ----\n\
                      font default: sans-serif 10\nfont titles: sans-serif 10\n\n---- columns ----\nselection:\n    SELECT @All\n\
                      column 1: Name \"Name\" (width 10)\n";
        // These actions are in every new view.
        let [view, folder] = [view, folder].map(|text| format!("{text}\n{USUAL_ACTIONS}"));
        let elements = [
            new(NewKind::View, "a", view.as_bytes()),
            new(NewKind::Folder, "Marked", folder.as_bytes()),
        ];
        let (image, ids) = create(&elements).unwrap();
        let db = Database::open(&image).unwrap();
        let notes = db.enumerate_notes().unwrap().notes;
        for (text, id) in [&view[..], &folder].into_iter().zip(ids) {
            let note = notes.iter().find(|n| n.rrv_identifier == id).unwrap();
            let source = db.design_source(note).unwrap();
            let columns = db.view_design(note).unwrap();
            assert_eq!(source.text(columns.as_ref()).trim_end(), text.trim_end());
        }

        // Options that are not there are the usual ones, and the hierarchy can have its
        // former place.
        let short = "title: Marked\n---- columns ----\nresponses in a hierarchy: yes\n\
                     column 1: Name \"Name\" (width 10)\n";
        let (image, ids) = create(&[new(NewKind::Folder, "Marked", short.as_bytes())]).unwrap();
        assert_eq!(text_of(&image, ids[0]).trim_end(), folder.trim_end());

        // The program finds a name for a column.
        let unnamed = view.replace("$1 \"Name\"", "\"Name\"");
        let (named, _) = create(&[new(NewKind::View, "a", unnamed.as_bytes())]).unwrap();
        let db = Database::open(&named).unwrap();
        let notes = db.enumerate_notes().unwrap().notes;
        let texts = notes.iter().filter_map(|n| {
            let columns = db.view_design(n).unwrap();
            Some(db.design_source(n)?.text(columns.as_ref()))
        });
        assert!(texts.into_iter().any(|t| t.trim_end() == view.trim_end()));
    }

    const USUAL_ACTIONS: &str = "---- actions ----\nbar background: white\n\
        bar line: single, black\n\
        action 1: \"Categori_ze\" (categorize, not in the bar)\n\
        action 2: \"_Edit Document\" (edit, not in the bar)\n\
        action 3: \"Send Docu_ment\" (send, not in the bar)\n\
        action 4: \"_Forward\" (forward, not in the bar)\n\
        action 5: \"_Move to Folder...\" (move to a folder, not in the bar)\n\
        action 6: \"_Remove from Folder...\" (remove from a folder, not in the bar)\n";

    fn text_of(image: &[u8], id: u32) -> String {
        let db = Database::open(image).unwrap();
        let notes = db.enumerate_notes().unwrap().notes;
        let note = notes.iter().find(|n| n.rrv_identifier == id).unwrap();
        let view = db.view_design(note).unwrap();
        db.design_source(note).unwrap().text(view.as_ref())
    }

    #[test]
    fn one_view_is_the_default() {
        let text = "---- view ----\ndefault view: yes\n\n---- columns ----\nselection:\n    \
                    SELECT @All\ncolumn 1: A \"A\" (width 10)\n";
        let marks = |raw: &[u8]| {
            let notes = Database::open(raw)
                .unwrap()
                .enumerate_notes()
                .unwrap()
                .notes;
            let marked = notes.iter().filter(|n| n.header.note_class.0 == 0x8008);
            marked.map(|n| n.rrv_identifier).collect::<Vec<_>>()
        };
        let one = new(NewKind::View, "a", text.as_bytes());
        let other = new(NewKind::View, "b", text.as_bytes());
        assert!(create(&[one, other]).is_err());
        // New databases have a default view, which loses its mark.
        let (image, ids) = create(&[one]).unwrap();
        assert_eq!(marks(&image), ids);
        let text = text_of(&image, ids[0]);
        assert!(text.contains("\ndefault view: yes\n"));
        let db = Database::open(&image).unwrap();
        let without = text.replace("default view: yes\n", "");
        let us = Locale::us();
        let new = crate::replace_element_file(&db, ids[0], 0, without.as_bytes(), &us, TIME);
        assert!(marks(&new.unwrap().bytes.unwrap()).is_empty());
    }

    #[test]
    fn options_of_a_view_are_changed() {
        let view = "---- columns ----\nselection:\n    SELECT @All\n\
                    column 1: A \"A\" (width 10, ascending, click descending)\n";
        let (image, ids) = create(&[new(NewKind::View, "a", view.as_bytes())]).unwrap();
        let change = |image: &[u8], edited: &str| {
            let db = Database::open(image).unwrap();
            let notes = db.enumerate_notes().unwrap().notes;
            let note = notes.iter().find(|n| n.rrv_identifier == ids[0]).unwrap();
            let view = db.view_design(note).unwrap();
            let source = db.design_source(note).unwrap();
            let changes = crate::design_text_changes(&source, view.as_ref(), edited)?;
            let changes = [(ids[0], changes.view)];
            crate::replace_view_formulas(&db, &changes, &Locale::us(), TIME)
        };
        let names = |image: &[u8]| {
            let db = Database::open(image).unwrap();
            let notes = db.enumerate_notes().unwrap().notes;
            let note = notes.iter().find(|n| n.rrv_identifier == ids[0]).unwrap();
            let names = db.bucket_descriptor_block().unwrap().unwrap();
            let items = db.note_items(note).into_iter();
            let items = items.map(|i| (names.name(i.name_id).unwrap().into(), i.data().to_vec()));
            items.collect::<std::collections::HashMap<String, Vec<u8>>>()
        };
        let old = text_of(&image, ids[0]);
        let new = old
            .replace("hierarchy: no", "hierarchy: yes")
            .replace("alternate rows: none", "alternate rows: #f0f4fa")
            .replace(
                "\n\n---- styles",
                "\nshow in menu: yes\npublic access: yes\nempty categories: no\n\
                 unique keys: yes\nlog updates: yes\n\n---- styles",
            )
            .replace("width 10, ascending", "width 10, descending");
        let changed = change(&image, &new).unwrap();
        assert_eq!(text_of(&changed, ids[0]), new);
        let items = names(&changed);
        assert_eq!(
            (&items["$Index"][..], &items["$Flags"][..]),
            (&b"/C"[..], &b""[..])
        );
        assert_eq!((items["$Collation"][4], items["$Collation1"][4]), (1, 0));
        let has_parents = |formula: &[u8]| formula.windows(13).any(|w| w == b"$Conflict$REF");
        assert!(has_parents(&items["$Formula"]));

        // Together with a new column in front, and one that goes.
        let column = "column 1: A \"A\" (width 10, descending, click descending)\n";
        let both = new
            .replace("grid: none", "grid: solid, red")
            .replace("unread marks: none\n", "unread marks: none\nmargin: 3px\n")
            .replace(
                column,
                "column 1: B \"B\" (width 5)\ncolumn 2: A \"A\" (width 10, descending, click descending)\n",
            );
        let more = change(&changed, &both).unwrap();
        assert_eq!(text_of(&more, ids[0]), both);
        assert_eq!(names(&more)["$Collation"][4], 1);
        let less = change(&more, &new).unwrap();
        assert_eq!(text_of(&less, ids[0]), new);

        // Without a line, the usual counts again; and all is as before.
        let back = change(&changed, &old).unwrap();
        assert_eq!(text_of(&back, ids[0]), old);
        let (before, after) = (names(&image), names(&back));
        for name in ["$Formula", "$ViewFormat", "$Index", "$Flags", "$Collation"] {
            // The color of alternate rows stays, though nobody sees it.
            assert_eq!(before[name].len(), after[name].len(), "{name}");
            assert!(
                name == "$ViewFormat" || before[name] == after[name],
                "{name}"
            );
        }
        assert!(!after.contains_key("$PublicAccess") && !after.contains_key("$LogViewUpdates"));

        for (from, to, reason) in [
            (
                "headings: beveled",
                "headings: round",
                "line 8: this is one of: beveled",
            ),
            ("grid: none", "gird: none", "line 7: 'gird' is no option"),
            (
                "grid: none",
                "grid",
                "line 7: an option is a name and a value",
            ),
            (
                "grid: none",
                "headings: flat",
                "line 8: 'headings' is given twice",
            ),
            ("grid: none", "grid: none\n    x", "line 7: the lines below"),
            ("---- view ----\n", "", "is missing"),
        ] {
            let error = change(&image, &old.replace(from, to))
                .unwrap_err()
                .to_string();
            assert!(error.contains(reason), "{error}");
        }
    }

    #[test]
    fn columns_get_another_look() {
        let view = "---- columns ----\nselection:\n    SELECT @All\n\
                    column 1: A \"A\" (width 10, ascending)\n\
                    column 2: B \"B\" (width 10)\n    B\n\
                    column 3: C \"C\" (width 10)\n";
        let (image, ids) = create(&[new(NewKind::View, "a", view.as_bytes())]).unwrap();
        let change = |image: &[u8], edited: &str| {
            let db = Database::open(image).unwrap();
            let notes = db.enumerate_notes().unwrap().notes;
            let note = notes.iter().find(|n| n.rrv_identifier == ids[0]).unwrap();
            let view = db.view_design(note).unwrap();
            let source = db.design_source(note).unwrap();
            let changes = crate::design_text_changes(&source, view.as_ref(), edited)?;
            crate::replace_view_formulas(&db, &[(ids[0], changes.view)], &Locale::us(), TIME)
        };
        let old = text_of(&image, ids[0]);
        // Two names for the same look stay apart.
        let new = old
            .replace(
                "font titles: sans-serif 10\n",
                "font titles: Verdana 9, #1f3f5f\nfont one: Arial 12, italic\nfont two: Arial 12, italic\n",
            )
            .replace("10, ascending)\n", "10, ascending, icons, case sensitive)\n  font: two\n")
            .replace("    B\n", "    B\n  font: one\n  title font: two\n  numbers: general, percent\n")
            .replace("(width 10)\n  C", "")
            .replace(
                "\"C\" (width 10)",
                "\"C\" (width 10, click descending, then by A ascending, sorting on demand, \
                 separated by commas, hidden title, row 2)",
            );
        // Notes has only some colors for the texts of views.
        let error = change(&image, &new).unwrap_err().to_string();
        assert!(error.contains("the nearest is in 'Verdana 9, #"), "{error}");
        let new = new.replace("#1f3f5f", "dark blue");
        let changed = change(&image, &new).unwrap();
        assert_eq!(text_of(&changed, ids[0]), new);

        // The names go with their columns.
        let first = "column 1: A \"A\" (width 10, ascending, icons, case sensitive)\n  font: two\n";
        assert!(new.contains(first));
        let last = format!("{}\n---- actions", first.replace("column 1", "column 9"));
        let moved = new.replace(first, "").replace("\n---- actions", &last);
        let moved = change(&changed, &moved).unwrap();
        let text = text_of(&moved, ids[0]);
        assert!(
            text.contains("(width 10, ascending, icons, case sensitive)\n  font: two"),
            "{text}"
        );
        assert!(
            text.contains("\n    B\n  font: one\n  title font: two\n"),
            "{text}"
        );
        assert!(
            text.contains("column 2: C \"C\" (width 10, click descending, then by A"),
            "{text}"
        );

        // And back again.
        let back = change(&changed, &old).unwrap();
        assert_eq!(text_of(&back, ids[0]), old);

        for (from, to, reason) in [
            (
                "column 2: B \"B\" (width 10)",
                "column 2: B \"B\" (width 10, case sensitive)",
                "only fits",
            ),
            (
                "(width 10)",
                "(width 10, then by A ascending)",
                "'then by' needs",
            ),
            (
                "(width 10)",
                "(width 10, click ascending, then by X ascending)",
                "no other column X",
            ),
            ("    B\n", "    B\n  font: x\n", "there is no font 'x'"),
            ("    B\n", "    B\n  numbers: fixed\n", "how many decimals?"),
            (
                "    B\n",
                "    B\n  dates: yesterday\n",
                "'yesterday' is not known for dates",
            ),
            (
                "    B\n",
                "    B\n  dates: day, format \"DD.MM.\"\n",
                "is no format of dates",
            ),
            (
                "    B\n",
                "    B\n  numbers: general, percent\n    B\n",
                "the lines below",
            ),
            ("---- styles ----\n", "", "is missing"),
            (
                "font default: sans-serif 10\n",
                "",
                "there is no font 'default'",
            ),
            (
                "font default:",
                "paragraph p: centered\nfont default:",
                "no paragraph styles",
            ),
        ] {
            let error = change(&image, &old.replacen(from, to, 1));
            let error = error.map(|_| from).unwrap_err().to_string();
            assert!(error.contains(reason), "{error}");
        }
    }

    #[test]
    fn unusable_views_are_refused() {
        let refused = |text: &str, reason: &str| {
            let view = new(NewKind::View, "a", text.as_bytes());
            let error = create(&[view]).unwrap_err().to_string();
            assert!(error.contains(reason), "{error}");
        };
        refused("selection:\n    SELECT @All\n", "belongs below");
        refused("title: a|b\n", "no name");
        refused("title: a\n\n---- fields ----\n", "no other sections");
        let actions = |line: &str| format!("title: a\n\n---- actions ----\n{line}\n");
        refused(
            &actions("action 1: \"A\" (shared action 3)"),
            "no shared action 3",
        );
        refused(&actions("action 1: \"A\""), "needs a command of Notes");
        refused(&actions("column 1: A \"A\" (width 10)"), "above the line");
        let column = |line: &str| format!("---- columns ----\n{line}\n");
        refused(
            &column("column 2: A \"a\" (width 10)"),
            "the numbers 1, 2, 3",
        );
        refused(&column("column 1: \"a\" (width 10)"), "name of a field");
        refused(&column("column 1: A \"a\" (width 10)\n    1 +"), "column 1");
        refused(
            &column("column 1: $1 \"a\" (width 10)\n    @DocNumber"),
            "@DocNumber",
        );
        refused(
            &column("column 1: A \"a\" (width 10, shared column b)"),
            "shared",
        );
        refused(&column("sorting: a"), "not understood");
        refused(
            "---- view ----\ngrid: wavy\n",
            "line 2: this is one of: none, solid",
        );
        // A folder has the same names as views.
        let text = "---- columns ----\n".as_bytes();
        let error = create(&[
            new(NewKind::View, "a", text),
            new(NewKind::Folder, "A", text),
        ]);
        assert!(error.unwrap_err().to_string().contains("already"));
    }

    #[test]
    fn unusable_elements_are_refused() {
        let refused = |elements: &[NewDesign<'_>], reason: &str| {
            let error = create(elements).unwrap_err().to_string();
            assert!(error.contains(reason), "{error}");
        };
        let css = new(NewKind::StyleSheet, "a.css", b"");
        refused(
            &[
                css,
                NewDesign {
                    title: "A.css",
                    ..css
                },
            ],
            "already",
        );
        refused(&[NewDesign { title: " ", ..css }], "no name");
        refused(
            &[NewDesign {
                title: "a|b",
                ..css
            }],
            "no name",
        );
        refused(&[new(NewKind::Image, "a", b"text")], "not a GIF");
        refused(&[new(NewKind::JavaScriptLibrary, "a", b" \n")], "no code");
        refused(&[new(NewKind::JavaScriptLibrary, "a", b"\xFF")], "UTF-8");
        refused(&[new(NewKind::FormulaAgent, "a", b"1 +")], "'a'");
        assert!(create(&[]).unwrap().1.is_empty());
    }
}
