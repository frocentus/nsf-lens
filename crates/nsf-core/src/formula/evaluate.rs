//! Calculating formulas.

use std::cmp::Ordering;
use std::collections::HashMap;

use super::collate::Collation;
use super::functions;
use super::locale::{Local, TICKS_PER_DAY};
use super::value::MAX_SIZE;
use super::value::{pairs, single, EvaluationError, FormulaError, Outcome, Problem, Value};
use super::{
    Expr, Formula, Function, Locale, Operator, Statement, StatementKind, Target, Unary, Zone,
    MAX_DEPTH,
};
use crate::{FieldKind, TimeEntry, Timedate};

/// How many steps a formula may take.
const MAX_STEPS: usize = 20_000_000;

/// What a formula can ask about the document it is calculated for.
pub trait FormulaDocument {
    /// The value of an item; names are compared without regard to case.
    fn item(&self, name: &str) -> Option<Value>;

    /// The result of a function that this library cannot calculate itself, such
    /// as `@Created` or `@DbLookup`. `None` ends the calculation with
    /// [`EvaluationError::Unsupported`].
    fn function(&self, function: Function, arguments: &[Value]) -> Option<Value> {
        let _ = (function, arguments);
        None
    }
}

/// A document without items.
impl FormulaDocument for () {
    fn item(&self, _: &str) -> Option<Value> {
        None
    }
}

/// The surroundings of a calculation.
#[derive(Debug, Clone)]
pub struct Settings {
    pub locale: Locale,
    /// The moment `@Now` returns.
    pub now: Timedate,
    /// The name `@UserName` returns, such as `CN=Anna Berg/O=Acme`.
    pub user_name: String,
}

/// The result of a formula.
#[derive(Debug, Clone, PartialEq)]
pub struct Evaluation {
    pub value: Value,
    /// Items that the formula set with `FIELD` or `@SetField`, by name; the
    /// document itself is not changed. [`Value::Unavailable`] removes an item.
    pub fields: Vec<(String, Value)>,
}

impl Formula {
    /// Calculates the formula. Errors of the formula itself are values.
    pub fn evaluate(
        &self,
        document: &dyn FormulaDocument,
        settings: &Settings,
    ) -> Result<Evaluation, EvaluationError> {
        self.evaluate_with(HashMap::new(), document, settings)
    }

    fn evaluate_with(
        &self,
        variables: HashMap<String, Value>,
        document: &dyn FormulaDocument,
        settings: &Settings,
    ) -> Result<Evaluation, EvaluationError> {
        let mut evaluator = Evaluator {
            document,
            settings,
            variables,
            fields: Vec::new(),
            steps: 0,
            depth: 0,
        };
        let value = match evaluator.run(&self.statements) {
            Ok(value) => value.settle(),
            Err(Stop::Return(value)) => value.settle(),
            Err(Stop::Failed(error)) => return Err(error),
        };
        Ok(Evaluation {
            value,
            fields: evaluator.fields,
        })
    }
}

/// A calculated column of a view, by its name.
pub(crate) type Column<'a> = (&'a str, Option<&'a Formula>);

/// Calculates the columns of a view from left to right. A formula can use the
/// columns before it by name. A field with the name of a column takes precedence
/// over the formula, and a column without a formula shows that field. `None`
/// stands for a missing field.
pub(crate) fn evaluate_columns(
    columns: &[Column<'_>],
    document: &dyn FormulaDocument,
    settings: &Settings,
) -> Vec<Result<Option<Value>, EvaluationError>> {
    let mut known = HashMap::new();
    let mut failed: Vec<(&str, EvaluationError)> = Vec::new();
    let mut values = Vec::new();
    for (name, formula) in columns {
        let field = document.item(name);
        let (None, Some(formula)) = (&field, formula) else {
            values.push(Ok(field));
            continue;
        };
        // The formula cannot be calculated without a column that failed.
        let reads = |failed: &str| {
            let mut is_name =
                |e: &Expr| matches!(e, Expr::Variable(name) if name.eq_ignore_ascii_case(failed));
            formula.any(&mut is_name)
        };
        let result = match failed.iter().find(|(failed, _)| reads(failed)) {
            Some((_, error)) => Err(*error),
            None => formula.evaluate_with(known.clone(), document, settings),
        };
        match &result {
            Ok(result) => {
                known.insert(name.to_lowercase(), result.value.clone());
            }
            Err(error) => failed.push((name, *error)),
        }
        values.push(result.map(|r| Some(r.value)));
    }
    values
}

/// Why the calculation of an expression ends early.
enum Stop {
    /// `@Return`
    Return(Value),
    Failed(EvaluationError),
}

type Step = Result<Value, Stop>;

struct Evaluator<'a> {
    document: &'a dyn FormulaDocument,
    settings: &'a Settings,
    /// By name in lower case.
    variables: HashMap<String, Value>,
    fields: Vec<(String, Value)>,
    steps: usize,
    depth: usize,
}

impl Evaluator<'_> {
    fn run(&mut self, statements: &[Statement]) -> Step {
        let mut result = None;
        for statement in statements {
            match &statement.kind {
                StatementKind::Expression(value) => {
                    self.value(value)?;
                }
                StatementKind::Main { value, .. } => result = Some(self.value(value)?),
                StatementKind::Assign {
                    target,
                    name,
                    value,
                } => match target {
                    Target::Variable => {
                        let value = self.value(value)?;
                        self.variables.insert(name.to_lowercase(), value);
                    }
                    Target::Field => {
                        let value = self.value(value)?;
                        self.set_field(name, value);
                    }
                    Target::Default => {
                        if self.find(name).is_none() {
                            let value = self.value(value)?;
                            self.variables.insert(name.to_lowercase(), value);
                        }
                    }
                    Target::Environment => {
                        self.value(value)?;
                    }
                },
                StatementKind::Remark(_) => {}
            }
        }
        result.ok_or(Stop::Failed(EvaluationError::NoMainExpression))
    }

    /// Counts the effort for a value.
    fn charge(&mut self, value: &Value) -> Result<(), Stop> {
        let size = value.size();
        self.steps += 1 + size / 64;
        if self.steps > MAX_STEPS || size > MAX_SIZE {
            return Err(Stop::Failed(EvaluationError::TooExpensive));
        }
        Ok(())
    }

    /// The value of a variable or else of a field.
    fn find(&self, name: &str) -> Option<Value> {
        let variable = self.variables.get(&name.to_lowercase());
        variable.cloned().or_else(|| self.field(name))
    }

    fn field(&self, name: &str) -> Option<Value> {
        let mut fields = self.fields.iter();
        match fields.find(|f| f.0.eq_ignore_ascii_case(name)) {
            Some((_, value)) => Some(value.clone()),
            None => self.document.item(name),
        }
    }

    /// Is the expression a field or variable that exists, or anything else?
    fn is_available(&mut self, expression: &Expr) -> Result<bool, Stop> {
        Ok(match expression {
            Expr::Group(inner) => self.is_available(inner)?,
            Expr::Variable(name) => self.find(name).is_some_and(|v| v != Value::Unavailable),
            other => self.value(other)? != Value::Unavailable,
        })
    }

    fn set_field(&mut self, name: &str, value: Value) {
        let mut fields = self.fields.iter_mut();
        match fields.find(|f| f.0.eq_ignore_ascii_case(name)) {
            Some(field) => field.1 = value,
            None => self.fields.push((name.to_string(), value)),
        }
        self.variables.remove(&name.to_lowercase());
    }

    fn value(&mut self, expression: &Expr) -> Step {
        self.depth += 1;
        // `@Eval` can nest more deeply than a single formula.
        if self.depth > MAX_DEPTH + 10 {
            return Err(Stop::Failed(EvaluationError::TooExpensive));
        }
        let value = self.expression(expression)?;
        self.depth -= 1;
        self.charge(&value)?;
        Ok(value)
    }

    /// A value to calculate with.
    fn operand(&mut self, expression: &Expr) -> Step {
        self.value(expression).map(Value::settle)
    }

    fn expression(&mut self, expression: &Expr) -> Step {
        Ok(match expression {
            // The compiled form of `@Error`.
            Expr::Number(number) if number.is_infinite() => Value::Error(FormulaError::ERROR),
            Expr::Number(number) => Value::number(*number),
            Expr::Text(text) => Value::text(text.clone()),
            Expr::Time(time) => Value::Time(vec![*time]),
            Expr::RelativeTime(text) => {
                let settings = self.settings;
                match settings.locale.parse_constant(text, settings.now) {
                    Some(constant) => Value::Time(vec![constant.time]),
                    // Such as `[29.2]` in most years.
                    None => Value::Error(FormulaError::NOT_A_TIME),
                }
            }
            // Functions look at their keywords themselves.
            Expr::Keyword(_) => Value::Error(FormulaError::INCORRECT_TYPE),
            Expr::Variable(name) => readable(self.find(name))?,
            Expr::Group(value) => self.value(value)?,
            Expr::Unary(unary, value) => {
                let value = self.operand(value)?;
                self.finish(apply(*unary, value), None)?
            }
            Expr::Chain(first, rest) => {
                let mut left = self.operand(first)?;
                for (operator, right) in rest {
                    let right = self.operand(right)?;
                    let zone = self.settings.locale.zone;
                    let result = operate(*operator, left, right, zone);
                    left = self.finish(result, None)?;
                    self.charge(&left)?;
                }
                left
            }
            Expr::Assign { field, name, value } => {
                let value = self.value(value)?;
                match field {
                    true => self.set_field(name, value.clone()),
                    false => {
                        self.variables.insert(name.to_lowercase(), value.clone());
                    }
                }
                value
            }
            Expr::Call(function, arguments) => self.call(*function, arguments)?,
        })
    }

    fn finish(&self, outcome: Outcome, function: Option<Function>) -> Step {
        let failure = match (outcome, function) {
            (Ok(value), _) => return Ok(value),
            (Err(Problem::Error(error)), _) => return Ok(Value::Error(error)),
            (Err(Problem::Unsupported), Some(f)) => EvaluationError::Unsupported(f),
            (Err(_), _) => EvaluationError::TooExpensive,
        };
        Err(Stop::Failed(failure))
    }

    /// Calculates the arguments from `from` on, one after the other.
    fn sequence(&mut self, arguments: &[Expr]) -> Step {
        let mut last = Value::text("");
        for argument in arguments {
            last = self.value(argument)?;
        }
        Ok(last)
    }

    fn call(&mut self, function: Function, arguments: &[Expr]) -> Step {
        let name = function.name().unwrap_or("");
        Ok(match (name, arguments) {
            ("If" | "V2If", _) => return self.choose(arguments),
            ("Do", _) => return self.sequence(arguments),
            ("Return", [value]) => {
                let value = self.value(value)?;
                return Err(Stop::Return(value));
            }
            ("IfError", [value, rest @ ..]) => match self.value(value)? {
                Value::Error(_) => return self.sequence(rest),
                value => value,
            },
            ("IsError", [value]) => {
                let value = self.value(value)?;
                Value::truth(value.is_impossible() || matches!(value, Value::Error(_)))
            }
            ("IsAvailable", [value]) => Value::truth(self.is_available(value)?),
            ("IsUnavailable", [value]) => Value::truth(!self.is_available(value)?),
            ("IsNumber" | "IsText" | "IsTime" | "IsNull", [value]) => {
                let value = self.operand(value)?;
                Value::truth(match name {
                    "IsNumber" => matches!(value, Value::Number(_)),
                    "IsText" => matches!(value, Value::Text(_)),
                    "IsTime" => matches!(value, Value::Time(_)),
                    _ => value.is_empty_text(),
                })
            }
            ("Select", [index, choices @ ..]) if !choices.is_empty() => {
                let index = self.operand(index)?;
                match index.count() {
                    _ if index.is_error() => index,
                    Ok(index) => {
                        let index = index.clamp(1, choices.len() as i64);
                        self.value(&choices[index as usize - 1])?
                    }
                    Err(error) => Value::Error(error),
                }
            }
            ("Unavailable" | "DeleteField", []) => Value::Unavailable,
            ("Nothing", []) => Value::Nothing,
            ("While", [condition, body @ ..]) => return self.repeat(condition, body, &[]),
            ("DoWhile", [body @ .., condition]) => {
                self.sequence(body)?;
                return self.repeat(condition, body, &[]);
            }
            ("For", [start, condition, step, body @ ..]) => {
                self.value(start)?;
                return self.repeat(condition, body, std::slice::from_ref(step));
            }
            ("Transform", [list, name, body]) => return self.transform(list, name, body),
            ("Sort", [list, order, rest @ ..]) => return self.sort(function, list, order, rest),
            ("Eval", [text]) => return self.evaluate_text(text),
            ("GetField", [names]) => {
                let mut result = Value::Nothing;
                for name in self.operand(names)?.elements() {
                    let value = match &name {
                        Value::Text(name) => self.field(&name.concat()),
                        name if name.is_error() => return Ok(name.clone()),
                        _ => return Ok(Value::Error(FormulaError::TEXT_EXPECTED)),
                    };
                    let value = readable(value)?;
                    result = self.append(result, value)?;
                }
                result
            }
            ("Set" | "SetField", [target, value]) => {
                let target = match self.operand(target)? {
                    Value::Text(names) => names.into_iter().next().unwrap_or_default(),
                    error if error.is_error() => return Ok(error),
                    _ => return Ok(Value::Error(FormulaError::TEXT_EXPECTED)),
                };
                let value = self.value(value)?;
                match name {
                    "Set" => {
                        self.variables.insert(target.to_lowercase(), value.clone());
                    }
                    _ => self.set_field(&target, value.clone()),
                }
                value
            }
            ("Text", [value, format @ ..]) => match self.operand(value)? {
                Value::Error(error) => match error.message() {
                    Some(text) => Value::text(text),
                    None => Value::Error(error),
                },
                Value::Unavailable => Value::text(""),
                value => {
                    let mut values = vec![value];
                    for format in format {
                        values.push(self.operand(format)?);
                    }
                    return self.calculate(function, name, &[], &values);
                }
            },
            _ => return self.plain_call(function, name, arguments),
        })
    }

    /// Calls a function that needs nothing but its values.
    fn plain_call(&mut self, function: Function, name: &str, arguments: &[Expr]) -> Step {
        let mut keywords = Vec::new();
        let mut values = Vec::new();
        for argument in arguments {
            match read_keywords(argument) {
                Some(found) => keywords.extend(found),
                None => match self.operand(argument)? {
                    error if error.is_error() => return Ok(error),
                    value => values.push(value),
                },
            }
        }
        self.calculate(function, name, &keywords, &values)
    }

    fn calculate(
        &mut self,
        function: Function,
        name: &str,
        keywords: &[&'static str],
        values: &[Value],
    ) -> Step {
        let call = functions::Call {
            name,
            keywords,
            values,
            settings: self.settings,
        };
        match call.result() {
            Err(Problem::Unsupported) if keywords.is_empty() => {
                let value = self.document.function(function, values);
                value.ok_or(Stop::Failed(EvaluationError::Unsupported(function)))
            }
            result => self.finish(result, Some(function)),
        }
    }

    /// Is a condition met? Otherwise it may be an error.
    fn condition(&mut self, expression: &Expr) -> Result<Result<bool, Value>, Stop> {
        let value = self.operand(expression)?;
        Ok(match value {
            Value::Number(_) => Ok(value.is_true()),
            _ if value.is_error() => Err(value),
            _ => Err(Value::Error(FormulaError::NUMBER_EXPECTED)),
        })
    }

    /// Calculates `body` and `step` as long as the condition is met.
    fn repeat(&mut self, condition: &Expr, body: &[Expr], step: &[Expr]) -> Step {
        loop {
            match self.condition(condition)? {
                Ok(true) => {}
                Ok(false) => return Ok(Value::truth(true)),
                Err(error) => return Ok(error),
            }
            self.sequence(body)?;
            self.sequence(step)?;
        }
    }

    /// Appends a value to a list; `Nothing` is the empty one.
    fn append(&mut self, list: Value, value: Value) -> Step {
        if list == Value::Nothing {
            return Ok(value);
        }
        let zone = self.settings.locale.zone;
        let joined = operate(Operator::List, list, value, zone);
        let joined = self.finish(joined, None)?;
        self.charge(&joined)?;
        Ok(joined)
    }

    fn choose(&mut self, arguments: &[Expr]) -> Step {
        let mut rest = arguments;
        while let [condition, value, others @ ..] = rest {
            match self.condition(condition)? {
                Ok(true) => return self.value(value),
                Ok(false) => rest = others,
                Err(error) => return Ok(error),
            }
        }
        match rest {
            [otherwise] => self.value(otherwise),
            _ => Ok(Value::text("")),
        }
    }

    /// `@Transform(list; "x"; formula with x)`
    fn transform(&mut self, list: &Expr, name: &Expr, body: &Expr) -> Step {
        let list = self.operand(list)?;
        let name = match self.operand(name)? {
            Value::Text(names) => names.first().map(|n| n.to_lowercase()),
            error if error.is_error() => return Ok(error),
            _ => return Ok(Value::Error(FormulaError::TEXT_EXPECTED)),
        };
        let name = name.unwrap_or_default();
        if list.is_error() {
            return Ok(list);
        }
        let mut result = Value::Nothing;
        for element in list.elements() {
            // The variable keeps the last element afterwards.
            self.variables.insert(name.clone(), element);
            match self.value(body)? {
                Value::Nothing => {}
                value => result = self.append(result, value.settle())?,
            }
            if result.is_error() {
                break;
            }
        }
        Ok(result)
    }

    /// `@Sort` with options.
    fn sort(&mut self, function: Function, list: &Expr, order: &Expr, rest: &[Expr]) -> Step {
        let list = self.operand(list)?;
        let unsupported = Err(Stop::Failed(EvaluationError::Unsupported(function)));
        let Some(keywords) = read_keywords(order) else {
            return unsupported;
        };
        let has = |name: &str| keywords.iter().any(|k| k.eq_ignore_ascii_case(name));
        let compare = match (rest, has("CustomSort")) {
            ([], false) => {
                let collation = Collation {
                    ignore_case: has("CaseInsensitive"),
                    // Notes does not follow `[AccentInsensitive]` here.
                    ignore_accents: false,
                    unicode: false,
                };
                return Ok(functions::sorted_in(
                    list,
                    collation,
                    has("Descending"),
                    self.settings,
                ));
            }
            ([compare], true) => compare,
            _ => return unsupported,
        };
        // The expression is greater than 0 if `$A` belongs behind `$B`.
        let mut elements = list.elements();
        for end in 1..elements.len() {
            for place in (0..end).rev() {
                for (name, element) in [("$a", place), ("$b", place + 1)] {
                    let element = elements[element].clone();
                    self.variables.insert(name.into(), element);
                }
                let value = self.operand(compare)?;
                match value.first_number() {
                    _ if value.is_error() => return Ok(value),
                    Ok(order) if order > 0.0 => elements.swap(place, place + 1),
                    Ok(_) => break,
                    Err(error) => return Ok(Value::Error(error)),
                }
            }
        }
        let mut sorted = Value::Nothing;
        for element in elements {
            sorted = self.append(sorted, element)?;
        }
        Ok(sorted)
    }

    /// `@Eval`: the texts are formulas that see the variables of this one.
    fn evaluate_text(&mut self, text: &Expr) -> Step {
        let texts = match self.operand(text)? {
            Value::Text(texts) => texts,
            error if error.is_error() => return Ok(error),
            _ => return Ok(Value::Error(FormulaError::TEXT_EXPECTED)),
        };
        let mut last = Value::text("");
        for text in texts {
            if text.trim().is_empty() {
                continue;
            }
            self.steps += text.len();
            let locale = &self.settings.locale;
            let formula = match Formula::parse(&text, locale) {
                // A formula that only assigns has the value 1.
                Err(error) if error.code == FormulaError::NO_MAIN_EXPRESSION => {
                    let formula = Formula::parse(&(text + ";1"), locale);
                    let is_remark = |s: &Statement| matches!(s.kind, StatementKind::Remark(_));
                    match formula {
                        Ok(f) if f.statements.iter().rev().skip(1).all(is_remark) => {
                            return Ok(Value::Error(FormulaError::MISSING_SEMICOLON))
                        }
                        formula => formula,
                    }
                }
                formula => formula,
            };
            last = match formula {
                Ok(formula) => self.run(&formula.statements)?,
                Err(error) => return Ok(Value::Error(error.code)),
            };
        }
        Ok(last)
    }
}

/// The value of a field or variable; a missing one is an empty text.
fn readable(value: Option<Value>) -> Step {
    match value {
        Some(Value::Other(FieldKind::Unknown, _)) => {
            Err(Stop::Failed(EvaluationError::UnsupportedItem))
        }
        value => Ok(value.unwrap_or_else(|| Value::text(""))),
    }
}

/// The names in an argument that consists of keywords, such as `[OK]` or
/// `[Ascending]:[CaseInsensitive]`.
fn read_keywords(argument: &Expr) -> Option<Vec<&'static str>> {
    let name = |e: &Expr| match e {
        Expr::Keyword(keyword) => keyword.name(),
        _ => None,
    };
    match argument {
        Expr::Chain(first, rest) => {
            let rest = rest.iter().map(|(operator, value)| match operator {
                Operator::List => name(value),
                _ => None,
            });
            std::iter::once(name(first)).chain(rest).collect()
        }
        Expr::Group(value) => read_keywords(value),
        value => name(value).map(|name| vec![name]),
    }
}

/// `inf` for results that are no number.
pub(super) fn checked(number: f64) -> f64 {
    match number.is_finite() {
        true => number,
        false => f64::INFINITY,
    }
}

fn apply(unary: Unary, value: Value) -> Outcome {
    if value.is_error() || unary == Unary::Plus {
        return Ok(value);
    }
    let list = value.numbers()?.iter();
    Ok(match unary {
        Unary::Plus | Unary::Minus => Value::Number(list.map(|n| -n).collect()),
        Unary::Not if value.is_impossible() => Value::number(f64::INFINITY),
        Unary::Not => Value::Number(list.map(|n| f64::from(u8::from(*n == 0.0))).collect()),
    })
}

/// Compares the parts two times have in common; without any they are equal.
pub(super) fn compare_times(a: Timedate, b: Timedate, zone: Zone) -> Ordering {
    let (a, b) = (Local::new(a, zone), Local::new(b, zone));
    let days = match (a.day, b.day) {
        (Some(a), Some(b)) => a.cmp(&b),
        _ => Ordering::Equal,
    };
    let ticks = match (a.ticks, b.ticks) {
        (Some(a), Some(b)) => a.cmp(&b),
        _ => Ordering::Equal,
    };
    days.then(ticks)
}

/// Seconds between two times, from the parts they have in common. These are the
/// stored ones: a moment is in UTC, a day or a time alone is not.
fn seconds_between(a: Timedate, b: Timedate) -> f64 {
    let (a, b) = (Local::new(a, Zone::UTC), Local::new(b, Zone::UTC));
    let days = a.day.zip(b.day).map_or(0, |(a, b)| a - b);
    let ticks = a.ticks.zip(b.ticks).map_or(0, |(a, b)| a - b);
    (days * TICKS_PER_DAY + ticks).div_euclid(100) as f64
}

/// `&` and `|`. One side is enough if it already decides.
fn connect(operator: Operator, left: Value, right: Value) -> Outcome {
    let decisive = operator == Operator::Or;
    let truth = |value: &Value| match value {
        Value::Number(_) => Some(value.is_true()),
        _ => None,
    };
    if [&left, &right].map(truth).contains(&Some(decisive)) {
        return Ok(Value::truth(decisive));
    }
    for value in [&left, &right] {
        if value.is_error() {
            return Ok(value.clone());
        }
    }
    left.numbers()?;
    right.numbers()?;
    Ok(Value::truth(!decisive))
}

/// Applies an operator to two values.
pub(super) fn operate(operator: Operator, left: Value, right: Value, zone: Zone) -> Outcome {
    if let Operator::And | Operator::Or = operator {
        return connect(operator, left, right);
    }
    if left.is_error() {
        return Ok(left);
    }
    if right.is_error() {
        return Ok(right);
    }
    let (operator, permuted) = match operator {
        Operator::PermutedAdd => (Operator::Add, true),
        Operator::PermutedSubtract => (Operator::Subtract, true),
        Operator::PermutedMultiply => (Operator::Multiply, true),
        Operator::PermutedDivide => (Operator::Divide, true),
        Operator::PermutedEqual => (Operator::Equal, true),
        Operator::PermutedNotEqual => (Operator::NotEqual, true),
        Operator::PermutedLessEqual => (Operator::LessEqual, true),
        Operator::PermutedGreaterEqual => (Operator::GreaterEqual, true),
        Operator::PermutedLess => (Operator::Less, true),
        Operator::PermutedGreater => (Operator::Greater, true),
        operator => (operator, false),
    };
    let accept: fn(Ordering) -> bool = match operator {
        Operator::List => return join(left, right),
        Operator::Element => return element(&left, &right),
        Operator::Add | Operator::Subtract | Operator::Multiply | Operator::Divide => {
            return calculate(operator, &left, &right, permuted)
        }
        Operator::Equal => Ordering::is_eq,
        Operator::NotEqual => Ordering::is_ne,
        Operator::Less => Ordering::is_lt,
        Operator::LessEqual => Ordering::is_le,
        Operator::Greater => Ordering::is_gt,
        _ => Ordering::is_ge,
    };
    let equality = matches!(operator, Operator::Equal | Operator::NotEqual);
    let numbers = matches!((&left, &right), (Value::Number(_), Value::Number(_)));
    if (numbers || equality) && (left.is_impossible() || right.is_impossible()) {
        return Ok(Value::number(f64::INFINITY));
    }
    let found = match (&left, &right) {
        (Value::Text(a), Value::Text(b)) if equality => {
            combine(a, b, permuted, |a, b| accept(a.cmp(b)))
        }
        (Value::Text(a), Value::Text(b)) => combine(a, b, permuted, |a, b| {
            accept(Collation::default().compare(a, b))
        }),
        (Value::Number(a), Value::Number(b)) => combine(a, b, permuted, |a, b| {
            accept(a.partial_cmp(b).unwrap_or(Ordering::Equal))
        }),
        // Notes does not permute times. It goes through the list on the left.
        (Value::Time(a), Value::Time(b)) => {
            let count = if permuted { a.len() } else { usize::MAX };
            let compare = |(a, b)| accept(compare_times(start(a), start(b), zone));
            Ok(pairs(a, b).take(count).map(compare).collect())
        }
        (Value::Other(..), Value::Other(..)) if equality => {
            // Notes finds a value of these kinds even unequal to itself.
            let equal = left == right;
            return Ok(Value::truth(operator == Operator::NotEqual || equal));
        }
        _ if equality => return Ok(Value::truth(operator == Operator::NotEqual)),
        (Value::Other(..), Value::Other(..)) => return Err(FormulaError::INCORRECT_TYPE.into()),
        _ => return Err(FormulaError::DIFFERENT_TYPES.into()),
    };
    Ok(Value::truth(found?.contains(&true)))
}

/// The time to compare an entry by; a range counts from its start.
fn start(entry: &TimeEntry) -> Timedate {
    match entry {
        TimeEntry::One(time) | TimeEntry::Range(time, _) => *time,
    }
}

/// Combines the elements of two lists, pair by pair or each with each.
fn combine<A, B, R>(
    a: &[A],
    b: &[B],
    permuted: bool,
    f: impl Fn(&A, &B) -> R,
) -> Result<Vec<R>, Problem> {
    if !permuted {
        return Ok(pairs(a, b).map(|(a, b)| f(a, b)).collect());
    }
    if a.len().saturating_mul(b.len()) > MAX_SIZE / 8 {
        return Err(Problem::TooExpensive);
    }
    let f = &f;
    let all = a.iter().flat_map(|a| b.iter().map(move |b| f(a, b)));
    Ok(all.collect())
}

fn join(left: Value, right: Value) -> Outcome {
    Ok(match (left, right) {
        (Value::Text(mut a), Value::Text(mut b)) => {
            a.append(&mut b);
            Value::Text(a)
        }
        (Value::Number(mut a), Value::Number(mut b)) => {
            a.append(&mut b);
            Value::Number(a)
        }
        (Value::Time(mut a), Value::Time(mut b)) => {
            a.append(&mut b);
            Value::Time(a)
        }
        (Value::Text(_), _) => return Err(FormulaError::TEXT_EXPECTED.into()),
        (Value::Number(_), _) => return Err(FormulaError::NUMBER_EXPECTED.into()),
        (Value::Other(..), _) => return Err(FormulaError::LIST_EXPECTED.into()),
        _ => return Err(FormulaError::TIME_EXPECTED.into()),
    })
}

fn element(list: &Value, index: &Value) -> Outcome {
    let index = index.count()?;
    let index =
        usize::try_from(index.saturating_sub(1)).map_err(|_| FormulaError::OUT_OF_BOUNDS)?;
    let found = match list {
        Value::Text(list) => list.get(index).map(|t| Value::text(t.clone())),
        Value::Number(list) => list.get(index).map(|n| Value::number(*n)),
        Value::Time(list) => list.get(index).map(|t| Value::Time(vec![*t])),
        other => (index == 0).then(|| other.clone()),
    };
    found.ok_or(FormulaError::OUT_OF_BOUNDS.into())
}

fn calculate(operator: Operator, left: &Value, right: &Value, permuted: bool) -> Outcome {
    match (operator, left) {
        (Operator::Add | Operator::Subtract, Value::Other(..)) => {
            Err(FormulaError::INCORRECT_TYPE.into())
        }
        (Operator::Add, Value::Text(a)) => {
            let b = right.texts()?;
            // Both lists are repeated at most as often as the other is long.
            let size = left
                .size()
                .saturating_mul(if permuted { b.len() } else { 1 });
            if size > MAX_SIZE * 4 {
                return Err(Problem::TooExpensive);
            }
            combine(a, b, permuted, |a, b| format!("{a}{b}")).map(Value::Text)
        }
        (Operator::Add, Value::Time(_)) | (Operator::Subtract, Value::Text(_))
            if !permuted || operator == Operator::Add =>
        {
            Err(FormulaError::INCORRECT_TYPE.into())
        }
        (Operator::Subtract, Value::Time(_)) if !permuted => {
            let (a, b) = (left.times()?, right.times()?);
            combine(&a, &b, permuted, |a, b| seconds_between(*a, *b)).map(Value::Number)
        }
        _ => {
            let (a, b) = (left.numbers()?, right.numbers()?);
            let result = combine(a, b, permuted, |a, b| {
                checked(match operator {
                    Operator::Add => a + b,
                    Operator::Subtract => a - b,
                    Operator::Multiply => a * b,
                    _ => a / b,
                })
            });
            result.map(Value::Number)
        }
    }
}

/// Orders the entries of a list; ranges count as empty times.
pub(super) fn compare_entries(a: &TimeEntry, b: &TimeEntry, zone: Zone) -> Ordering {
    compare_times(single(a), single(b), zone)
}
