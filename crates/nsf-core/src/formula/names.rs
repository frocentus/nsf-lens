//! `@Name`: the parts of user and server names.

use super::functions::Call;
use super::value::{Outcome, Problem, Value};

/// Components of a hierarchical name with their labels, such as `CN` and `O`.
struct Name<'a> {
    /// In the order of [`LABELS`].
    parts: Vec<(&'a str, &'a str)>,
    labelled: bool,
    /// Notes does not convert names with unknown, repeated or missing parts.
    valid: bool,
    /// Is the organization missing?
    open: bool,
}

/// The order in a canonical name: parts of the person's name come first.
const LABELS: [&str; 10] = ["G", "I", "S", "Q", "CN", "OU", "O", "P", "A", "C"];

/// A name has at most this many units.
const MAX_UNITS: usize = 4;

/// Is the text an internet address such as `anna@acme.com`?
fn is_address(name: &str) -> bool {
    name.contains('@') && !name.contains('/')
}

impl<'a> Name<'a> {
    /// `None` for names without hierarchy.
    fn read(text: &'a str) -> Option<Self> {
        let parts: Vec<&str> = text.split('/').map(str::trim).collect();
        let mut name = if parts.iter().any(|part| label(part).is_some()) {
            Self::labelled(&parts)
        } else if parts.len() < 2 || is_address(text) {
            return None;
        } else {
            Self::unlabelled(&parts)
        };
        let units = name.parts.iter().filter(|p| p.0 == "OU").count();
        // The units next to the organization stay.
        let mut surplus = units.saturating_sub(MAX_UNITS);
        name.valid &= surplus == 0 || !name.labelled;
        name.parts.retain(|p| {
            let dropped = p.0 == "OU" && surplus > 0;
            surplus -= usize::from(dropped);
            !dropped
        });
        name.valid &= units == 0 || name.has("O") || name.has("C");
        let person_only = name.labelled && name.valid && name.parts.iter().all(|p| p.0 == "CN");
        name.open = person_only || name.parts.contains(&("O", ""));
        name.parts.retain(|p| !p.1.is_empty());
        let order = |part: &(&str, &str)| LABELS.iter().position(|l| *l == part.0);
        name.parts.sort_by_key(order);
        Some(name)
    }

    fn labelled(texts: &[&'a str]) -> Self {
        let mut parts: Vec<(&str, &str)> = Vec::new();
        // A plus sign would join several labels in one part.
        let mut valid = !texts.iter().any(|t| t.contains('+'));
        for text in texts.iter().filter(|t| !t.is_empty()) {
            let previous = parts.last().map(|p| p.0);
            let (label, value) = match (label(text), previous) {
                (Some(part), _) => part,
                (None, None) if *text == "*" => ("CN", *text),
                // A slash in the name of a unit or country.
                (None, Some(label @ ("OU" | "C"))) if !text.contains('=') => (label, *text),
                (None, _) => {
                    valid = false;
                    continue;
                }
            };
            let known = parts.iter_mut().find(|p| p.0 == label && label != "OU");
            match known {
                Some(country) if label == "C" => country.1 = value,
                Some(_) => valid = false,
                None => parts.push((label, value)),
            }
        }
        Self {
            parts,
            labelled: true,
            valid,
            open: false,
        }
    }

    /// Without labels the last part is the organization, or the country if it
    /// has two letters.
    fn unlabelled(texts: &[&'a str]) -> Self {
        let last = texts.len() - 1;
        let country = is_country(texts[last]);
        let organization = if country { last - 1 } else { last };
        let labelled = texts.iter().enumerate().map(|(index, text)| {
            let label = match index {
                0 => "CN",
                _ if index < organization => "OU",
                _ if index == organization => "O",
                _ => "C",
            };
            (label, *text)
        });
        Self {
            parts: labelled.collect(),
            labelled: false,
            valid: !texts.iter().any(|t| t.contains('=')),
            open: false,
        }
    }

    fn has(&self, label: &str) -> bool {
        self.parts.iter().any(|p| p.0 == label)
    }

    fn part(&self, label: &str) -> &'a str {
        let found = self.parts.iter().find(|p| p.0 == label);
        found.map_or("", |p| p.1)
    }

    /// Units count from the organization to the person.
    fn unit(&self, number: usize) -> &'a str {
        let mut units = self.parts.iter().rev().filter(|p| p.0 == "OU");
        units.nth(number - 1).map_or("", |p| p.1)
    }

    fn is_personal(&self) -> bool {
        let mut parts = self.parts.iter();
        parts.any(|p| ["G", "S", "I", "Q", "A", "P"].contains(&p.0))
    }

    fn canonical(&self) -> String {
        let parts = self
            .parts
            .iter()
            .map(|(label, value)| match (*label, *value) {
                ("CN", "*") => "*".to_string(),
                (label, value) => format!("{label}={value}"),
            });
        parts.collect::<Vec<_>>().join("/")
    }

    fn abbreviated(&self) -> String {
        // Without its label, a short organization would become a country.
        let ambiguous = |value: &str| value.len() == 2 && !self.has("C");
        let parts = self.parts.iter().map(|(label, value)| match *label {
            "O" if ambiguous(value) => format!("O={value}"),
            _ => value.to_string(),
        });
        let start = if self.has("CN") { "" } else { "/" };
        start.to_string() + &parts.collect::<Vec<_>>().join("/")
    }
}

/// The text behind the name of the person.
fn behind_person(text: &str, labelled: bool) -> &str {
    let mut rest = text;
    while let Some((part, behind)) = rest.split_once('/') {
        rest = behind;
        if !labelled || part == "*" || label(part.trim()).is_some_and(|p| p.0 == "CN") {
            return rest.trim_end_matches('/');
        }
    }
    ""
}

/// Label and value of a part such as `CN=Anna`.
fn label(part: &str) -> Option<(&'static str, &str)> {
    let (label, value) = part.split_once('=')?;
    let known = LABELS.iter().find(|l| l.eq_ignore_ascii_case(label))?;
    Some((known, value))
}

fn is_country(text: &str) -> bool {
    text.len() == 2 && text.bytes().all(|b| b.is_ascii_alphabetic())
}

/// Phrase and address of an internet address such as `"Anna" <anna@acme.com>`.
fn internet(text: &str) -> Option<(&str, &str)> {
    let (phrase, rest) = match text.split_once('<') {
        Some((phrase, rest)) => (phrase.trim(), rest.split('>').next().unwrap_or("")),
        None => ("", text.trim()),
    };
    is_address(rest).then_some((phrase, rest))
}

fn convert(action: &str, text: &str) -> Option<String> {
    let name = Name::read(text);
    // Notes takes a missing organization from the user.
    let action = action.to_ascii_uppercase();
    let takes_organization = ["CANONICALIZE", "ABBREVIATE", "O", "TOKEYWORD"];
    if takes_organization.contains(&&*action) && name.as_ref().is_some_and(|n| n.open) {
        return None;
    }
    let part = |label| name.as_ref().map_or("", |n| n.part(label)).to_string();
    let unit = |number| name.as_ref().map_or("", |n| n.unit(number)).to_string();
    let address = internet(text);
    let local = address.and_then(|a| a.1.split('@').next()).unwrap_or("");
    Some(match action.as_str() {
        "CANONICALIZE" => match name {
            Some(name) if name.valid => name.canonical(),
            _ => text.to_string(),
        },
        "ABBREVIATE" => match name {
            Some(name) if name.valid && !name.is_personal() => name.abbreviated(),
            _ => text.to_string(),
        },
        "CN" => match (name, address) {
            (Some(name), _) => name.part("CN").to_string(),
            (None, Some(("", _))) => local.to_string(),
            (None, Some((phrase, _))) => phrase.to_string(),
            (None, None) => text.to_string(),
        },
        "O" => part("O"),
        "OU1" => unit(1),
        "OU2" => unit(2),
        "OU3" => unit(3),
        "OU4" => unit(4),
        "C" => part("C"),
        "G" => part("G"),
        "S" => part("S"),
        "I" => part("I"),
        "Q" => part("Q"),
        "A" => part("A"),
        "P" => part("P"),
        "HIERARCHYONLY" => match name {
            Some(name) if name.has("CN") => behind_person(text, name.labelled).to_string(),
            _ => String::new(),
        },
        "TOKEYWORD" => match name {
            Some(name) => {
                let units = ["C", "O", "OU"];
                let parts = name.parts.iter().rev().filter(|p| units.contains(&p.0));
                parts.map(|p| p.1).collect::<Vec<_>>().join("\\")
            }
            None => text.to_string(),
        },
        "TOFIELD" | "TOAT" => text.to_string(),
        "LP" => local.to_string(),
        "PHRASE" => address.map_or("", |a| a.0).to_string(),
        "ADDRESS821" => address.map_or("", |a| a.1).to_string(),
        _ => return None,
    })
}

/// The name without its labels, or the text if it is no hierarchical name.
pub(crate) fn abbreviate(text: &str) -> String {
    convert("ABBREVIATE", text).unwrap_or_else(|| text.to_string())
}

/// The name with its labels, or the text if it is no hierarchical name.
pub(crate) fn canonicalize(text: &str) -> String {
    convert("CANONICALIZE", text).unwrap_or_else(|| text.to_string())
}

impl Call<'_> {
    pub(super) fn part_of_name(&self) -> Outcome {
        let ([action], [names, ..]) = (self.keywords, self.values) else {
            return Err(Problem::Unsupported);
        };
        let names = names.texts()?.iter();
        let converted: Option<Vec<String>> = names.map(|name| convert(action, name)).collect();
        converted.map(Value::Text).ok_or(Problem::Unsupported)
    }
}
