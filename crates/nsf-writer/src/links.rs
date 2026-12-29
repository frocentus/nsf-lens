//! The lines of framesets and outlines, and what a frame or an entry opens.

use nsf_core::{encode_lmbcs, ElementLink};

use crate::edit::u16_of;

pub(crate) type Outcome<T> = std::result::Result<T, String>;

const HEADER: usize = 22;
/// Where the header has the length of the name.
const NAME_SIZE: usize = 8;
const KIND_ADDRESS: u16 = 1;
const KIND_IDS: u16 = 2;
const KIND_NAME: u16 = 3;
pub(crate) const KIND_ACTION: u16 = 5;
pub(crate) const CLASS_ACTION: u16 = 14;
const FORMULA: u32 = 1;
const IDS: u32 = 2;
/// The database is one that each user has.
const USER_DATABASE: u32 = 0x80;
const USER_DATABASES: [(&str, u32); 3] = [
    ("mail file", 0x0E00),
    ("address book", 0x0E01),
    ("subscriptions", 0x0E02),
];
/// The class of each kind of link. An image is one from the resources.
const CLASSES: [(&str, u16); 14] = [
    ("URL", 0),
    ("document", 1),
    ("view", 2),
    ("form", 3),
    ("navigator", 4),
    ("database", 5),
    ("frameset", 6),
    ("page", 7),
    ("image", 19),
    ("icon", 9),
    ("help about the database", 10),
    ("help on using the database", 11),
    ("folder", 20),
    // A formula calculates the kind.
    ("element", 0),
];
pub(crate) const FROM_FORMULA: &str = "from a formula";

/// Splits a line at its commas, except for those in quotation marks and parentheses.
pub(crate) fn split_line(line: &str) -> Outcome<Vec<&str>> {
    let (mut parts, mut start) = (Vec::new(), 0);
    let (mut is_quoted, mut depth) = (false, 0usize);
    for (at, c) in line.char_indices() {
        match c {
            '"' => is_quoted = !is_quoted,
            _ if is_quoted => {}
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                parts.push(line[start..at].trim());
                start = at + 1;
            }
            _ => {}
        }
    }
    if is_quoted {
        return Err("a quotation mark is missing; one inside of a name is written twice".into());
    }
    parts.push(line[start..].trim());
    Ok(parts)
}

/// The text in quotation marks.
pub(crate) fn unquote(text: &str) -> Outcome<String> {
    let inner = text.strip_prefix('"').and_then(|t| t.strip_suffix('"'));
    let inner = inner.filter(|t| !t.replace("\"\"", "").contains('"'));
    let inner = inner.ok_or_else(|| format!("'{text}' has to be in quotation marks"))?;
    if inner.contains('\u{FFFD}') {
        return Err(format!(
            "'{text}' has a character that the text cannot show"
        ));
    }
    Ok(inner.replace("\"\"", "\""))
}

/// The name of a frame, which only needs quotation marks if it has a comma or the like.
pub(crate) fn frame_name(text: &str) -> Outcome<String> {
    match text.contains('"') {
        true => unquote(text),
        false => unquote(&format!("\"{text}\"")),
    }
}

/// What a line opens, such as `view "All" in the mail file`, or `None` if this is
/// something else.
pub(crate) fn parse_link(text: &str) -> Outcome<Option<ElementLink>> {
    let is_kind = |kind: &str| {
        text.strip_prefix(kind)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
    };
    let Some((kind, _)) = CLASSES.into_iter().find(|c| is_kind(c.0)) else {
        return Ok(None);
    };
    let fail = |detail: &str| Err(format!("'{text}': {detail}"));
    let mut rest = text[kind.len()..].trim();
    let (mut name, mut is_formula) = (String::new(), false);
    if let Some(after) = rest.strip_prefix(FROM_FORMULA) {
        (is_formula, rest) = (true, after.trim());
    } else if rest.starts_with('"') {
        // The end is a quotation mark without a second one.
        let mut marks = rest[1..].match_indices('"').map(|m| m.0 + 1);
        let end = loop {
            let Some(at) = marks.next() else {
                return fail("a quotation mark is missing");
            };
            match rest[at + 1..].starts_with('"') {
                true => marks.next(),
                false => break at + 1,
            };
        };
        name = unquote(&rest[..end])?;
        rest = rest[end..].trim();
    }
    let database = match rest {
        "" => None,
        id if kind == "database" => Some(id),
        _ => {
            let place = rest.strip_prefix("in database ");
            let place = place.or_else(|| rest.strip_prefix("in the "));
            match place {
                Some(place) => Some(place.trim()),
                None => return fail("a name is in quotation marks, and 'in database' or 'in the mail file' can follow"),
            }
        }
    };
    if let Some(name) = database {
        let is_user = USER_DATABASES.iter().any(|d| d.0 == name) && kind != "database";
        if !is_user && replica_id(name).is_none() {
            return fail(
                "a database is given by its replica ID, as in 'in database 85255F6B:005A8AFA', or \
                 it is 'the mail file', 'the address book' or 'the subscriptions'",
            );
        }
    }
    let needs_name = !["database"].contains(&kind) && !kind.starts_with("help ");
    if needs_name && name.is_empty() && !is_formula && kind != "element" {
        return fail("the name is missing");
    }
    if kind == "element" && !is_formula {
        return fail("only 'element from a formula' is possible");
    }
    Ok(Some(ElementLink {
        kind,
        name,
        is_formula,
        database: database.map(str::to_owned),
    }))
}

/// Both parts of an ID such as `85255F6B:005A8AFA`, as they are stored.
fn replica_id(text: &str) -> Option<[u8; 8]> {
    let (high, low) = text.split_once(':')?;
    let part = |t: &str| {
        let is_hex = t.len() == 8 && t.bytes().all(|b| b.is_ascii_hexdigit());
        u32::from_str_radix(t, 16).ok().filter(|_| is_hex)
    };
    let [low, high] = [part(low)?, part(high)?].map(u32::to_le_bytes);
    [low, high].concat().try_into().ok()
}

/// A universal ID as it is stored.
fn universal_id(text: &str) -> Option<[u8; 16]> {
    if text.len() != 32 || !text.is_ascii() {
        return None;
    }
    let first = replica_id(&format!("{}:{}", &text[..8], &text[8..16]))?;
    let second = replica_id(&format!("{}:{}", &text[16..24], &text[24..]))?;
    [first, second].concat().try_into().ok()
}

/// Is a link stored by IDs and not by a name?
fn has_ids(link: &ElementLink) -> bool {
    let is_id = !link.is_formula && universal_id(&link.name).is_some();
    link.kind == "database" || ["view", "folder"].contains(&link.kind) && is_id
}

/// The number that says how a link is stored.
pub(crate) fn storage(link: &ElementLink) -> u16 {
    match link.kind {
        "URL" => KIND_ADDRESS,
        _ if has_ids(link) => KIND_IDS,
        _ => KIND_NAME,
    }
}

pub(crate) fn class(link: &ElementLink) -> u16 {
    let found = CLASSES.iter().find(|c| c.0 == link.kind);
    found.map_or(0, |c| c.1)
}

/// The body of the record with a link. `formulas` has the compiled ones for the name
/// and the kind, one behind the other.
pub(crate) fn encode_link(link: &ElementLink, formulas: &[u8]) -> Outcome<Vec<u8>> {
    if link.kind == "document" {
        return Err("a link to a document can only be made in Designer".into());
    }
    let storage = storage(link);
    let mut flags = 0;
    let mut data = Vec::new();
    let mut database = [0; 8];
    if let Some(name) = &link.database {
        match USER_DATABASES.iter().find(|d| d.0 == name) {
            Some((_, number)) => {
                flags |= USER_DATABASE;
                database[..4].copy_from_slice(&number.to_le_bytes());
            }
            None => database = replica_id(name).ok_or("the database is no replica ID")?,
        }
    }
    if storage != KIND_ADDRESS {
        data.extend(database);
    }
    let name = match storage {
        KIND_IDS => {
            if flags & USER_DATABASE != 0 {
                return Err(
                    "a view in a database that each user has is given by its name, not by its ID"
                        .into(),
                );
            }
            flags |= IDS;
            data.extend(universal_id(&link.name).unwrap_or_default());
            data.extend([0; 16]);
            Vec::new()
        }
        _ if link.is_formula => {
            flags |= FORMULA;
            formulas.to_vec()
        }
        KIND_ADDRESS => [encode_lmbcs(&link.name), vec![0]].concat(),
        _ => encode_lmbcs(&link.name),
    };
    body(flags, storage, class(link), &name, &data)
}

/// The body of the record with the formula of an entry that runs one.
pub(crate) fn encode_action(formula: &[u8]) -> Outcome<Vec<u8>> {
    body(FORMULA, KIND_ACTION, CLASS_ACTION, formula, &[])
}

fn body(flags: u32, storage: u16, class: u16, name: &[u8], front: &[u8]) -> Outcome<Vec<u8>> {
    let size = u16::try_from(name.len()).map_err(|_| "this is too long")?;
    let mut out = vec![0; HEADER];
    out[..4].copy_from_slice(&flags.to_le_bytes());
    out[4..6].copy_from_slice(&storage.to_le_bytes());
    out[6..8].copy_from_slice(&class.to_le_bytes());
    out[NAME_SIZE..NAME_SIZE + 2].copy_from_slice(&size.to_le_bytes());
    out.extend(front);
    out.extend(name);
    Ok(out)
}

/// Where a stored link has its name or formulas.
fn name_start(body: &[u8]) -> Option<usize> {
    let head = body.get(..HEADER)?;
    let id = if u16_of(head, 4) == usize::from(KIND_NAME) {
        8
    } else {
        0
    };
    // The server and the file of the database can be in front.
    let start = HEADER + u16_of(head, 10) + u16_of(head, 12) + id;
    (start + u16_of(head, NAME_SIZE) == body.len()).then_some(start)
}

/// Changes the flags for what a frame shows of its contents: no action bar, no header and
/// a simple appearance.
pub(crate) fn set_choices(body: &mut [u8], choices: [bool; 3]) {
    const CHOICES: u8 = 1;
    let [no_action_bar, no_header, simple] = choices;
    let bits = u8::from(no_action_bar) << 7 | u8::from(no_header) << 6 | u8::from(simple) << 4;
    if let Some([_, choices, _, high]) = body.get_mut(..4) {
        *high = *high & 0x2F | bits;
        // One more flag, which is not known, is among these.
        let has_some = *high & 0xF0 != 0;
        *choices = *choices & !CHOICES | u8::from(has_some);
    }
}

/// Gives a stored link other formulas, and leaves all else.
pub(crate) fn replace_formulas(body: &[u8], formulas: &[u8]) -> Option<Vec<u8>> {
    let start = name_start(body)?;
    let size = u16::try_from(formulas.len()).ok()?;
    let mut out = body[..start].to_vec();
    out[NAME_SIZE..NAME_SIZE + 2].copy_from_slice(&size.to_le_bytes());
    out.extend(formulas);
    Some(out)
}

/// The compiled formulas of a stored link for the name and the kind.
pub(crate) fn stored_formulas(body: &[u8]) -> [Vec<u8>; 2] {
    let formulas = name_start(body).map(|start| &body[start..]);
    let is_formula = body.first().is_some_and(|f| u32::from(*f) & FORMULA != 0);
    let Some(formulas) = formulas.filter(|f| is_formula && f.len() > 2) else {
        return [Vec::new(), Vec::new()];
    };
    // Each formula begins with its length.
    let first = u16_of(formulas, 0).clamp(2, formulas.len());
    let (name, kind) = formulas.split_at(first);
    [name.to_vec(), kind.to_vec()]
}

/// A section with a formula or something else below its heading.
#[derive(Debug, Clone)]
pub(crate) struct Section<'a> {
    pub heading: &'a str,
    /// The number of the line with the heading, from 1.
    pub at: usize,
    pub text: String,
}

/// The parts of the text of a frameset or outline.
pub(crate) struct Sections<'a> {
    /// Title, aliases and comment.
    pub head: Vec<&'a str>,
    /// The lines of the section that all of this is about, with their numbers.
    pub lines: Option<Vec<(usize, &'a str)>>,
    pub codes: Vec<Section<'a>>,
}

impl<'a> Sections<'a> {
    pub(crate) fn read(text: &'a str, name: &str) -> Outcome<Self> {
        let mut out = Self {
            head: Vec::new(),
            lines: None,
            codes: Vec::new(),
        };
        let mut is_inside = false;
        for (i, line) in text.lines().enumerate() {
            let line = line.trim_end();
            let heading = line.strip_prefix("---- ");
            if let Some(heading) = heading.and_then(|h| h.strip_suffix(" ----")) {
                is_inside = heading == name;
                if !is_inside {
                    out.codes.push(Section {
                        heading,
                        at: i + 1,
                        text: String::new(),
                    });
                } else if out.lines.replace(Vec::new()).is_some() {
                    return Err(format!(
                        "line {}: the section '{name}' is there twice",
                        i + 1
                    ));
                } else if !out.codes.is_empty() {
                    return Err(format!(
                        "line {}: the section '{name}' has to be in front of all formulas",
                        i + 1
                    ));
                }
                continue;
            }
            match (is_inside, out.codes.last_mut()) {
                (true, _) if !line.is_empty() => {
                    out.lines.get_or_insert_with(Vec::new).push((i + 1, line));
                }
                (false, Some(code)) => {
                    code.text += line;
                    code.text.push('\n');
                }
                (false, None) if !line.is_empty() => out.head.push(line),
                _ => {}
            }
        }
        Ok(out)
    }

    /// The lines of an edited text. Nothing else than them and the codes can be different.
    pub(crate) fn lines_after(&self, old: &Self, name: &str) -> Outcome<&[(usize, &'a str)]> {
        if self.head != old.head {
            return Err("the title, the aliases and the comment cannot be changed here".into());
        }
        match (&self.lines, &old.lines) {
            (None, Some(_)) => Err(format!("the line '---- {name} ----' is missing")),
            (None, None) => Ok(&[]),
            (Some(lines), _) => Ok(lines),
        }
    }
}

/// The text with single spaces, as in headings.
pub(crate) fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A place such as `frame "A, B"`, as it is in headings: without the quotation marks.
pub(crate) fn plain_place(place: &str) -> String {
    let quoted = place.split_once('"').and_then(|(start, rest)| {
        let name = unquote(&format!("\"{rest}")).ok()?;
        Some(format!("{} {name}", start.trim_end()))
    });
    one_line(&quoted.unwrap_or_else(|| place.to_owned()))
}

/// How far a line is to the right, and the rest of it.
pub(crate) fn level(line: &str) -> Outcome<(usize, &str)> {
    let rest = line.trim_start();
    let space = &line[..line.len() - rest.len()];
    let width: usize = space.chars().map(|c| if c == '\t' { 4 } else { 1 }).sum();
    match width % 4 {
        0 => Ok((width / 4, rest)),
        _ => Err("each level has 4 spaces in front of the line".into()),
    }
}

/// The head of a new element: title, aliases and comment.
#[derive(Debug, Clone, Default)]
pub(crate) struct NewHead {
    pub title: String,
    pub aliases: Vec<String>,
    pub comment: String,
}

impl NewHead {
    /// `name` is the title if the text has none.
    pub(crate) fn read(name: &str, lines: &[&str]) -> Outcome<Self> {
        let mut out = Self {
            title: name.to_owned(),
            ..Self::default()
        };
        for line in lines {
            let value = |start: &str| line.strip_prefix(start).map(|v| v.trim().to_owned());
            if let Some(title) = value("title:") {
                out.title = title;
            } else if let Some(alias) = value("alias:") {
                out.aliases.push(alias);
            } else if let Some(comment) = value("comment:") {
                out.comment = comment;
            } else {
                return Err(format!("the line '{line}' is not understood"));
            }
        }
        Ok(out)
    }
}

/// The place and the event in the heading of a formula.
pub(crate) fn formula_heading<'a>(
    heading: &'a str,
    events: &[&'static str],
) -> Option<(&'a str, &'static str)> {
    let place = heading.strip_suffix(" (formula)")?;
    events.iter().find_map(|event| {
        let place = place.strip_suffix(event)?.strip_suffix(", ")?;
        Some((place, *event))
    })
}

/// The text of a formula, which cannot be empty.
pub(crate) fn code_text(section: &Section<'_>) -> Outcome<String> {
    match section.text.trim_end() {
        "" => Err(format!(
            "line {}: {}: the code is missing",
            section.at, section.heading
        )),
        text => Ok(text.to_owned()),
    }
}
