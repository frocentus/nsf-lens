//! Reading compiled formulas.
//!
//! ```text
//! u16  length of the whole formula
//! then statements:
//!   u16  kind
//!   u16  length including this header
//!   u16  length of the name, name, padding    (assignments only)
//!   tokens
//! ```
//!
//! Every token has an even length. Values are pushed on a stack, operators and
//! functions replace their arguments by the result.

use super::{
    Expr, Formula, Function, Keyword, Layout, Statement, StatementKind, Target, Unary, MAX_DEPTH,
    OPERATORS,
};
use crate::{decode_lmbcs, Error, Result, TimeEntry, Timedate};

const STRUCTURE: &str = "formula";

fn bad(offset: usize, field: &'static str, detail: impl Into<String>) -> Error {
    Error::BadField {
        structure: STRUCTURE,
        offset: offset as u64,
        field,
        detail: detail.into(),
    }
}

fn bytes(data: &[u8], offset: usize, length: usize) -> Result<&[u8]> {
    let end = offset.checked_add(length);
    end.and_then(|end| data.get(offset..end))
        .ok_or(Error::TooShort {
            structure: STRUCTURE,
            offset: offset as u64,
            needed: length,
            available: data.len().saturating_sub(offset),
        })
}

fn word(data: &[u8], offset: usize) -> Result<usize> {
    let b = bytes(data, offset, 2)?;
    Ok(usize::from(u16::from_le_bytes([b[0], b[1]])))
}

/// Text with its length in front, and the offset behind the padding.
fn text(data: &[u8], offset: usize) -> Result<(String, usize)> {
    let length = word(data, offset)?;
    let raw = bytes(data, offset + 2, length)?;
    let text = decode_lmbcs(raw).replace('\0', "\n");
    Ok((text, offset + 2 + length + length % 2))
}

/// The part of a text before a zero byte.
fn first_line(mut text: String) -> String {
    text.truncate(text.find('\n').unwrap_or(text.len()));
    text
}

impl Formula {
    /// Reads the value of a formula item, or a formula of a view column.
    pub fn from_compiled(data: &[u8]) -> Result<Self> {
        let length = word(data, 0)?;
        let data = bytes(data, 0, length)?;
        let mut formula = Self::default();
        let mut offset = 2;
        while offset < length {
            let kind = word(data, offset)?;
            let size = word(data, offset + 2)?;
            if size < 4 {
                return Err(bad(offset, "statement length", size.to_string()));
            }
            let body = &bytes(data, offset, size)?[4..];
            let place = offset + 4;
            let kind = match kind {
                0 => Some(StatementKind::Main {
                    name: None,
                    value: expression(body, 0, place)?,
                }),
                8 => Some(StatementKind::Expression(expression(body, 0, place)?)),
                1 | 2 | 3 | 6 => {
                    let (name, start) = text(body, 0)?;
                    let name = first_line(name);
                    let target = match kind {
                        1 => Target::Variable,
                        2 => Target::Default,
                        3 => Target::Field,
                        _ => Target::Environment,
                    };
                    Some(StatementKind::Assign {
                        target,
                        name,
                        value: expression(body, start, place)?,
                    })
                }
                // The statements so far calculate the columns of a view.
                4 => {
                    formula.columns.append(&mut formula.statements);
                    None
                }
                // Names of all items a view needs.
                5 => None,
                7 => {
                    let (text, _) = text(body, 0)?;
                    match text.strip_prefix('\t') {
                        Some(layout) => {
                            if let Some(last) = formula.statements.last_mut() {
                                read_layout(
                                    last.layout.get_or_insert_with(Layout::default),
                                    layout,
                                )
                                .ok_or_else(|| bad(place, "layout", layout))?;
                            }
                            None
                        }
                        None => Some(StatementKind::Remark(text.to_string())),
                    }
                }
                // The formula uses functions of the second group.
                10 => None,
                other => return Err(bad(offset, "statement kind", other.to_string())),
            };
            formula.statements.extend(kind.map(Statement::new));
            offset += size;
        }
        for statements in [&mut formula.columns, &mut formula.statements] {
            name_main_expression(statements);
        }
        Ok(formula)
    }
}

/// The formula of a view column ends with an assignment to the item of the
/// column instead of a main expression.
fn name_main_expression(statements: &mut [Statement]) {
    let is_main = |s: &Statement| matches!(s.kind, StatementKind::Main { .. });
    if statements.iter().any(is_main) {
        return;
    }
    let is_default = |s: &&mut Statement| {
        let target = Target::Default;
        matches!(&s.kind, StatementKind::Assign { target: t, .. } if *t == target)
    };
    let Some(last) = statements.iter_mut().rfind(is_default) else {
        return;
    };
    if let StatementKind::Assign { name, value, .. } = &mut last.kind {
        let value = std::mem::replace(value, Expr::Number(0.0));
        let name = Some(std::mem::take(name));
        last.kind = StatementKind::Main { name, value };
    }
}

/// Reads layout such as `1S2S6RS3E`: before token 1 and 2 a space, before
/// token 6 a line break and three spaces.
fn read_layout(layout: &mut Layout, text: &str) -> Option<()> {
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        if first == 'L' {
            layout.select = true;
            rest = &rest[1..];
            continue;
        }
        let digits = rest.find(|c: char| !c.is_ascii_digit())?;
        if digits == 0 {
            return None;
        }
        let token = rest[..digits].parse::<u16>().ok()?;
        rest = &rest[digits..];
        let mut spaces = String::new();
        while let Some(kind) = rest.chars().next() {
            let space = match kind {
                'S' => ' ',
                'T' => '\t',
                'R' => '\n',
                _ => break,
            };
            rest = &rest[1..];
            // A number followed by `E` repeats the character.
            let digits = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(0);
            let repeated = digits > 0 && rest[digits..].starts_with('E');
            let count = match repeated {
                true => rest[..digits].parse::<u16>().ok()?,
                false => 1,
            };
            spaces.extend(std::iter::repeat(space).take(usize::from(count)));
            if repeated {
                rest = &rest[digits + 1..];
            }
        }
        layout.spaces.push((usize::from(token), spaces));
    }
    Some(())
}

/// The value the tokens leave on the stack. `place` is the position of `data`
/// in the formula, for messages.
fn expression(data: &[u8], start: usize, place: usize) -> Result<Expr> {
    let mut stack: Vec<(Expr, usize)> = Vec::new();
    let mut offset = start;
    loop {
        let here = place + offset;
        let head = bytes(data, offset, 2)?;
        let (code, count) = (head[0], usize::from(head[1]));
        offset += 2;
        let value = match code {
            0x00 => {
                let raw = bytes(data, offset, 8)?;
                offset += 8;
                let raw = raw.try_into().expect("eight bytes");
                Expr::Number(f64::from_le_bytes(raw))
            }
            0x01 | 0x05 => {
                let (text, next) = text(data, offset)?;
                offset = next;
                match code {
                    0x01 => Expr::Text(text),
                    // Some names are followed by a zero byte and other data.
                    _ => Expr::Variable(first_line(text)),
                }
            }
            0x02 => {
                let raw = bytes(data, offset, 8)?;
                offset += 8;
                let time = Timedate::from_bytes(raw)?;
                match time.inner_1 {
                    0 => Expr::Keyword(Keyword(time.inner_0)),
                    _ => Expr::Time(TimeEntry::One(time)),
                }
            }
            0x06 => {
                let raw = bytes(data, offset, 16)?;
                offset += 16;
                Expr::Time(TimeEntry::Range(
                    Timedate::from_bytes(raw)?,
                    Timedate::from_bytes(&raw[8..])?,
                ))
            }
            0x03 => {
                let value = stack.pop().ok_or_else(|| bad(here, "stack", "empty"))?;
                if !stack.is_empty() {
                    return Err(bad(here, "stack", "more than one value"));
                }
                return Ok(value.0);
            }
            // Jumps save Notes from calculating the branches `@If` and others
            // do not need. The tree does not need them.
            0xAE => {
                bytes(data, offset, 2)?;
                offset += 2;
                continue;
            }
            0xAF => {
                bytes(data, offset, 4)?;
                offset += 4;
                continue;
            }
            _ => {
                let function = match code {
                    0xFB => {
                        let more = bytes(data, offset, 2)?;
                        offset += 2;
                        Function(u16::from(more[1]) << 8 | u16::from(more[0]))
                    }
                    _ => Function(u16::from(code)),
                };
                let count = if code == 0x04 { 1 } else { count };
                let first = stack.len().checked_sub(count);
                let first = first.ok_or_else(|| bad(here, "stack", "too few values"))?;
                let (arguments, mut depths): (Vec<Expr>, Vec<usize>) = stack.drain(first..).unzip();
                let (value, chained) = combine(function, arguments, here)?;
                // What was a chain before does not get deeper.
                if chained {
                    depths[0] = depths[0].saturating_sub(1);
                }
                let depth = 1 + depths.into_iter().max().unwrap_or(0);
                if depth > MAX_DEPTH {
                    return Err(bad(here, "expression", "nested too deeply"));
                }
                stack.push((value, depth));
                continue;
            }
        };
        stack.push((value, 0));
    }
}

/// An operator or function with its arguments, and whether it only continued a
/// chain.
fn combine(function: Function, mut arguments: Vec<Expr>, here: usize) -> Result<(Expr, bool)> {
    let wrong = || {
        bad(
            here,
            "arguments",
            format!("of operator {:#04X}", function.0),
        )
    };
    let simple = |value| Ok((value, false));
    let operator = OPERATORS.iter().find(|o| u16::from(o.0) == function.0);
    if let Some((_, operator, ..)) = operator {
        let right = arguments.pop().ok_or_else(wrong)?;
        let left = arguments.pop().ok_or_else(wrong)?;
        let chained = matches!(left, Expr::Chain(..));
        if !arguments.is_empty() {
            return Err(wrong());
        }
        return Ok((Expr::chain(left, *operator, right), chained));
    }
    match function.0 {
        0x04 => simple(Expr::Group(Box::new(arguments.pop().ok_or_else(wrong)?))),
        0x10 | 0x11 | 0x1E if arguments.len() == 1 => {
            let unary = match function.0 {
                0x10 => Unary::Minus,
                0x11 => Unary::Plus,
                _ => Unary::Not,
            };
            let value = Box::new(arguments.pop().ok_or_else(wrong)?);
            simple(Expr::Unary(unary, value))
        }
        0x09 | 0x21 if arguments.len() == 2 => {
            let value = Box::new(arguments.pop().ok_or_else(wrong)?);
            match arguments.pop() {
                Some(Expr::Variable(name)) => simple(Expr::Assign {
                    field: function.0 == 0x21,
                    name,
                    value,
                }),
                _ => Err(wrong()),
            }
        }
        0x28.. => simple(Expr::Call(function, arguments)),
        _ => Err(wrong()),
    }
}
