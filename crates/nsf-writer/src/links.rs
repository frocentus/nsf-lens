//! The lines of framesets and outlines, and what a frame or an entry opens.

use nsf_core::{encode_lmbcs, ElementLink, LINK_IDS, USER_DATABASES};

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
    let is_document = kind == "document";
    if is_document && (is_formula || universal_id(&name).is_none()) {
        return fail(
            "a document is given by its universal ID, as in 'document \
             \"0123456789ABCDEF0123456789ABCDEF\"'",
        );
    }
    let mut view = None;
    if let Some(after) = rest.strip_prefix("in view ").filter(|_| is_document) {
        let (id, after) = after.split_at(after.find(' ').unwrap_or(after.len()));
        let id = unquote(id)?;
        if universal_id(&id).is_none() {
            return fail("the view of a document is given by its universal ID");
        }
        view = Some(id);
        rest = after.trim();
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
        view,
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

/// The sections that have links.
const WITH_LINKS: [&str; 4] = ["frames", "entries", "hotspots", "embedded elements"];

/// Where a link by IDs begins and ends in this line, if it does not say in which database.
fn without_database(line: &str) -> Option<(usize, usize)> {
    let id = |at: usize| {
        let end = at + 32;
        let has_id = line
            .get(at..end)
            .is_some_and(|id| universal_id(id).is_some());
        (has_id && line[end..].starts_with('"')).then_some(end + 1)
    };
    ["document \"", "view \"", "folder \""]
        .iter()
        .find_map(|kind| {
            let places = line.match_indices(kind).map(|(at, _)| at);
            places
                .filter(|at| {
                    *at == 0 || line[..*at].ends_with(' ') && !line[..*at].ends_with(" in ")
                })
                .find_map(|at| {
                    let mut end = id(at + kind.len())?;
                    let view = " in view \"";
                    if line[end..].starts_with(view) {
                        end = id(end + view.len())?;
                    }
                    let has_database = [" in database ", " in the "]
                        .iter()
                        .any(|d| line[end..].starts_with(d));
                    (!has_database).then_some((at, end))
                })
        })
}

/// The text with the own database in all new links by IDs that have none: Notes does not look
/// for these IDs in the database of the link, but in the one that is open at the time.
pub(crate) fn with_own_database(
    text: &str,
    old: impl FnOnce() -> String,
    database: Option<&str>,
) -> String {
    let mut section = "";
    let mut places = Vec::new();
    let mut start = 0;
    for line in text.split_inclusive('\n') {
        let heading = line.trim_end().strip_prefix("---- ");
        if let Some(heading) = heading.and_then(|h| h.strip_suffix(" ----")) {
            section = heading;
        }
        // Below hotspots, there are texts of pop-ups and comments.
        let can_be_deeper = ["frames", "entries"].contains(&section);
        let is_line =
            WITH_LINKS.contains(&section) && (can_be_deeper || !line.starts_with([' ', '\t']));
        if let Some((at, end)) = without_database(line).filter(|_| is_line) {
            places.push((start + at, start + end));
        }
        start += line.len();
    }
    let (Some(database), false) = (database, places.is_empty()) else {
        return text.to_owned();
    };
    // Those that are there already stay as they are.
    let old = old();
    let old: Vec<&str> = { old.lines() }
        .filter_map(|l| without_database(l).map(|(at, end)| &l[at..end]))
        .collect();
    let mut out = text.to_owned();
    for (at, end) in places.into_iter().rev() {
        if !old.contains(&&text[at..end]) {
            out.insert_str(end, &format!(" in database {database}"));
        }
    }
    out
}

/// Is a link stored by IDs and not by a name?
fn has_ids(link: &ElementLink) -> bool {
    let is_id = !link.is_formula && universal_id(&link.name).is_some();
    link.kind == "database" || ["view", "folder", "document"].contains(&link.kind) && is_id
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
                return Err(match link.kind {
                    "document" => "the database of a document is given by its replica ID",
                    _ => {
                        "a view in a database that each user has is given by its name, not by its \
                         ID"
                    }
                }
                .into());
            }
            flags |= IDS;
            let own = universal_id(&link.name).unwrap_or_default();
            let view = link.view.as_deref().and_then(universal_id);
            let (view, document) = match link.kind {
                "document" => (view.unwrap_or_default(), own),
                _ => (own, [0; 16]),
            };
            data.extend([view, document].concat());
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

/// The IDs of what an icon leads to, which cannot have a name.
pub(crate) fn icon_ids(text: &str) -> Outcome<[u8; LINK_IDS]> {
    let link = parse_link(text)?.filter(has_ids).ok_or_else(|| {
        format!(
            "'{text}': a link icon leads to a document or a view by its universal ID, such as \
             'view \"0123456789ABCDEF0123456789ABCDEF\"', or to a database, such as 'database \
             85255F6B:005A8AFA'"
        )
    })?;
    let body = encode_link(&link, &[])?;
    let ids = body.len().checked_sub(LINK_IDS).map(|at| &body[at..]);
    let ids = ids.and_then(|ids| ids.try_into().ok());
    Ok(ids.ok_or("the IDs are missing")?)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_by_ids_get_their_own_database() {
        let (a, b) = ("0123456789ABCDEF".repeat(2), "FEDCBA9876543210".repeat(2));
        let own = "85255F6B:005A8AFA";
        let with = |text: &str, old: &str| with_own_database(text, || old.to_owned(), Some(own));
        let links = [
            format!("document \"{a}\""),
            format!("document \"{a}\" in view \"{b}\""),
            format!("view \"{a}\""),
            format!("folder \"{a}\""),
        ];
        for link in &links {
            let text = |link: &str| {
                format!("---- hotspots ----\nh1: link to {link}, with a border\n    frame: A\n")
            };
            let found = with(&text(link), "");
            assert_eq!(found, text(&format!("{link} in database {own}")));
            // Once is enough, and what is there already stays.
            assert_eq!(with(&found, ""), found);
            assert_eq!(
                with(&text(link), &text(link).replace("h1", "h2")),
                text(link)
            );
            assert_eq!(
                with_own_database(&text(link), String::new, None),
                text(link)
            );
        }
        let others = [
            format!("---- text ----\nview \"{a}\"\n"),
            format!("---- hotspots ----\nh1: pop-up on click\n    text: view \"{a}\"\n"),
            format!("---- entries ----\nentry 1 \"A view \"\"{a}\"\"\", view \"Orders\"\n"),
            format!("---- entries ----\nentry 1 \"A\", view \"{a}\" in the mail file\n"),
            "---- frames ----\nframe A, view \"Orders\"\n".to_owned(),
        ];
        for text in others {
            assert_eq!(with(&text, ""), text);
        }
    }
}
