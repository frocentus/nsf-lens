//! Writing formulas as text.

use super::{Expr, Formula, Layout, Locale, Operator, Statement, StatementKind, Target, Unary};

impl Formula {
    /// The formula as Notes shows it, with the white space of the original
    /// where it was stored. The values of view columns within a selection
    /// formula are left out, as in Notes.
    pub fn source(&self, locale: &Locale) -> String {
        self.write(locale, false)
    }

    /// The same for a formula that selects documents. As in Notes, it has the
    /// word `SELECT` even if its author left it out.
    pub fn selection_source(&self, locale: &Locale) -> String {
        self.write(locale, true)
    }

    fn write(&self, locale: &Locale, selects: bool) -> String {
        let mut writer = Writer {
            out: String::new(),
            locale,
            selects,
            layout: None,
            token: 0,
        };
        let last = self.statements.len().saturating_sub(1);
        for (index, statement) in self.statements.iter().enumerate() {
            let remark = matches!(statement.kind, StatementKind::Remark(_));
            writer.statement(statement, index < last || remark, index > 0);
        }
        writer.out
    }
}

struct Writer<'a> {
    out: String,
    locale: &'a Locale,
    selects: bool,
    layout: Option<&'a Layout>,
    /// Number of the next token of the statement.
    token: usize,
}

impl Writer<'_> {
    /// Writes a token with the white space before it. `usual` is the space for
    /// statements without a stored layout.
    fn token(&mut self, text: &str, usual: &str) {
        match self.layout {
            Some(layout) => {
                let found = layout.spaces.iter().find(|s| s.0 == self.token);
                self.out.push_str(found.map_or("", |s| &s.1));
            }
            None => self.out.push_str(usual),
        }
        self.out.push_str(text);
        self.token += 1;
    }
}

impl<'a> Writer<'a> {
    fn statement(&mut self, statement: &'a Statement, terminated: bool, follows: bool) {
        self.layout = statement.layout.as_ref();
        self.token = 0;
        let start = if follows { "\n" } else { "" };
        match &statement.kind {
            StatementKind::Expression(value) => self.expression(value, start),
            StatementKind::Main { value, .. } => {
                let select = self.layout.is_some_and(|l| l.select);
                if select {
                    self.token("SELECT", start);
                }
                if self.selects && !select {
                    // It is not counted in the layout.
                    self.out.push_str(start);
                    self.out.push_str("SELECT ");
                    self.expression(value, "");
                } else {
                    self.expression(value, if select { " " } else { start });
                }
            }
            StatementKind::Assign {
                target,
                name,
                value,
            } => {
                let modifier = match target {
                    Target::Variable => None,
                    Target::Field => Some("FIELD"),
                    Target::Default => Some("DEFAULT"),
                    Target::Environment => Some("ENVIRONMENT"),
                };
                if let Some(modifier) = modifier {
                    self.token(modifier, start);
                }
                self.token(name, if modifier.is_some() { " " } else { start });
                self.token(":=", " ");
                self.expression(value, " ");
            }
            StatementKind::Remark(text) => {
                self.token("REM", start);
                if !text.is_empty() {
                    self.token(&format!("{{{}}}", text.replace('}', "\\}")), " ");
                }
            }
        }
        if terminated {
            self.token(";", "");
        }
    }

    fn expression(&mut self, value: &Expr, space: &str) {
        match value {
            Expr::Number(number) => {
                let text = self.locale.number(*number);
                self.token(&text, space);
            }
            Expr::Text(text) => {
                let text = text.replace('\\', "\\\\").replace('"', "\\\"");
                self.token(&format!("\"{text}\""), space);
            }
            Expr::Time(time) => {
                let text = format!("[{}]", self.locale.entry(*time));
                self.token(&text, space);
            }
            Expr::RelativeTime(text) => self.token(&format!("[{text}]"), space),
            Expr::Keyword(keyword) => {
                let text = match keyword.name() {
                    Some(name) => format!("[{name}]"),
                    None => format!("[?{}]", keyword.number()),
                };
                self.token(&text, space);
            }
            Expr::Variable(name) => self.token(name, space),
            Expr::Group(value) => {
                self.token("(", space);
                self.expression(value, "");
                self.token(")", "");
            }
            Expr::Unary(unary, value) => {
                let sign = match unary {
                    Unary::Minus => "-",
                    Unary::Plus => "+",
                    Unary::Not => "!",
                };
                self.token(sign, space);
                self.expression(value, "");
            }
            Expr::Chain(first, rest) => {
                self.expression(first, space);
                for (operator, value) in rest {
                    if *operator == Operator::Element {
                        self.token("[", "");
                        self.expression(value, "");
                        self.token("]", "");
                    } else {
                        self.token(operator.text(), " ");
                        self.expression(value, " ");
                    }
                }
            }
            Expr::Assign { field, name, value } => {
                if *field {
                    self.token("FIELD", space);
                }
                self.token(name, if *field { " " } else { space });
                self.token(":=", " ");
                self.expression(value, " ");
            }
            Expr::Call(function, arguments) => {
                let name = match function.name() {
                    Some(name) => format!("@{name}"),
                    None => format!("@?{}", function.number()),
                };
                self.token(&name, space);
                for (index, argument) in arguments.iter().enumerate() {
                    self.token(if index == 0 { "(" } else { ";" }, "");
                    self.expression(argument, if index == 0 { "" } else { " " });
                }
                if !arguments.is_empty() {
                    self.token(")", "");
                }
            }
        }
    }
}
