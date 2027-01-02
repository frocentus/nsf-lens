//! Calculates constants, and creates what Notes creates on the way.

use super::builtins::{Function, Pass, Returns};
use super::object::{Declarations, Names};
use super::parser::{fold, Result};
use super::precise;
use super::syntax::{Binary, Expression};
use super::types::{radix, Type, Value};

const NOT_CONSTANT: &str = "this is not constant";

pub struct Calculator<'a> {
    pub names: &'a mut Names,
    pub declarations: &'a mut Declarations,
}

impl Calculator<'_> {
    /// The value of an expression of constants, and whether it is a result that
    /// Notes has not created yet. Everything in it is created on the way.
    pub fn calculate(&mut self, expression: &Expression) -> Result<(Value, bool)> {
        Ok(match expression {
            Expression::Constant(value) => {
                self.create(value);
                (value.clone(), false)
            }
            Expression::Named(value, _) => (value.marked(), false),
            Expression::Group(inner) => {
                let (value, new) = self.calculate(inner)?;
                (self.settle(value, new, Type::Variant)?, false)
            }
            Expression::Binary(binary) => {
                let Binary {
                    operator,
                    left,
                    right,
                    ..
                } = &**binary;
                // The left side can be very long, so it is only calculated once.
                let (left_value, is_left_new) = self.calculate(left)?;
                let folded = match left {
                    // This is another value than that in the parentheses.
                    Expression::Group(_) | Expression::Named(..) => {
                        fold(left)?.ok_or(NOT_CONSTANT)?
                    }
                    _ => left_value.clone(),
                };
                let right_folded = fold(right)?.ok_or(NOT_CONSTANT)?;
                let types = [folded.type_(), right_folded.type_()];
                let has_variant = types.contains(&Type::Variant);
                let wanted = |value: &Value, first| match has_variant {
                    true => value.next_to(Type::Variant, *operator, first),
                    false => Ok(operator.rule(types[0], types[1]).constant),
                };
                let type_ = wanted(&left_value, true)?;
                self.settle(left_value, is_left_new, type_)?;
                let (right_value, is_right_new) = self.calculate(right)?;
                let type_ = wanted(&right_value, false)?;
                self.settle(right_value, is_right_new, type_)?;
                let result = operator.fold(&folded, &right_folded)?;
                (result.ok_or(NOT_CONSTANT)?, true)
            }
            Expression::Builtin(function, arguments, _) => {
                let result = fold(expression)?;
                for (argument, (pass, _)) in arguments.iter().zip(function.arguments) {
                    if let Some(argument) = argument {
                        if matches!(argument, Expression::Implied(_)) {
                            continue;
                        }
                        let (value, new) = self.calculate(argument)?;
                        let type_ = passed(function, *pass, &value, true);
                        self.settle(value, new, type_)?;
                    }
                }
                (result.ok_or(NOT_CONSTANT)?, true)
            }
            Expression::Negate(inner) | Expression::Not(inner) => {
                let result = fold(expression)?;
                let (value, new) = self.calculate(inner)?;
                let not = matches!(expression, Expression::Not(_));
                let type_ = match value.plain_number() {
                    Value::String(_) | Value::Double(_) if not => Type::Long,
                    Value::String(_) => Type::Double,
                    _ => Type::Variant,
                };
                self.settle(value, new, type_)?;
                (result.ok_or(NOT_CONSTANT)?, true)
            }
            _ => return Err(NOT_CONSTANT.into()),
        })
    }

    /// Converts a constant. It is created unless it is there already.
    pub fn settle(&mut self, value: Value, new: bool, type_: Type) -> Result<Value> {
        let converted = value.convert(type_)?;
        if converted.type_() != value.type_() {
            self.need_version(type_);
        }
        if new || converted.type_() != value.type_() {
            self.create(&converted);
        }
        Ok(converted)
    }

    pub fn create(&mut self, value: &Value) {
        if let Value::Variant(value) = value {
            if let Value::String(_) = **value {
                return self.create(value);
            }
        }
        if let Value::String(text) = value {
            self.names.add(text);
        } else if value.is_stored() {
            self.declarations.count_value();
        }
    }

    /// Notes 6 added these types.
    pub fn need_version(&mut self, type_: Type) {
        if matches!(type_, Type::Byte | Type::Boolean) {
            self.declarations.need_version((5, 0));
        }
    }
}

/// The value of a constant with a name and the number of its type. A text is one
/// of the names.
pub fn stored(names: &mut Names, value: &Value) -> ([u8; 8], u32) {
    match value {
        Value::String(text) => {
            let mut bytes = [0; 8];
            bytes[..2].copy_from_slice(&names.add(text).to_le_bytes());
            (bytes, 0)
        }
        _ => (value.bytes(), value.stored_type()),
    }
}

/// The type to which a constant argument is converted.
fn passed(function: &Function, pass: Pass, value: &Value, is_created: bool) -> Type {
    match pass {
        Pass::As(type_) => type_,
        _ if *value == Value::Null => Type::Variant,
        // Notes does not store the text of a number.
        Pass::Text if is_created => Type::Variant,
        Pass::Text => Type::String,
        _ => match (function.returns, value) {
            (Returns::SameNumber, Value::String(_)) => Type::Double,
            _ => Type::Variant,
        },
    }
}

/// The result of a function for constants, if Notes calculates it while it
/// compiles. There is none if an argument is no constant.
pub fn call(
    function: &Function,
    arguments: &[Option<Expression>],
    type_: Option<Type>,
) -> Result<Option<Value>> {
    if function.runs {
        return Ok(None);
    }
    let mut values = Vec::new();
    for (argument, (pass, _)) in arguments.iter().zip(function.arguments) {
        values.push(match argument {
            None => None,
            Some(Expression::Implied(value)) => Some(Value::Integer(i16::from(*value))),
            Some(argument) => match fold(argument)? {
                Some(value) => Some(value.convert(passed(function, *pass, &value, false))?),
                None => return Ok(None),
            },
        });
    }
    let value = calculated(function.name, &values)
        .ok_or_else(|| format!("{} cannot be compiled with constants yet", function.name))?;
    if value == Value::Null && type_ == Some(Type::String) {
        return Err("Null is no text".into());
    }
    // These calculate in the place of their argument.
    let is_in_place = function.returns == Returns::SameNumber
        || matches!(
            function.name,
            "SQR" | "LOG" | "EXP" | "ROUND" | "SIN" | "COS" | "TAN" | "ATN" | "ASIN" | "ACOS"
        );
    if let (Some(Some(Value::Marked(_))), true) = (values.first(), is_in_place) {
        return Ok(Some(value.into_marked()));
    }
    Ok(Some(match (function.returns, type_) {
        (Returns::Text, Some(Type::Variant)) | (Returns::Is(Type::Variant), _) => {
            value.into_variant()
        }
        (Returns::SameNumber, _) if matches!(values[..], [Some(Value::Variant(_))]) => {
            value.into_variant()
        }
        _ => value,
    }))
}

/// Longer texts of one character are not made while compiling.
const MOST_REPEATED: usize = 1000;

/// The results that are known to be the same as in Notes.
fn calculated(name: &str, arguments: &[Option<Value>]) -> Option<Value> {
    let argument = |index: usize| match arguments.get(index)?.as_ref()? {
        Value::Variant(value) | Value::Marked(value) => Some(&**value),
        value => Some(value),
    };
    let first = argument(0);
    let is_null = |index| argument(index) == Some(&Value::Null);
    match name {
        "INSTR" if is_null(1) || is_null(2) => return None,
        "STR" | "LEN" | "LENB" if is_null(0) => return None,
        "TYPENAME" | "DATATYPE" | "VARTYPE" => {}
        _ if is_null(0) => return Some(Value::Null),
        _ => {}
    }
    let text = |index| match argument(index)? {
        Value::String(text) => Some(text.as_str()),
        _ => None,
    };
    let number = |index| match argument(index)? {
        Value::Long(value) => Some(*value),
        _ => None,
    };
    let length = |index| usize::try_from(number(index)?).ok();
    // Notes counts in units of UTF-16.
    let units = |index| Some(text(index)?.encode_utf16().collect::<Vec<_>>());
    let cut = |units: &[u16]| String::from_utf16(units).ok().map(Value::String);
    Some(match name {
        "LCASE" => Value::String(text(0)?.chars().map(lower).collect::<Option<_>>()?),
        "UCASE" => Value::String(text(0)?.chars().map(upper).collect::<Option<_>>()?),
        "TRIM" | "LTRIM" | "RTRIM" => {
            let text = text(0)?;
            // Notes also removes wide spaces.
            if text.contains('\u{3000}') {
                return None;
            }
            let text = match name {
                "TRIM" => text.trim_matches(' '),
                "LTRIM" => text.trim_start_matches(' '),
                _ => text.trim_end_matches(' '),
            };
            Value::String(text.to_string())
        }
        "LEN" => Value::Long(i32::try_from(units(0)?.len()).ok()?),
        "LENB" => Value::Long(i32::try_from(units(0)?.len() * 2).ok()?),
        "LEFT" => {
            let units = units(0)?;
            cut(&units[..length(1)?.min(units.len())])?
        }
        "RIGHT" => {
            let units = units(0)?;
            cut(&units[units.len().saturating_sub(length(1)?)..])?
        }
        "MID" => {
            let units = units(0)?;
            let start = length(1)?.checked_sub(1)?.min(units.len());
            let rest = &units[start..];
            let count = match arguments.get(2) {
                None | Some(None) => rest.len(),
                Some(Some(_)) => length(2)?.min(rest.len()),
            };
            cut(&rest[..count])?
        }
        "INSTR" => {
            let start = match arguments.first() {
                Some(Some(_)) => length(0)?.checked_sub(1)?,
                _ => 0,
            };
            let no_case = match arguments.get(3) {
                None | Some(None | Some(Value::Integer(0 | 4))) => false,
                Some(Some(Value::Integer(1 | 5))) => true,
                _ => return None,
            };
            // Other texts could be compared in another way.
            if !text(1)?.is_ascii() || !text(2)?.is_ascii() {
                return None;
            }
            let all = || units(1).filter(|all| start < all.len());
            let (all, part) = (all().unwrap_or_default(), units(2)?);
            let (all, part) = match no_case {
                true => (small(&all), small(&part)),
                false => (all, part),
            };
            if part.is_empty() {
                let found = if all.is_empty() { 0 } else { start + 1 };
                return Some(Value::Long(i32::try_from(found).ok()?));
            }
            let mut places = all.windows(part.len()).skip(start);
            let found = places.position(|place| place == part);
            Value::Long(found.map_or(0, |found| (start + found + 1) as i32))
        }
        "LEFTB" | "RIGHTB" | "MIDB" | "INSTRB" => return bytes(name, arguments),
        "USTRING" => {
            let count = length(0)?;
            let unit = match argument(1)? {
                Value::String(text) => text.encode_utf16().next()?,
                Value::Integer(code) => u16::try_from(*code).ok()?,
                _ => return None,
            };
            if unit == 0 || count > MOST_REPEATED {
                return None;
            }
            cut(&vec![unit; count])?
        }
        "FRACTION" => match first? {
            Value::Integer(_) => Value::Integer(0),
            Value::Long(_) => Value::Long(0),
            Value::Double(value) => Value::Double(value.fract().copysign(*value)),
            _ => return None,
        },
        "SQR" => match first? {
            Value::Double(value) if *value >= 0.0 => Value::Double(value.sqrt()),
            _ => return None,
        },
        "HEX" => Value::String(format!("{:X}", number(0)?)),
        "OCT" => Value::String(format!("{:o}", number(0)?)),
        "BIN" => Value::String(format!("{:b}", number(0)?)),
        "STR" => Value::String(match first? {
            Value::Integer(value) if *value < 0 => value.to_string(),
            Value::Long(value) if *value < 0 => value.to_string(),
            Value::Integer(value) => format!(" {value}"),
            Value::Long(value) => format!(" {value}"),
            Value::Boolean(value) => format!(" {}", if *value { "True" } else { "False" }),
            Value::Double(value) => number_text(*value, 15)?,
            Value::Single(value) => number_text(f64::from(*value), 7)?,
            Value::Currency(value) if value.abs() < 1_000_000_000_000_000 => {
                number_text(*value as f64 / 10_000.0, 15)?
            }
            _ => return None,
        }),
        "VAL" => Value::Double(value_of(text(0)?)?),
        "ROUND" => match (argument(0)?, argument(1)?) {
            (Value::Double(value), Value::Integer(decimals)) => {
                Value::Double(precise::round(*value, (*decimals).into())?)
            }
            _ => return None,
        },
        "SIN" | "COS" | "TAN" | "ATN" | "ASIN" | "ACOS" | "EXP" | "LOG" => match first? {
            Value::Double(value) => Value::Double(match name {
                "LOG" => precise::ln(*value)?,
                _ => precise::known(name, *value)?,
            }),
            _ => return None,
        },
        "TIMENUMBER" | "TIMESERIAL" => {
            let part = |index| match argument(index)? {
                Value::Integer(value) => Some(f64::from(*value)),
                _ => None,
            };
            let seconds = part(0)? * 3600.0 + part(1)? * 60.0 + part(2)?;
            if seconds < 0.0 {
                return None;
            }
            Value::Date(seconds / 86_400.0)
        }
        "ABS" => match first? {
            Value::Integer(value) => Value::Integer(value.checked_abs()?),
            Value::Long(value) => Value::Long(value.checked_abs()?),
            Value::Double(value) => Value::Double(value.abs()),
            Value::Single(value) => Value::Single(value.abs()),
            Value::Currency(value) => Value::Currency(value.checked_abs()?),
            _ => return None,
        },
        "INT" | "FIX" => match first? {
            value @ (Value::Integer(_) | Value::Long(_)) => value.clone(),
            Value::Double(value) if name == "INT" => Value::Double(value.floor()),
            Value::Double(value) => Value::Double(value.trunc()),
            _ => return None,
        },
        "SGN" => match first? {
            Value::Double(value) if *value == 0.0 => Value::Integer(0),
            Value::Double(value) => Value::Integer(value.signum() as i16),
            _ => return None,
        },
        "UCHR" => Value::String(char::from_u32(number(0)?.try_into().ok()?)?.into()),
        "UNI" => match units(0)?[..] {
            [first, ..] => Value::Long(first.into()),
            [] => return None,
        },
        "TYPENAME" => Value::String(first?.type_name()?.0.to_string()),
        "DATATYPE" | "VARTYPE" => Value::Integer(first?.type_name()?.1),
        _ => return None,
    })
}

/// A text with small letters, for a comparison.
fn small(units: &[u16]) -> Vec<u16> {
    let is_large = |unit: &u16| (0x41..=0x5A).contains(unit);
    let small = |unit: &u16| unit + if is_large(unit) { 0x20 } else { 0 };
    units.iter().map(small).collect()
}

/// A number as `Str` writes it, with up to so many digits.
fn number_text(value: f64, digits: usize) -> Option<String> {
    if value == 0.0 {
        return Some(" 0".into());
    }
    let sign = if value < 0.0 { '-' } else { ' ' };
    let text = format!("{:.*e}", digits - 1, value.abs());
    let (number, exponent) = text.split_once('e')?;
    let exponent: i32 = exponent.parse().ok()?;
    let digits_of_number: String = number.chars().filter(|c| *c != '.').collect();
    let shown = digits_of_number.trim_end_matches('0');
    let whole = usize::try_from(exponent + 1).unwrap_or(0);
    if whole > digits {
        let (first, rest) = shown.split_at(1);
        let point = if rest.is_empty() { "" } else { "." };
        return Some(format!("{sign}{first}{point}{rest}E+{exponent}"));
    }
    if whole >= shown.len() {
        return Some(format!("{sign}{shown:0<whole$}"));
    }
    let zeros = usize::try_from(-exponent - 1).unwrap_or(0);
    // How Notes writes smaller ones is not known.
    if zeros + shown.len() - whole > 10 && zeros > 0 {
        return None;
    }
    let (before, after) = shown.split_at(whole);
    Some(format!("{sign}{before}.{}{after}", "0".repeat(zeros)))
}

/// The number at the beginning of a text, as `Val` reads it.
fn value_of(text: &str) -> Option<f64> {
    let text: String = text.chars().filter(|c| !matches!(c, ' ' | '\t')).collect();
    if !text.is_ascii() || text.contains(|c: char| c.is_ascii_control()) {
        return None;
    }
    if let Some(number) = text.strip_prefix('&') {
        let Some(radix) = radix(number) else {
            return Some(0.0);
        };
        let digits = &number[1..];
        let end = digits.find(|c: char| !c.is_digit(radix));
        let digits = &digits[..end.unwrap_or(digits.len())];
        if digits.is_empty() {
            return Some(0.0);
        }
        let number = u32::from_str_radix(digits, radix).ok()?;
        return Some(match u16::try_from(number) {
            Ok(number) => f64::from(number as i16),
            Err(_) => f64::from(number as i32),
        });
    }
    let bytes = text.as_bytes();
    let digits = |from: usize| {
        let rest = bytes.get(from..).unwrap_or_default();
        from + rest.iter().take_while(|byte| byte.is_ascii_digit()).count()
    };
    let start = usize::from(text.starts_with(['+', '-']));
    let mut end = digits(start);
    let mut count = end - start;
    if bytes.get(end) == Some(&b'.') {
        let last = digits(end + 1);
        count += last - end - 1;
        end = last;
    }
    if count == 0 {
        return Some(0.0);
    }
    let mut number = text[..end].to_string();
    if let Some(b'E' | b'e' | b'D' | b'd') = bytes.get(end) {
        let sign = usize::from(matches!(bytes.get(end + 1), Some(b'+' | b'-')));
        let last = digits(end + 1 + sign);
        if last > end + 1 + sign {
            let exponent = &text[end + 1..last];
            // Notes does not round others correctly.
            if exponent.parse::<i32>().map_or(true, |e| e.abs() > 15) {
                return None;
            }
            number = format!("{number}e{exponent}");
        }
    }
    let value: f64 = number.parse().ok().filter(|_| count <= 15)?;
    (value != 0.0 || !number.starts_with('-')).then_some(value)
}

/// The results of functions that count bytes. Half of a character is refused.
fn bytes(name: &str, arguments: &[Option<Value>]) -> Option<Value> {
    let mut arguments = arguments.to_vec();
    let is_even = |value: i32| value % 2 == 0;
    let place = |value: i32| (value % 2 == 1).then_some(value / 2 + 1);
    let change = |argument: &mut Option<Value>, to: &dyn Fn(i32) -> Option<i32>| match argument {
        Some(Value::Long(value)) => {
            *value = to(*value)?;
            Some(())
        }
        Some(_) => None,
        None => Some(()),
    };
    let half = |value: i32| is_even(value).then_some(value / 2);
    match name {
        "LEFTB" | "RIGHTB" => change(arguments.get_mut(1)?, &half)?,
        "MIDB" => {
            change(arguments.get_mut(1)?, &place)?;
            if let Some(length) = arguments.get_mut(2) {
                change(length, &half)?;
            }
        }
        _ => change(arguments.get_mut(0)?, &place)?,
    }
    match calculated(name.strip_suffix('B')?, &arguments)? {
        Value::Long(found @ 1..) => Some(Value::Long(found * 2 - 1)),
        value => Some(value),
    }
}

/// Other characters are not known enough. Notes does not change those that
/// would become two.
fn lower(character: char) -> Option<char> {
    match character {
        '\u{130}' => Some(character),
        '\0'..='\u{17F}' | '\u{400}'..='\u{527}' => character.to_lowercase().next(),
        _ => None,
    }
}

/// The character in upper case, as far as it is known what Notes does.
pub fn upper(character: char) -> Option<char> {
    match character {
        '\u{B5}' | '\u{DF}' | '\u{149}' | '\u{17F}' => Some(character),
        '\0'..='\u{17F}' | '\u{400}'..='\u{527}' => character.to_uppercase().next(),
        _ => None,
    }
}

/// A name in upper case. Characters whose upper case is not known stay.
pub fn upper_text(name: &str) -> String {
    let upper = |character| upper(character).unwrap_or(character);
    name.chars().map(upper).collect()
}
