//! What starts an agent and on which documents it runs, from the items of its note
//! to text and back. The search conditions and simple actions are in
//! [`crate::agent_steps`].

use crate::agent_steps::{self, Compile, Line};
use crate::reader::u16_at;
use crate::view_options::one_of;
use crate::{Timedate, ViewOptions};

const UNKNOWN: &str = ViewOptions::UNKNOWN;

// Where the values are in `$AssistInfo`.
const TRIGGER_AT: usize = 2;
const DOCUMENTS_AT: usize = 4;
const INTERVAL_KIND_AT: usize = 6;
const INTERVAL_AT: usize = 8;
const FROM_AT: usize = 10;
const TO_AT: usize = 14;
const FIRST_DAY_AT: usize = 18;
const LAST_DAY_AT: usize = 26;
const SWITCHES_AT: usize = 34;
const INFO_SIZE: usize = 38;

// Bits at `SWITCHES_AT`.
const NOT_IN_MENU: u32 = 0x01;
const NO_WEEKENDS: u32 = 0x02;
const HIGHLIGHTS: u32 = 0x04;
const CHOOSE_SERVER: u32 = 0x10;

const SCHEDULED: u16 = 1;
const BY_USER: u16 = 4;
const TRIGGERS: [(&str, u16); 7] = [
    ("scheduled", SCHEDULED),
    ("after new mail has arrived", 2),
    ("documents are pasted", PASTED),
    (MENU, BY_USER),
    ("documents are created or modified", 5),
    ("before new mail arrives", BEFORE_MAIL),
    ("server start", 8),
];
const MENU: &str = "action menu selection";
const LIST: &str = "agent list selection";
/// Those that say themselves on which documents the agent runs.
const WITH_DOCUMENTS: [u16; 3] = [2, 3, 5];
/// Designer has no documents for this one, but the DXL import of Notes needs them.
const BEFORE_MAIL: u16 = 6;
/// Those that have days and a server.
const WITH_SERVER: [u16; 3] = [SCHEDULED, 5, 8];
/// Those that run in the background, which is an `S` in `$Flags`.
const IN_BACKGROUND: [u16; 5] = [SCHEDULED, 2, 5, BEFORE_MAIL, 8];
/// This one has an `I` in `$Flags`.
const PASTED: u16 = 3;
const ALL: u16 = 1;
const SELECTED: u16 = 4;
const DOCUMENTS: [(&str, u16); 7] = [
    ("all documents", ALL),
    ("new documents since the last run", 2),
    ("new and modified documents since the last run", 3),
    ("selected documents", SELECTED),
    ("all documents in the view", 5),
    ("unread documents in the view", 6),
    ("none", 8),
];

const BY_MINUTES: u16 = 1;
const DAILY: u16 = 2;
const WEEKLY: u16 = 3;
const MONTHLY: u16 = 4;
const DAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];
/// Hundredths of a second.
const TICKS_PER_DAY: u32 = 8_640_000;
const NEVER: &str = "never";
const ANY_SERVER: &str = "any server";
const CHOOSE: &str = "choose when enabled";

const ENABLED: &str = "enabled";
const TRIGGER: &str = "trigger";
const SCHEDULE: &str = "schedule";
const WEEKENDS: &str = "weekends";
const FIRST_DAY: &str = "first day";
const LAST_DAY: &str = "last day";
const RUNS_ON: &str = "runs on";
const RUNS_ON_DOCUMENTS: &str = "documents";
const FORMULA: &str = "formula";
const BEHALF: &str = "run on behalf of";
const WEB_USER: &str = "run as web user";
const RESTRICTED: &str = "restricted operations";
/// All options with their usual values. One without a usual value is only there if it
/// is needed.
const OPTIONS: [(&str, &str); 20] = [
    (ENABLED, "yes"),
    (TRIGGER, MENU),
    (SCHEDULE, ""),
    (WEEKENDS, ""),
    (FIRST_DAY, ""),
    (LAST_DAY, ""),
    (RUNS_ON, ""),
    (RUNS_ON_DOCUMENTS, ""),
    (FORMULA, MODIFIES),
    ("store highlights", "no"),
    ("background thread", "no"),
    ("in search bar menu", "no"),
    (WEB_USER, "no"),
    (BEHALF, ""),
    ("remote debugging", "no"),
    (RESTRICTED, NOT_ALLOWED),
    ("private", "no"),
    ("public access", "no"),
    ("user activation", "no"),
    ("profile", "no"),
];
const MODIFIES: &str = "modifies documents";
/// By the flags in front of the formula.
const RESULTS: [(&str, u32); 3] = [
    (MODIFIES, 0),
    ("selects documents", 1),
    ("creates documents", 2),
];
const NOT_ALLOWED: &str = "not allowed";
/// By the number in `$Restricted`.
const LEVELS: [(&str, u8); 3] = [
    (NOT_ALLOWED, 1),
    ("allowed", 0),
    ("allowed with full administration rights", 2),
];

/// What starts an agent, on which documents it runs, and what it does with them if it
/// has simple actions: the items of its note.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AgentOptions {
    /// `$AssistInfo`.
    pub info: Vec<u8>,
    /// `$AssistFlags`.
    pub switches: String,
    /// `$Flags`.
    pub flags: String,
    /// `$FlagsExt`.
    pub more_flags: String,
    /// `$MachineName`: the server, or the user in whose client the agent runs.
    pub machine: Option<String>,
    /// `$OnBehalfOf`.
    pub behalf: Option<String>,
    /// The number in `$Restricted`.
    pub restricted: Option<u8>,
    /// `$PublicAccess`.
    pub public_access: bool,
    /// `$AssistQuery`.
    pub query: Vec<u8>,
    /// `$AssistAction`.
    pub actions: Vec<u8>,
}

type Outcome<T> = Result<T, String>;

impl AgentOptions {
    /// The names of the sections in the text of an agent.
    pub const HEADING: &'static str = "agent";
    pub const SEARCH_HEADING: &'static str = "search";
    pub const ACTIONS_HEADING: &'static str = "simple actions";

    fn word(&self, at: usize) -> u16 {
        self.info.get(at..at + 2).map_or(0, |b| u16_at(b, 0))
    }

    fn long(&self, at: usize) -> u32 {
        u32::from(self.word(at)) | u32::from(self.word(at + 2)) << 16
    }

    fn put(&mut self, at: usize, data: &[u8]) {
        if self.info.len() < at + data.len() {
            self.info.resize(at + data.len(), 0);
        }
        self.info[at..at + data.len()].copy_from_slice(data);
    }

    fn put_word(&mut self, at: usize, value: u16) {
        self.put(at, &value.to_le_bytes());
    }

    fn has(&self, bit: u32) -> bool {
        self.long(SWITCHES_AT) & bit != 0
    }

    fn set_bit(&mut self, bit: u32, on: bool) {
        let old = self.long(SWITCHES_AT);
        let new = if on { old | bit } else { old & !bit };
        self.put(SWITCHES_AT, &new.to_le_bytes());
    }

    pub fn is_enabled(&self) -> bool {
        self.switches.contains('E')
    }

    /// Does it belong to one user? Its note then has the class [`crate::NoteClass::PRIVATE`] in
    /// addition.
    pub fn is_private(&self) -> bool {
        self.switches.contains('P')
    }

    /// What starts it, such as `scheduled` or `action menu selection`.
    pub fn trigger(&self) -> Option<&'static str> {
        match self.word(TRIGGER_AT) {
            BY_USER if self.switches.contains('H') => Some(LIST),
            number => name_of(&TRIGGERS, number),
        }
    }

    /// The documents it runs on, such as `selected documents`.
    pub fn documents(&self) -> Option<&'static str> {
        name_of(&DOCUMENTS, self.word(DOCUMENTS_AT))
    }

    /// Whether it has simple actions, and no formula or script of its own.
    pub fn has_simple_actions(&self) -> bool {
        agent_steps::is_simple(&self.actions)
    }

    /// All options that are not the usual ones, and the most important ones.
    pub fn text(&self) -> String {
        let mut out = String::new();
        for (name, usual) in OPTIONS {
            let value = self.get(name).unwrap_or_default();
            let always = matches!(name, ENABLED | TRIGGER);
            if !value.is_empty() && (always || value != usual) {
                out += &format!("{name}: {value}\n");
            }
        }
        out
    }

    /// The conditions for the documents, one in a line. Empty if there are none.
    pub fn search_text(&self) -> String {
        join(agent_steps::conditions(&self.query))
    }

    /// The simple actions. Empty for an agent with a formula, a script or Java.
    pub fn actions_text(&self) -> String {
        match self.has_simple_actions() {
            true => join(agent_steps::actions(&self.actions)),
            false => String::new(),
        }
    }

    /// The names of the options with the usual values. Those without a usual value can
    /// be left out.
    pub fn options() -> impl Iterator<Item = (&'static str, &'static str)> {
        OPTIONS.into_iter()
    }

    /// The value of an option, which is empty if the agent does not need it.
    pub fn get(&self, name: &str) -> Option<String> {
        let yes = |on: bool| if on { "yes" } else { "no" }.to_owned();
        let is_scheduled = self.word(TRIGGER_AT) == SCHEDULED;
        let has_days = WITH_SERVER.contains(&self.word(TRIGGER_AT));
        let day = |at: usize| {
            let day = Timedate {
                inner_0: self.long(at),
                inner_1: self.long(at + 4),
            };
            match day {
                _ if !has_days || day.inner_0 == 0 && day.inner_1 == 0 => String::new(),
                day if day.is_date_only() => day.iso8601().unwrap_or_else(|| UNKNOWN.into()),
                _ => UNKNOWN.to_owned(),
            }
        };
        Some(match name {
            ENABLED => yes(self.is_enabled()),
            TRIGGER => self.trigger().unwrap_or(UNKNOWN).to_owned(),
            SCHEDULE if is_scheduled => self.schedule().unwrap_or_else(|| UNKNOWN.into()),
            WEEKENDS if has_days && self.has(NO_WEEKENDS) => "no".to_owned(),
            SCHEDULE | WEEKENDS => String::new(),
            FIRST_DAY => day(FIRST_DAY_AT),
            LAST_DAY => day(LAST_DAY_AT),
            RUNS_ON => match &self.machine {
                _ if self.has(CHOOSE_SERVER) => CHOOSE.to_owned(),
                Some(name) if name == "*" => ANY_SERVER.to_owned(),
                Some(name) if !name.is_empty() => agent_steps::quoted(name),
                _ => String::new(),
            },
            RUNS_ON_DOCUMENTS => match (self.word(DOCUMENTS_AT), self.documents()) {
                (0, _) => String::new(),
                (_, name) => name.unwrap_or(UNKNOWN).to_owned(),
            },
            FORMULA => match agent_steps::formula_flags(&self.actions) {
                None => String::new(),
                Some(flags) => name_of(&RESULTS, flags).unwrap_or(UNKNOWN).to_owned(),
            },
            "store highlights" => yes(self.has(HIGHLIGHTS)),
            "background thread" => yes(self.switches.contains('T')),
            "in search bar menu" => yes(self.flags.contains('q')),
            WEB_USER => yes(self.switches.contains('u')),
            BEHALF => match &self.behalf {
                Some(name) if !name.is_empty() => agent_steps::quoted(name),
                _ => String::new(),
            },
            "remote debugging" => yes(self.switches.contains('R')),
            RESTRICTED => match self.restricted {
                None => NOT_ALLOWED.to_owned(),
                Some(level) => name_of(&LEVELS, level).unwrap_or(UNKNOWN).to_owned(),
            },
            "private" => yes(self.is_private()),
            "public access" => yes(self.public_access),
            "user activation" => yes(self.more_flags.contains('a')),
            "profile" => yes(self.more_flags.contains('F')),
            _ => return None,
        })
    }

    /// Give an option another value.
    fn set(&mut self, name: &str, value: &str) -> Outcome<()> {
        let yes = || match value {
            "yes" => Ok(true),
            "no" => Ok(false),
            _ => Err(format!("'{value}' is neither yes nor no")),
        };
        match name {
            ENABLED => set_letter(&mut self.switches, 'E', yes()?),
            TRIGGER => {
                let is_list = value == LIST;
                let number = match is_list {
                    true => BY_USER,
                    false => number_of(&TRIGGERS, value, Some(LIST))?,
                };
                let before = self.word(TRIGGER_AT);
                if WITH_SERVER.contains(&before) && number != before {
                    self.put(INTERVAL_KIND_AT, &[0; SWITCHES_AT - INTERVAL_KIND_AT]);
                    self.set_bit(NO_WEEKENDS, false);
                }
                self.put_word(TRIGGER_AT, number);
                self.set_bit(NOT_IN_MENU, is_list);
                set_letter(&mut self.switches, 'H', is_list);
                set_letter(&mut self.flags, 'S', IN_BACKGROUND.contains(&number));
                set_letter(&mut self.flags, 'I', number == PASTED);
            }
            SCHEDULE if value.is_empty() => {}
            SCHEDULE => self.set_schedule(value)?,
            WEEKENDS => self.set_bit(NO_WEEKENDS, !value.is_empty() && !yes()?),
            FIRST_DAY | LAST_DAY => {
                let day = match value {
                    "" => (0, 0),
                    _ => {
                        let day = Timedate::from_iso8601(value).filter(Timedate::is_date_only);
                        let day =
                            day.ok_or_else(|| format!("'{value}' is no date such as 2027-01-31"))?;
                        (day.inner_0, day.inner_1)
                    }
                };
                let at = if name == FIRST_DAY {
                    FIRST_DAY_AT
                } else {
                    LAST_DAY_AT
                };
                self.put(at, &day.0.to_le_bytes());
                self.put(at + 4, &day.1.to_le_bytes());
            }
            RUNS_ON => {
                self.set_bit(CHOOSE_SERVER, value == CHOOSE);
                self.machine = match value {
                    "" | CHOOSE => None,
                    ANY_SERVER => Some("*".to_owned()),
                    _ => Some(name_in(value).map_err(|_| {
                        format!(
                            "this is '{ANY_SERVER}', '{CHOOSE}', or the name of a server or user \
                             between quotes, as in \"CN=Hub/O=Org\""
                        )
                    })?),
                };
            }
            RUNS_ON_DOCUMENTS => {
                let number = match value {
                    "" => 0,
                    _ => number_of(&DOCUMENTS, value, None)?,
                };
                self.put_word(DOCUMENTS_AT, number);
            }
            FORMULA => {
                let flags = number_of(&RESULTS, value, None)?;
                if !agent_steps::set_formula_flags(&mut self.actions, flags) {
                    return Err("this is only for agents with a formula".into());
                }
            }
            "store highlights" => self.set_bit(HIGHLIGHTS, yes()?),
            "background thread" => set_letter(&mut self.switches, 'T', yes()?),
            "in search bar menu" => set_letter(&mut self.flags, 'q', yes()?),
            WEB_USER => {
                let on = yes()?;
                set_letter(&mut self.switches, 'u', on);
                set_letter(&mut self.switches, 's', !on);
                set_letter(&mut self.flags, 'u', on);
            }
            BEHALF => {
                self.behalf = match value {
                    "" => None,
                    _ => Some(name_in(value)?),
                };
                // The version of the item.
                self.put_word(0, if self.behalf.is_some() { 2 } else { 1 });
            }
            "remote debugging" => set_letter(&mut self.switches, 'R', yes()?),
            RESTRICTED => self.restricted = Some(number_of(&LEVELS, value, None)?),
            "private" => {
                let on = yes()?;
                set_letter(&mut self.switches, 'P', on);
                set_letter(&mut self.flags, 'V', on);
            }
            "public access" => self.public_access = yes()?,
            "user activation" => set_letter(&mut self.more_flags, 'a', yes()?),
            "profile" => set_letter(&mut self.more_flags, 'F', yes()?),
            _ => {
                let names = OPTIONS.map(|o| o.0).join(", ");
                return Err(format!("there is no '{name}', only {names}"));
            }
        }
        Ok(())
    }

    /// Such as `every day at 01:00`.
    fn schedule(&self) -> Option<String> {
        let (count, from, to) = (self.word(INTERVAL_AT), self.long(FROM_AT), self.long(TO_AT));
        let at = time_text(from)?;
        Some(match self.word(INTERVAL_KIND_AT) {
            0 => NEVER.to_owned(),
            BY_MINUTES => {
                let every = match (count, count / 60, count % 60) {
                    (0, ..) => return None,
                    (1, ..) => "minute".to_owned(),
                    (60, ..) => "hour".to_owned(),
                    (_, hours, 0) => format!("{hours} hours"),
                    _ => format!("{count} minutes"),
                };
                match (from, to) {
                    (0, TICKS_PER_DAY) => format!("every {every}"),
                    _ => format!("every {every}, from {at} to {}", time_text(to)?),
                }
            }
            DAILY if count == 1 => format!("every day at {at}"),
            WEEKLY if count == 1 => {
                let day = DAYS.get((to as usize).checked_sub(1)?)?;
                format!("every {day} at {at}")
            }
            MONTHLY if count == 1 && (1..=31).contains(&to) => {
                format!("every month on day {to} at {at}")
            }
            _ => return None,
        })
    }

    fn set_schedule(&mut self, value: &str) -> Outcome<()> {
        let (kind, count, from, to) = match value {
            NEVER => (0, 0, 0, 0),
            _ => parse_schedule(value).ok_or_else(|| {
                format!(
                    "'{value}' is no schedule. Possible are 'every 30 minutes', 'every 2 hours, \
                     from 08:00 to 17:00', 'every day at 01:00', 'every Monday at 01:00', \
                     'every month on day 1 at 01:00' and '{NEVER}'"
                )
            })?,
        };
        // Notes does not use the second time here, but agents can have one.
        let to = match (kind, self.word(INTERVAL_KIND_AT)) {
            (DAILY, DAILY) => self.long(TO_AT),
            _ => to,
        };
        self.put_word(INTERVAL_KIND_AT, kind);
        self.put_word(INTERVAL_AT, count);
        self.put(FROM_AT, &from.to_le_bytes());
        self.put(TO_AT, &to.to_le_bytes());
        Ok(())
    }

    /// The agent with the options in these lines. Those that are missing get their usual
    /// values.
    pub fn with_options(&self, lines: &[Line<'_>]) -> Outcome<Self> {
        let mut given: Vec<(&str, &str, usize)> = Vec::new();
        for &(number, line) in lines.iter().filter(|l| !l.1.trim().is_empty()) {
            let fail = |detail: String| Err(format!("line {number}: {detail}"));
            let Some((name, value)) = line.split_once(':') else {
                return fail("an option is a name and a value, as in 'enabled: yes'".into());
            };
            let (name, value) = (name.trim(), value.trim());
            if given.iter().any(|g| g.0 == name) {
                return fail(format!("'{name}' is given twice"));
            }
            if value.is_empty() {
                return fail(format!("{name}: the value is missing"));
            }
            if !OPTIONS.iter().any(|o| o.0 == name) {
                return fail(self.clone().set(name, value).unwrap_err());
            }
            given.push((name, value, number));
        }
        let mut after = self.clone();
        for (name, usual) in OPTIONS {
            let found = given.iter().find(|g| g.0 == name);
            let value = found.map_or(usual, |g| g.1);
            let present = after.get(name).unwrap_or_default();
            if present == value || name == FORMULA && found.is_none() && present.is_empty() {
                continue;
            }
            after.set(name, value).map_err(|detail| match found {
                Some((_, _, line)) => format!("line {line}: {name}: {detail}"),
                None => format!("{name}: {detail}"),
            })?;
        }
        let number = |name: &str| given.iter().find(|g| g.0 == name).map(|g| g.2);
        let trigger = after.word(TRIGGER_AT);
        let has_none = self.word(DOCUMENTS_AT) == 0 && self.word(TRIGGER_AT) == trigger;
        if number(RUNS_ON_DOCUMENTS).is_none() && !WITH_DOCUMENTS.contains(&trigger) && !has_none {
            let usual = match trigger {
                BY_USER => SELECTED,
                BEFORE_MAIL => 0,
                _ => ALL,
            };
            after.put_word(DOCUMENTS_AT, usual);
        }
        after.check(self, number)?;
        Ok(after)
    }

    /// Whether the options fit together. `line` has the place of an option.
    fn check(&self, before: &Self, line: impl Fn(&str) -> Option<usize>) -> Outcome<()> {
        let fail = |name: &str, detail: String| {
            let line = line(name).or_else(|| line(TRIGGER));
            Err(match line {
                Some(line) => format!("line {line}: {detail}"),
                None => detail,
            })
        };
        let trigger = self.word(TRIGGER_AT);
        let name = self.trigger().unwrap_or(UNKNOWN);
        let is_new = trigger != before.word(TRIGGER_AT);
        if trigger == SCHEDULED {
            for wanted in [SCHEDULE, RUNS_ON] {
                let had = !before.get(wanted).unwrap_or_default().is_empty();
                if line(wanted).is_none() && (is_new || had) {
                    let detail = format!("the trigger '{name}' needs the line '{wanted}: …'");
                    return fail(TRIGGER, detail);
                }
            }
        } else if line(SCHEDULE).is_some() {
            let detail = format!("'{SCHEDULE}' needs the trigger 'scheduled'");
            return fail(SCHEDULE, detail);
        }
        if WITH_SERVER.contains(&trigger) {
            let (first, last) = (self.long(FIRST_DAY_AT + 4), self.long(LAST_DAY_AT + 4));
            if last != 0 && last < first {
                return fail(
                    LAST_DAY,
                    format!("the {LAST_DAY} is before the {FIRST_DAY}"),
                );
            }
        } else {
            let had = before.get(RUNS_ON).unwrap_or_default();
            let can_run_on = !is_new && !had.is_empty();
            for wrong in [WEEKENDS, FIRST_DAY, LAST_DAY, RUNS_ON] {
                if line(wrong).is_some() && !(wrong == RUNS_ON && can_run_on) {
                    let names = WITH_SERVER.map(|t| name_of(&TRIGGERS, t).unwrap_or(UNKNOWN));
                    let detail = format!(
                        "'{wrong}' needs another trigger, {}",
                        one_of(names.into_iter())
                    );
                    return fail(wrong, detail);
                }
            }
        }
        let documents = self.word(DOCUMENTS_AT);
        if !is_new && documents == before.word(DOCUMENTS_AT) {
            return Ok(());
        }
        match (WITH_DOCUMENTS.contains(&trigger), documents) {
            (true, 1..) => {
                let detail = format!("the trigger '{name}' has no '{RUNS_ON_DOCUMENTS}'");
                fail(RUNS_ON_DOCUMENTS, detail)
            }
            (false, 0) if trigger != BEFORE_MAIL => {
                let detail = format!("the line '{RUNS_ON_DOCUMENTS}: …' is missing");
                fail(TRIGGER, detail)
            }
            _ => Ok(()),
        }
    }

    /// The agent with the conditions in these lines.
    pub fn with_search(&self, lines: &[Line<'_>]) -> Outcome<Self> {
        let query = agent_steps::with_conditions(&self.query, lines)?;
        Ok(Self {
            query,
            ..self.clone()
        })
    }

    /// The agent with the simple actions in these lines. `compile` makes formulas.
    pub fn with_actions(&self, lines: &[Line<'_>], compile: Compile<'_>) -> Outcome<Self> {
        let actions = agent_steps::with_actions(&self.actions, lines, compile)?;
        Ok(Self {
            actions,
            ..self.clone()
        })
    }

    /// Whether the items have a size that this version knows.
    pub(crate) fn is_known(&self) -> bool {
        self.info.len() >= INFO_SIZE && matches!(self.word(0), 1 | 2)
    }
}

fn join(steps: Vec<String>) -> String {
    steps.iter().map(|s| format!("{s}\n")).collect()
}

fn name_of<T: PartialEq + Copy>(list: &[(&'static str, T)], number: T) -> Option<&'static str> {
    list.iter().find(|l| l.1 == number).map(|l| l.0)
}

fn number_of<T: Copy>(list: &[(&str, T)], name: &str, more: Option<&str>) -> Outcome<T> {
    let found = list.iter().find(|l| l.0 == name).map(|l| l.1);
    found.ok_or_else(|| {
        let names = list.iter().map(|l| l.0).chain(more);
        format!("'{name}' is unknown, {}", one_of(names))
    })
}

/// The name between quotes.
fn name_in(value: &str) -> Outcome<String> {
    match agent_steps::take_quoted(value) {
        Some((name, "")) if !name.is_empty() => Ok(name),
        _ => Err(format!("'{value}' has to be a name between quotes")),
    }
}

fn set_letter(letters: &mut String, letter: char, on: bool) {
    if !on {
        letters.retain(|c| c != letter);
    } else if !letters.contains(letter) {
        letters.push(letter);
    }
}

/// Such as `08:30`, with seconds only if there are some.
fn time_text(ticks: u32) -> Option<String> {
    let (seconds, rest) = (ticks / 100, ticks % 100);
    if ticks > TICKS_PER_DAY || rest != 0 {
        return None;
    }
    let text = format!("{:02}:{:02}", seconds / 3600, seconds / 60 % 60);
    Some(match seconds % 60 {
        0 => text,
        seconds => format!("{text}:{seconds:02}"),
    })
}

fn parse_time(text: &str) -> Option<u32> {
    if text == "24:00" {
        return Some(TICKS_PER_DAY);
    }
    let parts: Vec<&str> = text.split(':').collect();
    let is_number = |p: &&str| (1..=2).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit());
    if !(2..=3).contains(&parts.len()) || !parts.iter().all(is_number) || parts[1].len() != 2 {
        return None;
    }
    let mut numbers = parts.iter().map(|p| p.parse::<u32>().unwrap_or(99));
    let (hours, minutes) = (numbers.next()?, numbers.next()?);
    let seconds = numbers.next().unwrap_or(0);
    (hours < 24 && minutes < 60 && seconds < 60)
        .then_some((hours * 3600 + minutes * 60 + seconds) * 100)
}

/// The kind of the interval, its length and two times.
fn parse_schedule(value: &str) -> Option<(u16, u16, u32, u32)> {
    let rest = value.strip_prefix("every ")?;
    if let Some((what, time)) = rest.split_once(" at ") {
        let from = parse_time(time.trim()).filter(|t| *t < TICKS_PER_DAY)?;
        if what == "day" {
            return Some((DAILY, 1, from, 0));
        }
        if let Some(day) = DAYS.iter().position(|d| d.eq_ignore_ascii_case(what)) {
            return Some((WEEKLY, 1, from, day as u32 + 1));
        }
        let day = what.strip_prefix("month on day ")?.trim();
        let day: u32 = day.parse().ok().filter(|d| (1..=31).contains(d))?;
        return Some((MONTHLY, 1, from, day));
    }
    let (every, (from, to)) = match rest.split_once(',') {
        None => (rest, (0, TICKS_PER_DAY)),
        Some((every, times)) => {
            let (from, to) = times.trim().strip_prefix("from ")?.split_once(" to ")?;
            (every, (parse_time(from.trim())?, parse_time(to.trim())?))
        }
    };
    let (count, unit) = every.split_once(' ').unwrap_or(("1", every));
    let minutes = match unit {
        "minute" | "minutes" => 1,
        "hour" | "hours" => 60,
        _ => return None,
    };
    let count = count.parse::<u16>().ok()?.checked_mul(minutes)?;
    (1..=24 * 60)
        .contains(&count)
        .then_some((BY_MINUTES, count, from, to))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent(info: &[u8]) -> AgentOptions {
        let mut info = info.to_vec();
        info.resize(102, 0);
        AgentOptions {
            info,
            switches: "sE".into(),
            flags: "f3".into(),
            ..AgentOptions::default()
        }
    }

    fn with(agent: &AgentOptions, text: &str) -> Outcome<AgentOptions> {
        let lines: Vec<Line<'_>> = text.lines().enumerate().map(|(i, l)| (i + 1, l)).collect();
        agent.with_options(&lines)
    }

    /// Schedules as the DXL import of Notes writes them.
    #[test]
    fn schedules() {
        let by_user = agent(&[1, 0, 4, 0, 4]);
        let day_end = 0x83D600u32;
        for (text, kind, count, from, to) in [
            ("never", 0, 0, 0, 0),
            ("every minute", 1, 1, 0, day_end),
            ("every 5 minutes", 1, 5, 0, day_end),
            ("every hour", 1, 60, 0, day_end),
            ("every 2 hours", 1, 120, 0, day_end),
            (
                "every 90 minutes, from 08:00 to 17:00",
                1,
                90,
                2_880_000,
                6_120_000,
            ),
            ("every day at 06:15", 2, 1, 2_250_000, 0),
            ("every Sunday at 01:00", 3, 1, 360_000, 1),
            ("every Wednesday at 13:30", 3, 1, 4_860_000, 4),
            ("every month on day 31 at 23:59", 4, 1, 8_634_000, 31),
        ] {
            let lines = format!(
                "enabled: yes\ntrigger: scheduled\nschedule: {text}\nruns on: any server\n\
                 documents: all documents\n"
            );
            let new = with(&by_user, &lines).unwrap();
            assert_eq!(new.text(), lines);
            assert_eq!(new.word(INTERVAL_KIND_AT), kind, "{text}");
            assert_eq!(new.word(INTERVAL_AT), count, "{text}");
            assert_eq!((new.long(FROM_AT), new.long(TO_AT)), (from, to), "{text}");
            assert_eq!(new.machine.as_deref(), Some("*"));
            assert!(new.flags.contains('S'));
            // Nothing of it stays when the user starts the agent again.
            let old = with(&new, &by_user.text()).unwrap();
            assert_eq!(old, by_user);
        }
        for text in [
            "sometimes",
            "every 0 minutes",
            "every day",
            "every day at 24:00",
            "every Someday at 01:00",
            "every month on day 32 at 01:00",
            "every 5 minutes, from 08:00",
        ] {
            let lines = format!("trigger: scheduled\nschedule: {text}");
            let error = with(&by_user, &lines).unwrap_err();
            assert!(error.starts_with("line 2: "), "{text}: {error}");
        }
    }

    /// As Designer writes `$AssistInfo` and `$Flags` with each of the triggers.
    #[test]
    fn triggers() {
        let old = agent(&[1, 0, 4, 0, 4]);
        for (name, number, documents, letter) in [
            ("after new mail has arrived", 2, 0, "S"),
            ("documents are pasted", 3, 0, "I"),
            ("documents are created or modified", 5, 0, "S"),
            ("before new mail arrives", 6, 0, "S"),
            ("server start", 8, 1, "S"),
        ] {
            let new = with(&old, &format!("trigger: {name}")).unwrap();
            assert_eq!(
                (new.word(TRIGGER_AT), new.word(DOCUMENTS_AT)),
                (number, documents)
            );
            assert_eq!(new.flags.replace(&old.flags, ""), letter, "{name}");
            assert_eq!(with(&new, &old.text()).unwrap(), old);
            let lines = format!(
                "enabled: yes\ntrigger: {name}\nweekends: no\nfirst day: 2026-12-30\n\
                 runs on: \"CN=A/O=B\"\n"
            );
            let new = with(&old, &lines);
            assert_eq!(new.is_ok(), WITH_SERVER.contains(&number), "{name}");
            if let Ok(new) = new {
                assert!(new.text().starts_with(&lines), "{}", new.text());
                assert_eq!(with(&new, &old.text()).unwrap(), old);
            }
        }
        // What Designer has in one after its settings were open.
        let mut new = agent(&[1, 0, 5, 0, 0, 0, 1]);
        new.put(FIRST_DAY_AT, &[0xFF, 0xFF, 0xFF, 0xFF, 0xDD, 0x8E, 0x25, 0]);
        new.put(SWITCHES_AT, &[2]);
        let text = "enabled: yes\ntrigger: documents are created or modified\nweekends: no\n\
                    first day: 2026-12-30\n";
        assert_eq!(new.text(), text);
        assert_eq!(with(&new, text).unwrap(), new);
    }

    #[test]
    fn every_option() {
        let text = "enabled: no\ntrigger: scheduled\nschedule: every hour\nweekends: no\n\
                    first day: 2027-01-02\nlast day: 2027-02-02\nruns on: \"CN=A/O=B\"\n\
                    documents: new and modified documents since the last run\n\
                    store highlights: yes\nbackground thread: yes\nin search bar menu: yes\n\
                    run as web user: yes\nrun on behalf of: \"CN=C\"\nremote debugging: yes\n\
                    restricted operations: allowed\npublic access: yes\nuser activation: yes\n\
                    profile: yes\n";
        let old = agent(&[1, 0, 4, 0, 4]);
        let new = with(&old, text).unwrap();
        assert_eq!(new.text(), text);
        assert!(!new.is_enabled());
        assert_eq!(new.trigger(), Some("scheduled"));
        // What is left out has its usual value then.
        let short = with(&new, "enabled: yes").unwrap();
        assert_eq!(short.text(), old.text());
        let short = with(&old, "trigger: server start").unwrap();
        assert_eq!(short.documents(), Some("all documents"));
        let back = with(&new, &old.text()).unwrap();
        assert_eq!(back.text(), old.text());
    }

    #[test]
    fn wrong_options() {
        let old = agent(&[1, 0, 4, 0, 4]);
        for text in [
            "enabled: perhaps",
            "color: red",
            "enabled yes",
            "enabled: yes\nenabled: yes",
            "trigger: sometimes",
            "trigger: action menu selection\nschedule: never",
            "trigger: documents are pasted\ndocuments: all documents",
            "trigger: scheduled\nschedule: never\nfirst day: 2027-13-01",
            "restricted operations: maybe",
            "formula: selects documents",
        ] {
            let error = with(&old, text);
            assert!(error.is_err(), "{text}");
            assert!(error.unwrap_err().starts_with("line "), "{text}");
        }
    }
}
