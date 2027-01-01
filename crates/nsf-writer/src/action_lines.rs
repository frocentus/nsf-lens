//! Change the actions of forms and views as their text shows them.

use std::collections::{BTreeMap, HashSet};

use nsf_core::{
    encode_lmbcs, Action, ActionBar, ActionClick, CodeLanguage, Database, DesignCode, DesignKind,
    DesignSource, FieldKind, Formula, Locale, NoteClass, Result, Timedate,
};

use crate::codes::compiled_items;
use crate::design::design_changed;
use crate::edit::{check_version, find_note, next_time, refuse, store_in, Encoded, Image};
use crate::events::{event_of_new, event_records, is_button_event, NewEvent};
use crate::form_lines::font_family;
use crate::lotusscript::designer_source_of;
use crate::record::Record;
use crate::scripts::TYPE_ACTION_COMPILED;
use crate::simple_actions;

const ACTIONS: &str = "$V5ACTIONS";
/// The same for older clients. Designer no longer writes it.
const OLD_ACTIONS: &str = "$ACTIONS";
const HEADING: &str = "---- actions ----";
/// Notes has at most 64 KB in an item.
const MAX_VALUE: usize = 64_000;

type Outcome<T> = std::result::Result<T, String>;

/// The actions that an element should have.
#[derive(Debug, Clone, Default)]
pub struct ActionChanges {
    /// All options of the bar with their values.
    options: Vec<(String, String)>,
    lines: Vec<ActionLine>,
    /// New formulas for the images of the bar, each with its option.
    images: Vec<(String, String)>,
    /// How many actions the element had.
    count: usize,
    /// Are these the shared actions themselves, and not copies of them?
    is_own: bool,
}

#[derive(Debug, Clone, Default)]
struct ActionLine {
    /// The number of the action that it was, from 0.
    old: Option<usize>,
    title: String,
    properties: String,
    /// Formulas that are added or removed.
    formulas: Vec<(String, Option<String>)>,
    /// What a new action does.
    code: Option<(CodeLanguage, String)>,
    /// JavaScript of a new action, instead of another code.
    events: Vec<NewEvent>,
    /// The number of a shared action that is added as a copy.
    shared: Option<u16>,
    /// The number that a new shared action gets, if the text tells it.
    given: Option<u16>,
    /// What the text shows of its codes. They have to be those of the shared action.
    copied: Vec<CodeSection>,
}

/// How Designer makes a new bar. These are the options that do not have their usual value.
const NEW_BAR: [(&str, &str); 5] = [
    ("bar background", "#f0f0f0"),
    ("bar line", "single, black"),
    ("bar border", "solid 0px 0px 1px 0px, black"),
    ("button font", "default, system color"),
    ("button background", "#f0f0f0"),
];

/// The heading of the formula for an image of the bar, without the dashes.
fn image_heading(option: &str) -> String {
    format!("{}, {option} (formula)", ActionBar::PLACE)
}

/// The option whose image the formula below this heading chooses.
fn option_of_image(heading: &str) -> Option<&'static str> {
    let mut options = ActionBar::IMAGES.into_iter();
    options.find(|o| image_heading(o) == heading)
}

/// The event of the formula for the title of the menu that an action is in.
const MENU_LABEL: &str = "parent label";

/// A shared action, and what it does.
pub(crate) struct SharedAction {
    action: Action,
    codes: Vec<DesignCode>,
}

/// The title without the menus in front of it.
fn without_menu(title: &str) -> &str {
    title.rsplit('\\').next().unwrap_or(title)
}

impl SharedAction {
    /// The copy that a form or view gets.
    ///
    /// Notes takes everything from the shared action, except for the menu in front of the title
    /// and its label. So a text that says something else is refused.
    fn copy(&self, number: u16, line: &ActionLine) -> Outcome<Action> {
        let own = self.action.properties();
        let short = format!("shared action {number}");
        if line.properties != short && line.properties != own {
            return Err(format!(
                "in the shared actions, its properties are ({own}), and Notes uses these; \
                 '({short})' is enough"
            ));
        }
        for section in &line.copied {
            let heading = &section.heading;
            let is_it = |c: &&DesignCode| {
                one_line(&c.event) == section.event && c.language == section.language
            };
            let Some(code) = self.codes.iter().find(is_it) else {
                return Err(format!(
                    "remove the section '{heading}': shared action {number} has no such code, and \
                     Notes uses the shared action"
                ));
            };
            if !crate::codes::same_text(&code.source, &section.text) {
                return Err(format!(
                    "the section '{heading}' is different in shared action {number}, and Notes \
                     uses the shared action; change the code there, or remove the section here"
                ));
            }
        }
        let mut copy = self.action.clone();
        if one_line(&copy.title()) != one_line(&line.title) {
            copy.set_title(&line.title)?;
        }
        Ok(copy)
    }
}

impl ActionChanges {
    /// Are there other actions, or are they in another order?
    fn is_moved(&self) -> bool {
        let old = self.lines.iter().map(|l| l.old);
        !old.eq((0..self.count).map(Some))
    }

    /// The bar with the changes. `compile` makes the formulas.
    fn apply(
        &self,
        old: &ActionBar,
        shared: &[SharedAction],
        last: u16,
        compile: &dyn Fn(&str) -> Outcome<Vec<u8>>,
    ) -> Outcome<ActionBar> {
        let mut out = old.clone();
        for (name, value) in &self.options {
            out.set_option(name, value, font_family)?;
        }
        for (option, text) in &self.images {
            let formula = compile(text).map_err(|e| format!("{}: {e}", image_heading(option)))?;
            out.set_image_formula(option, &formula)?;
        }
        out.actions.clear();
        for line in &self.lines {
            let action = line.action(old, shared, compile);
            let fail = |e| format!("action \"{}\": {e}", line.title);
            out.actions.push(action.map_err(fail)?);
        }
        if self.is_own {
            self.share_new(&mut out, last)?;
        }
        Ok(out)
    }

    /// Give new shared actions their numbers. `last` is the highest one that the database
    /// knows: an old copy must not become one of the new action.
    fn share_new(&self, bar: &mut ActionBar, last: u16) -> Outcome<()> {
        let given = self.lines.iter().filter_map(|l| l.given).max();
        let mut last = last.max(bar.last_number()).max(given.unwrap_or(0));
        let lines = self.lines.iter().zip(&mut bar.actions);
        for (line, action) in lines.filter(|l| l.0.old.is_none()) {
            let next = || last.checked_add(1).ok_or("there is no free number left");
            let number = line.given.map_or_else(next, Ok)?;
            action.share(number);
            last = last.max(number);
        }
        let mut numbers = HashSet::new();
        for number in bar.actions.iter().filter_map(Action::number) {
            if !numbers.insert(number) {
                return Err(format!(
                    "there are two shared actions with the number {number}"
                ));
            }
        }
        if self.is_moved() {
            bar.set_last_number(bar.last_number().max(last))?;
        }
        Ok(())
    }
}

impl ActionLine {
    fn action(
        &self,
        old: &ActionBar,
        shared: &[SharedAction],
        compile: &dyn Fn(&str) -> Outcome<Vec<u8>>,
    ) -> Outcome<Action> {
        let mut formulas = Vec::new();
        for (event, text) in &self.formulas {
            let formula = text
                .as_ref()
                .map(|text| compile(text).map_err(|e| format!("{event}: {e}")));
            formulas.push((event, formula.transpose()?));
        }
        if let Some(number) = self.shared {
            // A database can have several elements with shared actions.
            let mut all = shared
                .iter()
                .filter(|s| s.action.number() == Some(number))
                .peekable();
            let first = all.peek();
            let first = first.ok_or_else(|| format!("there is no shared action {number}"))?;
            let first = one_line(&first.action.title());
            let is_same = |s: &&SharedAction| {
                let own = one_line(&s.action.title());
                one_line(without_menu(&own)) == one_line(without_menu(&self.title))
            };
            let mut copies = all.filter(is_same).map(|s| s.copy(number, self));
            let Some(copy) = copies.next() else {
                return Err(format!(
                    "the title of shared action {number} is \"{first}\"; only the menu in front \
                     of it can be another one"
                ));
            };
            let mut copy = copy.or_else(|e| copies.find_map(|c| c.ok()).ok_or(e))?;
            for (event, formula) in &formulas {
                copy.set_formula(event, formula.as_deref())?;
            }
            return Ok(copy);
        }
        let mut action = match (self.old.and_then(|n| old.actions.get(n)), &self.code) {
            (Some(action), _) => action.clone(),
            (None, code) => {
                let click = match code {
                    None if !self.events.is_empty() => {
                        ActionClick::JavaScript(event_records(&self.events).concat())
                    }
                    None => ActionClick::Command,
                    Some((CodeLanguage::Formula, text)) if text.is_empty() => {
                        ActionClick::Formula(Vec::new())
                    }
                    Some((CodeLanguage::Formula, text)) => ActionClick::Formula(compile(text)?),
                    Some((CodeLanguage::SimpleAction, text)) => {
                        ActionClick::SimpleActions(simple_actions::with(&[], text, compile)?)
                    }
                    Some((_, text)) => {
                        let text = designer_source_of(&text.replace("\r\n", "\n"), Some("BUTTON"))?;
                        let mut text = [&encode_lmbcs(&text)[..], &[0]].concat();
                        text.resize(text.len().next_multiple_of(2), 0);
                        ActionClick::LotusScript(text)
                    }
                };
                // The formula to hide it is not there yet.
                let mut properties = Action::new(&self.title, "", click.clone());
                if formulas.is_empty() || properties.is_err() {
                    properties = Action::new(&self.title, &self.properties, click);
                }
                properties?
            }
        };
        if one_line(&action.title()) != one_line(&self.title) {
            action.set_title(&self.title)?;
        }
        // That of the image needs the property first.
        let (images, others): (Vec<_>, Vec<_>) =
            formulas.iter().partition(|f| f.0 == Action::IMAGE_EVENT);
        for (event, formula) in others {
            action.set_formula(event, formula.as_deref())?;
        }
        action.set_properties(&self.properties)?;
        for (event, formula) in images {
            action.set_formula(event, formula.as_deref())?;
        }
        if action.needs_image_formula() {
            return Err(format!(
                "'image by a formula' needs a section '---- action {}, {} (formula) ----'",
                one_line(&self.title),
                Action::IMAGE_EVENT
            ));
        }
        Ok(action)
    }
}

/// What was edited in the actions of an element.
pub(crate) struct EditedActions {
    /// The text without the actions and their codes.
    pub rest: String,
    pub changes: Option<ActionChanges>,
    /// The numbers of codes in [`DesignSource::codes`] with their new text.
    pub codes: Vec<(usize, String)>,
}

/// Can the actions of this element be changed as text?
pub(crate) fn can_have_actions(source: &DesignSource) -> bool {
    use DesignKind::*;
    let is_old = |c: &nsf_core::DesignCode| c.place.starts_with("action ");
    match source.kind {
        SharedActions => source.actions.is_some(),
        Form | Subform | Page | View | Folder => {
            source.actions.is_some() || !source.codes.iter().any(is_old)
        }
        _ => false,
    }
}

/// A section with a code of an action.
#[derive(Debug, Clone)]
struct CodeSection {
    /// The title of the action, on one line.
    title: String,
    event: String,
    language: CodeLanguage,
    heading: String,
    text: String,
}

/// A line such as `action 2: "Send" (icon 5)`.
struct EditedLine<'a> {
    /// The line of the text.
    at: usize,
    number: Option<usize>,
    title: &'a str,
    properties: &'a str,
}

/// Take the actions out of an edited text.
pub(crate) fn take_actions(source: &DesignSource, edited: &str) -> Outcome<EditedActions> {
    let lines: Vec<&str> = edited.split_inclusive('\n').collect();
    let heading = lines.iter().position(|l| l.trim_end() == HEADING);
    let mut out = EditedActions {
        rest: String::new(),
        changes: None,
        codes: Vec::new(),
    };
    if !can_have_actions(source) {
        if heading.is_some() {
            return Err("the actions of this element cannot be changed as text".into());
        }
        edited.clone_into(&mut out.rest);
        return Ok(out);
    }
    let is_new = source.actions.is_none() && heading.is_some();
    let is_heading = |l: &&str| l.starts_with("---- ") && l.trim_end().ends_with(" ----");
    let end = heading.map(|h| {
        let after = lines[h + 1..].iter().position(is_heading);
        after.map_or(lines.len(), |a| h + 1 + a)
    });
    let present = source
        .actions
        .as_ref()
        .map_or_else(String::new, ActionBar::text);
    let section: Vec<(usize, &str)> = match (heading, end) {
        (Some(start), Some(end)) => {
            let lines = lines[start + 1..end].iter();
            let lines = lines
                .enumerate()
                .map(|(i, l)| (start + 2 + i, l.trim_end()));
            lines.collect()
        }
        // Texts from before had no such section.
        _ => present.lines().enumerate().collect(),
    };
    let (mut options, new) = read_lines(&section)?;
    // Texts that were exported always have the background. Without it, somebody has written
    // a new bar and left its look to the program.
    let has_look = section.iter().any(|l| {
        let name = l.1.split(':').next().map(str::trim);
        ActionBar::options().any(|o| Some(o.0) == name)
    });
    if is_new && !has_look {
        for (name, value) in NEW_BAR {
            let mut own = options.iter_mut().filter(|o| o.0 == name);
            own.by_ref().for_each(|o| value.clone_into(&mut o.1));
        }
    }

    // The sections with the codes of actions, which can be old or new ones.
    let old: Vec<Action> = source
        .actions
        .iter()
        .flat_map(|a| a.actions.clone())
        .collect();
    let mut titles: Vec<String> = old.iter().map(|a| one_line(&a.title())).collect();
    titles.extend(new.iter().map(|l| one_line(l.title)));
    let others: HashSet<String> = {
        let is_action = |i: &usize| source.action_codes.iter().any(|r| r.contains(i));
        let others = source.codes.iter().enumerate();
        let others = others.filter(|(i, _)| !is_action(i));
        others.map(|(_, code)| code.heading()).collect()
    };
    let mut sections: Vec<CodeSection> = Vec::new();
    let mut in_action = false;
    let mut images: Vec<(String, String)> = Vec::new();
    let mut in_image = false;
    let taken = heading.unwrap_or(0)..end.unwrap_or(0);
    for (i, line) in lines.iter().enumerate() {
        if taken.contains(&i) {
            continue;
        }
        let name = line.trim_end().strip_prefix("---- ");
        if let Some(name) = name.and_then(|n| n.strip_suffix(" ----")) {
            in_image = false;
            if others.contains(name) {
                in_action = false;
            } else if name == "actions" {
                return Err(format!("line {}: the actions are there twice", i + 1));
            } else if let Some(option) = option_of_image(name) {
                if images.iter().any(|i| i.0 == option) {
                    return Err(format!("the section '{name}' is there twice"));
                }
                images.push((option.to_owned(), String::new()));
                (in_action, in_image) = (false, true);
                continue;
            } else if let Some(section) = code_section(source, &titles, name)? {
                in_action = true;
                sections.push(section);
                continue;
            }
        }
        if let Some(image) = images.last_mut().filter(|_| in_image) {
            image.1 += line;
            continue;
        }
        match sections.last_mut().filter(|_| in_action) {
            Some(section) => section.text += line,
            None => out.rest += line,
        }
    }

    check_images(&options, &mut images, &lines)?;
    let matched = match_lines(&old, &new, &sections, source)?;
    let mut changes = ActionChanges {
        options,
        images,
        is_own: source.kind == DesignKind::SharedActions,
        count: old.len(),
        ..ActionChanges::default()
    };
    let owners = owners(&new, &matched, &sections)?;
    let mut sections: Vec<Option<CodeSection>> = sections.into_iter().map(Some).collect();
    let done = repeated_codes(
        source,
        &old,
        (&new, &matched),
        &mut sections,
        &mut out.codes,
    )?;
    for (n, (line, found)) in new.iter().zip(&matched).enumerate() {
        let title = one_line(line.title);
        let fail = |e: String| format!("line {}: {e}", line.at);
        let is_done = found.is_some_and(|n| done.contains(&n));
        let before = found.map(|n| one_line(&old[n].title()));
        let is_own = |s: &CodeSection| s.title == title || Some(&s.title) == before.as_ref();
        let own = sections.iter_mut().zip(&owners);
        let own = own.filter(|(s, owner)| {
            !is_done && s.as_ref().is_some_and(is_own) && owner.map_or(true, |o| o == n)
        });
        let own: Vec<CodeSection> = own.filter_map(|(s, _)| s.take()).collect();
        let mut changed = ActionLine {
            old: *found,
            title: line.title.to_owned(),
            properties: line.properties.to_owned(),
            ..ActionLine::default()
        };
        let is_copy = |a: &&Action| a.is_shared() && source.kind != DesignKind::SharedActions;
        let copy = found.map(|n| &old[n]).filter(is_copy);
        let count = out.codes.len();
        match found {
            Some(_) if is_done => {}
            // One that was added has no sections until the text is read again.
            Some(_) if copy.is_some() && own.is_empty() => {}
            Some(n) => own_codes(source, *n, own, &mut changed, &mut out.codes)?,
            None => {
                if changes.is_own {
                    let (number, others) = Action::split_number(line.properties).map_err(fail)?;
                    let is_same = |a: &(usize, &Action)| {
                        !matched.contains(&Some(a.0)) && one_line(&a.1.title()) == title
                    };
                    let mut before = old.iter().enumerate();
                    let before = before.find(is_same).and_then(|a| a.1.number());
                    if let (None, Some(before)) = (number, before) {
                        return Err(fail(format!(
                            "write 'shared action {before}' into its properties: forms and views \
                             know the action by this number"
                        )));
                    }
                    (changed.given, changed.properties) = (number, others);
                }
                new_codes(own, &mut changed).map_err(fail)?;
            }
        }
        if let Some(action) = copy {
            let number = line.properties.split(", ").next();
            let all = action.properties();
            let is_short = number == Some(line.properties) && all.split(", ").next() == number;
            changed.properties = all;
            let own = one_line(&action.title());
            let is_of_menu = |event: &str| event == MENU_LABEL;
            let mut codes = out.codes[count..].iter();
            let is_same = one_line(without_menu(&own)) == one_line(without_menu(&title))
                && (is_short || changed.properties == line.properties)
                && changed.formulas.iter().all(|f| is_of_menu(&f.0))
                && codes.all(|c| is_of_menu(&source.codes[c.0].event));
            if !is_same {
                return Err(fail(
                    "this is the copy of a shared action, and Notes uses the shared action; \
                     change it there, or remove it here. Only the menu in front of its title \
                     belongs to the copy"
                        .into(),
                ));
            }
        }
        changes.lines.push(changed);
    }
    if let Some(section) = sections.iter().flatten().next() {
        return Err(format!(
            "the action '{}' is not in the section 'actions', but the section '{}' is still there",
            section.title, section.heading
        ));
    }
    check(source, &section, &new, &changes)?;
    if is_new || changes.is_different(source, &present)? {
        out.changes = Some(changes);
    }
    Ok(out)
}

impl ActionChanges {
    /// Has the element other actions after the changes? `present` is their text.
    fn is_different(&self, source: &DesignSource, present: &str) -> Outcome<bool> {
        let has_formulas = |l: &ActionLine| !l.formulas.is_empty();
        let has_others = self.is_moved() || !self.images.is_empty();
        if has_others || self.lines.iter().any(has_formulas) {
            return Ok(true);
        }
        let Some(old) = &source.actions else {
            return Ok(false);
        };
        Ok(self.apply(old, &[], 0, &|_| Ok(vec![0; 2]))?.text() != present)
    }
}

/// Whether the images of the bar fit the sections with their formulas. `new` are those that
/// the element does not have yet.
fn check_images(
    options: &[(String, String)],
    new: &mut [(String, String)],
    lines: &[&str],
) -> Outcome<()> {
    for (_, text) in new.iter_mut() {
        text.truncate(text.trim_end().len());
    }
    for option in ActionBar::IMAGES {
        let value = options.iter().find(|o| o.0 == option);
        let is_computed = value.is_some_and(|o| ActionBar::is_computed_image(&o.1));
        let heading = image_heading(option);
        let line = format!("---- {heading} ----");
        let has_section = lines.iter().any(|l| l.trim_end() == line);
        if is_computed && !has_section {
            return Err(format!("'{option}: by a formula' needs a section '{line}'"));
        }
        if !is_computed && has_section {
            return Err(format!(
                "the section '{heading}' needs the line '{option}: by a formula'"
            ));
        }
        if new.iter().any(|i| i.0 == option && i.1.trim().is_empty()) {
            return Err(format!("{heading}: the code is missing"));
        }
    }
    Ok(())
}

/// The actions in the text of a view that does not exist yet.
pub(crate) fn new_view_actions(text: &str) -> Outcome<EditedActions> {
    let nothing = DesignSource::empty(DesignKind::View, String::new());
    take_actions(&nothing, &text.replace("\r\n", "\n"))
}

/// The options of the bar and the lines of the actions.
#[allow(clippy::type_complexity)]
fn read_lines<'a>(
    section: &[(usize, &'a str)],
) -> Outcome<(Vec<(String, String)>, Vec<EditedLine<'a>>)> {
    let usual = ActionBar::options().map(|(name, usual)| (name.to_owned(), usual.to_owned()));
    let mut options: Vec<(String, String)> = usual.collect();
    let mut given = HashSet::new();
    let mut lines = Vec::new();
    for (at, line) in section {
        if line.trim().is_empty() {
            continue;
        }
        let fail = |detail: String| Err(format!("line {at}: {detail}"));
        let Some((name, value)) = line.split_once(':') else {
            return fail(
                "a line with an option of the bar or an action is expected, such as 'action 1: \
                 \"New\"'"
                    .into(),
            );
        };
        let (name, value) = (name.trim(), value.trim());
        if let Some(number) = name.strip_prefix("action") {
            let Some((title, properties)) = Action::split_line(value) else {
                return fail(
                    "the title of an action is in quotation marks and its properties are in \
                     parentheses, as in 'action 1: \"New\" (icon 5)'"
                        .into(),
                );
            };
            let number = number.trim().parse::<usize>().ok();
            lines.push(EditedLine {
                at: *at,
                number: number.and_then(|n| n.checked_sub(1)),
                title,
                properties,
            });
            continue;
        }
        if name.starts_with("column ") {
            return fail(format!("columns belong above the line '{HEADING}'"));
        }
        let Some(option) = options.iter_mut().find(|o| o.0 == name) else {
            let names: Vec<String> = ActionBar::options().map(|o| format!("'{}'", o.0)).collect();
            let names = names.join(", ");
            return fail(format!(
                "'{name}' is no option of the bar; possible are {names}"
            ));
        };
        if !given.insert(name) {
            return fail(format!("'{name}' is there twice"));
        }
        value.clone_into(&mut option.1);
    }
    Ok((options, lines))
}

/// Is this heading the one of the actions, or one of a code that belongs to an action
/// in the text or that is about to?
pub(crate) fn is_of_actions(source: &DesignSource, text: &str, heading: &str) -> bool {
    if !can_have_actions(source) || heading == "actions" {
        return can_have_actions(source);
    }
    if option_of_image(heading).is_some() {
        return true;
    }
    let lines = text
        .lines()
        .filter_map(|l| l.strip_prefix("action ")?.split_once(": "));
    let titles = lines.filter_map(|l| Some(one_line(Action::split_line(l.1)?.0)));
    let titles: Vec<String> = titles.collect();
    !matches!(code_section(source, &titles, heading), Ok(None))
}

/// The section with this heading, if it is one with a code of an action.
fn code_section(
    source: &DesignSource,
    titles: &[String],
    heading: &str,
) -> Outcome<Option<CodeSection>> {
    let place = heading.strip_prefix("action");
    let Some(place) = place.filter(|p| p.starts_with([' ', ','])) else {
        return Ok(None);
    };
    let languages = [
        (" (formula)", CodeLanguage::Formula),
        (" (LotusScript)", CodeLanguage::LotusScript),
        (" (JavaScript)", CodeLanguage::JavaScript),
        (simple_actions::ENDING, CodeLanguage::SimpleAction),
    ];
    let mut found = languages.into_iter();
    let found = found.find_map(|(end, language)| Some((place.strip_suffix(end)?, language)));
    let Some((place, language)) = found else {
        return Ok(None);
    };
    let place = place.trim_start();
    // Of titles that begin in the same way, the longest one.
    let fits = |title: &&String| {
        let rest = place.strip_prefix(title.as_str());
        rest.is_some_and(|r| r.is_empty() || r.starts_with(", "))
    };
    let title = titles.iter().filter(fits).max_by_key(|t| t.len());
    let section = |title: &str, event: &str| CodeSection {
        title: title.to_owned(),
        event: event.trim_start_matches(", ").to_owned(),
        language,
        heading: heading.to_owned(),
        text: String::new(),
    };
    if let Some(title) = title {
        return Ok(Some(section(title, &place[title.len()..])));
    }
    // An action without a title has the event right behind the place.
    let mut codes = source
        .action_codes
        .iter()
        .flat_map(|r| &source.codes[r.clone()]);
    if codes.any(|c| c.heading() == heading) {
        return Ok(Some(section("", place)));
    }
    let event = place.rsplit_once(", ").map(|p| p.1);
    let is_event = |e: &str| match language {
        CodeLanguage::JavaScript => is_button_event(e),
        _ => e == "click" || Action::is_optional(e),
    };
    match event.map_or(language == CodeLanguage::LotusScript, is_event) {
        true => Err(format!(
            "the section '{heading}' belongs to no action in the section 'actions'"
        )),
        false => Ok(None),
    }
}

/// Which action each line was before.
///
/// The title tells it. The numbers matter if several actions have the same one, or
/// if a line has a new title.
fn match_lines(
    old: &[Action],
    new: &[EditedLine<'_>],
    sections: &[CodeSection],
    source: &DesignSource,
) -> Outcome<Vec<Option<usize>>> {
    let is_own = source.kind == DesignKind::SharedActions;
    // With another command or language, it is another action.
    let fits = |n: usize, line: &EditedLine<'_>| {
        let title = one_line(line.title);
        let codes = source.action_codes.get(n).cloned().unwrap_or_default();
        let codes = &source.codes[codes];
        let is_main = |event: &str| !Action::is_optional(event);
        let mut own = sections.iter();
        let is_there = |s: &CodeSection| {
            let mut codes = codes.iter();
            codes.any(|c| one_line(&c.event) == s.event && c.language == s.language)
        };
        old[n].is_like(line.properties)
            && own.all(|s| s.title != title || !is_main(&s.event) || is_there(s))
    };
    let mut found: Vec<Option<usize>> = vec![None; new.len()];
    let mut by_title: BTreeMap<String, (Vec<usize>, Vec<usize>)> = BTreeMap::new();
    for (i, action) in old.iter().enumerate() {
        by_title
            .entry(one_line(&action.title()))
            .or_default()
            .0
            .push(i);
    }
    for (i, line) in new.iter().enumerate() {
        by_title.entry(one_line(line.title)).or_default().1.push(i);
    }
    for (title, (olds, news)) in &by_title {
        let numbers = news.iter().map(|n| new[*n].number);
        let numbers: Vec<Option<usize>> = numbers.collect();
        let is_known = numbers.iter().all(|n| n.is_some_and(|n| olds.contains(&n)));
        let is_ascending = numbers.windows(2).all(|n| n[0] < n[1]);
        let at = news.last().map_or(0, |n| new[*n].at);
        if olds.len() > 1 && is_known && !is_ascending {
            return Err(format!(
                "line {at}: several actions have the title '{title}', and they have to stay in \
                 their order; give them different titles first"
            ));
        }
        if news.len() > olds.len() && !olds.is_empty() {
            // Separators in menus often have the same title. Without codes of their own,
            // there is no doubt which sections belong to them.
            let kept = numbers.iter().flatten().filter(|n| olds.contains(n));
            let added = news.iter().zip(&numbers);
            let added = added.filter(|(_, n)| !n.is_some_and(|n| olds.contains(&n)));
            let mut added = added.map(|(line, _)| new[*line].properties);
            let has_no_code = |p: &str| {
                Action::is_command(p) == Ok(true)
                    || Action::is_separator(p) == Ok(true)
                    || !is_own && matches!(Action::shared_number(p), Ok(Some(_)))
            };
            if !kept.eq(olds) || !added.all(has_no_code) {
                return Err(format!(
                    "line {at}: there is already an action with the title '{title}'"
                ));
            }
            for (line, number) in news.iter().zip(&numbers) {
                found[*line] = number.filter(|n| olds.contains(n));
            }
            continue;
        }
        if news.len() < olds.len() && !news.is_empty() && !(is_known && is_ascending) {
            return Err(format!(
                "line {at}: several actions have the title '{title}'; to remove one, keep the \
                 numbers of the others"
            ));
        }
        for (i, line) in news.iter().enumerate() {
            found[*line] = match news.len() == olds.len() {
                true if olds.len() == 1 => Some(olds[0]).filter(|n| fits(*n, &new[*line])),
                true => Some(olds[i]),
                false => numbers[i].filter(|_| !olds.is_empty()),
            };
        }
    }
    // The others have a new title, or they are new. After a change, the numbers can
    // be old ones, but then the place is right.
    let has_section = |title: &str| sections.iter().any(|s| s.title == title);
    for by_number in [true, false] {
        for i in 0..new.len() {
            let line = &new[i];
            let is_known = by_title.get(&one_line(line.title));
            if found[i].is_some() || is_known.is_some_and(|t| !t.0.is_empty()) {
                continue;
            }
            let place = if by_number { line.number } else { Some(i) };
            found[i] = place.filter(|n| {
                *n < old.len()
                    && !found.contains(&Some(*n))
                    && fits(*n, line)
                    && (by_number || !has_section(&one_line(&old[*n].title())))
            });
        }
    }
    Ok(found)
}

/// Codes of actions that share their title with others. These sections are in the
/// order of the actions, and none can be added or removed. Returns the numbers of
/// these actions.
fn repeated_codes(
    source: &DesignSource,
    old: &[Action],
    (new, matched): (&[EditedLine<'_>], &[Option<usize>]),
    sections: &mut [Option<CodeSection>],
    out: &mut Vec<(usize, String)>,
) -> Outcome<HashSet<usize>> {
    // With a new title, the sections can have this title or the one from before.
    let renamed = new.iter().zip(matched).filter_map(|(line, found)| {
        let title = one_line(line.title);
        let mut sections = sections.iter().flatten();
        found.filter(|n| one_line(&old[*n].title()) != title && sections.any(|s| s.title == title))
    });
    let renamed: HashSet<usize> = renamed.collect();
    let mut done = HashSet::new();
    let mut by_title: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, action) in old.iter().enumerate() {
        by_title
            .entry(one_line(&action.title()))
            .or_default()
            .push(i);
    }
    let is_repeated = |title: &str| {
        let lines = new.iter().filter(|l| one_line(l.title) == title);
        lines.count() > 1
    };
    let repeated = by_title.iter();
    for (title, numbers) in repeated.filter(|t| t.1.len() > 1 || is_repeated(t.0)) {
        let kept = numbers.iter().filter(|n| matched.contains(&Some(**n)));
        let kept: Vec<&usize> = kept.filter(|n| !renamed.contains(n)).collect();
        done.extend(kept.iter().copied());
        let kept = kept.into_iter();
        let kept = kept.filter_map(|n| source.action_codes.get(*n).cloned());
        let codes: Vec<usize> = kept.flatten().collect();
        let own = |s: &&mut Option<CodeSection>| s.as_ref().is_some_and(|s| s.title == *title);
        let own: Vec<CodeSection> = sections
            .iter_mut()
            .filter(own)
            .filter_map(Option::take)
            .collect();
        let is_same = own.len() == codes.len()
            && own.iter().zip(&codes).all(|(s, c)| {
                let code = &source.codes[*c];
                s.event == one_line(&code.event) && s.language == code.language
            });
        if !is_same {
            return Err(format!(
                "several actions have the title '{title}', and their sections do not fit: there \
                 are {} instead of {}; to add or remove a formula, give the actions different \
                 titles first",
                own.len(),
                codes.len()
            ));
        }
        for (section, number) in own.into_iter().zip(codes) {
            change_code(source, number, section, out)?;
        }
    }
    Ok(done)
}

/// The new lines that share their title with others, for each section.
///
/// The sections are in the order of the actions, and those of one action are together.
fn owners(
    new: &[EditedLine<'_>],
    matched: &[Option<usize>],
    sections: &[CodeSection],
) -> Outcome<Vec<Option<usize>>> {
    let mut by_title: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (n, line) in new.iter().enumerate() {
        if matched[n].is_none() {
            by_title.entry(one_line(line.title)).or_default().push(n);
        }
    }
    let mut out = vec![None; sections.len()];
    for (title, lines) in by_title.iter().filter(|t| t.1.len() > 1) {
        let mut groups: Vec<Vec<usize>> = Vec::new();
        for (n, section) in sections.iter().enumerate() {
            if section.title != *title {
                continue;
            }
            match groups.last_mut() {
                Some(group) if section.goes_with(sections, group, n) => group.push(n),
                _ => groups.push(vec![n]),
            }
        }
        let Some(first) = groups.first() else {
            continue;
        };
        // Copies of the same shared action have the same codes.
        let shared = |n: usize| Action::shared_number(new[n].properties);
        let number = shared(lines[0])?;
        let mut is_same = number.is_some();
        for line in lines {
            is_same &= shared(*line)? == number;
        }
        if groups.len() != lines.len() && !(is_same && groups.len() < lines.len()) {
            return Err(format!(
                "line {}: {} new actions have the title '{title}', and it is not clear which of \
                 them the section '{}' belongs to; give them different titles",
                new[lines[1]].at,
                lines.len(),
                sections[first[0]].heading
            ));
        }
        for (group, line) in groups.iter().zip(lines) {
            for section in group {
                out[*section] = Some(*line);
            }
        }
    }
    Ok(out)
}

fn change_code(
    source: &DesignSource,
    number: usize,
    section: CodeSection,
    codes: &mut Vec<(usize, String)>,
) -> Outcome<()> {
    if !crate::codes::same_text(&source.codes[number].source, &section.text) {
        codes.push((number, section.code()?));
    }
    Ok(())
}

impl CodeSection {
    /// Is this the next section of the action that has the sections in `group`? The text
    /// shows a formula or LotusScript first, then other formulas, and then JavaScript.
    fn goes_with(&self, all: &[Self], group: &[usize], number: usize) -> bool {
        let is_script = |s: &Self| s.language == CodeLanguage::JavaScript;
        let is_main = |s: &Self| !is_script(s) && !Action::is_optional(&s.event);
        let is_next = group.last().map(|n| n + 1) == Some(number);
        let mut own = group.iter().map(|n| &all[*n]);
        is_next
            && !is_main(self)
            && own.all(|s| {
                let is_other = s.event != self.event || s.language != self.language;
                is_other
                    && if is_script(self) {
                        !is_main(s)
                    } else {
                        !is_script(s)
                    }
            })
    }

    fn code(&self) -> Outcome<String> {
        match self.text.trim_end() {
            text if text.trim().is_empty() => Err(format!("{}: the code is missing", self.heading)),
            text => Ok(text.to_owned()),
        }
    }
}

/// The codes of an action that was there before.
fn own_codes(
    source: &DesignSource,
    number: usize,
    mut sections: Vec<CodeSection>,
    line: &mut ActionLine,
    codes: &mut Vec<(usize, String)>,
) -> Outcome<()> {
    // The line of a copy can be short.
    let has_image = Action::shared_number(&line.properties)?.is_some()
        || Action::is_image_computed(&line.properties)?;
    for index in source.action_codes.get(number).cloned().unwrap_or_default() {
        let code = &source.codes[index];
        let event = one_line(&code.event);
        let found = sections
            .iter()
            .position(|s| s.event == event && s.language == code.language);
        match found {
            Some(_) if event == Action::IMAGE_EVENT && !has_image => {
                let heading = code.heading();
                return Err(format!(
                    "the section '{heading}' needs the property 'image by a formula'"
                ));
            }
            Some(at) => change_code(source, index, sections.remove(at), codes)?,
            None if Action::is_optional(&event) => line.formulas.push((event, None)),
            None => {
                let heading = code.heading();
                return Err(format!("the line '---- {heading} ----' is missing"));
            }
        }
    }
    add_formulas(sections, line)
}

fn add_formulas(sections: Vec<CodeSection>, line: &mut ActionLine) -> Outcome<()> {
    for section in sections {
        let is_formula = section.language == CodeLanguage::Formula;
        if !is_formula || !Action::is_optional(&section.event) {
            let heading = section.heading;
            return Err(format!(
                "the section '{heading}' cannot be added to this action"
            ));
        }
        if line.formulas.iter().any(|f| f.0 == section.event) {
            return Err(format!("the section '{}' is there twice", section.heading));
        }
        let code = section.code()?;
        line.formulas.push((section.event, Some(code)));
    }
    Ok(())
}

/// What a new action does.
fn new_codes(mut sections: Vec<CodeSection>, line: &mut ActionLine) -> Outcome<()> {
    line.shared = Action::shared_number(&line.properties)?;
    if line.shared.is_some() {
        if sections.is_empty() {
            return Ok(());
        }
        let is_of_menu =
            |s: &CodeSection| s.event == MENU_LABEL && s.language == CodeLanguage::Formula;
        let (menu, copied) = sections.into_iter().partition(is_of_menu);
        line.copied = copied;
        add_formulas(menu, line)?;
        if line.formulas.is_empty() {
            line.formulas.push((MENU_LABEL.to_owned(), None));
        }
        return Ok(());
    }
    if !Action::is_command(&line.properties)? {
        let is_click = |s: &CodeSection| match s.language {
            CodeLanguage::Formula | CodeLanguage::SimpleAction => s.event == "click",
            CodeLanguage::LotusScript => s.event.is_empty(),
            _ => false,
        };
        let title = one_line(&line.title);
        let is_event = |s: &CodeSection| s.language == CodeLanguage::JavaScript;
        let (events, others): (Vec<_>, Vec<_>) = sections.into_iter().partition(is_event);
        sections = others;
        for section in events {
            let place = format!("action {title}");
            let code = section.code()?;
            let event = event_of_new(&section.heading, &place, &section.event, code)?;
            line.events.push(event);
        }
        line.code =
            match sections.iter().position(is_click) {
                Some(_) if !line.events.is_empty() => return Err(
                    "an action can only have one of these: a formula, LotusScript, JavaScript or \
                     simple actions"
                        .into(),
                ),
                Some(at) => {
                    let section = sections.remove(at);
                    let code = section.code()?;
                    simple_actions::check(&section.heading, section.language, &code)?;
                    Some((section.language, code))
                }
                None if !line.events.is_empty() => None,
                None if Action::is_separator(&line.properties)? => {
                    Some((CodeLanguage::Formula, String::new()))
                }
                None => {
                    return Err(format!(
                    "a new action needs a command of Notes, such as 'edit', or a section '---- \
                     action {title}, click (formula) ----', '---- action {title}, click (simple \
                     actions) ----', '---- action {title} (LotusScript) ----' or '---- action \
                     {title}, onClick (JavaScript) ----'"
                ))
                }
            };
    }
    add_formulas(sections, line)
}

/// Try the changes, to tell the lines with mistakes.
fn check(
    source: &DesignSource,
    section: &[(usize, &str)],
    lines: &[EditedLine<'_>],
    changes: &ActionChanges,
) -> Outcome<()> {
    let plain = ActionBar::plain();
    let mut bar = source.actions.clone().unwrap_or(plain);
    for (name, value) in &changes.options {
        bar.set_option(name, value, |_| 0).map_err(|e| {
            let is_line = |l: &&(usize, &str)| l.1.split(':').next().map(str::trim) == Some(name);
            match section.iter().find(is_line) {
                Some((at, _)) => format!("line {at}: {e}"),
                None => e,
            }
        })?;
    }
    for (line, change) in lines.iter().zip(&changes.lines) {
        if change.shared.is_none() {
            let action = change.action(&bar, &[], &|_| Ok(vec![0; 2]));
            action.map_err(|e| format!("line {}: {e}", line.at))?;
        }
    }
    Ok(())
}

/// Titles can have several spaces, which headings do not show.
fn one_line(text: &str) -> String {
    let is_space = |c: char| c.is_whitespace() || c == '\0';
    let words = text.split(is_space).filter(|w| !w.is_empty());
    words.collect::<Vec<_>>().join(" ")
}

/// The shared actions of a database.
pub(crate) fn shared_actions(db: &Database) -> Result<Vec<SharedAction>> {
    let notes = db.enumerate_notes()?.notes;
    let notes = notes.iter().filter(|n| {
        let is_form = n.header.note_class.0 & NoteClass::FORM != 0;
        is_form && !n.in_trash && !n.header.is_likely_deletion_stub()
    });
    let sources = notes.filter_map(|n| db.design_source(n));
    let shared = sources.filter(|s| s.kind == DesignKind::SharedActions);
    let mut out = Vec::new();
    for source in shared {
        let actions = source.actions.into_iter().flat_map(|a| a.actions);
        for (n, action) in actions.enumerate() {
            let codes = source.action_codes.get(n).cloned().unwrap_or_default();
            let codes = source.codes[codes].to_vec();
            out.push(SharedAction { action, codes });
        }
    }
    Ok(out)
}

fn compiler<'a>(locale: &'a Locale, changed: Timedate) -> impl Fn(&str) -> Outcome<Vec<u8>> + 'a {
    move |text| {
        let formula = Formula::parse(text, locale).map_err(|e| e.to_string())?;
        formula.compile(locale, changed).map_err(|e| e.to_string())
    }
}

/// The contents of the items with the actions of a new element.
pub(crate) fn new_actions(
    title: &str,
    changes: &ActionChanges,
    shared: &[SharedAction],
    locale: &Locale,
    created: Timedate,
) -> Result<Vec<Vec<u8>>> {
    let bar = changes.apply(&ActionBar::plain(), shared, 0, &compiler(locale, created));
    Ok(divide(&bar.map_err(|e| refuse(title, e))?))
}

/// The contents of the items: one, if there is enough space.
fn divide(bar: &ActionBar) -> Vec<Vec<u8>> {
    let mut out = vec![Vec::new()];
    for piece in bar.pieces() {
        match out.last_mut() {
            Some(last) if last.len() + piece.len() <= MAX_VALUE => last.extend(piece),
            _ => out.push(piece),
        }
    }
    out
}

/// Change, add, remove and move the actions of forms, subforms, pages, views and
/// folders, and the properties of their bar. Each has its note ID.
///
/// Numbers and dates in the formulas follow `locale`. The copy of the actions for
/// Notes 4 is removed, as Designer no longer writes it. So is the signature, and the
/// compiled LotusScript of actions that have another place now.
///
/// Changes of the shared actions themselves come first, so that the others can use new
/// ones. New ones get numbers that no action or copy has or had.
///
/// Returns an error, and never a partial result, if a formula cannot be compiled, if
/// a shared action does not exist, or if one is removed that still has copies. Only
/// ODS 55 can be written.
pub fn change_actions(
    db: &Database,
    elements: &[(u32, ActionChanges)],
    locale: &Locale,
    changed: Timedate,
) -> Result<Vec<u8>> {
    let (own, others): (Vec<_>, Vec<_>) = elements.iter().cloned().partition(|e| e.1.is_own);
    if own.is_empty() {
        return change_bars(db, elements, 0, locale, changed);
    }
    let last = last_number(db)?;
    let before = shared_actions(db)?;
    let mut bytes = change_bars(db, &own, last, locale, changed)?;
    if !others.is_empty() {
        bytes = change_bars(&Database::open(&bytes)?, &others, 0, locale, changed)?;
    }
    if own.iter().any(|e| e.1.is_moved()) {
        let db = Database::open(&bytes)?;
        let after = shared_actions(&db)?;
        let is_gone = |a: &&SharedAction| {
            let number = a.action.number();
            after.iter().all(|n| n.action.number() != number)
        };
        let gone: Vec<&SharedAction> = before.iter().filter(is_gone).collect();
        let copies = if gone.is_empty() {
            Vec::new()
        } else {
            copies(&db)?
        };
        for action in gone {
            let title = action.action.title();
            let own = copies
                .iter()
                .filter(|c| Some(c.1) == action.action.number());
            let mut users: Vec<&str> = own.map(|c| &c.0[..]).collect();
            users.dedup();
            if let Some(first) = users.first() {
                let others = match users.len() {
                    1 => String::new(),
                    n => format!(" and {} other(s)", n - 1),
                };
                return Err(refuse(
                    &title,
                    format!("this shared action is still used by '{first}'{others}; remove it there first"),
                ));
            }
        }
    }
    Ok(bytes)
}

/// The copies of shared actions: the title of the element that has it, and its number.
fn copies(db: &Database) -> Result<Vec<(String, u16)>> {
    let notes = db.enumerate_notes()?.notes;
    let notes = notes.iter();
    let notes = notes.filter(|n| !n.in_trash && !n.header.is_likely_deletion_stub());
    let sources = notes.filter_map(|n| db.design_source(n));
    let mut out = Vec::new();
    for source in sources.filter(|s| s.kind != DesignKind::SharedActions) {
        let actions = source.actions.iter().flat_map(|a| &a.actions);
        let numbers = actions.filter_map(Action::number);
        out.extend(numbers.map(|n| (source.title.clone(), n)));
    }
    Ok(out)
}

/// The highest number that a shared action has or had, or that a copy refers to.
fn last_number(db: &Database) -> Result<u16> {
    let notes = db.enumerate_notes()?.notes;
    let notes = notes.iter();
    let notes = notes.filter(|n| !n.in_trash && !n.header.is_likely_deletion_stub());
    let sources = notes.filter_map(|n| db.design_source(n));
    let shared = sources.filter(|s| s.kind == DesignKind::SharedActions);
    let stored = shared.filter_map(|s| Some(s.actions?.last_number()));
    let copied = copies(db)?.into_iter().map(|c| c.1);
    Ok(stored.chain(copied).max().unwrap_or(0))
}

fn change_bars(
    db: &Database,
    elements: &[(u32, ActionChanges)],
    last: u16,
    locale: &Locale,
    changed: Timedate,
) -> Result<Vec<u8>> {
    check_version(db, "design element")?;
    let shared = shared_actions(db)?;
    let mut changed = next_time(db, changed)?;
    let mut image = Image::new(db, Some(changed))?;
    for (n, (id, changes)) in elements.iter().enumerate() {
        if n > 0 {
            changed = image.tick().unwrap_or(changed);
        }
        let note = find_note(db, *id, "design element")?;
        let source = db.design_source(&note);
        let source = source.ok_or_else(|| refuse("actions", "this is no design element"))?;
        let old = source.actions.clone().unwrap_or_else(ActionBar::plain);
        let count = source.actions.as_ref().map_or(0, |a| a.actions.len());
        if count != changes.count {
            return Err(refuse(&source.title, "the actions were changed in between"));
        }
        let new = changes.apply(&old, &shared, last, &compiler(locale, changed));
        let new = divide(&new.map_err(|e| refuse(&source.title, e))?);

        let mut record = Record::read(db, &note, &source.title)?;
        record.count_version(changed);
        let mut outdated = vec![OLD_ACTIONS.to_owned(), "$Signature".to_owned()];
        let moved = changes.moved_scripts(&old);
        if changes.is_own && changes.is_moved() {
            outdated.extend(ownerless_scripts(&old, compiled_items(db, &note)?));
        }
        let mut renamed = Vec::new();
        for (name, new) in moved {
            match new.filter(|_| changes.is_own) {
                // Some cannot be compiled without the form that has a copy.
                Some(new) => renamed.push((name, new)),
                None => outdated.push(name),
            }
        }
        let outdated: Vec<&str> = outdated.iter().map(String::as_str).collect();
        record.take_items(&outdated);
        renamed.retain(|(name, _)| record.position(name).is_some());
        let new_names = renamed
            .iter()
            .map(|(_, new)| (&new[..], TYPE_ACTION_COMPILED));
        let numbers = image.typed_name_numbers(&new_names.collect::<Vec<_>>())?;
        let renamed = renamed.iter().map(|r| r.0.clone()).zip(numbers).collect();
        record.rename_items(&renamed, TYPE_ACTION_COMPILED);
        match record.positions(ACTIONS)[..] {
            [first, ref others @ ..] => {
                for other in others.iter().rev() {
                    record.replace_at(*other, &source.title, Vec::new())?;
                }
                record.replace_at(first, &source.title, new)?;
            }
            [] => {
                let number = image.all_name_numbers(&[(ACTIONS, FieldKind::RichText)])?;
                let new = Encoded {
                    flags: 0,
                    kind: FieldKind::RichText,
                    summary: Some(false),
                    values: new,
                    files: Vec::new(),
                };
                let count = new.values.len();
                record.add_value(ACTIONS, number[0].0, number[0].1, new)?;
                record.unseal(ACTIONS);
                let place = record.position("$Body");
                for _ in 0..count {
                    record.move_last_to(place);
                }
            }
        }
        store_in(&mut image, &note, record)?;
    }
    design_changed(&mut image, changed)?;
    image.finish()
}

/// The items with compiled code whose shared actions are gone since long, or have other
/// code now. An action that comes to this place must not get the code. In forms, buttons
/// can have such items, too.
fn ownerless_scripts(old: &ActionBar, compiled: Vec<String>) -> impl Iterator<Item = String> {
    let first = old.ignored_actions();
    let actions = old.actions.iter().enumerate();
    let scripts: HashSet<usize> = actions
        .filter_map(|(n, a)| a.has_script().then_some(first + n))
        .collect();
    compiled.into_iter().filter(move |name| {
        let place = name.strip_prefix("$SCRIPTOBJ_").map(str::parse);
        matches!(place, Some(Ok(n)) if n >= first && !scripts.contains(&n))
    })
}

impl ActionChanges {
    /// The items with compiled code of actions that have another place now, and their new
    /// names if the actions are still there. The items are named after the places.
    fn moved_scripts(&self, old: &ActionBar) -> Vec<(String, Option<String>)> {
        let scripts = old.actions.iter().enumerate().filter(|a| a.1.has_script());
        let first = old.ignored_actions();
        let name = |n: usize| format!("$SCRIPTOBJ_{}", first + n);
        let places = scripts.map(|(n, _)| (n, self.lines.iter().position(|l| l.old == Some(n))));
        let moved = places.filter(|(old, new)| *new != Some(*old));
        moved.map(|(old, new)| (name(old), new.map(name))).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::create_database;
    use crate::design::insert_own_note;
    use crate::element::replace_element_file;
    use crate::files::ITEM_SIGN;
    use nsf_core::ITEM_SUMMARY;

    const TIME: Timedate = Timedate {
        inner_0: 6_000_000,
        inner_1: 2_470_000,
    };

    /// A form without actions, and shared actions with a new number.
    fn database() -> (Vec<u8>, u32) {
        let raw = create_database("Test", TIME).unwrap();
        let db = Database::open(&raw).unwrap();
        let mut image = Image::new(&db, Some(TIME)).unwrap();
        let formula = compiler(&Locale::us(), TIME)("@Command([FileSave])").unwrap();
        let mut bar = ActionBar::plain();
        let click = ActionClick::Formula(formula);
        bar.actions
            .push(Action::new("Shared", "icon 3", click).unwrap());
        let mut shared = divide(&bar).remove(0);
        // Both numbers of a shared action.
        let action = shared.windows(2).position(|w| w == [0xBE, 0xFF]).unwrap();
        shared[action + 4 + 8] |= 1;
        shared[action + 4 + 14] = 7;
        let items = [
            ("$TITLE", 0x500, ITEM_SUMMARY, b"$ACTIONS".to_vec()),
            ("$Flags", 0x500, ITEM_SUMMARY, b"34yQC".to_vec()),
            (ACTIONS, 1, ITEM_SIGN, shared),
        ];
        insert_own_note(&mut image, NoteClass::FORM, &items, TIME).unwrap();
        let items = [
            ("$TITLE", 0x500, ITEM_SUMMARY, b"Form".to_vec()),
            ("$Flags", 0x500, ITEM_SUMMARY, b"C".to_vec()),
            ("$Signature", 0x500, ITEM_SUMMARY, b"x".to_vec()),
            ("$SCRIPTOBJ_1", 0, 0, vec![1, 2]),
            ("$Body", 1, 0, vec![0x81, 2, 0x83, 4, 1, 0]),
        ];
        let id = insert_own_note(&mut image, NoteClass::FORM, &items, TIME).unwrap();
        (image.finish().unwrap(), id)
    }

    fn source(bytes: &[u8], id: u32) -> DesignSource {
        let db = Database::open(bytes).unwrap();
        db.design_source(&find_note(&db, id, "").unwrap()).unwrap()
    }

    fn change(bytes: &[u8], id: u32, text: &str) -> Result<Vec<u8>> {
        let db = Database::open(bytes).unwrap();
        let new = replace_element_file(&db, id, 0, text.as_bytes(), &Locale::us(), TIME)?;
        Ok(new.bytes.unwrap_or_else(|| bytes.to_vec()))
    }

    const ACTIONS_OF_FORM: &str = "\
        title: Form\n\n\
        ---- actions ----\n\
        bar background: #f0f0f0\n\
        bar height: 30px\n\
        bar line: double, red\n\
        bar border: solid 0px 0px 1px 0px, gray\n\
        button font: Verdana 10, bold, #112233\n\
        button borders: always\n\
        action 1: \"Edit\" (edit, icon 5, hidden when editing)\n\
        action 2: \"More\\Greet, all\" (image \"a, b.gif\", right aligned, opens in \"Main\")\n\
        action 3: \"Save\" (checkbox)\n\n\
        ---- action More\\Greet, all (LotusScript) ----\n\
        Sub Click(Source As Button)\n\tPrint 1\nEnd Sub\n\n\
        ---- action Save, click (formula) ----\n\
        @Command([FileSave])\n\n\
        ---- action Save, hide when (formula) ----\n\
        @IsNewDoc\n\n\
        ---- action Save, label (formula) ----\n\
        \"Save\"\n";

    #[test]
    fn a_form_gets_actions() {
        let (raw, id) = database();
        let new = change(&raw, id, ACTIONS_OF_FORM).unwrap();
        let text = source(&new, id).text(None);
        // The program divides scripts as Designer does.
        let without_script = |text: &str| {
            let (before, script) = text.split_once("Sub Click").unwrap();
            let at = before.rfind("----\n").unwrap();
            let after = script.find("---- action Save, click").unwrap();
            format!("{}{}", &before[..at], &script[after..])
        };
        assert_eq!(without_script(&text), without_script(ACTIONS_OF_FORM));
        // The same text again changes nothing, and neither does one from before.
        assert_eq!(change(&new, id, &text).unwrap(), new);
        let start = text.find("---- actions").unwrap();
        let end = text.find("---- action More").unwrap();
        let old = format!("{}{}", &text[..start], &text[end..]);
        assert_eq!(change(&new, id, &old).unwrap(), new);

        // The actions come before the text, and are signed.
        let db = Database::open(&new).unwrap();
        let names = db.bucket_descriptor_block().unwrap().unwrap();
        let note = find_note(&db, id, "").unwrap();
        let items = db.note_items(&note);
        let names: Vec<_> = items
            .iter()
            .map(|i| names.name(i.name_id).unwrap())
            .collect();
        let at = names.iter().position(|n| *n == ACTIONS).unwrap();
        assert_eq!(names[at + 1], "$Body");
        assert!(!names.contains(&"$Signature"));
        assert_eq!(items[at].type_flags & (ITEM_SIGN | ITEM_SUMMARY), ITEM_SIGN);
    }

    #[test]
    fn actions_with_javascript() {
        let (raw, id) = database();
        let long = "text('\u{e4}');\n".repeat(9_000) + "end();";
        let text = format!(
            "title: Form\n\n\
             ---- actions ----\n\
             action 1: \"Web, 1\" (image \"a.gif\", hidden in Notes, opens in \"Main\")\n\
             action 2: \"Both\"\n\n\
             ---- action Web, 1, onClick (JavaScript) ----\na();\n\nb();\n\n\
             ---- action Web, 1, onFocus (JavaScript) ----\n{long}\n\n\
             ---- action Web, 1, hide when (formula) ----\n@IsNewDoc\n\n\
             ---- action Both, onClick (client) (JavaScript) ----\nc();\n\n\
             ---- action Both, onClick (JavaScript) ----\nd();\n"
        );
        let new = change(&raw, id, &text).unwrap();
        let shown = source(&new, id).text(None);
        for part in text.split("\n\n----").skip(2) {
            assert!(shown.contains(part.trim_end()), "{shown}");
        }
        assert!(shown.contains("action 1: \"Web, 1\" (image \"a.gif\""));
        assert_eq!(change(&new, id, &shown).unwrap(), new);

        // The order of the records is that of Designer.
        let db = Database::open(&new).unwrap();
        let names = db.bucket_descriptor_block().unwrap().unwrap();
        let note = find_note(&db, id, "").unwrap();
        let items = db.note_items(&note);
        let own = items.iter();
        let own = own.filter(|i| names.name(i.name_id) == Some(ACTIONS));
        let mut kinds: Vec<u16> = own
            .flat_map(|i| nsf_core::walk_cd(i.data()).records)
            .map(|r| r.signature)
            .skip_while(|s| *s != 0xFFBE)
            .collect();
        kinds.dedup();
        let expected = [
            0xFFBE, 0xFFF6, 0xFFF2, 0xFFF9, 0xFFDC, 0xFFF9, 0xFFDC, 0xFF5F, 0xFFBE, 0xFF66, 0xFF65,
            0xFFF9, 0xFFDC, 0xFF5F,
        ];
        assert_eq!(kinds, expected);

        // More of it later, and without the first one.
        let more = "\n---- action Both, onBlur (JavaScript) ----\ne();\n";
        let edited = change(&new, id, &(shown + more)).unwrap();
        let shown = source(&edited, id).text(None);
        assert!(shown.contains(more), "{shown}");
        let start = shown.find("---- action Web").unwrap();
        let end = shown.find("---- action Both").unwrap();
        let without = format!("{}{}", &shown[..start], &shown[end..]);
        let line = without.lines().find(|l| l.contains("\"Web, 1\"")).unwrap();
        let without = without.replace(&format!("{line}\n"), "");
        let shown = source(&change(&edited, id, &without).unwrap(), id).text(None);
        assert!(!shown.contains("Web") && shown.contains(more), "{shown}");

        for (from, to, expected) in [
            (
                "action Both, onClick (JavaScript)",
                "action Both, onLoad (JavaScript)",
                "no such event",
            ),
            (
                "action Both, onClick (JavaScript)",
                "action Both, click (formula)",
                "only have one",
            ),
            ("\"Both\"\n", "\"Both\" (edit)\n", "cannot be added"),
        ] {
            let error = change(&raw, id, &text.replace(from, to)).map(|_| to);
            let error = error.unwrap_err().to_string();
            assert!(error.contains(expected), "{to}: {error}");
        }
    }

    #[test]
    fn actions_are_moved_renamed_and_removed() {
        let (raw, id) = database();
        let first = change(&raw, id, ACTIONS_OF_FORM).unwrap();
        let text = source(&first, id).text(None);
        let lines = |text: &str| -> Vec<String> {
            let lines = text.lines().filter(|l| l.starts_with("action "));
            lines.map(str::to_owned).collect()
        };
        let old = lines(&text);

        // A moved line keeps its codes. A shared one brings them along.
        let moved = text.replace(&format!("{}\n", old[2]), "").replace(
            &old[0],
            &format!(
                "{}\naction 9: \"Shared\" (shared action 7)\n{}",
                old[2], old[0]
            ),
        );
        let new = change(&first, id, &moved).unwrap();
        let after = source(&new, id);
        let expected = [
            "action 1: \"Save\" (checkbox)",
            "action 2: \"Shared\" (shared action 7, icon 3)",
            "action 3: \"Edit\" (edit, icon 5, hidden when editing)",
        ];
        assert_eq!(lines(&after.text(None))[..3], expected);
        assert_eq!(after.codes[0].heading(), "action Save, click (formula)");
        assert_eq!(after.codes[3].heading(), "action Shared, click (formula)");
        assert_eq!(change(&new, id, &moved).unwrap(), new);

        // Lines in menus need no code, and can have the same title.
        let line = "action 8: \"More\\-\" (separator)\n";
        let lined = text.replace(&old[0], &format!("{line}{line}{}", old[0]));
        let new = lines(&source(&change(&first, id, &lined).unwrap(), id).text(None));
        assert_eq!(new[1], "action 2: \"More\\-\" (separator)");
        assert_eq!(new.len(), old.len() + 2);

        // A new title can be in the headings as well.
        for text in [
            text.replace("\"Save\" (checkbox)", "\"Store\"")
                .replace("action Save,", "action Store,"),
            text.replace("\"Save\" (checkbox)", "\"Store\""),
        ] {
            let new = source(&change(&first, id, &text).unwrap(), id);
            assert_eq!(lines(&new.text(None))[2], "action 3: \"Store\"");
            let last = new.codes.last().unwrap();
            assert_eq!(last.heading(), "action Store, label (formula)");
        }

        // Without their sections, these formulas are gone.
        let hidden = "---- action Save, hide when (formula) ----\n@IsNewDoc\n\n";
        assert!(text.contains(hidden));
        let new = change(&first, id, &text.replace(hidden, "")).unwrap();
        assert_eq!(source(&new, id).codes.len(), 3);

        // Without the line, the sections have to go too.
        let removed = text.replace(&format!("{}\n", old[2]), "");
        let error = change(&first, id, &removed).unwrap_err().to_string();
        assert!(error.contains("is still there"), "{error}");
        let end = removed.find("---- action Save, click").unwrap();
        let new = change(&first, id, &removed[..end]).unwrap();
        assert_eq!(lines(&source(&new, id).text(None)), old[..2]);
    }

    #[test]
    fn images_by_a_formula() {
        const BAR: &str = "---- actions, bar image (formula) ----";
        const BUTTON: &str = "---- actions, button image (formula) ----";
        const GO: &str = "---- action Go, name of a resource (formula) ----";
        const PRINT: &str = "---- action Print, name of a resource (formula) ----";
        let (raw, id) = database();
        let long = format!("\"{}\"", "a".repeat(400));
        let text = format!(
            "title: Form\n\n---- actions ----\n\
             bar background: white\n\
             bar image: by a formula, tiled horizontally\n\
             button image: by a formula\n\
             action 1: \"Go\" (image by a formula, only the icon)\n\
             action 2: \"Print\" (print, image by a formula)\n\n\
             {BAR}\n{long}\n\n{BUTTON}\n\"button.gif\"\n\n\
             ---- action Go, click (formula) ----\n@True\n\n\
             ---- action Go, hide when (formula) ----\n@IsNewDoc\n\n\
             {GO}\n@If(@IsNewDoc; \"a.gif\"; \"b.gif\")\n\n\
             {PRINT}\n\"print.gif\"\n"
        );
        let new = change(&raw, id, &text).unwrap();
        let shown = source(&new, id).text(None);
        for part in text.split("\n\n").skip(2) {
            assert!(shown.contains(part.trim_end()), "{part}\n\n{shown}");
        }
        assert!(shown.contains("bar image: by a formula, tiled horizontally\n"));
        assert!(shown.contains("action 2: \"Print\" (print, image by a formula)\n"));
        assert_eq!(change(&new, id, &shown).unwrap(), new);

        // Other formulas, and another way to repeat the image.
        let other = shown.replace("button.gif", "other.gif");
        let other = other.replace("\"b.gif\"", "\"c.gif\"");
        let other = other.replace("tiled horizontally", "once");
        assert_eq!(
            source(&change(&new, id, &other).unwrap(), id).text(None),
            other
        );

        // Names instead of the formulas, and back.
        let without = |text: &str, heading: &str| {
            let start = text.find(heading).unwrap();
            let end = text[start..]
                .find("\n\n")
                .map_or(text.len(), |e| start + e + 2);
            format!("{}{}", &text[..start], &text[end..])
        };
        let named = [BAR, BUTTON, GO, PRINT].iter();
        let named = named.fold(shown.clone(), |text, heading| without(&text, heading));
        let named = named.replace("bar image: by a formula", "bar image: \"bar.gif\"");
        let named = named.replace("button image: by a formula\n", "");
        let named = named.replace("(image by a formula, ", "(image \"go.gif\", ");
        let named = named.replace(", image by a formula", "");
        let fixed = change(&new, id, &named).unwrap();
        assert_eq!(source(&fixed, id).text(None).trim_end(), named.trim_end());
        let back = change(&fixed, id, &shown).unwrap();
        assert_eq!(source(&back, id).text(None), shown);

        for (raw, text) in [(&raw, &text), (&new, &shown)] {
            for (from, to, expected) in [
                (
                    "bar image: by a formula",
                    "bar image: \"a.gif\"",
                    "bar image (formula)' needs the line 'bar image: by a formula'",
                ),
                (
                    "(image by a formula, ",
                    "(",
                    "needs the property 'image by a formula'",
                ),
                (
                    "bar image: by a formula",
                    "bar image: b.gif",
                    "by a formula",
                ),
                ("\"button.gif\"", "@If(", "button image (formula)"),
            ] {
                let error = change(raw, id, &text.replacen(from, to, 1)).map(|_| to);
                let error = error.unwrap_err().to_string();
                assert!(error.contains(expected), "{to}: {error}");
            }
            for (heading, expected) in [
                (BAR, "'bar image: by a formula' needs a section"),
                (
                    GO,
                    "'image by a formula' needs a section '---- action Go, name",
                ),
                (
                    PRINT,
                    "'image by a formula' needs a section '---- action Print, name",
                ),
            ] {
                let error = change(raw, id, &without(text, heading)).map(|_| heading);
                let error = error.unwrap_err().to_string();
                assert!(error.contains(expected), "{heading}: {error}");
            }
        }
    }

    #[test]
    fn a_new_bar_looks_like_that_of_designer() {
        let (raw, id) = database();
        let bar = |options: &str| {
            let text =
                format!("title: Form\n\n---- actions ----\n{options}action 1: \"A\" (edit)\n");
            let text = source(&change(&raw, id, &text).unwrap(), id).text(None);
            let lines = text.lines().filter(|l| l.starts_with(['b', 'a']));
            lines.collect::<Vec<_>>().join("\n")
        };
        let action = "action 1: \"A\" (edit)";
        let expected = "bar background: #f0f0f0\nbar line: single, black\n\
                        bar border: solid 0px 0px 1px 0px, black\n\
                        button font: default, system color\nbutton background: #f0f0f0\n";
        assert_eq!(bar(""), format!("{expected}{action}"));
        // A text with options means what it says.
        let own = "bar background: white\n";
        assert_eq!(bar(own), format!("{own}{action}"));
    }

    /// The titles and numbers of the shared actions, the highest number, and the items with
    /// compiled code.
    type SharedState = (Vec<(String, Option<u16>)>, u16, Vec<(String, Vec<u8>)>);

    fn shared_state(raw: &[u8], id: u32) -> SharedState {
        let db = Database::open(raw).unwrap();
        let bar = source(raw, id).actions.unwrap();
        let names = db.bucket_descriptor_block().unwrap().unwrap();
        let note = find_note(&db, id, "").unwrap();
        let items = db.note_items(&note);
        let named = items
            .iter()
            .map(|i| (names.name(i.name_id).unwrap(), i.data()));
        let scripts = named.filter(|i| i.0.starts_with("$SCRIPTOBJ_"));
        let mut scripts: Vec<_> = scripts.map(|i| (i.0.to_owned(), i.1.to_vec())).collect();
        scripts.sort();
        let actions = bar.actions.iter().map(|a| (a.title(), a.number()));
        (actions.collect(), bar.last_number(), scripts)
    }

    #[test]
    fn shared_actions_are_added_moved_and_removed() {
        use crate::{compile_scripts, create_design, NewDesign, NewKind};
        let script =
            |text: &str| format!("Sub Click(Source As Button)\n\tPrint \"{text}\"\nEnd Sub");
        let text = format!(
            "title: $ACTIONS\n\n---- actions ----\n\
             action 1: \"One\" (icon 5)\n\
             action 2: \"Two\" (shared action 9)\n\
             action 3: \"Three\"\n\
             action 4: \"Print\" (print)\n\n\
             ---- action One, click (formula) ----\n@True\n\n\
             ---- action Two (LotusScript) ----\n{}\n\n\
             ---- action Three (LotusScript) ----\n{}\n",
            script("two"),
            script("three")
        );
        let empty = create_database("Test", TIME).unwrap();
        let us = Locale::us();
        let create = |raw: &[u8], kind, title, contents: &str| {
            let contents = contents.as_bytes();
            let new = NewDesign {
                kind,
                title,
                contents,
            };
            create_design(&Database::open(raw).unwrap(), &[new], &us, TIME)
        };
        let kind = NewKind::SharedActions;
        assert!(create(&empty, kind, "Others", &text).is_err());
        let (raw, ids) = create(&empty, kind, "$ACTIONS", &text).unwrap();
        let id = ids[0];
        assert!(create(&raw, kind, "$ACTIONS", &text).is_err());
        let form = "title: Form\n\n---- actions ----\naction 1: \"More\\Two\" (shared action 9)\n";
        let (raw, forms) = create(&raw, NewKind::Form, "Form", form).unwrap();
        let compiled = |raw: &[u8]| {
            let before = Database::open(&empty).unwrap();
            let db = Database::open(raw).unwrap();
            let new = compile_scripts(&db, &before, &|_| None, TIME).unwrap();
            assert!(new.refused.is_empty(), "{:?}", new.refused);
            new.bytes.unwrap()
        };
        let raw = compiled(&raw);
        let list = |all: &[(&str, u16)]| -> Vec<(String, Option<u16>)> {
            let all = all.iter().map(|(title, n)| ((*title).to_owned(), Some(*n)));
            all.collect()
        };
        let (actions, last, scripts) = shared_state(&raw, id);
        assert_eq!(
            actions,
            list(&[("One", 10), ("Two", 9), ("Three", 11), ("Print", 12)])
        );
        assert_eq!(last, 12);
        let names: Vec<&str> = scripts.iter().map(|s| &s.0[..]).collect();
        assert_eq!(names, ["$SCRIPTOBJ_1", "$SCRIPTOBJ_2"]);

        // In another order, with a new one and without the last one.
        let shown = source(&raw, id).text(None);
        let line = |n: usize| {
            let start = format!("action {n}: ");
            shown.lines().find(|l| l.starts_with(&start)).unwrap()
        };
        let lines = [1, 2, 3, 4].map(line).join("\n");
        let new = format!(
            "{}\naction 9: \"New\" (edit)\n{}\n{}",
            line(3),
            line(1),
            line(2)
        );
        let moved = change(&raw, id, &shown.replace(&lines, &new)).unwrap();
        let (actions, last, after) = shared_state(&moved, id);
        assert_eq!(
            actions,
            list(&[("Three", 11), ("New", 13), ("One", 10), ("Two", 9)])
        );
        assert_eq!(last, 13);
        // The compiled code goes with its action.
        let expected = [
            ("$SCRIPTOBJ_0".to_owned(), scripts[1].1.clone()),
            ("$SCRIPTOBJ_3".to_owned(), scripts[0].1.clone()),
        ];
        assert_eq!(after, expected);
        let shown = source(&moved, id).text(None);
        assert_eq!(change(&moved, id, &shown).unwrap(), moved);

        // The number of a removed one is not given again, except if the text says so.
        let gone = shown
            .lines()
            .filter(|l| !l.contains("\"New\""))
            .collect::<Vec<_>>()
            .join("\n");
        let gone = change(&moved, id, &gone).unwrap();
        assert_eq!(shared_state(&gone, id).1, 13);
        let shown = source(&gone, id).text(None);
        let heading = "\n---- action ";
        let add = |line: &str| shown.replacen(heading, &format!("{line}\n{heading}"), 1);
        for (line, number) in [
            ("action 4: \"Next\" (edit)", 14),
            ("action 4: \"Next\" (shared action 13, edit)", 13),
        ] {
            let new = change(&gone, id, &add(line)).unwrap();
            let (actions, last, _) = shared_state(&new, id);
            assert_eq!(actions.last().unwrap(), &("Next".to_owned(), Some(number)));
            assert_eq!(last, number.max(13));
        }

        let without = |title: &str| {
            let own = format!("---- action {title}");
            let mut is_own = false;
            let kept = shown.lines().filter(|l| {
                is_own = l.starts_with(&own) || is_own && !l.starts_with("---- ");
                !is_own
            });
            let text = kept.collect::<Vec<_>>().join("\n");
            let name = format!("\"{title}\"");
            let lines = text.lines().filter(|l| !l.contains(&name));
            lines.collect::<Vec<_>>().join("\n")
        };
        assert!(change(&gone, id, &without("One")).is_ok());
        for (text, expected) in [
            (without("Two"), "is still used by 'Form'"),
            (
                add("action 4: \"Next\" (shared action 9, edit)"),
                "two shared actions with the number 9",
            ),
            (
                shown.replace("shared action 10, ", ""),
                "write 'shared action 10' into its properties",
            ),
        ] {
            let error = change(&gone, id, &text).unwrap_err().to_string();
            assert!(error.contains(expected), "{error}");
        }
        // The other way of storing the code of a used one.
        let start = shown.find("---- action Two").unwrap();
        let end = shown[start + 1..]
            .find("---- action ")
            .map_or(shown.len(), |e| start + 1 + e);
        let formula = "---- action Two, click (formula) ----\n@False\n";
        let other = format!("{}{formula}{}", &shown[..start], &shown[end..]);
        let new = change(&gone, id, &other).unwrap();
        let shown = source(&new, id).text(None);
        assert!(shown.contains(formula) && shown.contains("\"Two\" (shared action 9)"));
        assert_eq!(shared_state(&new, id).2.len(), 1);
        assert_eq!(
            source(&new, forms[0]).actions.unwrap().actions[0].number(),
            Some(9)
        );
    }

    #[test]
    fn copies_of_shared_actions() {
        let (raw, id) = database();
        let text = "title: Form\n\n\
                    ---- actions ----\n\
                    action 1: \"More\\Shared\" (shared action 7, icon 3)\n\n\
                    ---- action More\\Shared, click (formula) ----\n\
                    @Command([FileSave])\n\n\
                    ---- action More\\Shared, parent label (formula) ----\n\
                    \"Menu\"\n";
        let first = change(&raw, id, text).unwrap();
        let shown = source(&first, id).text(None);
        for part in text.split("\n\n----").skip(2) {
            assert!(shown.contains(part.trim_end()), "{shown}");
        }
        assert!(shown.contains("(shared action 7, icon 3)"));
        assert_eq!(change(&first, id, &shown).unwrap(), first);

        // The menu and its label belong to the copy, now and later.
        for (from, to) in [
            ("\"Menu\"", "\"Other\""),
            (
                "\n---- action More\\Shared, parent label (formula) ----\n\"Menu\"\n",
                "",
            ),
            ("More\\Shared", "Less\\Shared"),
            ("More\\Shared", "Shared"),
        ] {
            assert!(shown.contains(from), "{from}");
            let edited = shown.replace(from, to);
            let new = change(&first, id, &edited).unwrap();
            assert_eq!(source(&new, id).text(None), edited);
        }

        // Notes takes everything else from the shared action.
        for (from, to, reason) in [
            ("FileSave", "FileClose", "is different in shared action 7"),
            ("icon 3", "icon 4", "are (shared action 7, icon 3)"),
            ("More\\Shared", "More\\Other", "only the menu in front"),
            (
                "parent label",
                "hide when",
                "shared action 7 has no such code",
            ),
        ] {
            let error = change(&raw, id, &text.replace(from, to)).map(|_| to);
            let error = error.unwrap_err().to_string();
            assert!(error.contains(reason), "{to}: {error}");
        }
        for (from, to) in [
            ("FileSave", "FileClose"),
            ("icon 3", "icon 4"),
            ("More\\Shared", "More\\Other"),
            ("parent label", "hide when"),
        ] {
            let error = change(&first, id, &shown.replace(from, to)).map(|_| to);
            let error = error.unwrap_err().to_string();
            assert!(error.contains("Notes uses the shared"), "{to}: {error}");
        }
    }

    #[test]
    fn sections_of_new_actions_with_the_same_title() {
        let (raw, id) = database();
        let text = "title: Form\n\n\
                    ---- actions ----\n\
                    action 1: \"A\" (edit)\n\
                    action 2: \"A\" (edit)\n";
        assert!(change(&raw, id, text).is_ok());
        let hidden = format!("{text}\n---- action A, hide when (formula) ----\n@IsNewDoc\n");
        let error = change(&raw, id, &hidden).unwrap_err().to_string();
        assert!(error.contains("it is not clear"), "{error}");
        // The sections are in the order of the actions.
        let more = "\n---- action A, hide when (formula) ----\n@IsNewDoc | @True\n";
        let two = change(&raw, id, &(hidden.clone() + more)).unwrap();
        let two = source(&two, id);
        assert_eq!(two.action_codes, [0..1, 1..2]);
        assert_eq!(two.codes[1].source, "@IsNewDoc | @True");
        let other = "\n---- action A, click (formula) ----\n@IsNewDoc | @True\n";
        let text = hidden.replace("2: \"A\" (edit)", "2: \"A\"") + other;
        let two = source(&change(&raw, id, &text).unwrap(), id);
        assert_eq!(two.codes[1].heading(), "action A, click (formula)");
        let script = "\n---- action A, onClick (JavaScript) ----\na();\n";
        let line = "2: \"A\" (edit)";
        let both = hidden.replace("\"A\" (edit)", "\"A\"");
        let two = source(
            &change(&raw, id, &format!("{both}{script}{script}")).unwrap(),
            id,
        );
        assert_eq!(two.action_codes, [0..2, 2..3]);
        // Here, the formula could belong to both.
        let text = format!("{}{script}", hidden.replace(line, "2: \"A\""));
        let error = change(&raw, id, &text).unwrap_err().to_string();
        assert!(error.contains("it is not clear"), "{error}");
        // Those of the same shared action are the same.
        let text = "title: Form\n\n\
                    ---- actions ----\n\
                    action 1: \"Shared\" (shared action 7)\n\
                    action 2: \"Shared\" (shared action 7)\n\n\
                    ---- action Shared, click (formula) ----\n@Command([FileSave])\n";
        let new = source(&change(&raw, id, text).unwrap(), id);
        assert_eq!(new.codes.len(), 2);
    }

    #[test]
    fn compiled_scripts_of_moved_actions_are_removed() {
        let (raw, id) = database();
        let first = change(&raw, id, ACTIONS_OF_FORM).unwrap();
        let has_compiled = |bytes: &[u8]| {
            let db = Database::open(bytes).unwrap();
            let names = db.bucket_descriptor_block().unwrap().unwrap();
            let items = db.note_items(&find_note(&db, id, "").unwrap());
            let mut names = items.iter().filter_map(|i| names.name(i.name_id));
            names.any(|n| n == "$SCRIPTOBJ_1")
        };
        let text = source(&first, id).text(None);
        let other = change(&first, id, &text.replace("(checkbox)", "(separator)")).unwrap();
        assert!(has_compiled(&other));
        let line = "action 1: \"Edit\" (edit, icon 5, hidden when editing)\n";
        let new = change(&first, id, &text.replace(line, "")).unwrap();
        assert!(!has_compiled(&new));
    }

    #[test]
    fn mistakes_in_actions_are_refused() {
        let (raw, id) = database();
        let first = change(&raw, id, ACTIONS_OF_FORM).unwrap();
        let text = source(&first, id).text(None);
        for (from, to, reason) in [
            (
                "bar height: 30px",
                "bar height: 30",
                "line 5: bar height: this is 'default'",
            ),
            (
                "bar height: 30px",
                "height: 30px",
                "line 5: 'height' is no option",
            ),
            ("bar height: 30px", "bar background: red", "is there twice"),
            ("double, red", "dotted, red", "'single', 'double', 'triple'"),
            (
                "solid 0px 0px 1px 0px",
                "solid 0px 1px",
                "one width or four",
            ),
            (
                "(edit, icon 5,",
                "(edit, icons 5,",
                "'icons 5' is no property",
            ),
            ("\"Edit\" (", "Edit (", "in quotation marks"),
            ("(checkbox)", "(checkbox, separator)", "does not fit"),
            (
                "(checkbox)",
                "(icon 3, image \"a\")",
                "either an icon or an image",
            ),
            ("\"More\\Greet, all\" (", "\"Save\" (", "already an action"),
            (
                "action Save, hide when",
                "action Store, hide when",
                "belongs to no action",
            ),
            (
                "---- action Save, click (formula) ----\n@Command([FileSave])\n\n",
                "",
                "is missing",
            ),
            (
                "action 1:",
                "action 9: \"X\" (shared action 8)\naction 1:",
                "no shared action 8",
            ),
            (
                "action 1:",
                "action 9: \"X\" (shared action 7)\naction 1:",
                "is \"Shared\"",
            ),
            (
                "action 1:",
                "action 9: \"X\"\naction 1:",
                "click (formula) ----'",
            ),
        ] {
            assert!(text.contains(from), "{from}");
            let error = change(&first, id, &text.replacen(from, to, 1));
            let error = error.map(|_| to).unwrap_err().to_string();
            assert!(error.contains(reason), "{to}: {error}");
        }
    }
}
