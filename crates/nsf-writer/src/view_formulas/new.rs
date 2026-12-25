//! Views and folders that are made from their text.

use nsf_core::{encode_lmbcs, Formula, Locale, Result, Timedate, ITEM_SUMMARY};

use super::columns::{all_changes, Heading};
use super::{
    constant, field, parts, uses_time, Column, Combined, Format, Place, COLUMN_2, FLAGS_3, FORMULA,
    ITEM_SIGN, ROW_FUNCTIONS, SORTING, TOTALS, TYPE_SORTING, TYPE_TEXT, TYPE_TEXT_LIST, USES_TIME,
    VIEW_FORMAT,
};
use crate::design::OwnItem;
use crate::edit::{put_u16, refuse};

const TYPE_FORMULA: u16 = 0x0600;
const TYPE_FORMAT: u16 = 0x0005;
const TYPE_RICH_TEXT: u16 = 0x0001;

/// What Notes writes for a view with a white background and no other settings:
/// its start, a column, more about the view, more about a column, and even more
/// about the view. Without the background, the view would be black on black.
const HEAD_FLAT: [u8; 10] = [1, 0, 0, 0, 0, 0, 0x0A, 2, 0, 0];
const FLAT: u8 = 2;
const COLUMN: [u8; 32] = [
    0x56, 0x43, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x50, 0, 1, 0, 0, 0x0A, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2,
    2, 0, 0, 0,
];
const ABOUT_VIEW: [u8; 38] = [
    0x26, 0, 1, 0, 0, 0, 1, 1, 0, 9, 1, 0, 0, 0x0A, 1, 1, 0, 0x0A, 0, 0, 1, 0, 0xAD, 0x2B, 0, 0, 1,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
];
const ABOUT_COLUMN: [u8; 46] = [
    0x57, 0x43, 1, 0, 0, 0x0A, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 6, 0, 0, 0, 0,
    0, 0xFF, 0xFF, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
];
const MORE_ABOUT_VIEW: [u8; 74] = [
    0x42, 0, 0x10, 0, 0, 0, 1, 0, 0xFF, 0xFF, 0xFF, 0, 5, 0, 0xFF, 0xFF, 0xFF, 0, 1, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0xFF, 0xFF, 0xFF, 0, 1, 0, 0xFF, 0xFF, 0xFF, 0, 0, 0, 1, 0, 0, 0,
    0, 0, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 8, 0, 0, 0, 0, 0, 1, 0,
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
/// A formula hides the column.
const HAS_HIDE_FORMULA: usize = 0x0008;

/// A view or folder, as [`nsf_core::DesignSource::text`] shows it.
pub(crate) struct NewView {
    pub title: String,
    pub aliases: Vec<String>,
    comment: String,
    hierarchical: bool,
    selection: Option<String>,
    columns: Vec<NewColumn>,
}

struct NewColumn {
    heading: String,
    formula: String,
    hidden_when: String,
}

impl NewView {
    /// `name` is the title if the text has none.
    pub(crate) fn parse(name: &str, text: &str) -> Result<Self> {
        let mut out = Self {
            title: name.to_owned(),
            aliases: Vec::new(),
            comment: String::new(),
            hierarchical: false,
            selection: None,
            columns: Vec::new(),
        };
        let mut in_columns = false;
        for part in parts(text) {
            let fail = |detail: &str| {
                let detail = format!("line {}: {detail}", part.number);
                Err(refuse(name, detail))
            };
            let line = part.line.trim_end();
            match part.place {
                Some(Place::Selection) if out.selection.is_none() => {
                    out.selection = Some(part.text);
                    continue;
                }
                Some(Place::Column(n)) if n == out.columns.len() => {
                    let heading = line.split_once(':').map_or("", |l| l.1).trim();
                    out.columns.push(NewColumn {
                        heading: heading.to_owned(),
                        formula: part.text,
                        hidden_when: String::new(),
                    });
                    continue;
                }
                Some(Place::Column(_)) => {
                    return fail("the columns have the numbers 1, 2, 3 and so on")
                }
                Some(Place::Hidden(n)) => {
                    let column = out.columns.get_mut(n);
                    match column.filter(|c| c.hidden_when.is_empty()) {
                        Some(column) => column.hidden_when = part.text,
                        None => return fail("there is no column to hide"),
                    }
                    continue;
                }
                Some(Place::Selection) => return fail("there are two selections"),
                None => {}
            }
            let value = |start: &str| line.strip_prefix(start).map(|v| v.trim().to_owned());
            if line.is_empty() {
                continue;
            } else if line.starts_with("---- ") {
                in_columns = line == "---- columns ----";
                if !in_columns {
                    return fail("a new view can only have columns, no other sections");
                }
            } else if let Some(hierarchy) =
                value("responses in a hierarchy:").filter(|_| in_columns)
            {
                out.hierarchical = match &hierarchy[..] {
                    "yes" => true,
                    "no" => false,
                    _ => return fail("this is either yes or no"),
                };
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
        Ok(out)
    }

    /// The items of the view, except for its name.
    pub(crate) fn items(
        &self,
        is_folder: bool,
        locale: &Locale,
        created: Timedate,
    ) -> Result<Vec<OwnItem<'static>>> {
        let fail = |detail: String| refuse(&self.title, detail);
        let compile = |place: &str, text: &str| {
            let formula = Formula::parse(text, locale);
            formula.map_err(|e| fail(format!("{place}: {e}")))
        };
        let selection = match &self.selection {
            Some(text) if is_folder && text.trim() != "SELECT @All" => {
                return Err(fail("a folder has no selection".into()));
            }
            // Notes writes it like this.
            _ if is_folder => "@All",
            Some(text) => text,
            None => "SELECT @All",
        };
        let selection = compile("selection", selection)?.compile(locale, created)?;

        let mut format = self.format(locale, created)?;
        for (i, column) in self.columns.iter().enumerate() {
            if column.hidden_when.is_empty() {
                continue;
            }
            let place = format!("column {}, hidden when", i + 1);
            let formula = compile(&place, &column.hidden_when)?.compile(locale, created)?;
            let flags = ABOUT_VIEW.len() + COLUMN_2 * i + FLAGS_3;
            let present = format.flags_3(i).unwrap_or(0);
            put_u16(&mut format.rest, flags, present | HAS_HIDE_FORMULA, "")?;
            (format.put_hide_formula(i, &formula, true))
                .ok_or_else(|| fail(format!("{place}: does not fit")))?;
        }
        let mut added = vec![b"$Conflict".to_vec()];
        if self.hierarchical {
            added.push(b"$REF".to_vec());
        }
        let empty = Combined {
            columns: Vec::new(),
            names: Vec::new(),
            names_last: false,
            selection: Vec::new(),
        };
        let formula = empty.write(&format, &selection[2..], &added)?;
        let uses_time = uses_time(&formula, &format)?;

        let signed = ITEM_SUMMARY | ITEM_SIGN;
        let text = |name, value: &str| (name, TYPE_TEXT, signed, encode_lmbcs(value));
        let mut items = vec![
            text("$FormulaClass", "1"),
            ("$V5ACTIONS", TYPE_RICH_TEXT, ITEM_SIGN, system_actions()),
            text("$Index", ""),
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
        Ok(items)
    }

    fn format(&self, locale: &Locale, created: Timedate) -> Result<Format> {
        let mut head = HEAD_FLAT.to_vec();
        if self.hierarchical {
            head[6] &= !FLAT;
        }
        put_u16(&mut head, 2, self.columns.len(), "number of columns")?;
        let mut format = Format {
            head,
            columns: Vec::new(),
            rest: [
                &ABOUT_VIEW[..],
                &ABOUT_COLUMN.repeat(self.columns.len()),
                &MORE_ABOUT_VIEW,
            ]
            .concat(),
        };
        let mut headings = Vec::new();
        for (i, column) in self.columns.iter().enumerate() {
            let heading = Heading::parse(&column.heading);
            let heading =
                heading.map_err(|e| refuse(&self.title, format!("column {}: {e}", i + 1)))?;
            // All names are needed to find free ones.
            format.columns.push(Column {
                data: COLUMN.to_vec(),
                name: encode_lmbcs(heading.name),
                title: Vec::new(),
                formula: Vec::new(),
                constant: Vec::new(),
            });
            headings.push(heading);
        }
        for (i, (new, heading)) in self.columns.iter().zip(&headings).enumerate() {
            let place = format!("column {}", i + 1);
            let fail = |detail: String| refuse(&self.title, format!("{place}: {detail}"));
            if heading.shared.is_some() {
                return Err(fail("a new view cannot use a shared column".into()));
            }
            for change in all_changes(heading) {
                format.change(i, &change).map_err(fail)?;
            }
            if new.formula.is_empty() {
                if heading.name.is_empty() {
                    return Err(fail("needs the name of a field or a formula".into()));
                }
                continue;
            }
            let formula = Formula::parse(&new.formula, locale).map_err(|e| fail(e.to_string()))?;
            if let Some(function) = ROW_FUNCTIONS.iter().find(|f| formula.calls(f)) {
                return Err(fail(format!("@{function} is not supported")));
            }
            let free = format.new_name();
            let column = &mut format.columns[i];
            if heading.name.is_empty() {
                column.name = field(&formula).map_or(free, encode_lmbcs);
            }
            column.constant = constant(&formula)
                .filter(|_| column.can_be_constant())
                .unwrap_or_default();
            let name = nsf_core::decode_lmbcs(&column.name);
            let compiled = formula.compile_column(&name, locale, created);
            column.formula = compiled.map_err(|e| fail(e.to_string()))?;
        }
        Ok(format)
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
    use super::*;

    #[test]
    fn new_views_are_not_black() {
        let text =
            "---- columns ----\ncolumn 1: A \"A\" (width 10)\ncolumn 2: B \"B\" (width 10)\n";
        let time = Timedate {
            inner_0: 6_000_000,
            inner_1: 2_470_000,
        };
        let view = NewView::parse("a", text).unwrap();
        let rest = view.format(&Locale::us(), time).unwrap().rest;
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
        let view = NewView::parse("a", text).unwrap();
        let items = view.items(true, &Locale::us(), time).unwrap();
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
