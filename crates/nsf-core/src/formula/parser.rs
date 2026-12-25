//! Reading formulas from text.

use std::fmt;

use super::{
    Expr, Formula, FormulaError, Function, Keyword, Layout, Locale, Operator, Statement,
    StatementKind, Target, Unary, MAX_DEPTH, OPERATORS,
};

use crate::Timedate;

/// Why a text is not a formula, and where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyntaxError {
    /// Number of characters before the place.
    pub position: usize,
    pub code: FormulaError,
    pub message: String,
}

impl fmt::Display for SyntaxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} at character {}", self.message, self.position + 1)
    }
}

impl std::error::Error for SyntaxError {}

/// 29 February 2000. Constants without a year are checked with it.
const LEAP_DAY: Timedate = Timedate {
    inner_0: 0,
    inner_1: 2_451_604,
};

type Parsed<T> = Result<T, SyntaxError>;

/// Other ways to write operators; longer ones come first.
const SPELLINGS: &[(&str, Operator)] = &[
    ("*<>", Operator::PermutedNotEqual),
    ("*><", Operator::PermutedNotEqual),
    ("*!=", Operator::PermutedNotEqual),
    ("*<=", Operator::PermutedLessEqual),
    ("*>=", Operator::PermutedGreaterEqual),
    ("<>", Operator::NotEqual),
    ("><", Operator::NotEqual),
    ("=!", Operator::NotEqual),
    ("!=", Operator::NotEqual),
    ("=<", Operator::LessEqual),
    ("<=", Operator::LessEqual),
    ("=>", Operator::GreaterEqual),
    (">=", Operator::GreaterEqual),
    ("*+", Operator::PermutedAdd),
    ("*-", Operator::PermutedSubtract),
    ("**", Operator::PermutedMultiply),
    ("*/", Operator::PermutedDivide),
    ("*=", Operator::PermutedEqual),
    ("*<", Operator::PermutedLess),
    ("*>", Operator::PermutedGreater),
];

/// Words that start a statement and cannot be names of fields.
fn is_reserved(name: &str) -> bool {
    ["REM", "SELECT", "FIELD", "DEFAULT", "ENVIRONMENT"]
        .iter()
        .any(|r| name.eq_ignore_ascii_case(r))
}

/// How tightly the operand of a sign and of `!` binds.
const SIGN: u8 = 6;
const NOT: u8 = 3;

struct Parser<'a> {
    text: Vec<char>,
    position: usize,
    locale: &'a Locale,
    layout: Layout,
    /// Tokens of the statement so far.
    tokens: usize,
    depth: usize,
}

impl Formula {
    /// Reads the text of a formula. Numbers and dates in it follow the
    /// regional settings, as in Notes.
    pub fn parse(text: &str, locale: &Locale) -> Result<Self, SyntaxError> {
        let mut parser = Parser {
            text: text.replace("\r\n", "\n").chars().collect(),
            position: 0,
            locale,
            layout: Layout::default(),
            tokens: 0,
            depth: 0,
        };
        parser.formula()
    }
}

/// Characters that cannot be part of a name. Notes allows some surprising
/// ones, such as `}` and `?`.
fn ends_name(c: char) -> bool {
    c.is_whitespace() || "!\"#&'()*+-/:;<=>[]{|".contains(c)
}

impl Parser<'_> {
    fn error<T>(&self, message: &str) -> Parsed<T> {
        let code = match message {
            "unknown function" => FormulaError::UNKNOWN_FUNCTION,
            "unknown keyword or date" => FormulaError::UNKNOWN_KEYWORD,
            "no main or selection expression" => FormulaError::NO_MAIN_EXPRESSION,
            _ if self.peek().is_none() => FormulaError::INCOMPLETE,
            _ => FormulaError::OPERATOR_EXPECTED,
        };
        Err(SyntaxError {
            position: self.position,
            code,
            message: message.into(),
        })
    }

    fn peek(&self) -> Option<char> {
        self.text.get(self.position).copied()
    }

    fn starts_with(&self, token: &str) -> bool {
        let mut rest = self.text[self.position..].iter();
        token.chars().all(|c| rest.next() == Some(&c))
    }

    fn skip_space(&mut self) {
        while self.peek().is_some_and(char::is_whitespace) {
            self.position += 1;
        }
    }

    /// Records the white space before the token that starts here.
    fn token(&mut self) {
        let spaces = self.text[..self.position].iter().rev();
        let spaces: Vec<char> = spaces.take_while(|c| c.is_whitespace()).copied().collect();
        if !spaces.is_empty() {
            let spaces = spaces.into_iter().rev().collect();
            self.layout.spaces.push((self.tokens, spaces));
        }
        self.tokens += 1;
    }

    /// Takes a fixed token if it comes next.
    fn take(&mut self, token: &str) -> bool {
        self.skip_space();
        let found = self.starts_with(token);
        if found {
            self.token();
            self.position += token.chars().count();
        }
        found
    }

    fn expect(&mut self, token: &str) -> Parsed<()> {
        match self.take(token) {
            true => Ok(()),
            false => self.error(&format!("{token} expected")),
        }
    }

    /// The name that comes next, without taking it.
    fn name(&mut self) -> Option<String> {
        self.skip_space();
        let rest = self.text[self.position..].iter();
        let name: String = rest.take_while(|c| !ends_name(**c)).collect();
        let valid = !name.is_empty() && !name.starts_with(|c: char| c.is_ascii_digit() || c == '@');
        valid.then_some(name)
    }

    fn take_name(&mut self) -> Option<String> {
        let name = self.name()?;
        self.token();
        self.position += name.chars().count();
        Some(name)
    }

    fn formula(&mut self) -> Parsed<Formula> {
        let mut formula = Formula::default();
        let mut main = None;
        loop {
            self.skip_space();
            if self.peek().is_none() {
                break;
            }
            if self.peek() == Some(';') {
                self.position += 1;
                continue;
            }
            self.layout = Layout::default();
            self.tokens = 0;
            let start = self.position;
            let kind = self.statement()?;
            if self.layout.select && main.replace(formula.statements.len()).is_some() {
                self.position = start;
                return self.error("only one SELECT is allowed");
            }
            self.skip_space();
            if self.peek().is_some() {
                self.expect(";")?;
            }
            formula.statements.push(Statement {
                kind,
                layout: Some(std::mem::take(&mut self.layout)),
            });
        }
        let statements = &mut formula.statements;
        let expression = |s: &Statement| matches!(s.kind, StatementKind::Expression(_));
        let main = main.or_else(|| statements.iter().rposition(expression));
        let Some(main) = main.and_then(|i| statements.get_mut(i)) else {
            return self.error("no main or selection expression");
        };
        let StatementKind::Expression(value) = &mut main.kind else {
            return self.error("no main or selection expression");
        };
        let value = std::mem::replace(value, Expr::Number(0.0));
        main.kind = StatementKind::Main { name: None, value };
        Ok(formula)
    }

    fn statement(&mut self) -> Parsed<StatementKind> {
        let name = self.name();
        let word = name.map(|n| n.to_ascii_uppercase()).unwrap_or_default();
        let target = match word.as_str() {
            "REM" => {
                self.take_name();
                self.skip_space();
                let text = match self.peek() {
                    Some('"' | '{') => self.quoted()?,
                    _ => String::new(),
                };
                if text.is_empty() {
                    // Shown without quotation marks.
                    self.tokens = 1;
                }
                return Ok(StatementKind::Remark(text));
            }
            "SELECT" => {
                self.take_name();
                self.layout.select = true;
                let value = self.expression(0)?;
                return Ok(StatementKind::Expression(self.no_assignment(value)?));
            }
            "FIELD" => Target::Field,
            "DEFAULT" => Target::Default,
            "ENVIRONMENT" => Target::Environment,
            _ => {
                return Ok(match self.expression(0)? {
                    Expr::Assign {
                        field: false,
                        name,
                        value,
                    } => StatementKind::Assign {
                        target: Target::Variable,
                        name,
                        value: *value,
                    },
                    value => StatementKind::Expression(self.no_assignment(value)?),
                })
            }
        };
        self.take_name();
        let name = self.name().filter(|n| !is_reserved(n));
        let Some(name) = name.and_then(|_| self.take_name()) else {
            return self.error("name of a field or variable expected");
        };
        self.expect(":=")?;
        Ok(StatementKind::Assign {
            target,
            name,
            value: self.expression(0)?,
        })
    }

    /// A statement that is only an expression must not be an assignment, also
    /// not with parentheses or a sign.
    fn no_assignment(&self, value: Expr) -> Parsed<Expr> {
        let inner = match &value {
            Expr::Group(inner) | Expr::Unary(_, inner) => inner,
            value => value,
        };
        match inner {
            Expr::Assign { .. } => self.error("no main or selection expression"),
            _ => Ok(value),
        }
    }

    /// The operator that comes next, with its length and how it binds.
    fn operator(&mut self) -> Option<(Operator, usize, u8)> {
        self.skip_space();
        if self.starts_with(":=") {
            return None;
        }
        let special = SPELLINGS.iter().find(|s| self.starts_with(s.0));
        let entry = |operator| OPERATORS.iter().find(|o| o.1 == operator);
        if let Some((text, operator)) = special {
            return entry(*operator).map(|o| (o.1, text.len(), o.3));
        }
        let mut single = OPERATORS.iter().filter(|o| o.2.len() == 1);
        single
            .find(|o| self.starts_with(o.2))
            .map(|o| (o.1, 1, o.3))
    }

    /// An expression of operators that bind at least as tightly as `binding`.
    fn expression(&mut self, binding: u8) -> Parsed<Expr> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return self.error("nested too deeply");
        }
        let mut left = self.operand()?;
        while let Some((operator, length, binds)) = self.operator() {
            if operator == Operator::Element {
                let index = self.index()?;
                left = Expr::chain(left, operator, index);
                continue;
            }
            if binds < binding {
                break;
            }
            self.token();
            self.position += length;
            let right = self.expression(binds + 1)?;
            left = Expr::chain(left, operator, right);
        }
        self.depth -= 1;
        Ok(left)
    }

    /// `[n]` after a value. In `list[2][1]`, Notes applies the second index to
    /// the first one.
    fn index(&mut self) -> Parsed<Expr> {
        self.expect("[")?;
        let mut index = self.expression(0)?;
        self.expect("]")?;
        self.skip_space();
        if self.peek() == Some('[') {
            self.depth += 1;
            if self.depth > MAX_DEPTH {
                return self.error("nested too deeply");
            }
            let inner = self.index()?;
            self.depth -= 1;
            index = Expr::chain(index, Operator::Element, inner);
        }
        Ok(index)
    }

    fn operand(&mut self) -> Parsed<Expr> {
        self.skip_space();
        let Some(first) = self.peek() else {
            return self.error("the formula is incomplete");
        };
        for (sign, unary, binding) in [
            ('-', Unary::Minus, SIGN),
            ('+', Unary::Plus, SIGN),
            ('!', Unary::Not, NOT),
        ] {
            if first == sign {
                self.token();
                self.position += 1;
                let value = self.expression(binding)?;
                return Ok(Expr::Unary(unary, Box::new(value)));
            }
        }
        match first {
            '(' => {
                self.expect("(")?;
                let value = self.expression(0)?;
                self.expect(")")?;
                Ok(Expr::Group(Box::new(value)))
            }
            '"' | '{' => self.quoted().map(Expr::Text),
            '[' => self.bracket(),
            '@' => self.call(),
            c if c.is_ascii_digit() => self.number(),
            c if c == self.locale.decimal && self.digit_at(1) => self.number(),
            _ => {
                let start = self.position;
                let Some(name) = self.take_name() else {
                    return self.error("value expected");
                };
                let field = name.eq_ignore_ascii_case("FIELD");
                if !field && is_reserved(&name) {
                    self.position = start;
                    return self.error("a value cannot start with this word");
                }
                let name = match field {
                    true => self.take_name(),
                    false => Some(name),
                };
                let Some(name) = name else {
                    return self.error("name of a field expected");
                };
                self.skip_space();
                if field || self.starts_with(":=") {
                    self.expect(":=")?;
                    let value = Box::new(self.expression(0)?);
                    return Ok(Expr::Assign { field, name, value });
                }
                Ok(Expr::Variable(name))
            }
        }
    }

    /// Text in quotation marks or braces.
    fn quoted(&mut self) -> Parsed<String> {
        self.token();
        let end = match self.peek() {
            Some('{') => '}',
            _ => '"',
        };
        let mut text = String::new();
        let mut position = self.position + 1;
        while let Some(&c) = self.text.get(position) {
            position += 1;
            if c == end {
                self.position = position;
                return Ok(text);
            }
            match (c, self.text.get(position)) {
                ('\\', Some(&next)) => {
                    text.push(next);
                    position += 1;
                }
                _ => text.push(c),
            }
        }
        self.error("the end of the text is missing")
    }

    fn number(&mut self) -> Parsed<Expr> {
        self.token();
        let mut text = String::new();
        let mut position = self.position;
        let digits = |position: &mut usize, text: &mut String| {
            while let Some(c) = self.text.get(*position).filter(|c| c.is_ascii_digit()) {
                text.push(*c);
                *position += 1;
            }
        };
        digits(&mut position, &mut text);
        if self.text.get(position) == Some(&self.locale.decimal) {
            position += 1;
            text.push('.');
            digits(&mut position, &mut text);
        }
        if matches!(self.text.get(position), Some('e' | 'E')) {
            position += 1;
            let mut exponent = String::new();
            if let Some(sign @ ('+' | '-')) = self.text.get(position) {
                position += 1;
                exponent.push(*sign);
            }
            let sign = exponent.len();
            digits(&mut position, &mut exponent);
            // Notes accepts a sign without digits.
            match (sign, exponent.len() > sign) {
                (_, true) => text = format!("{text}e{exponent}"),
                (0, false) => {
                    self.position = position;
                    return self.error("exponent expected");
                }
                _ => {}
            }
        }
        self.position = position;
        match text.parse() {
            Ok(number) => Ok(Expr::Number(number)),
            Err(_) => self.error("number expected"),
        }
    }

    fn digit_at(&self, distance: usize) -> bool {
        let c = self.text.get(self.position + distance);
        c.is_some_and(char::is_ascii_digit)
    }

    /// A keyword or date in brackets.
    fn bracket(&mut self) -> Parsed<Expr> {
        let rest = &self.text[self.position + 1..];
        let Some(length) = rest.iter().position(|c| *c == ']') else {
            return self.error("] expected");
        };
        let content: String = rest[..length].iter().collect();
        let value = match Keyword::from_name(&content) {
            Some(keyword) => Expr::Keyword(keyword),
            None if content.contains('\n') => return self.error("unknown keyword or date"),
            None => match self.locale.parse_constant(content.trim(), LEAP_DAY) {
                Some(constant) if constant.relative => {
                    Expr::RelativeTime(content.trim().to_owned())
                }
                Some(constant) => Expr::Time(constant.time),
                None => return self.error("unknown keyword or date"),
            },
        };
        self.token();
        self.position += length + 2;
        Ok(value)
    }

    fn call(&mut self) -> Parsed<Expr> {
        let rest = self.text[self.position + 1..].iter();
        let name: String = rest
            .take_while(|c| c.is_ascii_alphanumeric() || **c == '_')
            .collect();
        let Some(function) = Function::from_name(&name) else {
            return self.error("unknown function");
        };
        self.token();
        self.position += 1 + name.len();
        let mut arguments = Vec::new();
        if self.take("(") {
            arguments.push(self.expression(0)?);
            while self.take(";") {
                arguments.push(self.expression(0)?);
            }
            self.expect(")")?;
        }
        Ok(Expr::Call(function, arguments))
    }
}
