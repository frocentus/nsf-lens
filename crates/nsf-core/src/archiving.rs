//! What Notes archives: the dialog "Archive Settings". The settings are in a profile document
//! of the database, and each set of criteria is in another one.

use crate::agent_steps::{quoted, take_quoted};
use crate::database_properties::{line, text_line};
use crate::profile::profile_key;
use crate::replication::{named, quoted_list, take_quoted_list};
use crate::view_options::{is_yes, one_of, yes_or_no};
use crate::{Database, FieldKind, ResolvedNote, Timedate};

const DAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];
const UNITS: [&str; 3] = ["days", "months", "years"];
/// How old documents are, with the number in the profile document.
const AGES: [(&str, &str); 3] = [
    ("not modified for", "2"),
    ("expired for", "3"),
    ("older than", "5"),
];
const BY_HAND: (&str, &str) = ("selected by hand", "4");
/// What is left of an archived document: `HowToClean` and `PruneNoteOpts`.
const KEPT: [(&str, &str, &str); 3] = [
    ("nothing", "1", "0"),
    ("summary", "2", "1"),
    ("summary and 40 KB", "2", "2"),
];
const NOWHERE: &str = "nothing";
const MOST: usize = 255;
const TICKS_PER_MINUTE: u32 = 6000;
/// The list of the criteria in the profile document with the settings.
const LIST: &str = "ArchivePrivatePolicyList";

/// Settings for all criteria.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ArchiveSettings {
    /// Minutes of the day, and the days of the week from 0 for Sunday.
    schedule: Option<(u32, Vec<usize>)>,
    /// Documents are also deleted if there are responses that stay.
    ignores_responses: bool,
    log: Option<String>,
    links_in_log: bool,
    /// Something that the text does not show, such as archiving on a server.
    has_other: bool,
    pub criteria: Vec<ArchiveCriteria>,
}

/// Which documents are archived, and where to.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ArchiveCriteria {
    name: String,
    is_enabled: bool,
    documents: String,
    /// Empty for all.
    views: Vec<String>,
    /// Empty for the file that Notes chooses. `None` if documents are only deleted.
    archive: Option<String>,
    /// The number in [`KEPT`].
    kept: usize,
    has_other: bool,
}

/// A field of a profile document.
#[derive(Debug, Clone, PartialEq)]
pub enum ArchiveField {
    Text(String),
    List(Vec<String>),
    Time(Timedate),
}

impl ArchiveSettings {
    pub const HEADING: &'static str = "archiving";
    /// The name of the profile document with the settings.
    pub const PROFILE: &'static str = "archive profile";

    pub(crate) fn read(db: &Database) -> Option<Self> {
        let note = db.profiles().get(&profile_key(Self::PROFILE, ""))?;
        let fields = Fields::of(db, note)?;
        let text = |name: &str| fields.text(name);
        let time = (fields.items.iter()).find(|i| i.0.eq_ignore_ascii_case("Schedule"));
        let time = time.and_then(|i| i.3.filter(|t| t.is_time_only()));
        let days = fields.texts("WeekDays").into_iter();
        let days = days.filter_map(|d| d.parse::<usize>().ok()?.checked_sub(1));
        let days: Vec<usize> = days.filter(|d| *d < DAYS.len()).collect();
        let is_scheduled = text("ScheduleArchiveEnabled") == "1";
        let schedule = time.map(|t| (t.inner_0 / TICKS_PER_MINUTE, days));
        let schedule = schedule.filter(|s| !s.1.is_empty());
        let servers = ["ArchiveServer", "ArchivingServer", "ArchSrcServer"];
        let criteria = fields.texts(LIST).into_iter();
        let criteria = criteria.filter(|name| !name.is_empty());
        Some(Self {
            has_other: text("ArchiveOnClientOrServer") != "1"
                || is_scheduled && schedule.is_none()
                || servers.iter().any(|s| !text(s).is_empty()),
            schedule: schedule.filter(|_| is_scheduled),
            ignores_responses: text("NoDelPar") == "0",
            log: (text("EnblArcLog") == "1").then(|| text("ArchiveLogDBPath")),
            links_in_log: text("IncLnks") == "1",
            criteria: criteria.map(|n| ArchiveCriteria::read(db, n)).collect(),
        })
    }

    pub(crate) fn text(&self) -> String {
        let mut out = String::new();
        if let Some((minutes, days)) = &self.schedule {
            let days: Vec<&str> = days.iter().map(|d| DAYS[*d]).collect();
            let (hour, minute) = (minutes / 60, minutes % 60);
            out += &format!("schedule: {hour:02}:{minute:02} on {}\n", days.join(", "));
        }
        if self.ignores_responses {
            out += "delete documents with responses: yes\n";
        }
        if let Some(log) = &self.log {
            out += &format!("log: {}\n", quoted(&text_line(log)));
        }
        if self.links_in_log {
            out += "links in log: yes\n";
        }
        if self.has_other {
            out += "other settings: yes\n";
        }
        out
    }

    fn parse(lines: &[(usize, &str)], old: Option<&Self>) -> Result<Self, String> {
        let mut out = Self::default();
        read_lines(lines, |name, value| {
            match name {
                "schedule" => out.schedule = Some(take_schedule(value)?),
                "delete documents with responses" => out.ignores_responses = is_yes(value)?,
                "log" => out.log = Some(take_file(value)?),
                "links in log" => out.links_in_log = is_yes(value)?,
                "other settings" => {
                    out.has_other = is_yes(value)?;
                    if out.has_other && !old.is_some_and(|o| o.has_other) {
                        return Err("these can only be kept".into());
                    }
                }
                _ => return Err("there is no setting with this name".into()),
            }
            Ok(())
        })?;
        Ok(out)
    }

    /// The settings in these sections, or `None` if there is no section for archiving.
    pub(crate) fn parse_all(
        settings: Option<&[(usize, &str)]>,
        criteria: &[Vec<(usize, &str)>],
        old: Option<&Self>,
    ) -> Result<Option<Self>, String> {
        if settings.is_none() && criteria.is_empty() {
            return Ok(None);
        }
        let mut out = Self::parse(settings.unwrap_or_default(), old)?;
        for lines in criteria {
            let new = ArchiveCriteria::parse(lines, old)?;
            let first = lines.first().map_or(0, |l| l.0);
            if new.name.is_empty() {
                return Err(format!("line {first}: the name of the criteria is missing"));
            }
            if out.criteria.iter().any(|c| c.key() == new.key()) {
                return Err(format!("line {first}: there are two criteria of this name"));
            }
            out.criteria.push(new);
        }
        Ok(Some(out))
    }

    /// What is switched off has no fields of its own, so this also counts.
    pub fn is_scheduled(&self) -> bool {
        self.schedule.is_some()
    }

    pub fn has_log(&self) -> bool {
        self.log.is_some()
    }

    pub fn has_links_in_log(&self) -> bool {
        self.links_in_log
    }

    /// Fields that depend on the settings. Some have the same in the form of an older
    /// version.
    pub fn fields(&self) -> Vec<(&'static str, ArchiveField)> {
        let text = |t: &str| ArchiveField::Text(t.to_owned());
        let digit = |on: bool| text(if on { "1" } else { "0" });
        let yes = |on: bool| text(if on { "Yes" } else { "" });
        let names: Vec<String> = self.criteria.iter().map(|c| c.name.clone()).collect();
        let mut out = vec![
            ("ScheduleArchiveEnabled", digit(self.schedule.is_some())),
            ("NoDelPar", digit(!self.ignores_responses)),
            ("IgnoreChildren", yes(self.ignores_responses)),
            ("EnblArcLog", digit(self.log.is_some())),
            ("ArchiveLog", yes(self.log.is_some())),
            ("IncLnks", digit(self.links_in_log)),
            (LIST, ArchiveField::List(names)),
        ];
        // What is switched off keeps its values, as in Notes.
        if let Some((minutes, days)) = &self.schedule {
            let time = Timedate {
                inner_0: minutes * TICKS_PER_MINUTE,
                inner_1: 0xFFFF_FFFF,
            };
            let days = days.iter().map(|d| (d + 1).to_string()).collect();
            out.push(("Schedule", ArchiveField::Time(time)));
            out.push(("WeekDays", ArchiveField::List(days)));
        }
        if let Some(log) = &self.log {
            out.push(("ArchiveLogDBPath", text(log)));
        }
        out
    }
}

impl ArchiveCriteria {
    pub const HEADING: &'static str = "archive criteria";

    fn read(db: &Database, name: String) -> Self {
        let note = db.profiles().get(&profile_key(&name, ""));
        let Some(fields) = note.and_then(|n| Fields::of(db, n)) else {
            return Self {
                name,
                has_other: true,
                archive: Some(String::new()),
                documents: BY_HAND.0.to_owned(),
                ..Self::default()
            };
        };
        let text = |name: &str| fields.text(name);
        let documents = Self::documents_of(&text);
        let (clean, prune) = (text("HowToClean"), text("PruneNoteOpts"));
        let kept = (KEPT.iter()).position(|k| k.1 == clean && (clean == "1" || k.2 == prune));
        let views = match &text("ArcFldr")[..] {
            "1" => fields.texts("ArchPubFolderList"),
            _ => Vec::new(),
        };
        let target = text("HowToArc");
        Self {
            is_enabled: text("ArcEnbl") == "1",
            has_other: documents.is_none()
                || kept.is_none()
                || !["1", "2"].contains(&&target[..])
                || text("ArcFldr") == "1" && views.iter().all(String::is_empty)
                || text("PlaceholderByFormula") == "1",
            documents: documents.unwrap_or_default(),
            views,
            archive: (target != "2").then(|| text("ArchivePath")),
            kept: kept.unwrap_or_default(),
            name,
        }
    }

    fn documents_of(text: &impl Fn(&str) -> String) -> Option<String> {
        let kind = text("ArcSlctAge");
        if kind == BY_HAND.1 {
            return Some(BY_HAND.0.to_owned());
        }
        let age = AGES.iter().find(|a| a.1 == kind)?.0;
        let count: u32 = text("ArcAgeNum").trim().parse().ok()?;
        let unit = text("ArcAgeUnits").parse::<usize>().ok()?.checked_sub(1)?;
        (unit < UNITS.len()).then(|| age_text(age, count, unit))
    }

    /// The name of the profile document.
    pub fn key(&self) -> String {
        profile_key(&self.name, "")
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn views(&self) -> &[String] {
        &self.views
    }

    /// Whether documents are deleted without a copy in an archive.
    pub fn only_deletes(&self) -> bool {
        self.is_enabled && self.archive.is_none()
    }

    pub(crate) fn text(&self) -> String {
        let mut out = format!("name: {}\n", text_line(&self.name));
        let mut add = |name: &str, value: &str| out += &format!("{name}: {value}\n");
        add("enabled", &yes_or_no(self.is_enabled));
        if !self.documents.is_empty() {
            add("documents", &self.documents);
        }
        if !self.views.is_empty() {
            add("views", &quoted_list(&self.views));
        }
        match self.archive.as_deref() {
            None => add("archive", NOWHERE),
            Some("") => {}
            Some(file) => add("archive", &quoted(&text_line(file))),
        }
        if self.kept > 0 {
            add("keep", KEPT[self.kept].0);
        }
        if self.has_other {
            add("other settings", "yes");
        }
        out
    }

    fn parse(lines: &[(usize, &str)], old: Option<&ArchiveSettings>) -> Result<Self, String> {
        let mut out = Self {
            archive: Some(String::new()),
            ..Self::default()
        };
        read_lines(lines, |name, value| {
            match name {
                "name" => out.name = line(value, 100)?,
                "enabled" => out.is_enabled = is_yes(value)?,
                "documents" => {
                    let taken = take_documents(value)?;
                    let age = taken.and_then(|(kind, count, unit)| {
                        let age = AGES.iter().find(|a| a.1 == kind)?.0;
                        Some(age_text(age, count, unit))
                    });
                    out.documents = age.unwrap_or_else(|| value.to_owned());
                }
                "views" => out.views = take_quoted_list(value)?,
                "archive" if value == NOWHERE => out.archive = None,
                "archive" => out.archive = Some(take_file(value)?),
                "keep" => {
                    let found = KEPT.iter().position(|k| k.0 == value);
                    out.kept = found.ok_or_else(|| one_of(KEPT.iter().map(|k| k.0)))?;
                }
                "other settings" => out.has_other = is_yes(value)?,
                _ => return Err("there is no setting with this name".into()),
            }
            Ok(())
        })?;
        let first = lines.first().map_or(0, |l| l.0);
        let error = |e: &str| Err(format!("line {first}: {e}"));
        let mut before = old.iter().flat_map(|o| &o.criteria);
        let before = before.find(|c| c.key() == out.key());
        if before.is_some_and(|b| *b == out) {
            return Ok(out);
        }
        if out.has_other {
            return error("with 'other settings', only Notes can change these criteria");
        }
        if out.documents.is_empty() {
            return error("the line with the documents is missing");
        }
        if out.documents == BY_HAND.0 && !out.views.is_empty() {
            return error("documents that are selected by hand have no views");
        }
        if out.archive.is_none() && out.kept > 0 {
            return error("without an archive, nothing of the documents can be kept");
        }
        Ok(out)
    }

    /// The fields of its profile document.
    pub fn fields(&self) -> Vec<(&'static str, ArchiveField)> {
        let text = |t: &str| ArchiveField::Text(t.to_owned());
        let digit = |on: bool| text(if on { "1" } else { "0" });
        let (age, kind) = match take_documents(&self.documents) {
            Ok(Some(age)) => (Some(age), age.0),
            _ => (None, BY_HAND.1),
        };
        let (_, clean, prune) = KEPT[self.kept];
        let mut out = vec![
            ("FullName", text(&self.name)),
            (
                "HowToArc",
                text(if self.archive.is_some() { "1" } else { "2" }),
            ),
            ("ArcEnbl", digit(self.is_enabled)),
            ("HowToClean", text(clean)),
            ("PruneNoteOpts", text(prune)),
            ("PlaceholderByFormula", text("0")),
            ("ArcSel", digit(age.is_none())),
            ("ArcFldr", digit(!self.views.is_empty())),
            ("ArcBy", digit(age.is_some())),
            ("ArcSlctAge", text(kind)),
        ];
        if let Some(file) = &self.archive {
            out.push(("ArchivePath", text(file)));
        }
        if !self.views.is_empty() {
            let views = ArchiveField::List(self.views.clone());
            out.push(("ArchPubFolderList", views));
        }
        if let Some((_, count, unit)) = age {
            out.push(("ArcAgeNum", text(&count.to_string())));
            out.push(("ArcAgeUnits", text(&(unit + 1).to_string())));
        }
        out
    }

    /// All fields that [`ArchiveCriteria::fields`] can have.
    pub const FIELDS: [&'static str; 14] = [
        "FullName",
        "HowToArc",
        "ArchivePath",
        "ArcEnbl",
        "HowToClean",
        "PruneNoteOpts",
        "PlaceholderByFormula",
        "ArcSel",
        "ArcFldr",
        "ArchPubFolderList",
        "ArcBy",
        "ArcSlctAge",
        "ArcAgeNum",
        "ArcAgeUnits",
    ];
}

/// The fields of a profile document: name, kind, texts and time.
struct Fields {
    items: Vec<(String, FieldKind, Vec<String>, Option<Timedate>)>,
}

impl Fields {
    fn of(db: &Database, note: &ResolvedNote) -> Option<Self> {
        let names = db.cached_bdb()?;
        let items = db.note_items(note);
        let items = items.iter().filter_map(|item| {
            let name = names.name(item.name_id)?.to_owned();
            let kind = item.effective_kind(names.field_kind(item.name_id));
            let texts = match kind {
                FieldKind::TextList => item.as_text_list().unwrap_or_default(),
                FieldKind::Text => vec![item.as_text()],
                _ => Vec::new(),
            };
            let time = (kind == FieldKind::Time).then(|| item.as_timestamp());
            Some((name, kind, texts, time.flatten()))
        });
        Some(Self {
            items: items.collect(),
        })
    }

    fn texts(&self, name: &str) -> Vec<String> {
        let found = self.items.iter().find(|i| i.0.eq_ignore_ascii_case(name));
        found.map(|i| i.2.clone()).unwrap_or_default()
    }

    fn text(&self, name: &str) -> String {
        self.texts(name).into_iter().next().unwrap_or_default()
    }
}

/// Calls `set` with the name and the value of each line.
fn read_lines<'a>(
    lines: &[(usize, &'a str)],
    mut set: impl FnMut(&'a str, &'a str) -> Result<(), String>,
) -> Result<(), String> {
    let mut seen: Vec<&str> = Vec::new();
    for (number, text) in lines {
        let (name, value) = named(text).map_err(|e| format!("line {number}: {e}"))?;
        if seen.contains(&name) {
            return Err(format!("line {number}: '{name}' is given twice"));
        }
        seen.push(name);
        set(name, value).map_err(|e| format!("line {number}: {name}: {e}"))?;
    }
    Ok(())
}

/// The path of a database between quotes.
fn take_file(value: &str) -> Result<String, String> {
    match take_quoted(value) {
        Some((file, "")) if !file.is_empty() => line(&file, MOST),
        _ => Err("this is the path of a database, such as \"archive\\a_orders.nsf\"".into()),
    }
}

fn take_schedule(value: &str) -> Result<(u32, Vec<usize>), String> {
    let usage = || "this is a time with days, such as 12:00 on Monday, Friday".to_owned();
    let (time, days) = value.split_once(" on ").ok_or_else(usage)?;
    let (hour, minute) = time.split_once(':').ok_or_else(usage)?;
    let number = |text: &str, end: u32| {
        let is_digits = text.len() == 2 && text.bytes().all(|b| b.is_ascii_digit());
        let number = text.parse::<u32>().ok().filter(|_| is_digits);
        number.filter(|n| *n < end).ok_or_else(usage)
    };
    let minutes = number(hour, 24)? * 60 + number(minute, 60)?;
    let mut out = Vec::new();
    for day in days.split(',').map(str::trim) {
        let day = DAYS.iter().position(|d| *d == day);
        let day = day.ok_or_else(|| one_of(DAYS.into_iter()))?;
        if out.contains(&day) {
            return Err("a day is given twice".into());
        }
        out.push(day);
    }
    out.sort_unstable();
    Ok((minutes, out))
}

fn age_text(age: &str, count: u32, unit: usize) -> String {
    let unit = match count {
        1 => UNITS[unit].trim_end_matches('s'),
        _ => UNITS[unit],
    };
    format!("{age} {count} {unit}")
}

/// The number of the condition, how many, and the unit. `None` for documents that are
/// selected by hand.
fn take_documents(value: &str) -> Result<Option<(&'static str, u32, usize)>, String> {
    if value == BY_HAND.0 {
        return Ok(None);
    }
    let age = AGES.iter().find_map(|(name, number)| {
        let rest = value.strip_prefix(name)?.strip_prefix(' ')?;
        let (count, unit) = rest.split_once(' ')?;
        let count: u32 = count.parse().ok().filter(|c| (1..=9999).contains(c))?;
        let is_it = |u: &&str| **u == *unit || count == 1 && u.strip_suffix('s') == Some(unit);
        Some((*number, count, UNITS.iter().position(is_it)?))
    });
    age.map(Some).ok_or_else(|| {
        let ages = AGES.iter().map(|a| format!("{} 12 months", a.0));
        let ages = ages.collect::<Vec<_>>().join(", ");
        format!("this is such as {ages}, or {}", BY_HAND.0)
    })
}
