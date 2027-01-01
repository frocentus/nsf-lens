//! Which documents and elements a replica gets from others: the dialog "Replication Options"
//! of Notes stores that in a note for each computer, with an entry for each server that it
//! replicates with.

use crate::agent_steps::{quoted, take_quoted};
use crate::database_properties::{line, text_line};
use crate::{Database, FieldKind, Formula, Locale, NoteClass};

/// Stands for every computer and every server.
const ANY: &str = "-";
const ANY_SHOWN: &str = "any";
/// The classes of notes that belong to an element of the dialog.
const ELEMENTS: [(&str, u16); 5] = [
    ("documents", 0x001),
    ("design", 0x5BE),
    ("agents", 0x200),
    ("access control list", 0x040),
    ("replication rules", RULES),
];
const RULES: u16 = 0x800;
/// The bits above do not belong to one. Notes sets or clears them without a meaning that is
/// known.
const KNOWN_CLASSES: u16 = 0xFFF;
const USUAL_CLASSES: u16 = KNOWN_CLASSES & !RULES;
const NO_ELEMENTS: &str = "none";
/// The formula of a rule that goes by views instead.
const BY_VIEW: &str = "SELECT BY_VIEW_NOT_SUPPORTED";
const MOST: usize = 255;

const COMPUTER: &str = "computer";
const SOURCE: &str = "from";
const FORMULA: &str = "formula";
const VIEWS: &str = "views";
const ELEMENT_LIST: &str = "elements";
const FIELDS: &str = "fields";
const OTHER: &str = "other settings";

/// What one computer gets from one server.
#[derive(Debug, Clone, PartialEq)]
pub struct ReplicationRule {
    /// The name of the computer that gets the documents.
    computer: String,
    /// The name of the server they come from.
    source: String,
    /// Classes of notes.
    classes: u16,
    /// Empty for all documents.
    formula: String,
    views: Vec<String>,
    fields: Vec<String>,
    /// Something that the text does not show.
    private_folder: String,
    form: String,
    /// The formula if it cannot be read.
    unknown: Option<Vec<u8>>,
}

impl Default for ReplicationRule {
    fn default() -> Self {
        Self {
            computer: ANY.to_owned(),
            source: ANY.to_owned(),
            classes: USUAL_CLASSES,
            formula: String::new(),
            views: Vec::new(),
            fields: Vec::new(),
            private_folder: String::new(),
            form: "0".to_owned(),
            unknown: None,
        }
    }
}

impl ReplicationRule {
    /// The name of the section with a rule.
    pub const HEADING: &'static str = "replication";
    /// The formula of a rule for all documents.
    pub const ALL: &'static str = "SELECT @All";

    /// All rules, those of a computer one after the other.
    pub(crate) fn read_all(db: &Database) -> Vec<Self> {
        let notes = db.enumerate_notes().map(|n| n.notes).unwrap_or_default();
        let class = |n: &crate::ResolvedNote| n.header.note_class.0 & 0x7FFF;
        let rules = notes.iter().filter(|n| {
            class(n) == NoteClass::REPLFORMULA && !n.in_trash && !n.header.is_likely_deletion_stub()
        });
        let mut out: Vec<Self> = rules.flat_map(|n| Self::read(db, n)).collect();
        // The rule for all computers comes first, whatever the order of the notes.
        out.sort_by_key(|r| r.computer != ANY);
        out
    }

    fn read(db: &Database, note: &crate::ResolvedNote) -> Vec<Self> {
        let Some(names) = db.cached_bdb() else {
            return Vec::new();
        };
        let items = db.note_items(note);
        let named = |name: &str| {
            let is_it = |i: &&crate::NoteItem| names.name(i.name_id) == Some(name);
            items.iter().filter(is_it).collect::<Vec<_>>()
        };
        let texts = |name: &str| match named(name)[..] {
            [item, ..] => match item.effective_kind(names.field_kind(item.name_id)) {
                FieldKind::TextList => item.as_text_list().unwrap_or_default(),
                _ => vec![item.as_text()],
            },
            [] => Vec::new(),
        };
        let Some(computer) = texts("$TITLE").into_iter().next() else {
            return Vec::new();
        };
        let [masks, views, folders, fields, forms] = [
            "$ReplClassMasks",
            "$ReplView",
            "$ReplPrivateFolder",
            "$ReplFields",
            "$ReplForm",
        ]
        .map(texts);
        let formulas = named("$ReplFormula");
        let entry = |(i, source): (usize, String)| {
            let at = |list: &Vec<String>| list.get(i).cloned().unwrap_or_default();
            let list = |list: &Vec<String>| {
                let list = at(list);
                let names = list.split(';').filter(|n| !n.is_empty());
                names.map(str::to_owned).collect::<Vec<_>>()
            };
            let formula = formulas.get(i).map_or(&[][..], |f| f.data());
            let read = Formula::from_compiled(formula);
            let mut out = Self {
                computer: computer.clone(),
                source,
                classes: at(&masks).parse().unwrap_or(0),
                views: list(&views),
                fields: list(&fields),
                private_folder: at(&folders),
                ..Self::default()
            };
            if let Some(form) = forms.get(i) {
                out.form.clone_from(form);
            }
            match read {
                Ok(formula) => out.formula = formula.selection_source(&Locale::us()),
                Err(_) => out.unknown = Some(formula.to_vec()),
            }
            if out.formula == Self::ALL || !out.views.is_empty() && out.formula == BY_VIEW {
                out.formula.clear();
            }
            out
        };
        let sources = texts("$ReplSrcServers").into_iter();
        sources.enumerate().map(entry).collect()
    }

    /// The name of the computer as the note has it.
    pub fn computer(&self) -> &str {
        &self.computer
    }

    /// The name of the server as the note has it.
    pub fn source(&self) -> &str {
        &self.source
    }

    pub fn views(&self) -> &[String] {
        &self.views
    }

    /// A rule without limits: another one that is given does not apply.
    pub fn without_limits(computer: &str) -> Self {
        Self {
            computer: computer.to_owned(),
            ..Self::default()
        }
    }

    /// The source of the formula to store, or an error if it cannot be read.
    pub fn stored_formula(&self) -> Result<&str, &[u8]> {
        match (&self.unknown, &self.formula[..]) {
            (Some(bytes), _) => Err(bytes),
            _ if !self.views.is_empty() => Ok(BY_VIEW),
            (_, "") => Ok(Self::ALL),
            (_, formula) => Ok(formula),
        }
    }

    /// The entries of this rule in the lists of the note, with the names of the lists.
    pub fn entries(&self) -> [(&'static str, String); 6] {
        let fields: String = self.fields.iter().map(|f| format!("{f};")).collect();
        [
            ("$ReplSrcServers", self.source.clone()),
            ("$ReplClassMasks", self.classes.to_string()),
            ("$ReplForm", self.form.clone()),
            ("$ReplView", self.views.join(";")),
            ("$ReplPrivateFolder", self.private_folder.clone()),
            ("$ReplFields", fields),
        ]
    }

    fn key(&self) -> (String, String) {
        (self.computer.to_lowercase(), self.source.to_lowercase())
    }

    fn is_for_any(&self) -> bool {
        self.computer == ANY || self.source == ANY
    }

    /// Whether only a part of the classes for the design is replicated.
    fn has_odd_classes(&self) -> bool {
        let odd = |e: &(&str, u16)| ![0, e.1].contains(&(self.classes & e.1));
        ELEMENTS.iter().any(odd)
    }

    fn has_other(&self) -> bool {
        let is_by_both = !self.views.is_empty() && !self.formula.is_empty();
        self.unknown.is_some()
            || !self.private_folder.is_empty()
            || self.form != "0"
            || self.has_odd_classes()
            || is_by_both
    }

    fn has_limits(&self) -> bool {
        self.classes & KNOWN_CLASSES != USUAL_CLASSES
            || !self.formula.is_empty()
            || !self.views.is_empty()
            || !self.fields.is_empty()
            || self.has_other()
    }

    /// Rules that do not change anything are left out. One without limits can be an
    /// exception from another one, though.
    pub(crate) fn shown(rules: &[Self]) -> Vec<&Self> {
        let is_limited = rules.iter().any(|r| r.is_for_any() && r.has_limits());
        let shown = rules.iter().filter(|r| is_limited || r.has_limits());
        shown.collect()
    }

    pub(crate) fn text(&self) -> String {
        let mut out = String::new();
        let mut add = |name: &str, value: &str| {
            if !value.is_empty() {
                out += &format!("{name}: {value}\n");
            }
        };
        let names = [(COMPUTER, &self.computer), (SOURCE, &self.source)];
        for (name, value) in names {
            match &value[..] {
                ANY => add(name, ANY_SHOWN),
                value => add(name, &text_line(value)),
            }
        }
        add(VIEWS, &quoted_list(&self.views));
        match self.formula.contains('\n') {
            false => add(FORMULA, &self.formula),
            true => {
                let lines = self.formula.lines().map(|l| format!("    {l}"));
                let lines: Vec<String> = lines.collect();
                add(FORMULA, &format!("\n{}", lines.join("\n")));
            }
        }
        if self.classes & KNOWN_CLASSES != USUAL_CLASSES {
            let is_there = |e: &&(&str, u16)| self.classes & e.1 != 0;
            let names = ELEMENTS.iter().filter(is_there).map(|e| e.0);
            let names = names.collect::<Vec<_>>().join(", ");
            add(
                ELEMENT_LIST,
                if names.is_empty() {
                    NO_ELEMENTS
                } else {
                    &names
                },
            );
        }
        add(FIELDS, &self.fields.join(", "));
        add(OTHER, if self.has_other() { "yes" } else { "" });
        out.replace(": \n", ":\n")
    }

    /// Reads the lines of a section, which have their numbers.
    fn parse(lines: &[(usize, &str)], old: &[Self]) -> Result<Self, String> {
        let text: String = lines.iter().map(|l| format!("{}\n", l.1)).collect();
        if let Some(same) = old.iter().find(|r| r.text() == text) {
            return Ok(same.clone());
        }
        let mut out = Self::default();
        let mut seen: Vec<&str> = Vec::new();
        let mut has_other = false;
        let mut elements = None;
        let mut rest = lines.iter().peekable();
        while let Some((number, text)) = rest.next() {
            let error = |e: String| format!("line {number}: {e}");
            if text.starts_with(' ') {
                return Err(error("this line belongs to none of the settings".into()));
            }
            let (name, value) = named(text).map_err(error)?;
            if seen.contains(&name) {
                return Err(error(format!("'{name}' is given twice")));
            }
            seen.push(name);
            let set = |e: String| format!("line {number}: {name}: {e}");
            match name {
                COMPUTER | SOURCE => {
                    let value = match value {
                        ANY_SHOWN => ANY.to_owned(),
                        "" => return Err(set("the name is missing".into())),
                        value => line(value, MOST).map_err(set)?,
                    };
                    match name {
                        COMPUTER => out.computer = value,
                        _ => out.source = value,
                    }
                }
                VIEWS => {
                    out.views = take_quoted_list(value).map_err(set)?;
                    if out.views.iter().any(|v| v.contains(';')) {
                        return Err(set("names with ';' are not possible here".into()));
                    }
                }
                FORMULA => {
                    let mut formula = vec![value];
                    while let Some((_, text)) = rest.next_if(|l| l.1.starts_with("    ")) {
                        formula.push(&text[4..]);
                    }
                    out.formula = formula.join("\n").trim().to_owned();
                    if out.formula.is_empty() {
                        return Err(set("the formula is missing".into()));
                    }
                    if out.formula == Self::ALL {
                        out.formula.clear();
                    }
                }
                ELEMENT_LIST => elements = Some(take_elements(value).map_err(set)?),
                FIELDS => {
                    let names = value.split(',').map(str::trim);
                    out.fields = names.map(str::to_owned).collect();
                    let is_name = |n: &String| {
                        !n.is_empty() && !n.contains(|c: char| c.is_whitespace() || c == ';')
                    };
                    if !out.fields.iter().all(is_name) {
                        return Err(set("these are names of fields, such as Form, Status".into()));
                    }
                    for name in &out.fields {
                        line(name, MOST).map_err(set)?;
                    }
                }
                OTHER if value == "yes" => has_other = true,
                OTHER => return Err(set("this is yes, or the line is missing".into())),
                _ => return Err(error(format!("there is no setting '{name}' for a rule"))),
            }
        }
        let first = lines.first().map_or(0, |l| l.0);
        let error = |e: &str| Err(format!("line {first}: {e}"));
        out.classes = elements.unwrap_or(USUAL_CLASSES);
        let same = old.iter().find(|r| r.key() == out.key());
        match same.filter(|_| has_other) {
            Some(old) if old.unknown.is_some() || old.has_odd_classes() => {
                return error("only Notes can change this rule, because of its other settings");
            }
            Some(old) => {
                out.private_folder.clone_from(&old.private_folder);
                out.form.clone_from(&old.form);
            }
            None if has_other => {
                return error("a rule can only keep 'other settings', not get them");
            }
            None => {}
        }
        if !out.views.is_empty() && !out.formula.is_empty() {
            return error("a rule has either views or a formula");
        }
        // The bits that nobody knows stay as well.
        if let Some(old) = same.filter(|o| o.text() == out.text()) {
            return Ok(old.clone());
        }
        Ok(out)
    }

    /// The rules in these sections. Those that the text does not show stay if they still do
    /// not change anything.
    pub(crate) fn parse_all(
        sections: &[Vec<(usize, &str)>],
        old: &[Self],
    ) -> Result<Vec<Self>, String> {
        let mut out: Vec<Self> = Vec::new();
        for lines in sections {
            let rule = Self::parse(lines, old)?;
            let first = lines.first().map_or(0, |l| l.0);
            if out.iter().any(|r| r.key() == rule.key()) {
                let what = "there is another rule for this computer and server";
                return Err(format!("line {first}: {what}"));
            }
            out.push(rule);
        }
        let is_same = {
            let shown = Self::shown(old);
            shown.len() == out.len() && shown.iter().all(|r| out.contains(r))
        };
        if is_same {
            return Ok(old.to_vec());
        }
        let is_limited = out.iter().any(|r| r.is_for_any() && r.has_limits());
        if !is_limited {
            // Without limits, those that stay have none.
            let is_new = |r: &&Self| !r.has_limits() && !out.iter().any(|o| o.key() == r.key());
            let kept: Vec<Self> = old.iter().filter(is_new).cloned().collect();
            out.extend(kept);
        }
        // Notes has a rule for all servers in each note, as the first one.
        let computers: Vec<String> = out.iter().map(|r| r.computer.clone()).collect();
        for computer in computers {
            let same = |r: &Self| r.computer.eq_ignore_ascii_case(&computer);
            if out.iter().any(|r| same(r) && r.source == ANY) {
                continue;
            }
            if is_limited {
                let name = if computer == ANY {
                    ANY_SHOWN
                } else {
                    &computer
                };
                return Err(format!(
                    "the rule for the computer '{name}' from any server is missing; with \
                     other rules, Notes needs to know what applies there"
                ));
            }
            out.push(Self::without_limits(&computer));
        }
        out.sort_by_key(|r| {
            (
                r.computer != ANY,
                r.computer.to_lowercase(),
                r.source != ANY,
            )
        });
        Ok(out)
    }
}

/// The name and the value of a line.
pub(crate) fn named(text: &str) -> Result<(&str, &str), String> {
    let (name, value) = text.split_once(':').ok_or("a ':' is missing")?;
    Ok((name, value.trim()))
}

pub(crate) fn quoted_list(names: &[String]) -> String {
    let names = names.iter().map(|n| quoted(&text_line(n)));
    names.collect::<Vec<_>>().join(", ")
}

/// Names between quotes, separated by commas.
pub(crate) fn take_quoted_list(text: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let mut rest = text;
    loop {
        let taken = take_quoted(rest).filter(|(name, _)| !name.is_empty());
        let (name, after) = taken.ok_or("these are names such as \"A\", \"B\"")?;
        out.push(line(&name, MOST)?);
        rest = match after.strip_prefix(',') {
            Some(rest) => rest.trim_start(),
            None if after.is_empty() => return Ok(out),
            None => return Err("a comma is missing between the names".into()),
        };
    }
}

fn take_elements(value: &str) -> Result<u16, String> {
    if value == NO_ELEMENTS {
        return Ok(0);
    }
    let mut out = 0;
    for name in value.split(',').map(str::trim) {
        let found = ELEMENTS.iter().find(|e| e.0 == name);
        let names = ELEMENTS.iter().map(|e| e.0).chain([NO_ELEMENTS]);
        out |= found.ok_or_else(|| crate::view_options::one_of(names))?.1;
    }
    Ok(out)
}
