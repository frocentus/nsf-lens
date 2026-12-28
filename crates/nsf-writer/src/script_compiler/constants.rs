//! Calculates constants, and creates what Notes creates on the way.

use super::object::{Declarations, Names};
use super::parser::{fold, Result};
use super::syntax::Expression;
use super::types::{Type, Value};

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
            Expression::Named(value, _) => (value.clone(), false),
            Expression::Group(inner) => {
                let (value, new) = self.calculate(inner)?;
                (self.settle(value, new, Type::Variant)?, false)
            }
            Expression::Binary(operator, left, right) => {
                let result = fold(expression)?;
                let rule = operator.rule(type_of(left)?, type_of(right)?);
                for side in [left, right] {
                    let (value, new) = self.calculate(side)?;
                    self.settle(value, new, rule.constant)?;
                }
                (result.ok_or("")?, true)
            }
            Expression::Negate(inner) | Expression::Not(inner) => {
                let result = fold(expression)?;
                let (value, new) = self.calculate(inner)?;
                let not = matches!(expression, Expression::Not(_));
                let type_ = match value {
                    Value::String(_) | Value::Double(_) if not => Type::Long,
                    Value::String(_) => Type::Double,
                    _ => Type::Variant,
                };
                self.settle(value, new, type_)?;
                (result.ok_or("")?, true)
            }
            _ => return Err("this is not constant".into()),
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

/// The type of an expression of constants.
fn type_of(expression: &Expression) -> Result<Type> {
    Ok(fold(expression)?.ok_or("this is not constant")?.type_())
}
