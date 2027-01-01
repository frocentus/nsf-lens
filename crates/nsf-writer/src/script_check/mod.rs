//! Finds mistakes in LotusScript while it is written.
//!
//! The compiler next to this module knows a part of the language and refuses the
//! rest. A user must not be told that right code is wrong, so this check has its
//! own parser for the whole language. It only reports what Notes would refuse,
//! too, and is silent where it does not know enough: for example, unknown names
//! are not reported if a script library cannot be read.

mod expressions;
pub mod items;
pub mod java;
mod lexer;
mod names;
mod objects;
mod scope;
mod statements;
pub mod suggest;
pub mod words;

use items::FormField;
use java::JavaTypes;
use scope::{Checker, Known, Module};
use suggest::{Around, Cursor, ScriptCall, ScriptSpot};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    /// Notes would refuse the script.
    Error,
    /// Something could not be checked.
    Information,
}

/// A mistake in a script. Lines count from 0, and so do the places in the line,
/// in units of UTF-16 as in most editors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub line: usize,
    pub start: usize,
    pub end: usize,
    pub message: String,
    pub severity: Severity,
}

/// What a script library or another file could be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    Source(String),
    /// A script library with Java code, which has no names for the script.
    Java,
    /// It certainly does not exist, which is a mistake.
    Missing,
    /// It could not be looked for.
    Unknown,
}

/// Finds the source of other scripts.
pub trait Sources {
    /// A script library by the name in `Use`.
    fn library(&self, name: &str) -> Found;
    /// A file of `%INCLUDE`.
    fn include(&self, _name: &str) -> Found {
        Found::Unknown
    }
    /// The script in the part *Globals* of a form, if this one belongs to it.
    fn globals(&self) -> Option<String> {
        None
    }
    /// The names of all script libraries, for suggestions.
    fn libraries(&self) -> Vec<String> {
        Vec::new()
    }
    /// The fields that documents can have, for suggestions.
    fn fields(&self) -> Vec<FormField> {
        Vec::new()
    }
}

/// More mistakes than these are not worth showing.
const MOST: usize = 100;

/// Checks scripts, and remembers the declarations in script libraries.
#[derive(Debug, Default)]
pub struct ScriptChecker {
    known: Known,
}

impl ScriptChecker {
    /// The mistakes in a script, in the order of their places.
    pub fn check_script(&self, source: &str, sources: &dyn Sources) -> Vec<Problem> {
        self.known.next_round();
        self.check(source, sources)
    }

    /// The mistakes in the LotusScript of a design file, such as
    /// `forms/Order.txt`, where each script is a section of its own.
    pub fn check_design(&self, text: &str, sources: &dyn Sources) -> Vec<Problem> {
        self.known.next_round();
        let scripts = Scripts::read(text);
        let part = scripts.part(sources);
        let mut problems = Vec::new();
        for (name, from, script) in &scripts.list {
            let found = match is_script_of_globals(name) {
                true => self.check(script, sources),
                false => self.check(script, &part),
            };
            problems.extend(found.into_iter().map(|p| Problem {
                line: p.line + from,
                ..p
            }));
        }
        problems.truncate(MOST);
        problems
    }

    /// What could be written at a place of a script. Lines count from 0, and
    /// characters in units of UTF-16.
    pub fn suggest_in_script(
        &self,
        source: &str,
        place: (usize, usize),
        sources: &dyn Sources,
        types: &dyn JavaTypes,
    ) -> Option<ScriptSpot> {
        let (cursor, around) = self.search(source, place, sources, types);
        suggest::spot(cursor, around)
    }

    /// The same for a design file, such as `forms/Order.txt`.
    pub fn suggest_in_design(
        &self,
        text: &str,
        place: (usize, usize),
        sources: &dyn Sources,
        types: &dyn JavaTypes,
    ) -> Option<ScriptSpot> {
        let (cursor, around) = self.search(text, place, sources, types);
        suggest::in_design(cursor, around, suggest::spot)
    }

    /// The procedure or method in whose arguments a place is.
    pub fn call_in_script(
        &self,
        source: &str,
        place: (usize, usize),
        sources: &dyn Sources,
        types: &dyn JavaTypes,
    ) -> Option<ScriptCall> {
        let (cursor, around) = self.search(source, place, sources, types);
        suggest::call(cursor, around)
    }

    /// The same for a design file.
    pub fn call_in_design(
        &self,
        text: &str,
        place: (usize, usize),
        sources: &dyn Sources,
        types: &dyn JavaTypes,
    ) -> Option<ScriptCall> {
        let (cursor, around) = self.search(text, place, sources, types);
        suggest::in_design(cursor, around, suggest::call)
    }

    fn search<'a>(
        &'a self,
        source: &'a str,
        (line, character): (usize, usize),
        sources: &'a dyn Sources,
        types: &'a dyn JavaTypes,
    ) -> (Cursor<'a>, Around<'a>) {
        let cursor = Cursor {
            source,
            line,
            character,
        };
        let around = Around {
            sources,
            known: &self.known,
            types,
        };
        (cursor, around)
    }

    fn check(&self, source: &str, sources: &dyn Sources) -> Vec<Problem> {
        let read = lexer::read(source);
        let mut checker = Checker::new(&read.tokens);
        checker.problems = read.problems;
        checker.own = Module::read(&read.tokens);
        checker.load(&read.includes, sources, &self.known);
        checker.check_module();
        let mut problems = checker.problems;
        problems.sort_by_key(|p| (p.line, p.start));
        problems.dedup();
        problems.truncate(MOST);
        problems
    }
}

/// The scripts in a design file.
struct Scripts<'a> {
    /// The heading and the first line of each, and its text.
    list: Vec<(&'a str, usize, String)>,
}

impl<'a> Scripts<'a> {
    fn read(text: &'a str) -> Self {
        let lines: Vec<&str> = text.split('\n').collect();
        let mut list = Vec::new();
        let mut at = 0;
        while at < lines.len() {
            let name = heading(lines[at]);
            at += 1;
            let from = at;
            while at < lines.len() && heading(lines[at]).is_none() {
                at += 1;
            }
            let is_script = |n: &&str| n.ends_with("(LotusScript)") || *n == "LotusScript";
            if let Some(name) = name.filter(is_script) {
                list.push((name, from, lines[from..at].join("\n")));
            }
        }
        Self { list }
    }

    fn part<'b>(&self, sources: &'b dyn Sources) -> PartOfDesign<'b> {
        let globals = self.list.iter();
        let globals = globals.filter(|(name, ..)| is_script_of_globals(name));
        let globals: Vec<&str> = globals.map(|(.., script)| script.as_str()).collect();
        PartOfDesign {
            globals: globals.join("\n"),
            sources,
        }
    }
}

fn is_script_of_globals(name: &str) -> bool {
    name.starts_with("globals (") || name.starts_with("globals,")
}

pub(crate) fn heading(line: &str) -> Option<&str> {
    line.trim_end().strip_prefix("---- ")?.strip_suffix(" ----")
}

/// The sources for a script of a form, which has the part *Globals*, too.
struct PartOfDesign<'a> {
    globals: String,
    sources: &'a dyn Sources,
}

impl Sources for PartOfDesign<'_> {
    fn library(&self, name: &str) -> Found {
        self.sources.library(name)
    }

    fn include(&self, name: &str) -> Found {
        self.sources.include(name)
    }

    fn globals(&self) -> Option<String> {
        Some(self.globals.clone())
    }

    fn libraries(&self) -> Vec<String> {
        self.sources.libraries()
    }

    fn fields(&self) -> Vec<FormField> {
        self.sources.fields()
    }
}

#[cfg(test)]
mod tests;
