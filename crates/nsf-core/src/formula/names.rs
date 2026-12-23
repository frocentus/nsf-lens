//! `@Name`: the parts of user and server names.

use super::functions::Call;
use super::value::{Outcome, Problem, Value};

/// Components of a hierarchical name with their labels, such as `CN` and `O`.
struct Name<'a> {
    parts: Vec<(&'a str, &'a str)>,
    labelled: bool,
}

const LABELS: [&str; 10] = ["CN", "OU", "O", "C", "G", "S", "I", "Q", "A", "P"];

/// Is the text an internet address such as `anna@acme.com`?
fn is_address(name: &str) -> bool {
    name.contains('@') && !name.contains('/')
}

impl<'a> Name<'a> {
    /// `None` for names without hierarchy.
    fn read(text: &'a str) -> Option<Self> {
        let parts: Vec<&str> = text.split('/').collect();
        let labels = parts.iter().map(|part| {
            let (label, value) = part.split_once('=')?;
            let mut labels = LABELS.iter();
            let known = labels.find(|l| l.eq_ignore_ascii_case(label.trim()))?;
            Some((*known, value))
        });
        if let Some(parts) = labels.collect() {
            return Some(Self {
                parts,
                labelled: true,
            });
        }
        if parts.len() < 2 || is_address(text) {
            return None;
        }
        // Without labels the last part is the organization, or the country if
        // it has two letters and there is enough in front of it.
        let last = parts.len() - 1;
        let country = parts.len() > 2 && is_country(parts[last]);
        let organization = if country { last - 1 } else { last };
        let labelled = parts.iter().enumerate().map(|(index, part)| {
            let label = match index {
                0 => "CN",
                _ if index < organization => "OU",
                _ if index == organization => "O",
                _ => "C",
            };
            (label, *part)
        });
        Some(Self {
            parts: labelled.filter(|p| !p.1.is_empty()).collect(),
            labelled: false,
        })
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
        // Parts of the person's name come first, in a fixed order.
        let order = |label: &str| match label {
            "G" => 0,
            "I" => 1,
            "S" => 2,
            "Q" => 3,
            _ => 4,
        };
        let mut parts = self.parts.clone();
        parts.sort_by_key(|p| order(p.0));
        let parts = parts.iter().map(|(label, value)| match (*label, *value) {
            ("CN", "*") => "*".to_string(),
            (label, value) => format!("{label}={value}"),
        });
        parts.collect::<Vec<_>>().join("/")
    }

    fn abbreviated(&self) -> String {
        let values: Vec<&str> = self.parts.iter().map(|p| p.1).collect();
        let start = if self.part("CN").is_empty() { "/" } else { "" };
        start.to_string() + &values.join("/")
    }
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
    let part = |label| name.as_ref().map_or("", |n| n.part(label)).to_string();
    let unit = |number| name.as_ref().map_or("", |n| n.unit(number)).to_string();
    let address = internet(text);
    let local = address.and_then(|a| a.1.split('@').next()).unwrap_or("");
    Some(match action.to_ascii_uppercase().as_str() {
        "CANONICALIZE" => name.map_or(text.to_string(), |n| n.canonical()),
        "ABBREVIATE" => match name {
            Some(name) if name.labelled && !name.is_personal() => name.abbreviated(),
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
            Some(name) if name.part("CN").is_empty() => String::new(),
            Some(_) => text.split_once('/').map_or("", |t| t.1).to_string(),
            None => String::new(),
        },
        "TOKEYWORD" => match name {
            Some(name) => {
                let units = ["C", "O", "OU"];
                let parts = name.parts.iter().rev().filter(|p| units.contains(&p.0));
                parts.map(|p| p.1).collect::<Vec<_>>().join("\\")
            }
            None => text.to_string(),
        },
        "LP" => local.to_string(),
        "PHRASE" => address.map_or("", |a| a.0).to_string(),
        "ADDRESS821" => address.map_or("", |a| a.1).to_string(),
        _ => return None,
    })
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
