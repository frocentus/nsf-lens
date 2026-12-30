//! Finds mistakes in the syntax of JavaScript, for the browser, the Notes client
//! and the server.
//!
//! Only the first mistake of a script is reported, as what follows is often wrong
//! because of it. Right code must never be reported, so this check is silent where
//! it is not sure, and it does not know which names exist.

mod lexer;
mod parser;
mod xpage;

use std::ops::Range;

use crate::script_check::{heading, Problem, Severity};
use parser::Parser;

/// Enough for the depth at which the parser gives up.
const STACK: usize = 16 << 20;

/// The language, which is much older on the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Dialect {
    Browser,
    Server,
}

/// Where a script runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScriptPlace {
    /// All of a page: a script library or the JS header.
    Page,
    /// The event of a field, button and so on, where `return` is possible.
    Event,
    /// The server, with the additions of Notes: `@UserName()`, `var doc:NotesDocument`.
    Server,
}

/// The first mistake in a script.
pub fn check_javascript(source: &str, place: ScriptPlace) -> Vec<Problem> {
    let mistake = with_stack(|| first_mistake(source, place).into_iter().collect());
    let mistakes = mistake.into_iter();
    mistakes
        .map(|(range, message)| problem(source, range, message))
        .collect()
}

/// The parser calls itself for blocks in blocks, and the callers can have used a
/// part of their stack.
fn with_stack<T: Send>(find: impl FnOnce() -> Vec<T> + Send) -> Vec<T> {
    std::thread::scope(|scope| {
        let thread = std::thread::Builder::new().stack_size(STACK);
        let thread = thread.spawn_scoped(scope, find).ok();
        thread.and_then(|t| t.join().ok()).unwrap_or_default()
    })
}

/// The place of the mistake is in characters.
fn first_mistake(source: &str, place: ScriptPlace) -> Option<(Range<usize>, String)> {
    // A header can end the script and begin another one.
    if place != ScriptPlace::Server && source.to_ascii_lowercase().contains("</script") {
        return None;
    }
    let dialect = match place {
        ScriptPlace::Server => Dialect::Server,
        _ => Dialect::Browser,
    };
    let read = |is_async: bool| {
        let mut parser = match Parser::new(source, dialect, place != ScriptPlace::Page) {
            Ok(parser) => parser,
            Err(stop) => return stop.mistake(),
        };
        if is_async {
            parser.allow_await();
        }
        let mistake = parser.program().err()?.mistake();
        // What the server puts between the words of a script can make it right.
        mistake.filter(|_| !parser.is_computed())
    };
    let mistake = read(false)?;
    // Modules can wait outside of functions.
    let is_module = place == ScriptPlace::Page && source.contains("await");
    if is_module && read(true).is_none() {
        return None;
    }
    Some(mistake)
}

/// The first mistake in each piece of JavaScript in the source of an XPage or a
/// custom control: the code for the server in `#{javascript:…}`, and the scripts
/// for the browser.
pub fn check_xpage_javascript(source: &str) -> Vec<Problem> {
    let mistakes = with_stack(|| xpage::mistakes(source)).into_iter();
    mistakes
        .map(|(range, message)| problem(source, range, message))
        .collect()
}

/// The mistakes in the JavaScript of a file of a design, such as
/// `script-libraries/Tools.jss` or `forms/Order.txt`. Other files have none.
pub fn check_file_javascript(path: &str, text: &str) -> Vec<Problem> {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let ending = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
    match ending.as_deref() {
        // What agents can do with `return` is not known.
        Some("js") if path.starts_with("agents/") => check_javascript(text, ScriptPlace::Event),
        Some("js") => check_javascript(text, ScriptPlace::Page),
        Some("jss") => check_javascript(text, ScriptPlace::Server),
        Some("xsp") => check_xpage_javascript(text),
        Some("txt") => check_design_javascript(text),
        _ => Vec::new(),
    }
}

/// The mistakes in the JavaScript of a design file, such as `forms/Order.txt`,
/// where each script is a section of its own.
pub fn check_design_javascript(text: &str) -> Vec<Problem> {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut problems = Vec::new();
    let mut at = 0;
    while at < lines.len() {
        let place = heading(lines[at]).and_then(place_of);
        at += 1;
        let from = at;
        while at < lines.len() && heading(lines[at]).is_none() {
            at += 1;
        }
        if let Some(place) = place {
            let found = check_javascript(&lines[from..at].join("\n"), place);
            problems.extend(found.into_iter().map(|p| Problem {
                line: p.line + from,
                ..p
            }));
        }
    }
    problems
}

/// Where the script below a heading runs, such as `button OK, onClick (JavaScript)`.
fn place_of(heading: &str) -> Option<ScriptPlace> {
    if heading.ends_with("(server JavaScript)") || heading == "server JavaScript" {
        return Some(ScriptPlace::Server);
    }
    let event = heading.strip_suffix("(JavaScript)")?.trim_end();
    Some(match event.ends_with("JS header") {
        true => ScriptPlace::Page,
        // What the Notes client does with `return` in its header is not known.
        false => ScriptPlace::Event,
    })
}

/// A mistake at some characters, or at those in their first line.
fn problem(source: &str, range: Range<usize>, message: String) -> Problem {
    let mut line = 0;
    let mut column = 0;
    let mut place = None;
    for (i, c) in source.chars().enumerate() {
        if i == range.start {
            place = Some((line, column));
        }
        if place.is_some() && (i >= range.end || matches!(c, '\n' | '\r')) {
            break;
        }
        match c {
            '\n' => (line, column) = (line + 1, 0),
            _ => column += c.len_utf16(),
        }
    }
    let (line, start) = place.unwrap_or((line, column));
    Problem {
        line,
        start,
        end: column,
        message,
        severity: Severity::Error,
    }
}

#[cfg(test)]
mod tests;
