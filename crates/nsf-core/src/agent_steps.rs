//! The search conditions and the simple actions of agents, from their records to text
//! and back. Buttons and actions of forms and views have the same simple actions.
//!
//! A step is one line, with more lines below it if they are indented. When a text is
//! read, a step that is still the same keeps its record.

use crate::reader::{u16_at, u32_at};
use crate::{decode_lmbcs, encode_lmbcs, walk_cd, Formula, Locale, Timedate};

type Outcome<T> = Result<T, String>;
/// Stands for no date in a condition.
const NO_DAY: Timedate = Timedate {
    inner_0: 0,
    inner_1: 0,
};
/// A line of a text and its number, which begins with 1.
pub type Line<'a> = (usize, &'a str);
/// Makes a formula from its source text.
pub type Compile<'a> = &'a dyn Fn(&str) -> Outcome<Vec<u8>>;

/// The record in front of the others, in both items.
const START: u16 = 0x81;
const ACTIONS_START: [u8; 2] = [0x81, 2];
const SEARCH_START: [u8; 6] = [0x81, 6, 0, 0, 0, 0];
const INDENT: &str = "    ";

// Search conditions.
const WORDS: u16 = 0xFF82;
const FIELD: u16 = 0xFF83;
const BY_FORM: u16 = 0xFF87;
const FOLDER: u16 = 0xFF88;
const FORMS: u16 = 0xFF89;

/// In front of the words of a condition: flags and ten lengths.
const WORDS_HEAD: usize = 44;
const MOST_WORDS: usize = 8;
const ALL_WORDS: u32 = 0x04;
const ANY_WORD: u32 = 0x08;
const PLAIN_TEXT: u32 = 0x20;

const FIELD_HEAD: usize = 44;
const FIELD_VALUE: u32 = 0;
const DATE_VALUE: u32 = 1;
const AUTHOR_VALUE: u32 = 2;
const TYPE_TEXT: u16 = 0x0500;
const TYPE_TEXT_LIST: u16 = 0x0501;
const TYPE_TIME: u16 = 0x0400;
const CREATED: &str = "_CreationDate";
const MODIFIED: &str = "_RevisionDate";
const AUTHOR: &str = "$UpdatedBy";
const CONTAINS: u16 = 7;
const CONTAINS_NOT: u16 = 12;
/// Comparisons with one date, with two of them, and with a number of days.
const ONE_DATE: [(&str, u16); 4] = [("on", 6), ("not on", 3), ("after", 1), ("before", 2)];
const TWO_DATES: [(&str, u16); 2] = [("between", 4), ("not between", 5)];
const SOME_DAYS: [(&str, u16); 4] = [
    ("in the last", 8),
    ("in the next", 9),
    ("before the last", 10),
    ("after the next", 11),
];

// Simple actions.
const MODIFY_FIELD: u16 = 0xFF82;
const REPLY: u16 = 0xFF83;
const FORMULA: u16 = 0xFF84;
const SCRIPT: u16 = 0xFF85;
const SEND_MAIL: u16 = 0xFF86;
const COPY_TO_DATABASE: u16 = 0xFF87;
const MODIFY_BY_FORM: u16 = 0xFF89;
const NEWSLETTER: u16 = 0xFF8F;
const JAVA: u16 = 0xFF93;
/// Those without details.
const PLAIN: [(&str, u8); 4] = [
    ("delete from database", 0x88),
    ("mark document read", 0x8A),
    ("mark document unread", 0x8B),
    ("send document", 0x91),
];
/// Those with a name.
const NAMED: [(&str, u16); 4] = [
    ("move to folder", 0xFF8C),
    ("copy to folder", 0xFF8D),
    ("remove from folder", 0xFF8E),
    ("run agent", 0xFF90),
];
const RUN_FORMULA: &str = "run formula";
const RESULTS: [(&str, u32); 3] = [
    ("run formula", 0),
    ("run formula, selects documents", 1),
    ("run formula, creates documents", 2),
];
const REPLACE: u32 = 1;
const APPEND: u32 = 2;

const REPLY_TO_ALL: u32 = 0x01;
const REPLY_WITH_DOCUMENT: u32 = 0x02;
const NOT_TO_AGENTS: u32 = 0x08;
const REPLY_ONCE: u32 = 0x10;

const WITH_DOCUMENT: u32 = 0x01;
const WITH_LINK: u32 = 0x02;
/// The lines of a mail whose values can be formulas, with their bits.
const MAIL_LINES: [(&str, u32); 4] = [("to", 0x08), ("cc", 0x10), ("bcc", 0x20), ("subject", 0x40)];
const SUMMARY: u32 = 0x01;
const GATHER: u32 = 0x02;

const BODY: &str = "body";
const YES: [(&str, bool); 2] = [("yes", true), ("no", false)];

/// The text between quotes; those inside of it are there twice.
pub(crate) fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('"', "\"\""))
}

/// Takes a text between quotes from the beginning, and returns the rest without the
/// space in front of it.
pub(crate) fn take_quoted(text: &str) -> Option<(String, &str)> {
    let inner = text.strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = inner.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        match c {
            '"' if matches!(chars.peek(), Some((_, '"'))) => {
                chars.next();
                out.push('"');
            }
            '"' => return Some((out, inner[at + 1..].trim_start())),
            c => out.push(c),
        }
    }
    None
}

/// Signature, all bytes and contents of a record.
type Record<'a> = (u16, &'a [u8], &'a [u8]);

/// The records without the first one, and whether all of the item was read.
fn records(data: &[u8]) -> (Vec<Record<'_>>, bool) {
    let walk = walk_cd(data);
    let is_whole = walk.unread == 0;
    let mut records = walk.records.into_iter();
    let is_start = records.next().is_some_and(|r| r.signature == START);
    let records = records.map(|r| (r.signature, r.bytes, r.body)).collect();
    (records, is_whole && is_start)
}

/// Whether these are simple actions, and not the only formula or script of an agent.
pub(crate) fn is_simple(actions: &[u8]) -> bool {
    let (records, _) = records(actions);
    let is_code = |kind: u16| matches!(kind, SCRIPT | JAVA);
    match &records[..] {
        [] => false,
        [(FORMULA, ..)] => false,
        records => !records.iter().any(|r| is_code(r.0)),
    }
}

/// The flags in front of the only formula of an agent.
pub(crate) fn formula_flags(actions: &[u8]) -> Option<u32> {
    match &records(actions).0[..] {
        [(FORMULA, _, body)] if body.len() >= 6 => Some(u32_at(body, 0)),
        _ => None,
    }
}

pub(crate) fn set_formula_flags(actions: &mut [u8], flags: u32) -> bool {
    let is_formula = formula_flags(actions).is_some() && actions.starts_with(&ACTIONS_START);
    if is_formula {
        let at = ACTIONS_START.len() + 4;
        actions[at..at + 4].copy_from_slice(&flags.to_le_bytes());
    }
    is_formula
}

/// What the text has for a record that this version does not know.
fn unknown(what: &str, kind: u16) -> String {
    format!("unknown {what} 0x{kind:04X}")
}

const REST: &str = "unknown data";

/// Each search condition as text.
pub(crate) fn conditions(query: &[u8]) -> Vec<String> {
    let (records, is_whole) = records(query);
    let text = |r: &Record<'_>| {
        let text = condition(r.0, r.2).filter(|t| !has_lost_text(t));
        text.unwrap_or_else(|| unknown("condition", r.0))
    };
    let mut out: Vec<String> = records.iter().map(text).collect();
    if !is_whole && !query.is_empty() {
        out.push(REST.to_owned());
    }
    out
}

/// Each simple action as text.
pub(crate) fn actions(data: &[u8]) -> Vec<String> {
    let (records, is_whole) = records(data);
    let text = |r: &Record<'_>| action(r.0, r.2).unwrap_or_else(|| unknown("action", r.0));
    let mut out: Vec<String> = records.iter().map(text).collect();
    if !is_whole {
        out.push(REST.to_owned());
    }
    out
}

/// What an action, a button and a hotspot have in front of their simple actions.
const CLICK_START: [u8; 2] = [0x10, 0];

/// The simple actions of an action, button or hotspot in the text form.
pub(crate) fn click_actions(data: &[u8]) -> Vec<String> {
    actions(data.get(CLICK_START.len()..).unwrap_or_default())
}

/// The data of an action, button or hotspot with these simple actions. `old` is what it has
/// now, or nothing if it is new. `compile` makes the formulas.
///
/// The numbers of lines in messages count from the first one of `text`.
pub fn with_simple_actions(
    old: &[u8],
    text: &str,
    compile: Compile<'_>,
) -> std::result::Result<Vec<u8>, String> {
    let (start, old) = match old.is_empty() {
        true => (&CLICK_START[..], old),
        false => old.split_at(CLICK_START.len().min(old.len())),
    };
    let is_known = old.is_empty() || old.starts_with(&ACTIONS_START);
    if start.len() != CLICK_START.len() || !is_known {
        return Err("is stored in an unknown way".into());
    }
    if text.trim().is_empty() {
        return Err("at least one simple action is needed".into());
    }
    let lines: Vec<Line<'_>> = text.lines().zip(1..).map(|(l, n)| (n, l)).collect();
    Ok([start, &with_actions(old, &lines, compile)?].concat())
}

/// Characters that a line of the text cannot have.
fn has_lost_text(text: &str) -> bool {
    text.contains(|c: char| c == '\u{FFFD}' || c.is_control() && c != '\n')
}

/// The bytes of a record, one after the other.
struct Bytes<'a>(&'a [u8]);

impl<'a> Bytes<'a> {
    fn take(&mut self, len: usize) -> Option<&'a [u8]> {
        let data = self.0.get(..len)?;
        self.0 = &self.0[len..];
        Some(data)
    }

    fn word(&mut self) -> Option<u16> {
        self.take(2).map(|b| u16_at(b, 0))
    }

    fn long(&mut self) -> Option<u32> {
        self.take(4).map(|b| u32_at(b, 0))
    }

    fn text(&mut self, len: u16) -> Option<String> {
        self.take(len.into()).map(decode_lmbcs)
    }

    /// Whether only zero bytes are left.
    fn is_empty(&self) -> bool {
        self.0.iter().all(|b| *b == 0)
    }
}

/// A text that ends with a zero byte.
fn without_end(text: &str) -> &str {
    text.trim_end_matches('\0')
}

/// The same for a text of a mail. Designer can have any byte after the last zero byte,
/// if this makes the length even.
fn mail_text(data: &[u8]) -> String {
    let data = match data {
        [text @ .., 0, _] => text,
        [text @ .., 0] => text,
        text => text,
    };
    without_end(&decode_lmbcs(data)).to_owned()
}

/// The text of a mail as Designer writes it.
fn encoded_body(text: &str) -> Outcome<Vec<u8>> {
    encoded(&text.replace('\n', "\r\n"))
}

fn list(names: &[String]) -> String {
    let names: Vec<String> = names.iter().map(|n| quoted(n)).collect();
    names.join(", ")
}

fn name_of<T: PartialEq>(list: &[(&'static str, T)], number: &T) -> Option<&'static str> {
    list.iter().find(|l| l.1 == *number).map(|l| l.0)
}

/// `None` if there is something in it that the text cannot show.
fn condition(kind: u16, body: &[u8]) -> Option<String> {
    let mut data = Bytes(body);
    let flags = data.long()?;
    let text = match (kind, flags) {
        (WORDS, PLAIN_TEXT) => {
            let len = data.long()?;
            data.take(WORDS_HEAD - 8)
                .filter(|b| b.iter().all(|b| *b == 0))?;
            let text = data.text(u16::try_from(len).ok()?)?;
            format!("text {}", quoted(&text))
        }
        (WORDS, ALL_WORDS | ANY_WORD) => {
            let mut sizes = Vec::new();
            for _ in 0..(WORDS_HEAD - 4) / 4 {
                sizes.push(u16::try_from(data.long()?).ok()?);
            }
            let used = sizes.iter().take_while(|s| **s != 0).count();
            if used == 0 || sizes[used..].iter().any(|s| *s != 0) {
                return None;
            }
            let words = sizes[..used].iter().map(|s| data.text(*s));
            let words = list(&words.collect::<Option<Vec<_>>>()?);
            match flags {
                ALL_WORDS => format!("all of the words {words}"),
                _ => format!("any of the words {words}"),
            }
        }
        (FIELD, _) => field_condition(flags, &mut data)?,
        (FOLDER, 0) => {
            let len = data.word()?;
            format!("folder {}", quoted(&data.text(len)?))
        }
        (FORMS, 0) => {
            let count = data.word()?;
            let sizes = (0..count)
                .map(|_| data.word())
                .collect::<Option<Vec<_>>>()?;
            let names = sizes.into_iter().map(|s| data.text(s));
            let names = names.collect::<Option<Vec<_>>>()?;
            if names.is_empty() {
                return None;
            }
            format!("form {}", list(&names))
        }
        (BY_FORM, 0) => form_fields("like form", &mut data)?,
        _ => return None,
    };
    data.is_empty().then_some(text)
}

fn field_condition(flags: u32, data: &mut Bytes<'_>) -> Option<String> {
    let (kind, operator) = (data.word()?, data.word()?);
    let mut day = || {
        Some(Timedate {
            inner_0: data.long()?,
            inner_1: data.long()?,
        })
    };
    let (first, second) = (day()?, day()?);
    let mut number = || Some(f64::from_le_bytes(data.take(8)?.try_into().ok()?));
    let (days, more) = (number()?, number()?);
    let (name, value) = (data.word()?, data.word()?);
    let (name, value) = (data.text(name)?, data.text(value)?);
    let has_dates = first != NO_DAY || second != NO_DAY;
    if more != 0.0 {
        return None;
    }
    if kind == TYPE_TEXT && matches!(operator, CONTAINS | CONTAINS_NOT) && !has_dates {
        let contains = match operator {
            CONTAINS => "contains",
            _ => "does not contain",
        };
        return match flags {
            _ if days != 0.0 => None,
            FIELD_VALUE => Some(format!(
                "field {} {contains} {}",
                quoted(&name),
                quoted(&value)
            )),
            AUTHOR_VALUE if name == AUTHOR => Some(format!("author {contains} {}", quoted(&value))),
            _ => None,
        };
    }
    let what = match (flags, without_end(&name)) {
        (DATE_VALUE, CREATED) => "created",
        (DATE_VALUE, MODIFIED) => "modified",
        _ => return None,
    };
    if kind != TYPE_TIME || !value.is_empty() {
        return None;
    }
    let date = |day: Timedate| day.is_date_only().then(|| day.iso8601()).flatten();
    if let Some(name) = name_of(&SOME_DAYS, &operator) {
        let is_count = days >= 1.0 && days.fract() == 0.0 && days <= 99_999.0;
        return (is_count && !has_dates).then(|| format!("{what} {name} {days} days"));
    }
    if days != 0.0 {
        return None;
    }
    if let Some(name) = name_of(&TWO_DATES, &operator) {
        return Some(format!(
            "{what} {name} {} and {}",
            date(first)?,
            date(second)?
        ));
    }
    let name = name_of(&ONE_DATE, &operator)?;
    (second == NO_DAY).then_some(())?;
    Some(format!("{what} {name} {}", date(first)?))
}

/// The name of a form, and lines with values for its fields.
fn form_fields(head: &str, data: &mut Bytes<'_>) -> Option<String> {
    let (count, name) = (data.word()?, data.word()?);
    let mut lines = String::new();
    for _ in 0..count {
        let size = usize::from(data.word()?);
        let mut field = Bytes(data.take(size.checked_sub(2)?)?);
        let (flags, name, value) = (field.word()?, field.word()?, field.word()?);
        let reserved = field.long()?;
        let name = field.text(name)?;
        let mut value = Bytes(field.take(value.into())?);
        if flags != 1 || reserved != 0 || !field.is_empty() {
            return None;
        }
        if value.word()? != TYPE_TEXT_LIST {
            return None;
        }
        let count = value.word()?;
        let sizes = (0..count)
            .map(|_| value.word())
            .collect::<Option<Vec<_>>>()?;
        let texts = sizes.into_iter().map(|s| value.text(s));
        let texts = list(&texts.collect::<Option<Vec<_>>>()?);
        lines += &format!("\n{INDENT}{}: {texts}", quoted(&name));
    }
    let name = data.text(name)?;
    let text = format!("{head} {}{lines}", quoted(&name));
    (!text.contains('\0')).then_some(text)
}

/// A simple action as text, or `None` if there is something in it that the text cannot
/// show.
pub(crate) fn action(kind: u16, body: &[u8]) -> Option<String> {
    let mut data = Bytes(body);
    if let Some(name) = PLAIN.iter().find(|p| u16::from(p.1) == kind) {
        return data.is_empty().then(|| name.0.to_owned());
    }
    let flags = data.long()?;
    if let (Some(name), 0) = (name_of(&NAMED, &kind), flags) {
        let len = data.word()?;
        data.word()?;
        let text = format!("{name} {}", quoted(&data.text(len)?));
        return Some(text).filter(|t| data.is_empty() && !has_lost_text(t));
    }
    let text = match kind {
        MODIFY_FIELD => {
            let (name, value) = (data.word()?, data.word()?);
            let (name, value) = (quoted(&data.text(name)?), data.text(value)?);
            let head = match flags {
                REPLACE => format!("set field {name} to"),
                APPEND => format!("append to field {name}"),
                _ => return None,
            };
            match value.contains(['\n', '\0']) {
                true => head + &block(&value, 1),
                false => format!("{head} {}", quoted(&value)),
            }
        }
        COPY_TO_DATABASE if flags == 0 => {
            let (server, file) = (data.word()?, data.word()?);
            let (server, file) = (data.text(server)?, data.text(file)?);
            match server.is_empty() {
                true => format!("copy to database {}", quoted(&file)),
                false => format!("copy to database {} on {}", quoted(&file), quoted(&server)),
            }
        }
        MODIFY_BY_FORM if flags == 0 => form_fields("modify fields by form", &mut data)?,
        FORMULA => {
            let len = data.word()?;
            let formula = data.take(len.into())?;
            name_of(&RESULTS, &flags)?.to_owned() + &block(&formula_text(formula)?, 1)
        }
        REPLY => reply(flags, &mut data)?,
        SEND_MAIL => {
            let choices = [
                ("include document", WITH_DOCUMENT),
                ("include link", WITH_LINK),
            ];
            let mut text = "send mail message".to_owned();
            mail(flags, WITH_DOCUMENT | WITH_LINK, &mut data, None, &mut text)?;
            for (name, _) in choices.iter().filter(|c| flags & c.1 != 0) {
                text += &format!("\n{INDENT}{name}: yes");
            }
            text
        }
        NEWSLETTER => {
            let gather = data.long()?;
            let view = u16::try_from(data.long()?).ok()?;
            let mut text = "send newsletter summary".to_owned();
            let view = mail(flags, SUMMARY | GATHER, &mut data, Some(view), &mut text)?;
            text += &match view.as_str() {
                "" => String::new(),
                view => format!("\n{INDENT}view: {}", quoted(view)),
            };
            if flags & SUMMARY != 0 {
                text += &format!("\n{INDENT}include summary: yes");
            }
            // Agents can have the number without the bit.
            match (flags & GATHER != 0, gather) {
                (true, 1..) => text += &format!("\n{INDENT}at least: {gather} documents"),
                (true, 0) => return None,
                (false, _) => {}
            }
            text
        }
        _ => return None,
    };
    (data.is_empty() && !has_lost_text(&text)).then_some(text)
}

/// Lines below another one. Designer ends lines with two characters, and the DXL import
/// of Notes can have a zero byte there.
fn block(text: &str, depth: usize) -> String {
    let text = text.replace("\r\n", "\n").replace('\0', "\n");
    let lines = text.split('\n').map(|line| match line.is_empty() {
        true => "\n".to_owned(),
        false => format!("\n{}{line}", INDENT.repeat(depth)),
    });
    lines.collect()
}

fn formula_text(formula: &[u8]) -> Option<String> {
    let formula = Formula::from_compiled(formula).ok()?;
    Some(formula.source(&Locale::us()))
}

fn reply(flags: u32, data: &mut Bytes<'_>) -> Option<String> {
    if flags & !(REPLY_TO_ALL | REPLY_WITH_DOCUMENT | NOT_TO_AGENTS | REPLY_ONCE) != 0 {
        return None;
    }
    let mut text = match flags & REPLY_TO_ALL {
        0 => "reply to sender",
        _ => "reply to all",
    }
    .to_owned();
    let len = data.word()?;
    let body = data.text(len)?;
    if !body.is_empty() {
        text += &format!("\n{INDENT}{BODY}:{}", block(&body, 2));
    }
    for (name, is_set) in [
        ("include document", flags & REPLY_WITH_DOCUMENT != 0),
        ("once per person", flags & REPLY_ONCE != 0),
        ("also to mail from agents", flags & NOT_TO_AGENTS == 0),
    ] {
        if is_set {
            text += &format!("\n{INDENT}{name}: yes");
        }
    }
    Some(text)
}

/// Adds the lines of a mail, and returns the name of the view of a newsletter.
fn mail(
    flags: u32,
    others: u32,
    data: &mut Bytes<'_>,
    view: Option<u16>,
    text: &mut String,
) -> Option<String> {
    let known = MAIL_LINES.iter().fold(others, |all, line| all | line.1);
    if flags & !known != 0 {
        return None;
    }
    let mut sizes = [0; MAIL_LINES.len() + 1];
    for size in &mut sizes {
        *size = data.word()?;
    }
    let view = data.text(view.unwrap_or(0))?;
    for ((name, bit), size) in MAIL_LINES.into_iter().zip(sizes) {
        if flags & bit != 0 {
            let formula = formula_text(data.take(size.into())?)?;
            *text += &format!("\n{INDENT}{name} formula:{}", block(&formula, 2));
            continue;
        }
        let value = mail_text(data.take(size.into())?);
        if value.contains(['\0', '\n']) {
            return None;
        }
        if !value.is_empty() {
            *text += &format!("\n{INDENT}{name}: {}", quoted(&value));
        }
    }
    let body = mail_text(data.take(sizes[MAIL_LINES.len()].into())?);
    if !body.is_empty() {
        *text += &format!("\n{INDENT}{BODY}:{}", block(&body, 2));
    }
    Some(view)
}

/// A step of the text: its first line, and those below it.
struct Step<'a> {
    number: usize,
    head: &'a str,
    lines: Vec<Line<'a>>,
}

fn steps<'a>(lines: &[Line<'a>]) -> Outcome<Vec<Step<'a>>> {
    let mut steps: Vec<Step<'a>> = Vec::new();
    for &(number, line) in lines {
        let is_inside = line.starts_with([' ', '\t']) || line.trim().is_empty();
        match steps.last_mut() {
            Some(step) if is_inside => step.lines.push((number, line)),
            None if line.trim().is_empty() => {}
            None if is_inside => {
                return Err(format!("line {number}: this line belongs to nothing"));
            }
            _ => steps.push(Step {
                number,
                head: line.trim_end(),
                lines: Vec::new(),
            }),
        }
    }
    for step in &mut steps {
        while step.lines.last().is_some_and(|l| l.1.trim().is_empty()) {
            step.lines.pop();
        }
    }
    Ok(steps)
}

impl Step<'_> {
    /// The same as [`condition`] and [`action`] make.
    fn text(&self) -> String {
        let mut text = self.head.to_owned();
        for (_, line) in &self.lines {
            text.push('\n');
            text += line;
        }
        without_spaces(&text)
    }

    fn fail<T>(&self, detail: &str) -> Outcome<T> {
        Err(format!("line {}: {detail}", self.number))
    }

    /// For steps with only one line.
    fn is_alone(&self) -> Outcome<()> {
        match self.lines.first() {
            Some((number, _)) => Err(format!("line {number}: nothing can be below this line")),
            None => Ok(()),
        }
    }

    /// The lines below the first one, without their indent.
    fn block(&self) -> Outcome<String> {
        match self.lines.is_empty() {
            true => self.fail("the lines below it are missing, indented by 4 spaces"),
            false => dedent(&self.lines, 1),
        }
    }

    /// The names with their values, and the lines below them.
    fn values(&self) -> Outcome<Vec<Value<'_>>> {
        let mut values: Vec<Value<'_>> = Vec::new();
        for &(number, line) in &self.lines {
            let inner = line.strip_prefix(INDENT).unwrap_or(line);
            let is_deeper = inner.starts_with([' ', '\t']);
            if let Some(value) = values.last_mut() {
                if is_deeper || line.trim().is_empty() {
                    value.lines.push((number, line));
                    continue;
                }
            }
            if !line.starts_with(INDENT) || is_deeper {
                return Err(format!(
                    "line {number}: this has to be indented by 4 spaces"
                ));
            }
            let (name, rest) = match take_quoted(inner) {
                Some((name, rest)) => (name, rest.strip_prefix(':')),
                None => match inner.split_once(':') {
                    Some((name, rest)) => (name.trim().to_owned(), Some(rest)),
                    None => (String::new(), None),
                },
            };
            let Some(rest) = rest else {
                return Err(format!("line {number}: a ':' is missing"));
            };
            if values.iter().any(|v| v.name == name) {
                return Err(format!("line {number}: '{name}' is given twice"));
            }
            values.push(Value {
                number,
                name,
                value: rest.trim(),
                lines: Vec::new(),
            });
        }
        for value in &mut values {
            while value.lines.last().is_some_and(|l| l.1.trim().is_empty()) {
                value.lines.pop();
            }
        }
        Ok(values)
    }
}

/// Without the spaces and empty lines at the end, which an editor can remove.
fn without_spaces(text: &str) -> String {
    let lines: Vec<&str> = text.trim_end().split('\n').map(str::trim_end).collect();
    lines.join("\n")
}

struct Value<'a> {
    number: usize,
    name: String,
    value: &'a str,
    lines: Vec<Line<'a>>,
}

impl Value<'_> {
    fn fail<T>(&self, detail: &str) -> Outcome<T> {
        Err(format!("line {}: {}: {detail}", self.number, self.name))
    }

    fn check_alone(&self) -> Outcome<()> {
        match self.lines.first() {
            Some((number, _)) => Err(format!("line {number}: nothing can be below this line")),
            None => Ok(()),
        }
    }

    fn is_yes(&self) -> Outcome<bool> {
        self.check_alone()?;
        match YES.iter().find(|y| y.0 == self.value) {
            Some(yes) => Ok(yes.1),
            None => self.fail(&format!("'{}' is neither yes nor no", self.value)),
        }
    }

    fn quoted(&self) -> Outcome<String> {
        self.check_alone()?;
        match take_quoted(self.value) {
            Some((text, "")) => Ok(text),
            _ => self.fail("the value has to be between quotes"),
        }
    }

    fn block(&self) -> Outcome<String> {
        if !self.value.is_empty() || self.lines.is_empty() {
            return self.fail("its text is in the lines below, indented by 8 spaces");
        }
        dedent(&self.lines, 2)
    }
}

fn dedent(lines: &[Line<'_>], depth: usize) -> Outcome<String> {
    let indent = INDENT.repeat(depth);
    let mut out = Vec::new();
    for (number, line) in lines {
        out.push(match line.strip_prefix(&indent) {
            Some(line) => line.trim_end(),
            None if line.trim().is_empty() => "",
            None => {
                let spaces = indent.len();
                return Err(format!(
                    "line {number}: this has to be indented by {spaces} spaces"
                ));
            }
        });
    }
    Ok(out.join("\n"))
}

/// The records for the steps. Those with the same text as before stay the same.
fn with_steps(
    old: &[u8],
    texts: Vec<String>,
    start: &[u8],
    lines: &[Line<'_>],
    encode: &dyn Fn(&Step<'_>) -> Outcome<Vec<u8>>,
) -> Outcome<Vec<u8>> {
    let steps = steps(lines)?;
    let texts: Vec<String> = texts.iter().map(|t| without_spaces(t)).collect();
    if steps.iter().map(Step::text).eq(texts.iter().cloned()) {
        return Ok(old.to_vec());
    }
    let (records, is_whole) = records(old);
    if !is_whole && !old.is_empty() {
        return Err("there is something in it that this version cannot write".into());
    }
    let mut kept: Vec<(String, &[u8])> =
        texts.into_iter().zip(records.iter().map(|r| r.1)).collect();
    let mut out = match old.is_empty() {
        true => start.to_vec(),
        false => walk_cd(old).records[0].bytes.to_vec(),
    };
    for step in &steps {
        let text = step.text();
        let record = match kept.iter().position(|k| k.0 == text) {
            Some(at) => kept.remove(at).1.to_vec(),
            None => encode(step)?,
        };
        out.extend(record);
        out.resize(out.len().next_multiple_of(2), 0);
    }
    if out.len() > 0xFF00 {
        return Err("this is too long".into());
    }
    Ok(out)
}

pub(crate) fn with_conditions(old: &[u8], lines: &[Line<'_>]) -> Outcome<Vec<u8>> {
    with_steps(
        old,
        conditions(old),
        &SEARCH_START,
        lines,
        &encode_condition,
    )
}

pub(crate) fn with_actions(
    old: &[u8],
    lines: &[Line<'_>],
    compile: Compile<'_>,
) -> Outcome<Vec<u8>> {
    let encode = |step: &Step<'_>| encode_action(step, compile);
    with_steps(old, actions(old), &ACTIONS_START, lines, &encode)
}

fn record(kind: u16, body: &[u8]) -> Outcome<Vec<u8>> {
    let size = u16::try_from(body.len() + 4).map_err(|_| "this is too long".to_owned())?;
    Ok([&kind.to_le_bytes()[..], &size.to_le_bytes(), body].concat())
}

fn encoded(text: &str) -> Outcome<Vec<u8>> {
    if text.contains('\u{FFFD}') {
        return Err("there is a character that the text cannot show".into());
    }
    Ok(encode_lmbcs(text))
}

fn size(data: &[u8]) -> Outcome<[u8; 2]> {
    let size = u16::try_from(data.len()).map_err(|_| "this is too long".to_owned())?;
    Ok(size.to_le_bytes())
}

/// All texts between quotes, with commas in between.
fn quoted_list(text: &str) -> Option<Vec<String>> {
    let mut out = Vec::new();
    let mut rest = text;
    loop {
        let (name, after) = take_quoted(rest)?;
        out.push(name);
        match after.strip_prefix(',') {
            Some(after) => rest = after.trim_start(),
            None => return after.is_empty().then_some(out),
        }
    }
}

const CONDITIONS: &str = "possible are 'folder \"A\"', 'form \"A\", \"B\"', 'field \"A\" contains \
    \"x\"', 'author contains \"x\"', 'all of the words \"x\", \"y\"', 'any of the words \"x\"', \
    'created …', 'modified …', 'like form \"A\"' and 'text \" OR \"'";

fn encode_condition(step: &Step<'_>) -> Outcome<Vec<u8>> {
    let head = step.head;
    let fails = |detail: String| format!("line {}: {detail}", step.number);
    let names = |rest: &str| {
        let names = quoted_list(rest).filter(|n| n.iter().all(|n| !n.is_empty()));
        names.ok_or_else(|| fails("the names or words have to be between quotes".into()))
    };
    let one = |rest: &str| match <[String; 1]>::try_from(names(rest)?) {
        Ok([name]) => encoded(&name).map_err(fails),
        Err(_) => step.fail("this has only one name"),
    };
    if let Some(rest) = head.strip_prefix("like form ") {
        return encode_form_fields(BY_FORM, rest, step);
    }
    step.is_alone()?;
    if let Some(rest) = head.strip_prefix("text ") {
        let text = one(rest)?;
        let mut body = PLAIN_TEXT.to_le_bytes().to_vec();
        body.extend((text.len() as u32).to_le_bytes());
        body.resize(WORDS_HEAD, 0);
        body.extend(text);
        return record(WORDS, &body).map_err(fails);
    }
    let words = [
        ("all of the words ", ALL_WORDS),
        ("any of the words ", ANY_WORD),
    ];
    for (start, flags) in words {
        let Some(rest) = head.strip_prefix(start) else {
            continue;
        };
        let words = names(rest)?;
        if words.len() > MOST_WORDS {
            return step.fail(&format!("there can be up to {MOST_WORDS} words"));
        }
        let words = words
            .iter()
            .map(|w| encoded(w))
            .collect::<Outcome<Vec<_>>>();
        let words = words.map_err(fails)?;
        let mut body = flags.to_le_bytes().to_vec();
        for word in &words {
            body.extend((word.len() as u32).to_le_bytes());
        }
        body.resize(WORDS_HEAD, 0);
        body.extend(words.concat());
        return record(WORDS, &body).map_err(fails);
    }
    if let Some(rest) = head.strip_prefix("folder ") {
        let name = one(rest)?;
        let size = size(&name).map_err(fails)?;
        return record(FOLDER, &[&[0; 4][..], &size, &name].concat()).map_err(fails);
    }
    if let Some(rest) = head.strip_prefix("form ") {
        let names = names(rest)?
            .iter()
            .map(|n| encoded(n))
            .collect::<Outcome<Vec<_>>>();
        let names = names.map_err(fails)?;
        let mut body = vec![0; 4];
        body.extend((names.len() as u16).to_le_bytes());
        for name in &names {
            body.extend(size(name).map_err(fails)?);
        }
        body.extend(names.concat());
        return record(FORMS, &body).map_err(fails);
    }
    if let Some(record) = encode_field_condition(head).map_err(fails)? {
        return Ok(record);
    }
    step.fail(&format!("'{head}' is no condition; {CONDITIONS}"))
}

fn encode_field_condition(head: &str) -> Outcome<Option<Vec<u8>>> {
    let text = |rest: &str, flags: u32, name: &str| -> Outcome<Vec<u8>> {
        let (operator, value) = match rest.strip_prefix("does not contain ") {
            Some(value) => (CONTAINS_NOT, value),
            None => match rest.strip_prefix("contains ") {
                Some(value) => (CONTAINS, value),
                None => return Err("'contains' or 'does not contain' is missing".into()),
            },
        };
        let value = match take_quoted(value) {
            Some((value, "")) if !value.is_empty() => encoded(&value)?,
            _ => return Err("the value has to be between quotes".into()),
        };
        let name = encoded(name)?;
        field_record(flags, TYPE_TEXT, operator, [NO_DAY; 2], 0.0, &name, &value)
    };
    if let Some(rest) = head.strip_prefix("field ") {
        let (name, rest) = match take_quoted(rest) {
            Some((name, rest)) if !name.is_empty() => (name, rest),
            _ => return Err("the name of the field has to be between quotes".into()),
        };
        return text(rest, FIELD_VALUE, &name).map(Some);
    }
    if let Some(rest) = head.strip_prefix("author ") {
        return text(rest, AUTHOR_VALUE, AUTHOR).map(Some);
    }
    for (what, name) in [("created ", CREATED), ("modified ", MODIFIED)] {
        let Some(rest) = head.strip_prefix(what) else {
            continue;
        };
        let after = |name: &str| rest.strip_prefix(name)?.strip_prefix(' ');
        let date = |text: &str| {
            let day = Timedate::from_iso8601(text.trim()).filter(Timedate::is_date_only);
            day.ok_or_else(|| format!("'{text}' is no date such as 2027-01-31"))
        };
        let mut found = None;
        for (words, operator) in SOME_DAYS {
            if let Some(count) = after(words) {
                let number = count.strip_suffix(" days").or(count.strip_suffix(" day"));
                let number = number.and_then(|n| n.trim().parse::<u32>().ok());
                let number = number.filter(|n| (1..=99_999).contains(n));
                let number =
                    number.ok_or_else(|| format!("'{count}' is no number such as '7 days'"))?;
                found = Some((operator, [NO_DAY; 2], f64::from(number)));
            }
        }
        for (words, operator) in TWO_DATES {
            if let Some(dates) = after(words) {
                let (first, second) = dates
                    .split_once(" and ")
                    .ok_or("there have to be two dates with 'and' in between")?;
                found = Some((operator, [date(first)?, date(second)?], 0.0));
            }
        }
        for (words, operator) in ONE_DATE {
            if let (Some(day), None) = (after(words), found) {
                found = Some((operator, [date(day)?, NO_DAY], 0.0));
            }
        }
        let Some((operator, days, count)) = found else {
            let names = ONE_DATE.iter().chain(&TWO_DATES).chain(&SOME_DAYS);
            let names: Vec<&str> = names.map(|n| n.0).collect();
            return Err(format!(
                "after '{}' follows one of: {}",
                what.trim(),
                names.join(", ")
            ));
        };
        let name = encoded(name)?;
        return field_record(DATE_VALUE, TYPE_TIME, operator, days, count, &name, &[]).map(Some);
    }
    Ok(None)
}

fn field_record(
    flags: u32,
    kind: u16,
    operator: u16,
    days: [Timedate; 2],
    count: f64,
    name: &[u8],
    value: &[u8],
) -> Outcome<Vec<u8>> {
    let mut body = flags.to_le_bytes().to_vec();
    body.extend(kind.to_le_bytes());
    body.extend(operator.to_le_bytes());
    for day in days {
        body.extend(day.inner_0.to_le_bytes());
        body.extend(day.inner_1.to_le_bytes());
    }
    body.extend(count.to_le_bytes());
    body.extend(0f64.to_le_bytes());
    body.extend(size(name)?);
    body.extend(size(value)?);
    debug_assert_eq!(body.len(), FIELD_HEAD);
    body.extend(name);
    body.extend(value);
    record(FIELD, &body)
}

fn encode_form_fields(kind: u16, name: &str, step: &Step<'_>) -> Outcome<Vec<u8>> {
    let fails = |detail: String| format!("line {}: {detail}", step.number);
    let name = match take_quoted(name) {
        Some((name, "")) if !name.is_empty() => encoded(&name).map_err(fails)?,
        _ => return step.fail("the name of the form has to be between quotes"),
    };
    let values = step.values()?;
    if values.is_empty() {
        return step.fail("the fields are missing, in lines such as '    \"Status\": \"open\"'");
    }
    let mut body = vec![0; 4];
    body.extend((values.len() as u16).to_le_bytes());
    body.extend(size(&name).map_err(fails)?);
    for value in &values {
        let fails = |detail: String| format!("line {}: {detail}", value.number);
        value.check_alone()?;
        let Some(texts) = quoted_list(value.value) else {
            return value.fail("the values have to be between quotes");
        };
        let texts = texts
            .iter()
            .map(|t| encoded(t))
            .collect::<Outcome<Vec<_>>>();
        let texts = texts.map_err(fails)?;
        let mut data = TYPE_TEXT_LIST.to_le_bytes().to_vec();
        data.extend((texts.len() as u16).to_le_bytes());
        for text in &texts {
            data.extend(size(text).map_err(fails)?);
        }
        data.extend(texts.concat());
        let field = encoded(&value.name).map_err(fails)?;
        let mut out = 1u16.to_le_bytes().to_vec();
        out.extend(size(&field).map_err(fails)?);
        out.extend(size(&data).map_err(fails)?);
        out.extend([0; 4]);
        out.extend(field);
        out.extend(data);
        out.resize(out.len().next_multiple_of(2), 0);
        let len = u16::try_from(out.len() + 2).map_err(|_| fails("this is too long".into()))?;
        body.extend(len.to_le_bytes());
        body.extend(out);
    }
    body.extend(name);
    record(kind, &body).map_err(fails)
}

const ACTIONS: &str = "possible are 'set field \"A\" to \"x\"', 'append to field \"A\" \"x\"', \
    'copy to database \"a.nsf\" on \"Server\"', 'move to folder \"A\"', 'copy to folder \"A\"', \
    'remove from folder \"A\"', 'run agent \"A\"', 'run formula', 'modify fields by form \"A\"', \
    'reply to sender', 'reply to all', 'send mail message', 'send newsletter summary', 'send \
    document', 'mark document read', 'mark document unread' and 'delete from database'";

fn encode_action(step: &Step<'_>, compile: Compile<'_>) -> Outcome<Vec<u8>> {
    let head = step.head;
    let fails = |detail: String| format!("line {}: {detail}", step.number);
    let name = |rest: &str| match take_quoted(rest) {
        Some((name, "")) if !name.is_empty() => encoded(&name).map_err(fails),
        _ => step.fail("the name has to be between quotes"),
    };
    if let Some((_, kind)) = PLAIN.iter().find(|p| p.0 == head) {
        step.is_alone()?;
        return Ok(vec![*kind, 6, 0, 0, 0, 0]);
    }
    for (start, kind) in NAMED {
        if let Some(rest) = head.strip_prefix(start).and_then(|r| r.strip_prefix(' ')) {
            step.is_alone()?;
            let name = name(rest)?;
            let size = size(&name).map_err(fails)?;
            return record(kind, &[&[0; 4][..], &size, &[0; 2], &name].concat()).map_err(fails);
        }
    }
    if let Some((_, flags)) = RESULTS.iter().find(|r| r.0 == head) {
        let formula = compile(&step.block()?).map_err(fails)?;
        let size = size(&formula).map_err(fails)?;
        return record(
            FORMULA,
            &[&flags.to_le_bytes()[..], &size, &formula].concat(),
        )
        .map_err(fails);
    }
    if head.starts_with(RUN_FORMULA) {
        let names = RESULTS.map(|r| format!("'{}'", r.0)).join(", ");
        return step.fail(&format!(
            "possible are {names}, with the formula in the lines below"
        ));
    }
    if let Some(rest) = head.strip_prefix("modify fields by form ") {
        return encode_form_fields(MODIFY_BY_FORM, rest, step);
    }
    if let Some(rest) = head.strip_prefix("copy to database ") {
        step.is_alone()?;
        let wrong = "the names have to be between quotes, as in 'copy to database \"a.nsf\" on \
            \"Server/Org\"'";
        let (file, rest) = match take_quoted(rest) {
            Some((file, rest)) if !file.is_empty() => (encoded(&file).map_err(fails)?, rest),
            _ => return step.fail(wrong),
        };
        let server = match (rest, rest.strip_prefix("on ")) {
            ("", _) => Vec::new(),
            (_, Some(server)) => name(server)?,
            _ => return step.fail(wrong),
        };
        let sizes = [size(&server).map_err(fails)?, size(&file).map_err(fails)?].concat();
        return record(
            COPY_TO_DATABASE,
            &[&[0; 4][..], &sizes, &server, &file].concat(),
        )
        .map_err(fails);
    }
    for (start, flags) in [("set field ", REPLACE), ("append to field ", APPEND)] {
        let Some(rest) = head.strip_prefix(start) else {
            continue;
        };
        let (field, rest) = match take_quoted(rest) {
            Some((field, rest)) if !field.is_empty() => (encoded(&field).map_err(fails)?, rest),
            _ => return step.fail("the name of the field has to be between quotes"),
        };
        let rest = match flags {
            REPLACE => match rest.strip_prefix("to") {
                Some(rest) => rest.trim_start(),
                None => return step.fail("'to' is missing, as in 'set field \"A\" to \"x\"'"),
            },
            _ => rest,
        };
        let value = match (rest, take_quoted(rest)) {
            ("", _) => step.block()?,
            (_, Some((value, ""))) => {
                step.is_alone()?;
                value
            }
            _ => return step.fail("the value has to be between quotes"),
        };
        // Lines end with 0A here. Notes writes nothing after a zero byte into the field.
        let value = encoded(&value).map_err(fails)?;
        let sizes = [size(&field).map_err(fails)?, size(&value).map_err(fails)?].concat();
        let body = [&flags.to_le_bytes()[..], &sizes, &field, &value].concat();
        return record(MODIFY_FIELD, &body).map_err(fails);
    }
    match head {
        "reply to sender" => encode_reply(step, 0),
        "reply to all" => encode_reply(step, REPLY_TO_ALL),
        "send mail message" => encode_mail(step, compile, false),
        "send newsletter summary" => encode_mail(step, compile, true),
        _ => step.fail(&format!("'{head}' is no simple action; {ACTIONS}")),
    }
}

fn encode_reply(step: &Step<'_>, flags: u32) -> Outcome<Vec<u8>> {
    let mut flags = flags | NOT_TO_AGENTS;
    let mut body = Vec::new();
    for value in step.values()? {
        let fails = |detail: String| format!("line {}: {detail}", value.number);
        match value.name.as_str() {
            BODY => body = encoded_body(&value.block()?).map_err(fails)?,
            "include document" if value.is_yes()? => flags |= REPLY_WITH_DOCUMENT,
            "once per person" if value.is_yes()? => flags |= REPLY_ONCE,
            "also to mail from agents" if value.is_yes()? => flags &= !NOT_TO_AGENTS,
            "include document" | "once per person" | "also to mail from agents" => {}
            _ => {
                return value.fail(
                    "possible are body, include document, once per person, also to mail from \
                     agents",
                )
            }
        }
    }
    let size = size(&body).map_err(|e| format!("line {}: {e}", step.number))?;
    record(REPLY, &[&flags.to_le_bytes()[..], &size, &body].concat())
}

fn encode_mail(step: &Step<'_>, compile: Compile<'_>, is_newsletter: bool) -> Outcome<Vec<u8>> {
    /// Ends with one or two zero bytes, so that the length is even.
    fn ended(mut data: Vec<u8>) -> Vec<u8> {
        if !data.is_empty() {
            data.push(0);
            data.resize(data.len().next_multiple_of(2), 0);
        }
        data
    }
    let (mut flags, mut gather, mut view) = (0, 0u32, Vec::new());
    let mut parts: [Vec<u8>; MAIL_LINES.len() + 1] = Default::default();
    let last = MAIL_LINES.len();
    let values = step.values()?;
    for value in &values {
        let fails = |detail: String| format!("line {}: {detail}", value.number);
        let name = value.name.as_str();
        if let Some(at) = MAIL_LINES.iter().position(|l| l.0 == name) {
            parts[at] = ended(encoded(&value.quoted()?).map_err(fails)?);
            continue;
        }
        let of_formula = name.strip_suffix(" formula");
        let of_formula = of_formula.and_then(|n| MAIL_LINES.iter().position(|l| l.0 == n));
        if let Some(at) = of_formula {
            if values.iter().any(|v| v.name == MAIL_LINES[at].0) {
                return value.fail("there is a text for it, too");
            }
            flags |= MAIL_LINES[at].1;
            parts[at] = compile(&value.block()?).map_err(fails)?;
            continue;
        }
        match (name, is_newsletter) {
            (BODY, _) => parts[last] = ended(encoded_body(&value.block()?).map_err(fails)?),
            ("include document", false) if value.is_yes()? => flags |= WITH_DOCUMENT,
            ("include link", false) if value.is_yes()? => flags |= WITH_LINK,
            ("include summary", true) if value.is_yes()? => flags |= SUMMARY,
            ("include document" | "include link", false) | ("include summary", true) => {}
            ("view", true) => view = encoded(&value.quoted()?).map_err(fails)?,
            ("at least", true) => {
                value.check_alone()?;
                let count = value.value.strip_suffix(" documents");
                let count = count.and_then(|c| c.trim().parse::<u32>().ok());
                match count.filter(|c| (1..=0xFFFF).contains(c)) {
                    Some(count) => (flags, gather) = (flags | GATHER, count),
                    None => return value.fail("this is a number, as in '5 documents'"),
                }
            }
            _ => {
                let more = match is_newsletter {
                    true => "view, include summary, at least",
                    false => "include document, include link",
                };
                return value.fail(&format!(
                    "possible are to, cc, bcc and subject, also with the word 'formula' as in \
                     'to formula:', body, {more}"
                ));
            }
        }
    }
    if parts[0].is_empty() {
        return step.fail("the line '    to: …' is missing");
    }
    let fails = |detail: String| format!("line {}: {detail}", step.number);
    let mut body = flags.to_le_bytes().to_vec();
    if is_newsletter {
        body.extend(gather.to_le_bytes());
        body.extend(size(&view).map_err(fails)?);
        body.extend([0; 2]);
    }
    for part in &parts {
        body.extend(size(part).map_err(fails)?);
    }
    body.extend(view);
    body.extend(parts.concat());
    let kind = if is_newsletter { NEWSLETTER } else { SEND_MAIL };
    record(kind, &body).map_err(fails)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Formula, Locale};

    /// Bytes from hexadecimal digits; a number between bars stands for so many zeros.
    fn bytes(text: &str) -> Vec<u8> {
        let mut out = Vec::new();
        for (i, part) in text.split('|').enumerate() {
            if i % 2 == 1 {
                out.resize(out.len() + part.parse::<usize>().unwrap(), 0);
                continue;
            }
            for pair in part.as_bytes().chunks(2) {
                let pair = std::str::from_utf8(pair).unwrap();
                out.push(u8::from_str_radix(pair, 16).unwrap());
            }
        }
        out
    }

    fn numbered(text: &str) -> Vec<Line<'_>> {
        text.lines().enumerate().map(|(i, l)| (i + 1, l)).collect()
    }

    fn compile(text: &str) -> Outcome<Vec<u8>> {
        let formula = Formula::parse(text, &Locale::us()).map_err(|e| e.to_string())?;
        // These formulas have no line numbers of their own.
        let day = Timedate::from_iso8601("2026-12-30T12:00:00Z").unwrap();
        formula
            .compile(&Locale::us(), day)
            .map_err(|e| e.to_string())
    }

    /// As the DXL import of Notes writes them.
    #[test]
    fn conditions_as_notes_has_them() {
        let all = [
            (
                r#"author contains "CN=Test/O=Demo""#,
                "83ff480002000000000507|33|0a000e0024557064617465644279434e3d546573742f4f3d44656d6f",
            ),
            (
                r#"field "Status" does not contain "offen""#,
                "83ff3b|6|050c|33|060005005374617475736f6666656e00",
            ),
            (
                r#"form "Memo", "Task""#,
                "89ff1600000000000200040004004d656d6f5461736b",
            ),
            (
                r#"all of the words "eins", "zwei""#,
                "82ff3800040000000400000004|35|65696e737a776569",
            ),
            (
                r#"any of the words "eins""#,
                "82ff34000800000004|39|65696e73",
            ),
            (
                r#"created on 2027-01-02"#,
                "83ff3d000100000000040600ffffffffe08e25|25|0d0000005f4372656174696f6e4461746500",
            ),
            (
                r#"modified after 2027-01-02"#,
                "83ff3d000100000000040100ffffffffe08e25|25|0d0000005f5265766973696f6e4461746500",
            ),
            (
                r#"created in the last 7 days"#,
                "83ff3d0001000000000408|23|1c4000000000000000000d0000005f4372656174696f6e4461746500",
            ),
            (
                r#"created between 2027-01-02 and 2027-02-02"#,
                "83ff3d000100000000040400ffffffffe08e2500ffffffffff8e25|17|0d0000005f4372656174696f6e4461746500",
            ),
            (
                r#"created before the last 7 days"#,
                "83ff3d000100000000040a|23|1c4000000000000000000d0000005f4372656174696f6e4461746500",
            ),
            (
                r#"created not between 2027-01-02 and 2027-02-02"#,
                "83ff3d000100000000040500ffffffffe08e2500ffffffffff8e25|17|0d0000005f4372656174696f6e4461746500",
            ),
            (
                r#"like form "Memo"
    "Subject": "neu""#,
                "87ff2c0000000000010004001c00010007000900000000005375626a6563740105010003006e65754d656d6f",
            ),
            (
                r#"folder "Alle"
text " OR "
form "Memo""#,
                "88ff0e00000000000400416c6c6582ff34002000000004|39|204f522089ff100000000000010004004d656d6f",
            ),
            (
                r#"all of the words "w", "wx", "wxx", "wxxx", "wxxxx", "wxxxxx", "wxxxxxx", "wxxxxxxx""#,
                "82ff5400040000000100000002000000030000000400000005000000060000000700000008|11|777778777878777878787778787878777878787878777878787878787778787878787878",
            ),
        ];
        for (text, data) in all {
            let data = [&SEARCH_START[..], &bytes(data)].concat();
            assert_eq!(conditions(&data).join("\n"), text);
            assert_eq!(
                with_conditions(&[], &numbered(text)).unwrap(),
                data,
                "{text}"
            );
        }
    }

    #[test]
    fn actions_as_notes_has_them() {
        let all = [
            (
                r#"copy to database "x.nsf" on "S/O""#,
                "87ff14000000000003000500532f4f782e6e7366",
            ),
            (
                r#"copy to folder "F""#,
                "8dff0d0000000000010000004600",
            ),
            (
                r#"delete from database"#,
                "880600000000",
            ),
            (
                r#"mark document unread"#,
                "8b0600000000",
            ),
            (
                r#"set field "Status" to "x""#,
                "82ff130001000000060001005374617475737800",
            ),
            (
                r#"append to field "Status" "x""#,
                "82ff130002000000060001005374617475737800",
            ),
            (
                r#"remove from folder "F""#,
                "8eff0d0000000000010000004600",
            ),
            (
                r#"run agent "trig-agentlist""#,
                "90ff1a00000000000e000000747269672d6167656e746c697374",
            ),
            (
                r#"send document"#,
                "910600000000",
            ),
            (
                r#"send mail message
    to: "An"
    cc: "Kopie"
    bcc: "Blind"
    subject: "Betreff"
    body:
        Inhalt
    include document: yes
    include link: yes"#,
                "86ff32000300000004000600060008000800416e00004b6f70696500426c696e64004265747265666600496e68616c740000",
            ),
            (
                r#"send mail message
    to formula:
        SendTo
    subject formula:
        "Re: "+Subject"#,
                "86ff4e00480000001200000000002a0000001200000010000500060053656e64546f03002a0000001c000100040052653a20050007005375626a656374002202030007000c000500093053304500",
            ),
            (
                r#"send newsletter summary
    to: "An"
    subject: "Betreff"
    body:
        Inhalt
    view: "Alle"
    include summary: yes
    at least: 5 documents"#,
                "8fff320003000000050000000400000004000000000008000800416c6c65416e00004265747265666600496e68616c740000",
            ),
            (
                r#"modify fields by form "Memo"
    "Subject": "neu"
    "Zahl": "5""#,
                "89ff440000000000020004001c00010007000900000000005375626a6563740105010003006e65751800010004000700000000005a61686c01050100010035004d656d6f",
            ),
            (
                r#"mark document read
move to folder "F""#,
                "8a06000000008cff0d0000000000010000004600",
            ),
            (
                r#"reply to all
    body:
        Danke"#,
                "83ff0f0009000000050044616e6b6500",
            ),
            (
                r#"reply to sender
    body:
        Danke
    once per person: yes"#,
                "83ff0f0018000000050044616e6b6500",
            ),
            (
                r#"send newsletter summary
    to: "An"
    at least: 3 documents"#,
                "8fff1e000200000003|7|04|9|416e0000",
            ),
            (
                r#"send newsletter summary
    to: "ABC"
    view: "All"
    include summary: yes"#,
                "8fff210001|7|0300000004|9|416c6c4142430000",
            ),
            (
                r#"set field "Stat" to
    a
    b"#,
                "82ff1300010000000400030053746174610a6200",
            ),
            (
                r#"modify fields by form "M"
    "A": "x", "yz"
    "D": "02.01.2027""#,
                "89ff430000000000020001001800010001000b000000000041010502000100020078797a1e000100010010000000000044010501000a0030322e30312e32303237004d00",
            ),
            (
                r#"mark document read
run formula
    SELECT @All"#,
                "8a060000000084ff1e000000000014001400000008006600030007000a000400094c3153",
            ),
        ];
        for (text, data) in all {
            let data = [&ACTIONS_START[..], &bytes(data)].concat();
            assert_eq!(actions(&data).join("\n"), text);
            let new = with_actions(&[], &numbered(text), &compile).unwrap();
            assert_eq!(new, data, "{text}");
        }
    }

    /// Designer ends lines with two characters and fills texts up with any byte.
    #[test]
    fn actions_as_designer_has_them() {
        let text = r#"reply to sender
    body:
        a

        b
    once per person: yes
send mail message
    to: "Team"
    subject: "abc"
    body:
        c
        d"#;
        let designer = bytes(
            "8102\
             83ff1000180000000600610d0a0d0a62\
             86ff220000000000060000000000040006005465616d00ff61626300630d0a640099",
        );
        assert_eq!(actions(&designer).join("\n"), text);
        let new = with_actions(&designer, &numbered(text), &compile);
        assert_eq!(new.unwrap(), designer);
        let new = with_actions(&[], &numbered(text), &compile).unwrap();
        let mut expected = designer;
        for at in [designer_byte(&expected, 0xFF), expected.len() - 1] {
            expected[at] = 0;
        }
        assert_eq!(new, expected);
    }

    /// Where the last one of these bytes is.
    fn designer_byte(data: &[u8], byte: u8) -> usize {
        data.iter().rposition(|b| *b == byte).unwrap()
    }

    /// Records that are not understood stay as they are, and cannot be changed.
    #[test]
    fn unknown_steps_stay() {
        let unknown = [0x42, 0xFF, 6, 0, 1, 2];
        let known = [0x8A, 6, 0, 0, 0, 0];
        let old = [&ACTIONS_START[..], &unknown, &known].concat();
        let text = actions(&old).join("\n");
        assert_eq!(text, "unknown action 0xFF42\nmark document read");
        let new = with_actions(&old, &numbered(&text), &compile);
        assert_eq!(new.unwrap(), old);
        let swapped = "mark document read\nunknown action 0xFF42";
        let new = with_actions(&old, &numbered(swapped), &compile);
        assert_eq!(
            new.unwrap(),
            [&ACTIONS_START[..], &known, &unknown].concat()
        );
        let error = with_actions(&old, &numbered("unknown action 0xFF43"), &compile);
        assert!(error.unwrap_err().starts_with("line 1: "));
    }

    #[test]
    fn wrong_steps() {
        for text in [
            "fold \"A\"",
            "folder A",
            "folder \"A\" x",
            "form",
            "created on 2027-02-30",
            "created between 2027-01-02",
            "created in the last days",
            "all of the words \"1\", \"2\", \"3\", \"4\", \"5\", \"6\", \"7\", \"8\", \"9\", \"10\", \"11\"",
            "folder \"A\"\n    x: y",
        ] {
            let error = with_conditions(&[], &numbered(text));
            assert!(error.is_err(), "{text}");
        }
        for text in [
            "delete",
            "set field \"A\"",
            "send mail message",
            "send mail message\n    to: An",
            "send mail message\n    to: \"A\"\n    color: \"red\"",
            "send mail message\n    to formula:\n        @Nothing(",
            "reply to sender\n    once per person: maybe",
            "modify fields by form \"A\"\n    \"B\"",
            "run formula",
        ] {
            let error = with_actions(&[], &numbered(text), &compile);
            assert!(error.is_err(), "{text}");
        }
    }

    #[test]
    fn damaged_records_do_not_panic() {
        for kind in [
            0x82, 0x83, 0x84, 0x86, 0x87, 0x88, 0x89, 0x8C, 0x8D, 0x8F, 0x90, 0x93,
        ] {
            for len in 0..90u8 {
                for fill in [0, 1, 3, 0xFF] {
                    let mut data = vec![0x81, 2, kind, 0xFF, len.saturating_add(4), 0];
                    data.resize(data.len() + usize::from(len), fill);
                    actions(&data);
                    formula_flags(&data);
                    conditions(&data);
                    conditions(&[&[0x81, 6, 0, 0, 0, 0], &data[2..]].concat());
                }
            }
        }
    }
}
