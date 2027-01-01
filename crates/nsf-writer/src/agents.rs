//! What starts agents and on which documents they run, their search conditions and
//! simple actions.

use nsf_core::{
    encode_lmbcs, AgentOptions, Database, DesignKind, DesignSource, Locale, Result, Timedate,
    ITEM_SUMMARY,
};

use crate::design::{add_own_items, design_changed, OwnItem};
use crate::edit::{check_version, find_note, next_time, refuse, store_in, Image};
use crate::files::ITEM_SIGN;
use crate::form_lines::compile_text;
use crate::head::check_lines;
use crate::links::Outcome;
use crate::record::Record;
use crate::scripts::{
    ACTION, ACTION_COMPILED, ACTION_COMPILED_WRONG, ACTION_START, TYPE_ACTION, TYPE_ACTION_COMPILED,
};

const KIND: &str = "$AssistType";
/// The number of agents with simple actions in it, as the DXL import of Notes writes it.
const SIMPLE: f64 = -1.0;
const TYPE_NUMBER: u16 = 0x0300;
const TYPE_TIME: u16 = 0x0400;
const TYPE_TEXT: u16 = 0x0500;
const TYPE_QUERY: u16 = 0x000F;
const TYPE_INFO: u16 = 0x0011;
/// Stands for a formula that is not compiled yet.
const ANY_FORMULA: [u8; 4] = [4, 0, 0, 0];
/// When an agent was changed, apart from switching it on or off.
pub(crate) const VERSION: &str = "$AssistVersion";

const SECTIONS: [&str; 3] = [
    AgentOptions::HEADING,
    AgentOptions::SEARCH_HEADING,
    AgentOptions::ACTIONS_HEADING,
];

/// Lines with their numbers, which begin with 1.
type Lines<'a> = Vec<(usize, &'a str)>;

/// The text of an agent: the lines at its beginning, and its sections.
struct AgentText<'a> {
    head: Vec<&'a str>,
    sections: [Option<Lines<'a>>; 3],
}

impl<'a> AgentText<'a> {
    fn read(text: &'a str) -> Outcome<Self> {
        let mut out = Self {
            head: Vec::new(),
            sections: [None, None, None],
        };
        let mut current = None;
        for (i, line) in text.lines().enumerate() {
            let line = line.trim_end();
            let heading = line.strip_prefix("---- ");
            if let Some(heading) = heading.and_then(|h| h.strip_suffix(" ----")) {
                let fail = |detail: String| Err(format!("line {}: {detail}", i + 1));
                let Some(at) = SECTIONS.iter().position(|s| *s == heading) else {
                    return fail(format!(
                        "there is no section '{heading}', only {}",
                        SECTIONS.join(", ")
                    ));
                };
                if out.sections[at].replace(Vec::new()).is_some() {
                    return fail(format!("the section '{heading}' is there twice"));
                }
                current = Some(at);
                continue;
            }
            match current.and_then(|at| out.sections[at].as_mut()) {
                Some(lines) => lines.push((i + 1, line)),
                None if !line.is_empty() => out.head.push(line),
                None => {}
            }
        }
        Ok(out)
    }

    /// The agent `old` with the sections of this text. Without the section `agent`, its
    /// options stay as they are.
    fn apply(
        &self,
        old: &AgentOptions,
        compile: &dyn Fn(&str) -> Outcome<Vec<u8>>,
    ) -> Outcome<AgentOptions> {
        let [options, search, actions] = &self.sections;
        let mut new = match options {
            Some(lines) => old.with_options(lines)?,
            None => old.clone(),
        };
        new = new.with_search(search.as_deref().unwrap_or_default())?;
        let is_empty = |lines: &Lines<'_>| lines.iter().all(|l| l.1.is_empty());
        match actions.as_ref().filter(|a| !is_empty(a)) {
            Some(lines) => {
                new = new.with_actions(lines, compile)?;
                if !new.has_simple_actions() {
                    return Err(format!(
                        "line {}: an agent with only a formula is a file with the extension \
                         .formula",
                        lines[0].0
                    ));
                }
                Ok(new)
            }
            None if old.has_simple_actions() => Err(format!(
                "the section '{}' is missing",
                AgentOptions::ACTIONS_HEADING
            )),
            None => Ok(new),
        }
    }
}

/// Whether the text of the agent is another one. Everything in it is checked, except for
/// the formulas.
pub(crate) fn check_agent_text(source: &DesignSource, text: &str) -> Outcome<bool> {
    let any = |_: &str| Ok(ANY_FORMULA.to_vec());
    let old = source.agent.as_ref().ok_or("this is no agent")?;
    Ok(new_options(source, text, &any)? != *old)
}

fn new_options(
    source: &DesignSource,
    text: &str,
    compile: &dyn Fn(&str) -> Outcome<Vec<u8>>,
) -> Outcome<AgentOptions> {
    let old = source.agent.as_ref().ok_or("this is no agent")?;
    let present = source.text(None);
    let (before, after) = (AgentText::read(&present)?, AgentText::read(text)?);
    // A text for the code of a new agent does not need a title.
    if before.head != after.head && !after.head.is_empty() {
        return Err("the title, the aliases and the comment cannot be changed here".into());
    }
    let has_code = !source.codes.is_empty() || !source.files.is_empty();
    if let (true, Some(lines)) = (has_code || has_java(old), &after.sections[2]) {
        return Err(format!(
            "line {}: this agent has code, so it cannot have simple actions",
            lines.first().map_or(1, |l| l.0 - 1)
        ));
    }
    after.apply(old, compile)
}

/// Whether there is something in the actions that is not shown.
fn has_java(agent: &AgentOptions) -> bool {
    !agent.has_simple_actions() && agent.actions.len() > ACTION_START.len()
}

/// Give agents other options, search conditions and simple actions, each with its note
/// ID and its text as [`DesignSource::text`] returns it. The code of an agent is not in
/// it. Numbers and dates in formulas follow `locale`.
///
/// The signature is removed, so agents have to be signed again before they run. Returns
/// an error, and never a partial result, if something in a text cannot be written. Only
/// ODS 55 can be written.
pub fn change_agents(
    db: &Database,
    agents: &[(u32, String)],
    locale: &Locale,
    changed: Timedate,
) -> Result<Vec<u8>> {
    check_version(db, "agent")?;
    let mut changed = next_time(db, changed)?;
    let mut image = Image::new(db, Some(changed))?;
    let mut count = 0;
    for (id, text) in agents {
        let note = find_note(db, *id, "agent")?;
        let source = db.design_source(&note);
        let source = source.filter(|s| s.kind == DesignKind::Agent);
        let source = source.ok_or_else(|| refuse("agent", format!("note {id:X} is no agent")))?;
        let title = &source.title;
        let error = |detail: String| refuse(title, detail);
        let old = source.agent.clone().unwrap_or_default();
        let compile = |text: &str| compile_text(text, locale, changed);
        let new = new_options(&source, text, &compile).map_err(error)?;
        if new == old {
            continue;
        }
        if count > 0 {
            changed = image.tick().unwrap_or(changed);
        }
        count += 1;
        let mut record = Record::read(db, &note, title)?;
        record.take_items(&["$Signature"]);
        record.count_version(changed);
        if new.is_private() != old.is_private() {
            record.mark_private(new.is_private());
        }
        let mut added = Vec::new();
        let olds = option_items(&old);
        for (item, before) in option_items(&new).into_iter().zip(olds) {
            if item.data != before.data {
                put(&mut record, item, &mut added)?;
            }
        }
        if new.has_simple_actions() && new.actions != old.actions {
            // Designer has the kind of the first action here.
            let data = Some(SIMPLE.to_le_bytes().to_vec());
            let kind = AgentItem {
                name: KIND,
                kind: TYPE_NUMBER,
                flags: ITEM_SUMMARY | ITEM_SIGN,
                data,
            };
            put(&mut record, kind, &mut added)?;
        }
        // Notes does not count it as another version if an agent is switched on or off.
        let without_switch = |agent: &AgentOptions| AgentOptions {
            switches: agent.switches.replace('E', ""),
            ..agent.clone()
        };
        if without_switch(&old) != without_switch(&new) {
            put(&mut record, version_item(changed), &mut added)?;
        }
        repair_compiled(&mut record, &mut added);
        let sequence = record.sequence_number();
        add_own_items(&mut image, &mut record, &added, sequence)?;
        store_in(&mut image, &note, record)?;
    }
    design_changed(&mut image, changed)?;
    image.finish()
}

/// The DXL import of Notes gives this item a wrong name in some agents.
fn repair_compiled(record: &mut Record, added: &mut Vec<OwnItem<'static>>) {
    if !record.take_items(&[ACTION_COMPILED_WRONG]).is_empty() {
        added.push((
            ACTION_COMPILED,
            TYPE_ACTION_COMPILED,
            ITEM_SIGN,
            ACTION_START.to_vec(),
        ));
    }
}

/// An item of an agent. `None` if it does not need it.
struct AgentItem {
    name: &'static str,
    kind: u16,
    flags: u16,
    data: Option<Vec<u8>>,
}

fn put(record: &mut Record, item: AgentItem, added: &mut Vec<OwnItem<'static>>) -> Result<()> {
    let is_present = record.has(|name| name == item.name);
    match item.data {
        None => {
            record.take_items(&[item.name]);
        }
        Some(data) if is_present => record.replace_data(item.name, |_| Some(data))?,
        Some(data) => added.push((item.name, item.kind, item.flags, data)),
    }
    Ok(())
}

pub(crate) fn version_data(changed: Timedate) -> Vec<u8> {
    [changed.inner_0, changed.inner_1]
        .map(u32::to_le_bytes)
        .concat()
}

fn version_item(changed: Timedate) -> AgentItem {
    AgentItem {
        name: VERSION,
        kind: TYPE_TIME,
        flags: ITEM_SUMMARY | ITEM_SIGN,
        data: Some(version_data(changed)),
    }
}

fn option_items(agent: &AgentOptions) -> Vec<AgentItem> {
    let item = |name, kind, flags, data| AgentItem {
        name,
        kind,
        flags,
        data,
    };
    let signed = ITEM_SUMMARY | ITEM_SIGN;
    let text = |name, text: Option<&str>| item(name, TYPE_TEXT, signed, text.map(encode_lmbcs));
    let data = |name, kind, data: &[u8]| item(name, kind, ITEM_SIGN, Some(data.to_vec()));
    let trigger = agent
        .info
        .get(2..4)
        .map_or(0, |b| u16::from_le_bytes([b[0], b[1]]));
    let level = agent
        .restricted
        .map(|n| f64::from(n).to_le_bytes().to_vec());
    vec![
        data("$AssistInfo", TYPE_INFO, &agent.info),
        data("$AssistQuery", TYPE_QUERY, &agent.query),
        data(ACTION, TYPE_ACTION, &agent.actions),
        text("$AssistFlags", Some(&agent.switches)),
        text("$AssistTrigger", Some(&trigger.to_string())),
        text("$Flags", Some(&agent.flags)),
        text("$FlagsExt", Some(&agent.more_flags)),
        text("$MachineName", agent.machine.as_deref()),
        text("$OnBehalfOf", agent.behalf.as_deref()),
        text("$PublicAccess", agent.public_access.then_some("1")),
        item("$Restricted", TYPE_NUMBER, signed, level),
    ]
}

/// A new agent with simple actions.
pub(crate) struct NewAgent {
    text: String,
}

/// The usual options of a new agent: started in the menu, for the selected documents.
fn new_agent() -> AgentOptions {
    let mut info = vec![0; 102];
    info[..6].copy_from_slice(&[1, 0, 4, 0, 4, 0]);
    AgentOptions {
        info,
        switches: "sE".into(),
        flags: "f3".into(),
        restricted: Some(1),
        query: vec![0x81, 6, 0, 0, 0, 0],
        actions: Vec::new(),
        ..AgentOptions::default()
    }
}

impl NewAgent {
    pub(crate) fn parse(text: &str) -> Outcome<Self> {
        let parts = AgentText::read(text)?;
        check_lines(&parts.head)?;
        if parts.sections[2].as_ref().map_or(true, Vec::is_empty) {
            return Err(format!(
                "the section '{}' is missing; an agent with a formula or LotusScript begins \
                 with a file for its code, with the extension .formula or .lss",
                AgentOptions::ACTIONS_HEADING
            ));
        }
        Ok(Self {
            text: text.to_owned(),
        })
    }

    /// All items except for the title, the comment and the data of the last run.
    pub(crate) fn items(
        &self,
        locale: &Locale,
        created: Timedate,
    ) -> Outcome<Vec<OwnItem<'static>>> {
        let compile = |text: &str| compile_text(text, locale, created);
        let agent = AgentText::read(&self.text)?.apply(&new_agent(), &compile)?;
        let items = option_items(&agent).into_iter();
        let mut out: Vec<OwnItem<'_>> = items
            .filter_map(|i| Some((i.name, i.kind, i.flags, i.data?)))
            .collect();
        let start = ACTION_START.to_vec();
        out.push((ACTION_COMPILED, TYPE_ACTION_COMPILED, ITEM_SIGN, start));
        let signed = ITEM_SUMMARY | ITEM_SIGN;
        out.push((VERSION, TYPE_TIME, signed, version_data(created)));
        out.push(("$AssistLastRun", TYPE_TIME, ITEM_SUMMARY, vec![0; 8]));
        for (name, number) in [(KIND, SIMPLE), ("$AssistDocCount", 0.0)] {
            out.push((name, TYPE_NUMBER, signed, number.to_le_bytes().to_vec()));
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        check_element_file, check_new_element, create_database, create_design,
        replace_element_file, NewDesign, NewKind,
    };

    const TIME: Timedate = Timedate {
        inner_0: 6_000_000,
        inner_1: 2_470_000,
    };
    const TEXT: &str = "\
title: Clean up
alias: cleanup
comment: Every night

---- agent ----
enabled: no
trigger: scheduled
schedule: every day at 01:00
weekends: no
runs on: \"CN=Hub/O=Demo\"
documents: all documents

---- search ----
folder \"All\"
created before the last 30 days

---- simple actions ----
set field \"Status\" to \"old\"
send mail message
    to formula:
        SendTo
    subject: \"Old\"
move to folder \"Archive\"
";

    fn create(kind: NewKind, text: &str) -> Result<Vec<u8>> {
        let empty = create_database("Test", TIME).unwrap();
        let new = NewDesign {
            kind,
            title: "Clean up",
            contents: text.as_bytes(),
        };
        let db = Database::open(&empty).unwrap();
        create_design(&db, &[new], &Locale::us(), TIME).map(|r| r.0)
    }

    fn agent_of(raw: &[u8]) -> (u32, DesignSource) {
        let db = Database::open(raw).unwrap();
        let notes = db.enumerate_notes().unwrap().notes;
        let mut agents = notes
            .iter()
            .filter_map(|n| Some((n.rrv_identifier, db.design_source(n)?)));
        agents.next().unwrap()
    }

    /// The data of all items with this name.
    fn find_note_items(raw: &[u8], name: &str) -> Vec<Vec<u8>> {
        let db = Database::open(raw).unwrap();
        let names = db.bucket_descriptor_block().unwrap().unwrap();
        let (id, _) = agent_of(raw);
        let note = find_note(&db, id, "agent").unwrap();
        let items = db.note_items_walk(&note).items;
        let named = items.iter().filter(|i| names.name(i.name_id) == Some(name));
        named.map(|i| i.data().to_vec()).collect()
    }

    fn change(raw: &[u8], number: usize, text: &str) -> Result<Option<Vec<u8>>> {
        let db = Database::open(raw).unwrap();
        let (id, _) = agent_of(raw);
        let new = replace_element_file(&db, id, number, text.as_bytes(), &Locale::us(), TIME)?;
        Ok(new.bytes)
    }

    #[test]
    fn new_agent_with_simple_actions() {
        let raw = create(NewKind::SimpleAgent, TEXT).unwrap();
        let (_, source) = agent_of(&raw);
        assert_eq!(source.text(None), TEXT);
        assert_eq!(source.problems, [""; 0]);
        assert!(source.codes.is_empty());
        assert_eq!(find_note_items(&raw, "$AssistTrigger"), [b"1".to_vec()]);
        assert_eq!(find_note_items(&raw, KIND), [(-1f64).to_le_bytes()]);

        let text = TEXT.replace("---- simple actions ----", "---- actions ----");
        assert!(create(NewKind::SimpleAgent, &text).is_err());
        let (without, _) = TEXT.split_once("---- simple").unwrap();
        assert!(create(NewKind::SimpleAgent, without).is_err());
        let only = "---- simple actions ----\nrun formula:\n    SELECT @All\n";
        assert!(create(NewKind::SimpleAgent, only).is_err());
    }

    #[test]
    fn change_and_change_back() {
        let raw = create(NewKind::SimpleAgent, TEXT).unwrap();
        assert!(change(&raw, 0, TEXT).unwrap().is_none());
        let version = |raw: &[u8]| find_note_items(raw, VERSION);
        let text = TEXT
            .replace("every day at 01:00", "every 2 hours, from 08:00 to 17:00")
            .replace("folder \"All\"\n", "form \"A\", \"B\"\n")
            .replace("move to folder \"Archive\"\n", "")
            .replace(
                "runs on: \"CN=Hub/O=Demo\"\n",
                "runs on: choose when enabled\n",
            );
        let new = change(&raw, 0, &text).unwrap().unwrap();
        assert_eq!(agent_of(&new).1.text(None), text);
        assert!(find_note_items(&new, "$MachineName").is_empty());
        assert_ne!(version(&new), version(&raw));
        let back = change(&new, 0, TEXT).unwrap().unwrap();
        assert_eq!(agent_of(&back).1.agent, agent_of(&raw).1.agent);

        // Only switched on: the same version, as for Notes.
        let on = TEXT.replace("enabled: no", "enabled: yes");
        let new = change(&raw, 0, &on).unwrap().unwrap();
        assert_eq!(agent_of(&new).1.text(None), on);
        assert_eq!(version(&new), version(&raw));
    }

    #[test]
    fn private_agents() {
        let class = |raw: &[u8]| {
            let (id, source) = agent_of(raw);
            let db = Database::open(raw).unwrap();
            let note = find_note(&db, id, "agent").unwrap();
            let agent = source.agent.unwrap();
            (note.header.note_class.0, agent.switches, agent.flags)
        };
        let named = |class: u16, switches: &str, flags: &str| {
            (class, switches.to_owned(), flags.to_owned())
        };
        let text = TEXT.replace("enabled: no\n", "enabled: yes\nprivate: yes\n");
        let private = create(NewKind::SimpleAgent, &text).unwrap();
        assert_eq!(class(&private), named(0x1200, "sEP", "f3SV"));
        assert!(agent_of(&private).1.text(None).contains("\nprivate: yes\n"));
        let shared = change(&private, 0, &text.replace("private: yes\n", ""));
        let shared = shared.unwrap().unwrap();
        assert_eq!(class(&shared), named(0x0200, "sE", "f3S"));
        let private = change(&shared, 0, &text).unwrap().unwrap();
        assert_eq!(class(&private), named(0x1200, "sEP", "f3SV"));

        // The same for one with a script.
        let code = create(NewKind::LotusScriptAgent, "Sub Initialize\nEnd Sub").unwrap();
        let text = agent_of(&code).1.text(None) + "private: yes\n";
        let private = change(&code, 1, &text).unwrap().unwrap();
        assert_eq!(class(&private).0, 0x1200);
        assert_eq!(agent_of(&private).1.codes, agent_of(&code).1.codes);
    }

    #[test]
    fn options_of_agents_with_code() {
        for (kind, code) in [
            (NewKind::FormulaAgent, "FIELD A := 1;\nSELECT @All"),
            (NewKind::LotusScriptAgent, "Sub Initialize\nEnd Sub"),
        ] {
            let raw = create(kind, code).unwrap();
            let (_, source) = agent_of(&raw);
            let old = source.text(None);
            let text = old.replace(
                "trigger: action menu selection",
                "trigger: scheduled\nschedule: every hour\nruns on: any server",
            );
            let new = change(&raw, 1, &text).unwrap().unwrap();
            let (_, changed) = agent_of(&new);
            assert_eq!(changed.text(None), text);
            assert_eq!(changed.codes, source.codes);
            // The code is still the first file.
            assert!(change(&new, 0, &source.codes[0].source).unwrap().is_none());

            let simple = format!("{text}\n---- simple actions ----\nmark document read\n");
            assert!(change(&raw, 1, &simple).is_err());
            assert!(change(&raw, 2, &text).is_err());
            let other = old.replace("title: Clean up", "title: Other");
            let new = change(&raw, 1, &other).unwrap().unwrap();
            assert_eq!(agent_of(&new).1.title, "Other");
            let short = "---- agent ----\nenabled: no\n";
            assert!(change(&raw, 1, short).unwrap().is_some());
        }
        let raw = create(NewKind::FormulaAgent, "SELECT @All").unwrap();
        let text = agent_of(&raw).1.text(None) + "formula: selects documents\n";
        let new = change(&raw, 1, &text).unwrap().unwrap();
        assert_eq!(agent_of(&new).1.text(None), text);
        assert_eq!(agent_of(&new).1.codes[0].source, "SELECT @All");
    }

    #[test]
    fn problems_have_their_place() {
        let raw = create(NewKind::SimpleAgent, TEXT).unwrap();
        let db = Database::open(&raw).unwrap();
        let (id, _) = agent_of(&raw);
        for (from, to, line) in [
            ("every day at 01:00", "every day", 7),
            ("folder \"All\"", "folder All", 13),
            ("move to folder", "move into folder", 22),
            ("SendTo", "@Nothing(SendTo)", 20),
            ("SendTo", "@UpperCase(SendTo", 20),
            ("---- search ----", "---- searches ----", 12),
        ] {
            let text = TEXT.replace(from, to);
            let found = check_element_file(&db, id, 0, &text, &Locale::us(), TIME).unwrap();
            let lines: Vec<_> = found.iter().map(|p| p.line).collect();
            assert_eq!(lines, [line], "{to}: {found:?}");
            let text = text.replacen("Clean up", "Other", 1);
            let text = text.replacen("cleanup", "another", 1);
            let new = NewDesign {
                kind: NewKind::SimpleAgent,
                title: "Other",
                contents: text.as_bytes(),
            };
            let found = check_new_element(&db, &new, &Locale::us(), TIME).unwrap();
            let lines: Vec<_> = found.iter().map(|p| p.line).collect();
            assert_eq!(lines, [line], "new, {to}: {found:?}");
        }
    }
}
