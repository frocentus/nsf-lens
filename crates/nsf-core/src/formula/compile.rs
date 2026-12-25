//! Writing formulas in the compiled form of Notes. The form is described in
//! the module that reads it.

use super::tables::ARGUMENTS;
use super::{
    Expr, Formula, Function, Layout, Locale, Operator, Statement, StatementKind, Target, Unary,
    OPERATORS,
};
use crate::{encode_lmbcs, Error, Result, TimeEntry, Timedate};

/// The number of `@If`.
const IF: u16 = 0xB5;
const V2_IF: u16 = 74;
/// The number of `@Error`, which is stored as a constant.
const ERROR: u16 = 41;
const GROUP: u8 = 0x04;
const SECOND_GROUP: u8 = 0xFB;

impl Formula {
    /// The formula as Notes stores it, with the white space of its text. A
    /// constant such as `[Tomorrow]` becomes the day that it means at the moment
    /// `now`, as in Notes.
    pub fn compile(&self, locale: &Locale, now: Timedate) -> Result<Vec<u8>> {
        self.compile_for(None, locale, now)
    }

    /// The same for the formula of a view column whose values have the name
    /// `item`. Notes calculates all columns together. So that they do not disturb
    /// each other, their variables get names of their own, made from `now`.
    pub fn compile_column(&self, item: &str, locale: &Locale, now: Timedate) -> Result<Vec<u8>> {
        if self.statements.iter().any(Statement::selects) {
            return Err(Error::Unsupported {
                what: "formula",
                detail: "SELECT in the formula of a column".into(),
            });
        }
        self.compile_for(Some(item), locale, now)
    }

    fn compile_for(&self, item: Option<&str>, locale: &Locale, now: Timedate) -> Result<Vec<u8>> {
        if !self.columns.is_empty() {
            return Err(Error::Unsupported {
                what: "formula",
                detail: "with the columns of a view".into(),
            });
        }
        // Notes stores no white space for a formula of one token.
        let one_token = match &self.statements[..] {
            [statement] => is_token(statement),
            _ => false,
        };
        let mut writer = Writer {
            out: vec![0; 2],
            locale,
            now,
            second_group: false,
            item,
            variables: Vec::new(),
        };
        for statement in &self.statements {
            writer.statement(statement, !one_token)?;
        }
        if writer.second_group {
            writer.out.splice(2..2, [10, 0, 4, 0]);
        }
        let size = size(writer.out.len(), "the formula")?;
        writer.out[..2].copy_from_slice(&size);
        Ok(writer.out)
    }
}

/// A length as Notes stores it.
fn size(length: usize, what: &str) -> Result<[u8; 2]> {
    match u16::try_from(length) {
        Ok(length) => Ok(length.to_le_bytes()),
        Err(_) => Err(Error::Unsupported {
            what: "formula",
            detail: format!("{what} is too long"),
        }),
    }
}

struct Writer<'a> {
    out: Vec<u8>,
    locale: &'a Locale,
    now: Timedate,
    /// Functions of the second group were used.
    second_group: bool,
    /// The name of the column.
    item: Option<&'a str>,
    /// Those of a column that have been assigned so far, in lower case.
    variables: Vec<String>,
}

impl Writer<'_> {
    fn statement(&mut self, statement: &Statement, with_layout: bool) -> Result<()> {
        let start = self.out.len();
        let own = |name| self.item.or(name);
        let (kind, name, value) = match &statement.kind {
            StatementKind::Expression(value) => (8, None, Some(value)),
            StatementKind::Main { name, value } => match own(name.as_deref()) {
                Some(name) => (2, Some(name), Some(value)),
                None => (0, None, Some(value)),
            },
            StatementKind::Assign {
                target,
                name,
                value,
            } => {
                let kind = match target {
                    Target::Variable => 1,
                    Target::Default => 2,
                    Target::Field => 3,
                    Target::Environment => 6,
                };
                (kind, Some(&name[..]), Some(value))
            }
            StatementKind::Remark(text) => (7, Some(&text[..]), None),
        };
        self.out.extend([kind, 0, 0, 0]);
        if let StatementKind::Assign {
            target: Target::Variable,
            name,
            ..
        } = &statement.kind
        {
            let name = name.to_lowercase();
            if self.item.is_some() && !self.variables.contains(&name) {
                self.variables.push(name);
            }
        }
        match (&statement.kind, name) {
            (StatementKind::Assign { .. }, Some(name)) => self.name(name)?,
            (_, Some(name)) => self.text(name)?,
            _ => {}
        }
        if let Some(value) = value {
            self.expression(value)?;
            self.out.extend([0x03, 0]);
        }
        self.end_statement(start)?;

        let layout = statement.layout.as_ref().filter(|_| with_layout);
        if let Some(layout) = layout.map(layout_text) {
            let start = self.out.len();
            self.out.extend([7, 0, 0, 0]);
            self.text(&format!("\t{layout}"))?;
            self.end_statement(start)?;
        }
        Ok(())
    }

    fn end_statement(&mut self, start: usize) -> Result<()> {
        let size = size(self.out.len() - start, "a statement")?;
        self.out[start + 2..start + 4].copy_from_slice(&size);
        Ok(())
    }

    /// The name of a field or variable. Behind that of a variable of a column is
    /// a time that no other variable has.
    fn name(&mut self, name: &str) -> Result<()> {
        let mut bytes = encode_lmbcs(name);
        let known = name.to_lowercase();
        if let Some(number) = self.variables.iter().position(|v| *v == known) {
            bytes.push(0);
            bytes.extend(self.now.inner_0.wrapping_add(number as u32).to_le_bytes());
            // Without the time zone.
            bytes.extend((self.now.inner_1 & 0x00FF_FFFF).to_le_bytes());
        }
        self.bytes(&bytes)
    }

    /// Text with its length in front.
    fn text(&mut self, text: &str) -> Result<()> {
        self.bytes(&encode_lmbcs(&text.replace('\n', "\0")))
    }

    fn bytes(&mut self, bytes: &[u8]) -> Result<()> {
        self.out.extend(size(bytes.len(), "a text")?);
        self.out.extend(bytes);
        self.out.extend(vec![0; bytes.len() % 2]);
        Ok(())
    }

    fn times(&mut self, time: TimeEntry) {
        let (code, first, second) = match time {
            TimeEntry::One(time) => (0x02, time, None),
            TimeEntry::Range(from, to) => (0x06, from, Some(to)),
        };
        self.out.extend([code, 0]);
        for time in std::iter::once(first).chain(second) {
            self.out.extend(time.inner_0.to_le_bytes());
            self.out.extend(time.inner_1.to_le_bytes());
        }
    }

    fn expression(&mut self, value: &Expr) -> Result<()> {
        match value {
            Expr::Number(number) => {
                self.out.extend([0x00, 0]);
                self.out.extend(number.to_le_bytes());
            }
            Expr::Text(text) => {
                self.out.extend([0x01, 0]);
                self.text(text)?;
            }
            Expr::Variable(name) => {
                self.out.extend([0x05, 0]);
                self.name(name)?;
            }
            Expr::Time(time) => self.times(*time),
            Expr::RelativeTime(text) => {
                let constant = self.locale.parse_constant(text, self.now);
                let constant = constant.ok_or_else(|| Error::Unsupported {
                    what: "formula",
                    detail: format!("[{text}] is not a date"),
                })?;
                self.times(constant.time);
            }
            Expr::Keyword(keyword) => {
                self.out.extend([0x02, 0]);
                self.out.extend(keyword.0.to_le_bytes());
                self.out.extend([0; 4]);
            }
            Expr::Group(value) => {
                self.expression(value)?;
                self.out.extend([GROUP, 0]);
            }
            Expr::Unary(unary, value) => {
                self.expression(value)?;
                let code = match unary {
                    Unary::Minus => 0x10,
                    Unary::Plus => 0x11,
                    Unary::Not => 0x1E,
                };
                self.out.extend([code, 1]);
            }
            Expr::Chain(first, rest) => {
                self.expression(first)?;
                for (operator, value) in rest {
                    self.expression(value)?;
                    self.out.extend([code(*operator), 2]);
                }
            }
            Expr::Assign { field, name, value } => {
                self.out.extend([0x05, 0]);
                self.name(name)?;
                self.expression(value)?;
                self.out.extend([if *field { 0x21 } else { 0x09 }, 2]);
            }
            Expr::Call(Function(IF), arguments) => self.branches(arguments)?,
            Expr::Call(Function(ERROR), arguments) if arguments.is_empty() => {
                self.expression(&Expr::Number(f64::INFINITY))?;
            }
            Expr::Call(function, arguments) => {
                for argument in arguments {
                    self.expression(argument)?;
                }
                self.call(*function, arguments.len())?;
            }
        }
        Ok(())
    }

    fn call(&mut self, function: Function, arguments: usize) -> Result<()> {
        let count = u8::try_from(arguments).map_err(|_| Error::Unsupported {
            what: "formula",
            detail: "a function has more than 255 arguments".into(),
        })?;
        let odd = matches!(function.0, IF | V2_IF);
        let limits = ARGUMENTS.iter().find(|a| a.2.contains(&function.0));
        let allowed = match limits {
            Some((least, most, _)) => (*least..=*most).contains(&count),
            None => !odd || count % 2 == 1,
        };
        if !allowed {
            return Err(Error::Unsupported {
                what: "formula",
                detail: match function.name() {
                    Some(name) => format!("@{name} does not take {count} arguments"),
                    None => format!("function {} with {count} arguments", function.0),
                },
            });
        }
        match u8::try_from(function.0) {
            Ok(code) => self.out.extend([code, count]),
            Err(_) => {
                self.second_group = true;
                self.out.extend([SECOND_GROUP, count]);
                self.out.extend(function.0.to_le_bytes());
            }
        }
        Ok(())
    }

    /// `@If`. After each condition is a jump to the next one and to the end,
    /// after each value one to the end.
    fn branches(&mut self, arguments: &[Expr]) -> Result<()> {
        let mut to_end = Vec::new();
        let last = arguments.len().saturating_sub(1);
        for (index, argument) in arguments.iter().enumerate() {
            let is_condition = index % 2 == 0 && index < last;
            if is_condition {
                self.expression(argument)?;
                to_end.push(self.out.len());
                self.out.extend([0xAF, 0, 0, 0, 0, 0]);
                continue;
            }
            self.expression(argument)?;
            let end = self.out.len();
            to_end.push(end);
            self.out.extend([0xAE, 0, 0, 0]);
            // The jump of the condition counts from its last two bytes.
            if index % 2 == 1 {
                let jump = to_end[to_end.len() - 2] + 4;
                let distance = size(self.out.len() - jump, "a value of @If")?;
                self.out[jump..jump + 2].copy_from_slice(&distance);
            }
        }
        let end = self.out.len();
        for jump in to_end {
            let distance = size(end - jump, "@If")?;
            self.out[jump + 2..jump + 4].copy_from_slice(&distance);
        }
        self.call(Function(IF), arguments.len())
    }
}

fn code(operator: Operator) -> u8 {
    let entry = OPERATORS.iter().find(|o| o.1 == operator);
    entry.map_or(0, |o| o.0)
}

fn is_token(statement: &Statement) -> bool {
    let select = statement.selects();
    match &statement.kind {
        StatementKind::Main { value, .. } if !select => match value {
            Expr::Call(_, arguments) => arguments.is_empty(),
            Expr::Group(_) | Expr::Unary(..) | Expr::Chain(..) | Expr::Assign { .. } => false,
            _ => true,
        },
        _ => false,
    }
}

/// White space such as `L1S2S6RS3E`.
fn layout_text(layout: &Layout) -> String {
    // Without a layout, Notes would put in its usual spaces.
    if layout.is_empty() {
        return "0S0E".to_owned();
    }
    let mut out = String::new();
    let mut select = layout.select;
    for (token, spaces) in &layout.spaces {
        // Notes leaves out spaces at the end of a line.
        let mut spaces = spaces.clone();
        while spaces.contains(" \n") {
            spaces = spaces.replace(" \n", "\n");
        }
        if select && *token > 0 {
            out.push('L');
            select = false;
        }
        out += &token.to_string();
        if spaces.is_empty() {
            out += "S0E";
        }
        let mut rest = spaces.chars().peekable();
        while let Some(c) = rest.next() {
            let mut count = 1;
            while c == ' ' && rest.next_if_eq(&' ').is_some() {
                count += 1;
            }
            out.push(match c {
                '\n' => 'R',
                '\t' => 'T',
                _ => 'S',
            });
            if count > 1 {
                out += &format!("{count}E");
            }
        }
    }
    if select {
        out.push('L');
    }
    out
}
