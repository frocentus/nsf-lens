//! The functions that calculate their result from values alone.

use super::collate::Collation;
use super::evaluate::{checked, compare_entries, Settings};
use super::names::abbreviate;
use super::value::{pairs, single, FormulaError, Outcome, Problem, Value};
use super::Formula;
use crate::Timedate;

/// A call of a function with calculated arguments.
pub(super) struct Call<'a> {
    pub name: &'a str,
    /// Arguments in brackets, such as `[CN]`.
    pub keywords: &'a [&'static str],
    pub values: &'a [Value],
    pub settings: &'a Settings,
}

impl Call<'_> {
    pub fn has(&self, keyword: &str) -> bool {
        let mut keywords = self.keywords.iter();
        keywords.any(|k| k.eq_ignore_ascii_case(keyword))
    }

    pub fn result(&self) -> Outcome {
        for group in [
            Self::simple,
            Self::numeric,
            Self::list,
            Self::text,
            Self::time,
        ] {
            match group(self) {
                Err(Problem::Unsupported) => {}
                result => return result,
            }
        }
        Err(Problem::Unsupported)
    }

    fn simple(&self) -> Outcome {
        let unary = |value: bool| Ok(Value::truth(value));
        match (self.name, self.values) {
            ("True" | "All" | "Success", []) => unary(true),
            ("False", []) => unary(false),
            ("Error", []) => Err(FormulaError::ERROR.into()),
            ("Pi", []) => Ok(Value::number(std::f64::consts::PI)),
            ("NewLine", []) => Ok(Value::text("\n")),
            ("Random", []) => {
                use std::hash::{BuildHasher, Hasher};
                // Every state is created with other keys.
                let state = std::collections::hash_map::RandomState::new();
                let bits = state.build_hasher().finish() >> 11;
                Ok(Value::number(bits as f64 / (1u64 << 53) as f64))
            }
            ("Failure", [value]) => Ok(value.clone()),
            ("UserName", []) => Ok(Value::text(self.settings.user_name.clone())),
            ("V3UserName", []) => Ok(Value::text(abbreviate(&self.settings.user_name))),
            ("Nothing" | "UrlQueryString", []) => Ok(Value::text("")),
            // The answers of Notes 14.5.1 under Windows.
            ("Version", []) => Ok(Value::text("505")),
            ("Platform", []) if self.keywords.is_empty() => Ok(Value::text("Windows/64")),
            // Notes knows the names of these but does not calculate them.
            ("BitAnd" | "BitOr" | "BitXor" | "BitNot" | "BitShift", _) => {
                Err(FormulaError::NOT_IMPLEMENTED.into())
            }
            ("CheckFormulaSyntax", [text]) => {
                let text = text.first_text()?;
                let empty = text.trim().is_empty();
                let error = match Formula::parse(text, &self.settings.locale) {
                    Err(error) if !empty => error,
                    _ => return Ok(Value::text("1")),
                };
                let before = text.chars().take(error.position);
                let line = 1 + before.clone().filter(|c| *c == '\n').count();
                let column = before.fold(1, |n, c| if c == '\n' { 1 } else { n + 1 });
                let token = text.chars().skip(error.position).enumerate();
                let token = token.take_while(|(i, c)| c.is_alphanumeric() || *i == 0);
                let token: String = token.map(|(_, c)| c).collect();
                Ok(Value::Text(vec![
                    error.code.to_string(),
                    line.to_string(),
                    column.to_string(),
                    (error.position + 1).to_string(),
                    token.chars().count().to_string(),
                    token,
                ]))
            }
            _ => Err(Problem::Unsupported),
        }
    }

    fn numeric(&self) -> Outcome {
        let each = |f: fn(f64) -> f64| {
            let list = self.values[0].numbers()?.iter();
            Ok(Value::Number(list.map(|n| checked(f(*n))).collect()))
        };
        let both = |f: fn(f64, f64) -> f64| {
            let (a, b) = (self.values[0].numbers()?, self.values[1].numbers()?);
            let list = pairs(a, b).map(|(a, b)| checked(f(*a, *b)));
            Ok(Value::Number(list.collect()))
        };
        match (self.name, self.values.len()) {
            ("Abs", 1) => each(f64::abs),
            ("Sign", 1) => each(|n| if n == 0.0 { 0.0 } else { n.signum() }),
            ("Integer", 1) => each(f64::trunc),
            ("Round", 1) => each(f64::round),
            ("Round", 2) => both(|n, factor| (n / factor).round() * factor),
            ("Sqrt", 1) => each(f64::sqrt),
            ("Exp", 1) => each(f64::exp),
            ("Ln", 1) => each(f64::ln),
            ("Log", 1) => each(f64::log10),
            ("Sin", 1) => each(f64::sin),
            ("Cos", 1) => each(f64::cos),
            ("Tan", 1) => each(f64::tan),
            ("ASin", 1) => each(f64::asin),
            ("ACos", 1) => each(f64::acos),
            ("ATan", 1) => each(f64::atan),
            // The first argument is x, unlike in other languages.
            ("ATan2", 2) => both(|x, y| match x == 0.0 && y == 0.0 {
                true => f64::INFINITY,
                false => y.atan2(x),
            }),
            ("Power", 2) => both(|base, exponent| match base == 0.0 && exponent <= 0.0 {
                true => f64::INFINITY,
                false => base.powf(exponent),
            }),
            ("Modulo", 2) => both(|a, b| (a % b).trunc()),
            ("Sum", 1..) => {
                let mut sum = 0.0;
                for value in self.values {
                    sum += value.numbers()?.iter().sum::<f64>();
                }
                Ok(Value::number(checked(sum)))
            }
            ("FloatEq", 2 | 3) => {
                let tolerance = match self.values.get(2) {
                    Some(value) => value.first_number()?,
                    None => 0.0001,
                };
                let (a, b) = (self.values[0].numbers()?, self.values[1].numbers()?);
                let equal = |a: &f64| b.iter().any(|b| (a - b).abs() <= tolerance);
                let equal = a.iter().any(equal);
                Ok(Value::truth(equal))
            }
            ("Max" | "Min", 1..) => {
                let (first, rest) = (&self.values[0], &self.values[1..]);
                if rest.is_empty() {
                    return self.extreme(first);
                }
                // Several arguments must be numbers, a list may be anything.
                rest.iter()
                    .try_fold(first.clone(), |a, b| self.larger(&a, b))
            }
            _ => Err(Problem::Unsupported),
        }
    }

    /// The largest or smallest element of a list.
    fn extreme(&self, value: &Value) -> Outcome {
        let largest = self.name == "Max";
        let sorted = sorted_in(value.clone(), Collation::default(), largest, self.settings);
        Ok(match sorted {
            Value::Text(list) => Value::Text(list.into_iter().take(1).collect()),
            Value::Number(list) => Value::Number(list.into_iter().take(1).collect()),
            Value::Time(list) => match list.first() {
                Some(entry) => Value::time(single(entry)),
                None => Value::time(Timedate::EMPTY),
            },
            other => other,
        })
    }

    /// `@Max` or `@Min` of two lists, pair by pair.
    fn larger(&self, a: &Value, b: &Value) -> Outcome {
        let choose = if self.name == "Max" {
            f64::max
        } else {
            f64::min
        };
        let list = pairs(a.numbers()?, b.numbers()?).map(|(a, b)| choose(*a, *b));
        Ok(Value::Number(list.collect()))
    }

    fn list(&self) -> Outcome {
        match (self.name, self.values) {
            ("Elements", [value]) => {
                let count = match value {
                    value if value.is_empty_text() => 0,
                    Value::Text(list) => list.len(),
                    Value::Number(list) => list.len(),
                    Value::Time(list) => {
                        let one = |t: &&crate::TimeEntry| matches!(t, crate::TimeEntry::One(_));
                        list.iter().filter(one).count()
                    }
                    _ => 0,
                };
                Ok(Value::number(count as f64))
            }
            ("Count", [value]) => {
                let count = match value {
                    Value::Text(list) => list.len(),
                    Value::Number(list) => list.len(),
                    Value::Time(list) => list.len(),
                    _ => 1,
                };
                Ok(Value::number(count.max(1) as f64))
            }
            ("Subset", [list, count]) => {
                let count = count.count()?;
                if count == 0 {
                    return Err(FormulaError::SUBSET_ZERO.into());
                }
                Ok(match list {
                    Value::Text(list) => Value::Text(subset(list, count)),
                    Value::Number(list) => Value::Number(subset(list, count)),
                    Value::Time(list) => Value::Time(subset(list, count)),
                    Value::Other(..) => return Err(FormulaError::LIST_EXPECTED.into()),
                    other => other.clone(),
                })
            }
            ("Sort", [list]) => Ok(sorted_in(
                list.clone(),
                Collation::default(),
                false,
                self.settings,
            )),
            ("Unique", [list]) => {
                let mut seen = std::collections::HashSet::new();
                let list = list.texts()?.iter();
                let unique = list.filter(|t| seen.insert(t.as_str())).cloned();
                Ok(Value::Text(unique.collect()))
            }
            ("Member", [value, list]) => {
                let (value, list) = (value.first_text()?, list.texts()?);
                let place = list.iter().position(|t| t == value);
                Ok(Value::number(place.map_or(0.0, |p| p as f64 + 1.0)))
            }
            ("IsMember" | "IsNotMember", [values, list]) => {
                let (values, list) = (values.texts()?, list.texts()?);
                let list: std::collections::HashSet<&String> = list.iter().collect();
                let mut values = values.iter();
                Ok(Value::truth(match self.name {
                    "IsMember" => values.all(|v| list.contains(v)),
                    _ => !values.any(|v| list.contains(v)),
                }))
            }
            ("Replace", [list, from, to]) => {
                let (list, from, to) = (list.texts()?, from.texts()?, to.texts()?);
                let mut table = std::collections::HashMap::new();
                for (index, from) in from.iter().enumerate() {
                    let to = to.get(index).cloned().unwrap_or_default();
                    table.entry(from).or_insert(to);
                }
                let replaced = list.iter().map(|t| table.get(t).unwrap_or(t).clone());
                Ok(Value::Text(replaced.collect()))
            }
            ("Compare", [a, b]) => {
                let collation = Collation {
                    ignore_case: self.has("CaseInsensitive"),
                    ignore_accents: self.has("AccentInsensitive"),
                    unicode: false,
                };
                let compare = |(a, b): (&String, &String)| match collation.compare(a, b) {
                    std::cmp::Ordering::Less => -1.0,
                    std::cmp::Ordering::Equal => 0.0,
                    std::cmp::Ordering::Greater => 1.0,
                };
                let result = pairs(a.texts()?, b.texts()?).map(compare);
                Ok(Value::Number(result.collect()))
            }
            _ => Err(Problem::Unsupported),
        }
    }
}

fn subset<T: Clone>(list: &[T], count: i64) -> Vec<T> {
    let size = usize::try_from(count.unsigned_abs()).unwrap_or(usize::MAX);
    let size = size.min(list.len());
    match count > 0 {
        true => list[..size].to_vec(),
        false => list[list.len() - size..].to_vec(),
    }
}

/// Sorts numbers and texts; times need the settings.
pub(super) fn sorted_in(
    value: Value,
    collation: Collation,
    descending: bool,
    settings: &Settings,
) -> Value {
    let mut value = value;
    match &mut value {
        Value::Text(list) => list.sort_by(|a, b| collation.compare(a, b)),
        Value::Number(list) => list.sort_by(f64::total_cmp),
        Value::Time(list) => list.sort_by(|a, b| compare_entries(a, b, settings.locale.zone)),
        _ => return value,
    }
    if descending {
        match &mut value {
            Value::Text(list) => list.reverse(),
            Value::Number(list) => list.reverse(),
            Value::Time(list) => list.reverse(),
            _ => {}
        }
    }
    value
}
