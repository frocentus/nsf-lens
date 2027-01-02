//! Types, constant values, and what operators do with them.

/// The types of simple variables.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Type {
    Variant,
    Integer,
    Long,
    Single,
    Double,
    Currency,
    String,
    Byte,
    Boolean,
    /// An object of the class of Notes with this number.
    Object(u8),
    /// An object of the class of the script or of a library with this number.
    Own(u16),
    /// The values of a `Type`, whose number is among those of the classes.
    Record(u16),
}

use Type::*;

impl Type {
    /// The number in declarations.
    pub fn number(self) -> u16 {
        match self {
            Variant => 0,
            Integer => 1,
            Long => 2,
            Single => 3,
            Double => 4,
            Currency => 5,
            String => 6,
            Byte => 7,
            Boolean => 0x0D,
            Object(_) => super::classes::OBJECT,
            Own(_) => 0x0409,
            Record(_) => 0x0109,
        }
    }

    pub fn is_object(self) -> bool {
        matches!(self, Object(_) | Own(_))
    }

    pub fn has_class(self) -> bool {
        matches!(self, Object(_) | Own(_) | Record(_))
    }

    pub fn from_number(number: u16) -> Option<Self> {
        let types = [
            Variant, Integer, Long, Single, Double, Currency, String, Byte, Boolean,
        ];
        types.into_iter().find(|type_| type_.number() == number)
    }

    /// The number in the code and behind the value of a constant.
    pub fn code(self) -> u8 {
        match self {
            Variant => 0x0C,
            Integer => 2,
            Long => 3,
            Single => 4,
            Double => 5,
            Currency => 6,
            String => 8,
            Byte => 0x11,
            Boolean => 0x0B,
            Object(_) | Own(_) | Record(_) => 9,
        }
    }

    /// The bytes of a value. Those of a `Type` are in its declaration.
    pub fn size(self) -> u16 {
        match self {
            Variant => 24,
            Double | Currency | String => 8,
            Long | Single | Object(_) | Own(_) => 4,
            Record(_) => 0,
            Integer | Boolean => 2,
            Byte => 1,
        }
    }

    /// Offsets of variables are multiples of this.
    pub fn alignment(self) -> u16 {
        match self {
            Variant => 8,
            Currency => 4,
            _ => self.size(),
        }
    }

    /// Variables of these types have instructions of their own.
    pub fn is_direct(self) -> bool {
        matches!(self, Integer | Long | Single | Double)
    }

    /// The instruction that converts a value to this type.
    pub fn conversion(self) -> u8 {
        match self {
            Variant => 0x93,
            Byte => 0x94,
            Integer => 0x95,
            Long => 0x96,
            Single => 0x97,
            Double => 0x98,
            Currency => 0x99,
            String => 0x9B,
            Boolean => 0xDB,
            // Objects are never converted.
            Object(_) | Own(_) | Record(_) => 0,
        }
    }

    pub fn from_suffix(suffix: char) -> Option<Self> {
        Some(match suffix {
            '%' => Integer,
            '&' => Long,
            '!' => Single,
            '#' => Double,
            '@' => Currency,
            '$' => String,
            _ => return None,
        })
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "VARIANT" => Variant,
            "INTEGER" => Integer,
            "LONG" => Long,
            "SINGLE" => Single,
            "DOUBLE" => Double,
            "CURRENCY" => Currency,
            "STRING" => String,
            "BYTE" => Byte,
            "BOOLEAN" => Boolean,
            _ => return None,
        })
    }
}

/// Types behind the values of constants that only exist there.
pub const COMPARED: u32 = 0x800B;
pub const NULL: u32 = 0x8001;

/// The value of a constant.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Integer(i16),
    Long(i32),
    Double(f64),
    Boolean(bool),
    /// The result of a comparison of two constants, which is stored.
    Compared(bool),
    String(std::string::String),
    /// Values that are only made when a constant is stored somewhere.
    Single(f32),
    /// In units of 1/10,000.
    Currency(i64),
    Byte(u8),
    /// A variant that has no value.
    Null,
    /// A variant with a value, as some functions return it.
    Variant(Box<Value>),
}

impl Value {
    pub fn type_(&self) -> Type {
        match self {
            Value::Integer(_) => Integer,
            Value::Long(_) => Long,
            Value::Double(_) => Double,
            Value::Boolean(_) | Value::Compared(_) => Boolean,
            Value::String(_) => String,
            Value::Single(_) => Single,
            Value::Currency(_) => Currency,
            Value::Byte(_) => Byte,
            Value::Null | Value::Variant(_) => Variant,
        }
    }

    /// What `TypeName` and `DataType` say about a constant.
    pub fn type_name(&self) -> Option<(&'static str, i16)> {
        Some(match self {
            Value::Integer(_) => ("INTEGER", 2),
            Value::Long(_) => ("LONG", 3),
            Value::Double(_) => ("DOUBLE", 5),
            Value::String(_) => ("STRING", 8),
            Value::Boolean(_) | Value::Compared(_) => ("BOOLEAN", 11),
            Value::Null => ("NULL", 1),
            _ => return None,
        })
    }

    /// A variant with this value.
    pub fn into_variant(self) -> Self {
        match self {
            Value::Null | Value::Variant(_) => self,
            Value::Compared(value) => Value::Variant(Box::new(Value::Boolean(value))),
            _ => Value::Variant(Box::new(self)),
        }
    }

    /// The bytes of a number, for a constant in the declarations.
    pub fn bytes(&self) -> [u8; 8] {
        let mut bytes = [0; 8];
        match self {
            Value::Integer(value) => bytes[..2].copy_from_slice(&value.to_le_bytes()),
            Value::Long(value) => bytes[..4].copy_from_slice(&value.to_le_bytes()),
            Value::Single(value) => bytes[..4].copy_from_slice(&value.to_le_bytes()),
            Value::Double(value) => bytes = value.to_le_bytes(),
            Value::Currency(value) => bytes = value.to_le_bytes(),
            Value::Boolean(value) | Value::Compared(value) => {
                bytes[..2].fill(if *value { 0xFF } else { 0 })
            }
            Value::Variant(value) => return value.bytes(),
            Value::String(_) | Value::Byte(_) | Value::Null => {}
        }
        bytes
    }

    /// The number with these bytes. Constants with a name are of these types.
    pub fn from_bytes(type_: Type, bytes: [u8; 8]) -> Option<Self> {
        let [a, b, c, d, ..] = bytes;
        Some(match type_ {
            Integer => Value::Integer(i16::from_le_bytes([a, b])),
            Long => Value::Long(i32::from_le_bytes([a, b, c, d])),
            Double => Value::Double(f64::from_le_bytes(bytes)),
            Single => Value::Single(f32::from_le_bytes([a, b, c, d])),
            Currency => Value::Currency(i64::from_le_bytes(bytes)),
            Boolean => Value::Boolean(bytes != [0; 8]),
            _ => return None,
        })
    }

    /// Whether the value has no instruction of its own.
    pub fn is_stored(&self) -> bool {
        match self {
            Value::Integer(_) | Value::Boolean(_) | Value::String(_) | Value::Byte(_) => false,
            Value::Variant(value) => !matches!(**value, Value::String(_)),
            Value::Long(value) => i16::try_from(*value).is_err(),
            Value::Double(_)
            | Value::Single(_)
            | Value::Currency(_)
            | Value::Compared(_)
            | Value::Null => true,
        }
    }

    /// The type behind the value of a constant.
    pub fn stored_type(&self) -> u32 {
        match self {
            Value::Compared(_) => COMPARED,
            Value::Null => NULL,
            Value::Variant(value) => 0x8000 | value.stored_type(),
            _ => u32::from(self.type_().code()),
        }
    }

    /// The type of a constant next to a value of a type. Some operators only
    /// calculate with whole numbers.
    pub fn next_to(
        &self,
        other: Type,
        operator: Operator,
        first: bool,
    ) -> Result<Type, &'static str> {
        match operator {
            _ if self.type_() == Variant => Ok(Variant),
            Operator::Concatenate => Ok(String),
            Operator::Divide | Operator::Power => Ok(Double),
            Operator::Multiply => Ok(match self.type_() {
                Boolean => Integer,
                String => Double,
                _ => Variant,
            }),
            _ if operator.is_whole() => match (self, other) {
                (Value::Single(_) | Value::Currency(_) | Value::Byte(_), _) => {
                    Err("this constant cannot be used with this operator yet")
                }
                (Value::Double(_), _) => Ok(Long),
                (Value::String(_), Variant)
                    if matches!(operator, Operator::DivideWhole | Operator::Modulo) =>
                {
                    Ok(Long)
                }
                (_, Variant) => Ok(Variant),
                (Value::Boolean(_) | Value::Compared(_), Boolean)
                    if matches!(operator, Operator::DivideWhole | Operator::Modulo) =>
                {
                    Ok(Integer)
                }
                (Value::String(_), _) => Ok(Long),
                (Value::Boolean(_) | Value::Compared(_), Byte) if first => Ok(Integer),
                (_, Byte | Boolean) | (Value::Integer(_) | Value::Long(_), Integer) => Ok(Variant),
                (_, Integer) => Ok(Integer),
                _ => Ok(Long),
            },
            _ => Ok(Variant),
        }
    }

    fn number(&self) -> Option<f64> {
        Some(match self {
            Value::Integer(value) => f64::from(*value),
            Value::Long(value) => f64::from(*value),
            Value::Double(value) => *value,
            Value::Boolean(value) | Value::Compared(value) => 0.0 - f64::from(u8::from(*value)),
            Value::String(text) => {
                // Texts with a sign or a decimal point are left out: they
                // could depend on the regional settings.
                let digits =
                    (1..=9).contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_digit());
                return digits.then(|| text.parse().ok()).flatten();
            }
            Value::Variant(value) => return value.number(),
            Value::Single(_) | Value::Currency(_) | Value::Byte(_) | Value::Null => return None,
        })
    }

    /// The value as another type, as the compiler of Notes converts constants.
    pub fn convert(&self, type_: Type) -> Result<Value, &'static str> {
        if self.type_() == type_ || type_ == Variant {
            return Ok(self.clone());
        }
        if let Value::Variant(value) = self {
            return value.convert(type_);
        }
        if type_ == String {
            // Others depend on the regional settings, such as the decimal
            // point, or are not known.
            return match self {
                Value::Integer(value) => Ok(Value::String(value.to_string())),
                Value::Long(value) => Ok(Value::String(value.to_string())),
                Value::Boolean(value) | Value::Compared(value) => Ok(Value::String(
                    match value {
                        true => "True",
                        false => "False",
                    }
                    .to_string(),
                )),
                Value::Double(value) if value.fract() == 0.0 && value.abs() < 1e15 => {
                    Ok(Value::String((*value as i64).to_string()))
                }
                Value::Single(value) if value.fract() == 0.0 && value.abs() < 1e7 => {
                    Ok(Value::String((*value as i64).to_string()))
                }
                Value::Currency(value) if value % 10_000 == 0 => {
                    Ok(Value::String((value / 10_000).to_string()))
                }
                _ => Err("this constant cannot be converted to a string yet"),
            };
        }
        let number = self
            .number()
            .ok_or("this constant cannot be converted to the other type yet")?;
        let whole = |min: f64, max: f64| {
            let value = round_half_even(number);
            match (min..=max).contains(&value) {
                true => Ok(value),
                false => Err("the constant is too large for the type"),
            }
        };
        Ok(match type_ {
            Integer => Value::Integer(whole(-32_768.0, 32_767.0)? as i16),
            Long => Value::Long(whole(-2_147_483_648.0, 2_147_483_647.0)? as i32),
            Double => Value::Double(number),
            Single if (number as f32).is_finite() => Value::Single(number as f32),
            // It has four decimals. How Notes rounds more is not known.
            Currency if number.abs() < 1e11 && has_four_decimals(number) => {
                Value::Currency((number * 10_000.0).round() as i64)
            }
            Boolean => Value::Boolean(number != 0.0),
            Byte if self.type_() == Boolean => Value::Byte(if number != 0.0 { 0xFF } else { 0 }),
            Byte => Value::Byte(whole(0.0, 255.0)? as u8),
            _ => return Err("this constant cannot be converted to the other type yet"),
        })
    }
}

fn has_four_decimals(value: f64) -> bool {
    let value = value * 10_000.0;
    (value - value.round()).abs() <= value.abs() * 1e-15
}

fn round_half_even(value: f64) -> f64 {
    let floor = value.floor();
    let up = match value - floor {
        0.5 => floor % 2.0 != 0.0,
        rest => rest > 0.5,
    };
    floor + f64::from(u8::from(up))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operator {
    Add,
    Subtract,
    Multiply,
    Divide,
    DivideWhole,
    Modulo,
    Power,
    Concatenate,
    Less,
    LessOrEqual,
    Equal,
    GreaterOrEqual,
    Greater,
    Unequal,
    Imp,
    Eqv,
    Xor,
    Or,
    And,
    Like,
}

/// How an operator is compiled for two types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rule {
    /// The types to which the sides are converted.
    pub left: Type,
    pub right: Type,
    /// The types to which constants are converted instead.
    pub constant: Type,
    pub instruction: u8,
    pub result: Type,
}

impl Operator {
    fn instruction(self) -> u8 {
        match self {
            Self::Add => 0xA8,
            Self::Subtract => 0xA9,
            Self::Multiply => 0xAA,
            Self::Divide => 0xAB,
            Self::Less => 0xB0,
            Self::LessOrEqual => 0xB1,
            Self::Equal => 0xB2,
            Self::GreaterOrEqual => 0xB3,
            Self::Greater => 0xB4,
            Self::Unequal => 0xB5,
            Self::DivideWhole => 0xBC,
            Self::Modulo => 0xBD,
            Self::Power => 0xBE,
            Self::Concatenate => 0xBF,
            Self::Imp => 0xC0,
            Self::Eqv => 0xC1,
            Self::Xor => 0xC2,
            Self::Or => 0xC3,
            Self::And => 0xC4,
            Self::Like => 0xC6,
        }
    }

    pub fn is_comparison(self) -> bool {
        matches!(
            self,
            Self::Less
                | Self::LessOrEqual
                | Self::Equal
                | Self::GreaterOrEqual
                | Self::Greater
                | Self::Unequal
        )
    }

    pub fn rule(self, left: Type, right: Type) -> Rule {
        let instruction = self.instruction();
        // Both sides stay as they are.
        let keep = |constant, instruction, result| Rule {
            left,
            right,
            constant,
            instruction,
            result,
        };
        let convert = |type_, result| Rule {
            left: type_,
            right: type_,
            constant: type_,
            instruction,
            result,
        };
        let variant = left == Variant || right == Variant;
        match self {
            Self::Add | Self::Subtract | Self::Multiply | Self::Divide if variant => {
                keep(Variant, instruction + 4, Variant)
            }
            Self::Add if (left, right) == (String, String) => keep(String, instruction, String),
            Self::Add | Self::Subtract | Self::Multiply => {
                let type_ = self.common(left, right);
                convert(type_, type_)
            }
            Self::Divide if left == String => convert(Double, Double),
            Self::Divide => keep(Double, instruction, Double),
            Self::Power if variant => keep(Variant, instruction, Variant),
            Self::Power => keep(Double, instruction, Double),
            Self::Concatenate if variant => keep(String, instruction, Variant),
            Self::Concatenate => keep(String, instruction, String),
            Self::Like => keep(String, instruction, Boolean),
            _ if self.is_comparison() => {
                let fraction = |type_| matches!(type_, Single | Double | Currency);
                if variant {
                    keep(Variant, instruction + 6, Variant)
                } else if fraction(left) && fraction(right) {
                    keep(Variant, instruction + 6, Boolean)
                } else {
                    convert(comparison(left, right), Boolean)
                }
            }
            _ if variant => keep(Variant, instruction, Variant),
            _ => {
                let small = |type_| matches!(type_, Integer | Boolean | Byte);
                let logical = !matches!(self, Self::DivideWhole | Self::Modulo);
                let result = match (left, right) {
                    (Boolean, Boolean) if logical => Boolean,
                    (Byte, _) if small(right) => Byte,
                    _ if small(left) && small(right) => Integer,
                    _ => Long,
                };
                keep(result, instruction, result)
            }
        }
    }

    /// The type in which sums, differences and products are calculated.
    fn common(self, left: Type, right: Type) -> Type {
        let has = |type_| left == type_ || right == type_;
        let product = self == Self::Multiply;
        if has(Currency) && !(product && (has(String) || has(Single) || has(Double))) {
            Currency
        } else if has(String) || has(Double) || has(Currency) || has(Single) && has(Long) {
            Double
        } else if has(Single) {
            Single
        } else if has(Long) {
            Long
        } else if (left, right) == (Byte, Byte) {
            Byte
        } else {
            Integer
        }
    }

    /// Whether the operator only calculates with whole numbers.
    pub fn is_whole(self) -> bool {
        matches!(
            self,
            Self::DivideWhole
                | Self::Modulo
                | Self::And
                | Self::Or
                | Self::Xor
                | Self::Eqv
                | Self::Imp
        )
    }

    /// The same if one side is a variant. Texts are not compared here, as this
    /// needs the order of the language.
    fn fold_variants(self, left: &Value, right: &Value) -> Result<Option<Value>, &'static str> {
        match self.fold(left, right)? {
            Some(value) => Ok(Some(value.into_variant())),
            None => Err("texts cannot be compared here yet"),
        }
    }

    /// The value for two constants, as the compiler of Notes calculates it. It
    /// does not compare texts.
    pub fn fold(self, left: &Value, right: &Value) -> Result<Option<Value>, &'static str> {
        const LATER: &str = "this operator cannot be used with two constants yet";
        match (self, left, right) {
            (Self::Like, ..) => return Err(LATER),
            (_, Value::Null, Value::Null) => return Ok(Some(Value::Null)),
            (Self::Concatenate, Value::Null, text) | (Self::Concatenate, text, Value::Null) => {
                return Ok(Some(text.convert(String)?.into_variant()));
            }
            (_, Value::Null, other) | (_, other, Value::Null) => {
                let is_first = *right == Value::Null;
                other.convert(match self.is_whole() {
                    true => Long,
                    false => other.next_to(Variant, self, is_first)?,
                })?;
                return Ok(Some(Value::Null));
            }
            (_, Value::Variant(left), Value::Variant(right)) => {
                return self.fold_variants(left, right)
            }
            (_, Value::Variant(left), right) => return self.fold_variants(left, right),
            (_, left, Value::Variant(right)) => return self.fold_variants(left, right),
            _ => {}
        }
        if let (Value::String(left), Value::String(right)) = (left, right) {
            return match self {
                Self::Add | Self::Concatenate => Ok(Some(Value::String(format!("{left}{right}")))),
                _ if self.is_comparison() => Ok(None),
                _ => Err(LATER),
            };
        }
        if self == Self::Concatenate {
            return self.fold(&left.convert(String)?, &right.convert(String)?);
        }
        let types = (left.type_(), right.type_());
        let known = |type_| matches!(type_, Integer | Long | Double | Boolean | String);
        if !known(types.0) || !known(types.1) {
            return Err(LATER);
        }
        let rule = self.rule(types.0, types.1);
        let sides = (left.convert(rule.constant)?, right.convert(rule.constant)?);
        let (Some(a), Some(b)) = (sides.0.number(), sides.1.number()) else {
            return Err(LATER);
        };
        let number = match self {
            Self::Add => a + b,
            Self::Subtract => a - b,
            Self::Multiply => a * b,
            Self::Divide if b != 0.0 => a / b,
            Self::Power => {
                let result = a.powf(b);
                // Others could have another last digit.
                if b.fract() != 0.0 || result.fract() != 0.0 || result.abs() > 9e15 {
                    return Err(LATER);
                }
                result
            }
            _ if self.is_comparison() => {
                return Ok(Some(Value::Compared(match self {
                    Self::Less => a < b,
                    Self::LessOrEqual => a <= b,
                    Self::Equal => a == b,
                    Self::GreaterOrEqual => a >= b,
                    Self::Greater => a > b,
                    _ => a != b,
                })))
            }
            _ => {
                let (a, b) = (a as i64, b as i64);
                (match self {
                    Self::DivideWhole if b != 0 => a / b,
                    Self::Modulo if b != 0 => a % b,
                    Self::And => a & b,
                    Self::Or => a | b,
                    Self::Xor => a ^ b,
                    Self::Eqv => !(a ^ b),
                    Self::Imp => !a | b,
                    _ => return Err("a division by zero"),
                }) as f64
            }
        };
        if !number.is_finite() {
            return Err("the result is too large");
        }
        let compared = |value: &Value| matches!(value, Value::Compared(_));
        match Value::Double(number).convert(rule.result)? {
            Value::Boolean(value) if compared(left) || compared(right) => {
                Ok(Some(Value::Compared(value)))
            }
            value => Ok(Some(value)),
        }
    }
}

/// The type in which two values are compared.
fn comparison(left: Type, right: Type) -> Type {
    let has = |type_| left == type_ || right == type_;
    if left == right {
        left
    } else if has(Currency) {
        Currency
    } else if has(Double) || has(Long) && has(Single) {
        Double
    } else if has(Single) {
        Single
    } else if has(String) {
        match has(Boolean) {
            true => Boolean,
            false => Double,
        }
    } else if has(Long) {
        Long
    } else if has(Integer) {
        Integer
    } else {
        Byte
    }
}
