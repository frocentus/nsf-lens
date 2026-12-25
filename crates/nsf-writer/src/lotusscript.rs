//! LotusScript in the form in which the designer stores it: divided into
//! sections, each after a line with its name.

const MARK: &str = "'++LotusScript Development Environment:2:";

/// What a line of source is a part of.
#[derive(Clone, Copy, PartialEq)]
enum Text {
    Code,
    /// `%REM` up to `%END REM`.
    Remark,
    /// A string in `|` or `{}` can have several lines. This is its end.
    String(char),
}

/// The kinds of procedures, and their number in the mark.
const PROCEDURES: [(&str, u8); 4] = [
    ("function", 1),
    ("sub", 2),
    ("property get", 3),
    ("property set", 4),
];

struct Procedure {
    kind: u8,
    name: String,
    header: String,
    text: String,
}

#[derive(Default)]
struct Script {
    options: String,
    declarations: String,
    /// The first lines of classes.
    classes: Vec<String>,
    procedures: Vec<Procedure>,
}

impl Script {
    /// The part that was read last.
    fn last_part(&mut self, in_options: bool) -> &mut String {
        match self.procedures.last_mut() {
            Some(last) => &mut last.text,
            None if in_options => &mut self.options,
            None => &mut self.declarations,
        }
    }
}

/// Divide source as the designer does. Statements that are not part of a
/// procedure go to the declarations, and procedures and classes are declared
/// ahead, so that they can be used in any order.
pub(crate) fn designer_source(source: &str) -> Result<String, String> {
    let script = divide(source)?;
    let mut out = String::new();
    let mut section = |name: &str, place: &str, text: &str| {
        out += &format!("{MARK}{name}:{place}\n{}\n\n", text.trim_matches('\n'));
    };
    section("5:(Options)", "0:74", &script.options);
    let declared = script.procedures.iter().map(|p| &p.header);
    let forward: String = (script.classes.iter().chain(declared))
        .map(|header| format!("Declare {header}\n"))
        .collect();
    section("5:(Forward)", "0:1", &forward);
    section("5:(Declarations)", "0:10", &script.declarations);
    for p in &script.procedures {
        let lower = p.name.to_lowercase();
        let place = match &lower[..] {
            "initialize" | "terminate" => "1:10",
            _ => "1:8",
        };
        let suffix = match p.kind {
            3 => " Get",
            4 => " Set",
            _ => "",
        };
        section(&format!("{}:{}{suffix}", p.kind, p.name), place, &p.text);
    }
    out.truncate(out.trim_end_matches('\n').len());
    out.push('\n');
    Ok(out)
}

fn divide(source: &str) -> Result<Script, String> {
    let mut script = Script::default();
    // Comments and blank lines go to the statement that follows.
    let mut pending = String::new();
    let mut in_options = true;
    let mut text = Text::Code;
    // The statement at which a block starts, and the words at its end.
    let mut block: Option<(usize, &str)> = None;
    let mut conditions = 0;
    let mut lines = source.lines().enumerate();
    while let Some((number, line)) = lines.next() {
        if line.starts_with("'++LotusScript Development Environment") {
            return Err(format!("line {} is a mark of the designer", number + 1));
        }
        let is_code = text == Text::Code;
        let mut statement = format!("{line}\n");
        let words = if is_code { words(line) } else { String::new() };
        let mut continued = scan(line, &mut text);
        while is_code && (continued || matches!(text, Text::String(_))) {
            let Some((_, line)) = lines.next() else { break };
            statement += line;
            statement.push('\n');
            continued = scan(line, &mut text);
        }
        let is = |start: &str| starts_with_words(&words, start);
        if let Some((_, end)) = block {
            // A block inside of a procedure or class.
            let target = match end {
                "end class" | "end type" => &mut script.declarations,
                _ => &mut script.procedures.last_mut().ok_or("no procedure")?.text,
            };
            *target += &statement;
            if is(end) {
                block = None;
            }
            continue;
        }
        if words.is_empty() {
            pending += &statement;
            continue;
        }
        if is("%if") {
            conditions += 1;
        } else if is("%end if") || is("%endif") {
            conditions -= 1;
        }

        let plain = without_modifiers(&words);
        let procedure = PROCEDURES
            .iter()
            .find(|(start, _)| starts_with_words(plain, start));
        if let Some(&(start, kind)) = procedure {
            if conditions > 0 {
                let line = number + 1;
                return Err(format!("line {line}: a procedure inside of %If"));
            }
            let name = name_after(line, start);
            let name = name.ok_or_else(|| format!("line {}: no name", number + 1))?;
            // Only comments directly in front of it belong to the procedure.
            let near = pending.rfind("\n\n").map_or(0, |at| at + 2);
            let text = pending.split_off(near) + &statement;
            *script.last_part(in_options) += &std::mem::take(&mut pending);
            script.procedures.push(Procedure {
                kind,
                name,
                header: statement.trim().to_owned(),
                text,
            });
            in_options = false;
            let end = match kind {
                1 => "end function",
                2 => "end sub",
                _ => "end property",
            };
            block = Some((number, end));
            continue;
        }
        in_options &= is_option(&words);
        let target = match in_options {
            true => &mut script.options,
            false => &mut script.declarations,
        };
        *target += &std::mem::take(&mut pending);
        *target += &statement;
        if starts_with_words(plain, "class") {
            script.classes.push(statement.trim().to_owned());
            block = Some((number, "end class"));
        } else if starts_with_words(plain, "type") {
            block = Some((number, "end type"));
        }
    }
    if let Some((number, end)) = block {
        return Err(format!("line {}: there is no '{end}'", number + 1));
    }
    if text != Text::Code {
        return Err("a comment or a string has no end".into());
    }
    *script.last_part(in_options) += &pending;
    Ok(script)
}

/// The statements that the designer keeps in the options.
fn is_option(words: &str) -> bool {
    let first = words.split(' ').next().unwrap_or("");
    let types = [
        "bool", "byte", "cur", "dbl", "int", "lng", "sng", "str", "var",
    ];
    matches!(first, "option" | "use" | "uselsx" | "%include")
        || first
            .strip_prefix("def")
            .is_some_and(|t| types.contains(&t))
}

/// The first words of a line in lower case, with single spaces. Empty for a
/// comment.
fn words(line: &str) -> String {
    let end = line.find(['\'', '(', '"', '|', '{', ':', '=']);
    let line = line[..end.unwrap_or(line.len())].to_lowercase();
    let words: Vec<&str> = line.split_whitespace().collect();
    match words.first() {
        Some(&"rem" | &"%rem") => String::new(),
        _ => words.join(" "),
    }
}

fn starts_with_words(words: &str, start: &str) -> bool {
    let rest = words.strip_prefix(start);
    rest.is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
}

fn without_modifiers(mut words: &str) -> &str {
    while let Some((first, rest)) = words.split_once(' ') {
        if !matches!(first, "public" | "private" | "static") {
            break;
        }
        words = rest;
    }
    words
}

/// The name after the words of `start`, as it is written.
fn name_after(line: &str, start: &str) -> Option<String> {
    let last = start.rsplit(' ').next()?;
    let mut words = line.split(|c: char| c.is_whitespace() || c == '(');
    words.find(|w| w.eq_ignore_ascii_case(last))?;
    let name = words.find(|w| !w.is_empty())?;
    // A name can end with the sign of its type.
    let name = name.trim_end_matches(['$', '%', '&', '!', '#', '@']);
    (!name.is_empty()).then(|| name.to_owned())
}

/// Follow comments and strings through a line. Returns whether the statement
/// goes on in the next one.
fn scan(line: &str, text: &mut Text) -> bool {
    let trimmed = line.trim_start().to_lowercase();
    match text {
        Text::Remark => {
            let mut words = trimmed.split_whitespace();
            if matches!((words.next(), words.next()), (Some("%end"), Some("rem")))
                || trimmed.starts_with("%endrem")
            {
                *text = Text::Code;
            }
            return false;
        }
        Text::Code if starts_with_words(&trimmed, "%rem") || trimmed.starts_with("%rem\t") => {
            *text = Text::Remark;
            return false;
        }
        Text::Code if starts_with_words(&trimmed, "rem") || trimmed.starts_with("rem\t") => {
            return false;
        }
        _ => {}
    }
    // The last character, and the one in front of it.
    let (mut before, mut last) = (' ', ' ');
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        if let Text::String(end) = *text {
            if c == end {
                *text = Text::Code;
            }
            continue;
        }
        match c {
            '\'' => break,
            // This string ends in the same line.
            '"' => {
                chars.by_ref().find(|c| *c == '"');
            }
            '|' => *text = Text::String('|'),
            '{' => *text = Text::String('}'),
            _ => {}
        }
        if !(c.is_whitespace() && last == '_') {
            (before, last) = (last, c);
        }
    }
    // A name can end with `_` as well.
    last == '_' && !before.is_alphanumeric() && *text == Text::Code
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_gets_the_marks_of_the_designer() {
        let parts = [
            ("5:(Options):0:74", "Option Public\nUse \"lib\""),
            (
                "5:(Forward):0:1",
                "Declare Class C\nDeclare Private Function F%(a As String, _\n\
                 b As String) As Integer\nDeclare Property Get P As String",
            ),
            (
                "5:(Declarations):0:10",
                "Dim a As String\nClass C\n\tSub New\n\tEnd Sub\nEnd Class\n\
                 Declare Function D Lib \"x\" (ByVal a As Long) As Long\nDim b As String",
            ),
            (
                "1:F:1:8",
                "'About F\nPrivate Function F%(a As String, _\nb As String) As Integer\n\
                 \tF = |\nEnd Function\n| + \"'\" + {\"}\n%REM\nEnd Function\n%END REM\n\
                 End Function",
            ),
            ("3:P Get:1:8", "Property Get P As String\nEnd Property"),
        ];
        // The last declaration comes after a function.
        let (declarations, last) = parts[2].1.rsplit_once('\n').unwrap();
        let (options, function, property) = (parts[0].1, parts[3].1, parts[4].1);
        let source = format!("{options}\n{declarations}\n\n{function}\n{last}\n{property}");
        let expected: String = (parts.iter())
            .map(|(mark, text)| format!("{MARK}{mark}\n{text}\n"))
            .collect();
        let out = designer_source(&source).unwrap();
        let lines = out.lines().filter(|l| !l.is_empty());
        assert!(lines.eq(expected.lines()), "{out}");
    }

    #[test]
    fn incomplete_source_is_refused() {
        for source in [
            "Sub A",
            "Class A\nSub New\nEnd Sub",
            "a = |b",
            "%REM\nSub A\nEnd Sub",
            "%If X\nSub A\nEnd Sub\n%End If",
            "Sub\nEnd Sub",
            "'++LotusScript Development Environment:2:5:(Options):0:74",
        ] {
            assert!(designer_source(source).is_err(), "{source}");
        }
    }
}
