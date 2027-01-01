//! Views and folders that are made from their text.

use nsf_core::{
    encode_lmbcs, DesignKind, Formula, Locale, Result, Timedate, ViewOptions, ITEM_SUMMARY,
    STYLE_NAMES,
};

use super::calendar::{self, CalendarLines};
use super::columns::Heading;
use super::layout::{ColumnPlace, NewColumn, ONLY_ONE_LINE};
use super::looks::{LookLines, Styles, HEADING};
use super::shared::{needs_shared, SharedColumns};
use super::{
    options, parts, text_list, uses_time, CalendarChange, Combined, Format, Part, Place, FONTS,
    FORMULA, ITEM_SIGN, SORTING, TOTALS, TYPE_SORTING, TYPE_TEXT, TYPE_TEXT_LIST, USES_TIME,
    VIEW_FORMAT,
};
use crate::action_lines::{new_actions, new_view_actions, ActionChanges, SharedAction};
use crate::design::OwnItem;
use crate::edit::refuse;
use crate::head::only_names;
use crate::item_codes::{take_codes_of_new, ItemCodes};

const TYPE_FORMULA: u16 = 0x0600;
const TYPE_FORMAT: u16 = 0x0005;
const TYPE_RICH_TEXT: u16 = 0x0001;

/// What Notes writes for a view with a white background and no other settings:
/// its start, a column, more about the view, more about a column, and even more
/// about the view. Without the background, the view would be black on black. Rows and
/// headings have one line.
const HEAD_FLAT: [u8; 10] = [1, 0, 0, 0, 0, 0, 0x0A, 2, 0, 0];
const HIERARCHY: &str = "responses in a hierarchy:";
pub(super) const COLUMN: [u8; 32] = [
    0x56, 0x43, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x50, 0, 1, 0, 0, 0x0A, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2,
    2, 0, 0, 0,
];
const ABOUT_VIEW: [u8; 38] = [
    0x26, 0, 1, 0, 0, 0, 1, 1, 0, 9, 1, 0, 0, 0x0A, 1, 1, 0, 0x0A, 0, 0, 1, 0, 0xAD, 0x2B, 1, 0, 1,
    0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0,
];
pub(super) const ABOUT_COLUMN: [u8; 46] = [
    0x57, 0x43, 1, 0, 0, 0x0A, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 6, 0, 0, 0, 0,
    0, 0xFF, 0xFF, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
];
const MORE_ABOUT_VIEW: [u8; 74] = [
    0x42, 0, 0x10, 0, 0, 0, 1, 0, 0xFF, 0xFF, 0xFF, 0, 5, 0, 0xFF, 0xFF, 0xFF, 0, 1, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0xFF, 0xFF, 0xFF, 0, 1, 0, 0xFF, 0xFF, 0xFF, 0, 0, 0, 1, 0, 0, 0,
    0, 0, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 8, 0, 0, 0, 0, 0, 1, 0,
];
/// The start and the look of the view that a shared column is stored in.
const HEAD_SHARED: [u8; 10] = [1, 0, 0, 0, 0, 0, 8, 0, 0, 0];
const ABOUT_SHARED: [u8; 38] = [
    0x26, 0, 1, 0, 0, 0, 1, 1, 0, 9, 1, 0, 0, 0x0A, 1, 1, 0x0E, 0x0A, 0, 0, 1, 0, 0xAD, 0x2B, 1, 0,
    1, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0,
];
/// What Notes writes for the bar with the actions: white, with transparent buttons.
const ACTION_BAR: [u8; 28] = [
    0xBD, 0x1C, 1, 0, 0, 0, 1, 0, 1, 0, 0, 0, 5, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 9, 0, 0, 0, 0,
];
const MORE_ABOUT_BAR: u16 = 0xFF79;
const MORE_ABOUT_BAR_SIZE: usize = 0x6C;
const ACTION: u16 = 0xFFBE;
const ACTION_HEADER: usize = 22;
/// A command of Notes, only in the menu.
const SYSTEM_ACTION: [u8; 10] = [0, 0, 5, 0, 0, 0, 0x9D, 1, 0, 0];
/// The actions that Notes templates have in the menu of views and folders. Without
/// them, the client has no command to remove a document from a folder.
const SYSTEM_ACTIONS: [(&str, u16); 6] = [
    ("Categori_ze", 0x7C4E),
    ("_Edit Document", 0x0A02),
    ("Send Docu_ment", 0x0A03),
    ("_Forward", 0x0A04),
    ("_Move to Folder...", 0x7C3D),
    ("_Remove from Folder...", 0x7C3E),
];

/// A view or folder, as [`nsf_core::DesignSource::text`] shows it.
pub(crate) struct NewView {
    pub title: String,
    pub aliases: Vec<String>,
    comment: String,
    options: Vec<(String, String)>,
    has_options: bool,
    selection: Option<String>,
    pub columns: Vec<NewColumn>,
    /// The names of the fonts, if the text has some.
    styles: Vec<String>,
    calendar: Option<CalendarChange>,
    /// The usual ones, if the text has no section for them.
    actions: Option<ActionChanges>,
    /// The formulas and scripts for its events.
    codes: ItemCodes,
}

impl NewView {
    /// `name` is the title if the text has none.
    pub(crate) fn parse(kind: DesignKind, name: &str, text: &str) -> Result<Self> {
        let mut out = Self {
            title: name.to_owned(),
            aliases: Vec::new(),
            comment: String::new(),
            options: Vec::new(),
            has_options: false,
            selection: None,
            columns: Vec::new(),
            styles: Vec::new(),
            calendar: None,
            actions: None,
            codes: ItemCodes::default(),
        };
        let text = only_names(&text.replace("\r\n", "\n"));
        let taken = take_codes_of_new(kind, &text).map_err(|detail| refuse(name, detail))?;
        out.codes = taken.1;
        let text = &taken.0[..];
        let taken = new_view_actions(text).map_err(|detail| refuse(name, detail))?;
        out.actions = taken.changes;
        let text = &taken.rest[..];
        let mut in_columns = false;
        let all = parts(text);
        let is_option = |part: &&Part| part.place == Some(Place::Option);
        let given: Vec<&Part> = all.iter().filter(is_option).collect();
        let options = options::parse(&given).map_err(|detail| refuse(name, detail))?;
        // What is not named is like in a new view of Designer.
        out.options = options;
        out.has_options = !given.is_empty();
        let fail_all = |detail: String| refuse(name, detail);
        let mut lines: Vec<&Part> = all.iter().collect();
        let styles = Styles::take(&mut lines).map_err(fail_all)?;
        let calendar = CalendarLines::take(&mut lines).map_err(fail_all)?;
        out.calendar = calendar.as_new(&styles).map_err(fail_all)?;
        // The lines of each column, and those about its look.
        let mut looks: Vec<(&Part, LookLines)> = Vec::new();
        for part in &all {
            let fail = |detail: &str| {
                let detail = format!("line {}: {detail}", part.number);
                Err(refuse(name, detail))
            };
            let line = part.line.trim_end();
            match part.place {
                Some(Place::Selection) if out.selection.is_none() => {
                    out.selection = Some(part.text.clone());
                    continue;
                }
                Some(Place::Column(n)) if n == out.columns.len() => {
                    let heading = line.split_once(':').map_or("", |l| l.1).trim();
                    out.columns.push(NewColumn {
                        heading: heading.to_owned(),
                        formula: part.text.clone(),
                        ..NewColumn::default()
                    });
                    looks.push((part, LookLines::default()));
                    continue;
                }
                Some(Place::Column(_)) => {
                    return fail("the columns have the numbers 1, 2, 3 and so on")
                }
                Some(Place::Hidden(n)) => {
                    let column = out.columns.get_mut(n);
                    match column.filter(|c| c.hidden_when.is_empty()) {
                        Some(column) => column.hidden_when.clone_from(&part.text),
                        None => return fail("there is no column to hide"),
                    }
                    continue;
                }
                Some(Place::Selection) => return fail("there are two selections"),
                Some(Place::Look(_)) => {
                    let look = looks.last_mut().map(|l| l.1.add(part));
                    match look {
                        Some(result) => result.map_err(fail_all)?,
                        None => return fail("there is no column with this look"),
                    }
                    continue;
                }
                Some(Place::Option | Place::Style | Place::Calendar) => continue,
                None => {}
            }
            let value = |start: &str| line.strip_prefix(start).map(|v| v.trim().to_owned());
            if line.is_empty() {
                continue;
            } else if line.starts_with("---- ") {
                in_columns = line == "---- columns ----";
                if !in_columns && ![options::HEADING, calendar::HEADING, HEADING].contains(&line) {
                    return fail(
                        "a new view can only have options, a calendar, styles, columns, actions, \
                         and formulas and scripts for its events, no other sections",
                    );
                }
            } else if let Some(hierarchy) = value(HIERARCHY).filter(|_| in_columns) {
                // Its place before there were options.
                if !["yes", "no"].contains(&&hierarchy[..]) {
                    return fail("this is either yes or no");
                }
                let options = out.options.iter_mut();
                for option in options.filter(|o| HIERARCHY.trim_end_matches(':') == o.0) {
                    option.1.clone_from(&hierarchy);
                }
            } else if let Some(title) = value("title:").filter(|_| !in_columns) {
                out.title = title;
            } else if let Some(alias) = value("alias:").filter(|_| !in_columns) {
                out.aliases.push(alias);
            } else if let Some(comment) = value("comment:").filter(|_| !in_columns) {
                out.comment = comment;
            } else if !in_columns && (line == "selection:" || line.starts_with("column ")) {
                return fail("this belongs below the line '---- columns ----'");
            } else {
                return fail("this is not understood");
            }
        }
        for (column, (part, look)) in out.columns.iter_mut().zip(&looks) {
            if Heading::parse(&column.heading).is_ok_and(|h| h.is_short) {
                let has_more = !column.formula.is_empty() || !column.hidden_when.is_empty();
                if has_more || *look != LookLines::default() {
                    return Err(fail_all(format!("line {}: {ONLY_ONE_LINE}", part.number)));
                }
                continue;
            }
            let fonts = styles.fonts_of(part, look).map_err(fail_all)?;
            [column.font, column.title_font] = fonts;
            look.complete(column);
        }
        if styles.has_names() {
            let names: Vec<_> = looks.iter().map(|(_, look)| look.fonts()).collect();
            out.styles = styles.stored(&names, &calendar);
        }
        Ok(out)
    }

    /// Has it columns that come from shared ones?
    pub(crate) fn needs_shared(&self) -> bool {
        needs_shared(self.columns.iter().map(|c| &c.heading[..]))
    }

    /// The views that a click on the title of a column opens, by their names.
    pub(crate) fn opened_views(&self) -> impl Iterator<Item = &str> {
        let opened = self.columns.iter().map(|c| &c.opens[..]);
        opened.filter(|name| !name.is_empty())
    }

    /// The options that are given or usual.
    pub(crate) fn options(&self) -> &[(String, String)] {
        &self.options
    }

    /// The items of the view, except for its name.
    pub(crate) fn items(
        &self,
        kind: DesignKind,
        shared: &[SharedAction],
        columns: &SharedColumns,
        locale: &Locale,
        created: Timedate,
    ) -> Result<Vec<OwnItem<'_>>> {
        let is_shared = kind == DesignKind::SharedColumn;
        // Neither of them has a selection.
        let is_folder = kind == DesignKind::Folder || is_shared;
        let fail = |detail: String| refuse(&self.title, detail);
        let compile = |place: &str, text: &str| {
            let formula = Formula::parse(text, locale);
            formula.map_err(|e| fail(format!("{place}: {e}")))
        };
        let selection = match &self.selection {
            Some(text) if is_folder && text.trim() != "SELECT @All" => {
                return Err(fail("a folder or shared column has no selection".into()));
            }
            // Notes writes it like this.
            _ if is_folder => "@All",
            Some(text) => text,
            None => "SELECT @All",
        };
        let selection = compile("selection", selection)?.compile(locale, created)?;

        let mut format = self.format(is_shared, columns, locale, created)?;
        let mut plain = plain_options();
        if is_shared {
            (plain.head, plain.view) = (HEAD_SHARED.to_vec(), ABOUT_SHARED.to_vec());
            plain.flags = "^Y".into();
        } else if is_folder {
            plain.flags = "F3Y".into();
        }
        if self.calendar.is_some() {
            if is_folder {
                return Err(fail("only views can be calendars, not folders".into()));
            }
            plain.set_calendar(true);
        }
        let new = match is_shared {
            true => &[][..],
            false => &self.options,
        };
        let mut options = options::changed(&plain, new, locale, created).map_err(fail)?;
        let calendar = self.calendar.as_ref();
        let calendar = calendar.map(|c| c.apply(None, &mut options, &mut format));
        let calendar = calendar.transpose().map_err(fail)?.flatten();
        let mut added = vec![b"$Conflict".to_vec()];
        if is_shared {
            added.push(b"$REF".to_vec());
        }
        let added = options::names(&plain, &options, added).map_err(fail)?;
        let put = format.put_options(&options);
        put.ok_or_else(|| fail("the options do not fit".into()))?;
        let empty = Combined {
            columns: Vec::new(),
            names: Vec::new(),
            names_last: false,
            selection: Vec::new(),
        };
        let formula = empty.write(&format, &selection[2..], &added)?;
        let uses_time = uses_time(&formula, &format)?;

        let actions = match &self.actions {
            Some(actions) => new_actions(&self.title, actions, shared, locale, created)?,
            None => vec![system_actions()],
        };
        let signed = ITEM_SUMMARY | ITEM_SIGN;
        let text = |name, value: &str| (name, TYPE_TEXT, signed, encode_lmbcs(value));
        let mut items = vec![
            text("$FormulaClass", "1"),
            text("$Index", &options.index),
            (
                "$Flags",
                TYPE_TEXT,
                ITEM_SUMMARY,
                encode_lmbcs(&options.flags),
            ),
            (FORMULA, TYPE_FORMULA, signed, formula),
            (VIEW_FORMAT, TYPE_FORMAT, signed, format.write()?),
            text("$Comment", &self.comment),
            // The version whose formats these are.
            (
                "$DesignerVersion",
                TYPE_TEXT,
                ITEM_SUMMARY,
                b"8.5.3".to_vec(),
            ),
        ];
        if !is_shared {
            let parts = actions.into_iter();
            items.extend(parts.map(|part| ("$V5ACTIONS", TYPE_RICH_TEXT, ITEM_SIGN, part)));
        }
        items.extend(self.codes.items(kind, locale, created).map_err(fail)?);
        if let Some(calendar) = calendar {
            items.push((calendar::ITEM, calendar::TYPE, signed, calendar));
        }
        for (name, flags, list) in [
            (FONTS, ITEM_SUMMARY, &format.faces),
            (STYLE_NAMES, 0, &self.styles),
        ] {
            if !list.is_empty() {
                items.push((name, TYPE_TEXT_LIST, flags, text_list(&self.title, list)?));
            }
        }
        if uses_time {
            items.push((USES_TIME, TYPE_TEXT, ITEM_SUMMARY, Vec::new()));
        }
        if let Some(totals) = format.totals() {
            items.push((TOTALS, TYPE_TEXT_LIST, signed, totals));
        }
        let sortings = format.sortings();
        let sortings = sortings.ok_or_else(|| fail("the columns cannot be sorted".into()))?;
        for (i, sorting) in sortings.into_iter().enumerate() {
            let name = SORTINGS.get(i);
            let name = name.ok_or_else(|| fail("too many columns can be sorted".into()))?;
            items.push((name, TYPE_SORTING, ITEM_SUMMARY, sorting));
        }
        if options.unique_keys {
            if let Some(first) = items.iter_mut().find(|i| i.0 == SORTING) {
                options::set_unique_keys(&mut first.3, true);
            }
        }
        for (name, on) in [
            ("$LogViewUpdates", options.logs_updates),
            ("$PublicAccess", options.public_access),
        ] {
            if on {
                items.push(text(name, "1"));
            }
        }
        if !options.frame.is_empty() {
            let frame = text_list(&self.title, &options.frame)?;
            items.push((options::FRAME, TYPE_TEXT_LIST, signed, frame));
        }
        Ok(items)
    }

    /// A shared column is alone in a view of its own, and nothing else is given there.
    fn check_shared(&self) -> std::result::Result<(), &'static str> {
        if self.columns.len() != 1 {
            return Err("a shared column is always a single one");
        }
        if self.needs_shared() {
            return Err("a shared column cannot come from another one");
        }
        if self.actions.is_some() || self.calendar.is_some() || self.has_options {
            return Err("a shared column has no options, calendar or actions");
        }
        Ok(())
    }

    /// `is_shared` if this is a shared column. `shared` are those that columns can come from.
    pub(super) fn format(
        &self,
        is_shared: bool,
        shared: &SharedColumns,
        locale: &Locale,
        created: Timedate,
    ) -> Result<Format> {
        if is_shared {
            self.check_shared().map_err(|e| refuse(&self.title, e))?;
        }
        let (head, about) = match is_shared {
            true => (HEAD_SHARED, ABOUT_SHARED),
            false => (HEAD_FLAT, ABOUT_VIEW),
        };
        let mut format = Format {
            head: head.to_vec(),
            columns: Vec::new(),
            rest: [&about[..], &MORE_ABOUT_VIEW].concat(),
            faces: Vec::new(),
        };
        let columns = self
            .columns
            .iter()
            .cloned()
            .map(|c| ColumnPlace::New(Box::new(c)));
        let columns: Vec<_> = columns.collect();
        let arranged = format.arrange(&columns, shared, locale, created);
        arranged.map_err(|e| refuse(&self.title, e))?;
        Ok(format)
    }
}

/// The options of a view that has nothing but the usual ones.
pub(super) fn plain_options() -> ViewOptions {
    ViewOptions {
        head: HEAD_FLAT.to_vec(),
        view: ABOUT_VIEW.to_vec(),
        more: MORE_ABOUT_VIEW[..usize::from(MORE_ABOUT_VIEW[0])].to_vec(),
        even_more: MORE_ABOUT_VIEW[usize::from(MORE_ABOUT_VIEW[0])..].to_vec(),
        index: String::new(),
        flags: "Y".into(),
        ..ViewOptions::default()
    }
}

/// The bar with the actions of [`SYSTEM_ACTIONS`].
fn system_actions() -> Vec<u8> {
    let mut out = ACTION_BAR.to_vec();
    let mut more = [0; MORE_ABOUT_BAR_SIZE];
    more[..2].copy_from_slice(&MORE_ABOUT_BAR.to_le_bytes());
    more[2] = MORE_ABOUT_BAR_SIZE as u8;
    // The colors of the bar, of its line and of the buttons; and the type of the border.
    for (at, value) in [(4, 1), (10, 1), (16, 1), (22, 5), (30, 0x1F), (40, 3)] {
        more[at] = value;
    }
    for at in [6, 24] {
        more[at..at + 3].fill(0xFF);
    }
    out.extend(more);
    for (id, (title, command)) in (1u16..).zip(SYSTEM_ACTIONS) {
        let len = title.len() as u16;
        out.extend(ACTION.to_le_bytes());
        // The title fills an even number of bytes; the command is behind it.
        let size = ACTION_HEADER as u16 + len.next_multiple_of(2) + 4;
        out.extend(size.to_le_bytes());
        out.extend(SYSTEM_ACTION);
        out.extend(len.to_le_bytes());
        out.extend([0; 6]);
        out.extend(title.as_bytes());
        out.resize(out.len().next_multiple_of(2), 0);
        out.extend(id.to_le_bytes());
        out.extend(command.to_le_bytes());
    }
    out
}

/// The names of the sortings. More of them would be more than Notes can use.
const SORTINGS: [&str; 33] = [
    SORTING,
    "$Collation1",
    "$Collation2",
    "$Collation3",
    "$Collation4",
    "$Collation5",
    "$Collation6",
    "$Collation7",
    "$Collation8",
    "$Collation9",
    "$Collation10",
    "$Collation11",
    "$Collation12",
    "$Collation13",
    "$Collation14",
    "$Collation15",
    "$Collation16",
    "$Collation17",
    "$Collation18",
    "$Collation19",
    "$Collation20",
    "$Collation21",
    "$Collation22",
    "$Collation23",
    "$Collation24",
    "$Collation25",
    "$Collation26",
    "$Collation27",
    "$Collation28",
    "$Collation29",
    "$Collation30",
    "$Collation31",
    "$Collation32",
];

#[cfg(test)]
mod tests {
    use super::super::COLUMN_2;
    use super::*;

    #[test]
    fn new_views_are_not_black() {
        let text =
            "---- columns ----\ncolumn 1: A \"A\" (width 10)\ncolumn 2: B \"B\" (width 10)\n";
        let time = Timedate {
            inner_0: 6_000_000,
            inner_1: 2_470_000,
        };
        let view = NewView::parse(DesignKind::View, "a", text).unwrap();
        let shared = SharedColumns::default();
        let rest = view
            .format(false, &shared, &Locale::us(), time)
            .unwrap()
            .rest;
        let more = &rest[ABOUT_VIEW.len() + 2 * COLUMN_2..];
        assert_eq!((rest[2], rest[26]), (1, 1));
        assert_eq!((&more[..2], &more[8..11]), (&[0x42, 0][..], &[0xFF; 3][..]));
    }

    #[test]
    fn documents_can_be_removed_from_new_folders() {
        let text = "---- columns ----\ncolumn 1: A \"A\" (width 10)\n";
        let time = Timedate {
            inner_0: 6_000_000,
            inner_1: 2_470_000,
        };
        let view = NewView::parse(DesignKind::View, "a", text).unwrap();
        let shared = SharedColumns::default();
        let items = view
            .items(DesignKind::Folder, &[], &shared, &Locale::us(), time)
            .unwrap();
        let actions = items.iter().find(|i| i.0 == "$V5ACTIONS").unwrap();
        assert_eq!((actions.1, actions.2), (TYPE_RICH_TEXT, ITEM_SIGN));

        // All records have the size that they say, and the commands are at their ends.
        let mut rest = &actions.3[..];
        let mut commands = Vec::new();
        while !rest.is_empty() {
            let size = match rest[1] {
                0xFF => usize::from(u16::from_le_bytes([rest[2], rest[3]])),
                size => usize::from(size),
            };
            let (record, next) = rest.split_at(size);
            if record[..2] == ACTION.to_le_bytes() {
                let end = [record[size - 2], record[size - 1]];
                commands.push(u16::from_le_bytes(end));
            }
            rest = next;
        }
        assert_eq!(commands, SYSTEM_ACTIONS.map(|a| a.1));
    }
}
