//! Functions of numbers that Notes calculates while it compiles. The results are
//! rounded correctly, as in the library that it uses, and are the same on each
//! system. Those that are almost in the middle between two numbers are refused.

use std::f64::consts::{self, FRAC_PI_2, FRAC_PI_4, PI};
use std::ops::{Add, Div, Mul, Neg, Sub};

/// The sum of two numbers, of which the second one is too small for the first.
#[derive(Debug, Clone, Copy)]
struct Wide(f64, f64);

const LN_2: Wide = Wide(consts::LN_2, 2.319_046_813_846_299_6e-17);

/// The part of the distance to the next number that the library was seen to be
/// wrong by, and more.
const DOUBT: f64 = 0.05;

/// The exponents for which the logarithm above is exact enough.
const MAX_EXPONENT: f64 = 690.0;

fn sum(a: f64, b: f64) -> Wide {
    let sum = a + b;
    let part = sum - a;
    Wide(sum, (a - (sum - part)) + (b - part))
}

fn product(a: f64, b: f64) -> Wide {
    let split = |value: f64| {
        let high = 134_217_729.0 * value;
        let high = high - (high - value);
        (high, value - high)
    };
    let product = a * b;
    let ((a, a_rest), (b, b_rest)) = (split(a), split(b));
    let rest = ((a * b - product) + a * b_rest + a_rest * b) + a_rest * b_rest;
    Wide(product, rest)
}

impl From<f64> for Wide {
    fn from(value: f64) -> Self {
        Wide(value, 0.0)
    }
}

impl Add for Wide {
    type Output = Wide;

    fn add(self, other: Wide) -> Wide {
        let high = sum(self.0, other.0);
        let low = sum(self.1, other.1);
        let high = sum(high.0, high.1 + low.0);
        sum(high.0, high.1 + low.1)
    }
}

impl Neg for Wide {
    type Output = Wide;

    fn neg(self) -> Wide {
        Wide(-self.0, -self.1)
    }
}

impl Sub for Wide {
    type Output = Wide;

    fn sub(self, other: Wide) -> Wide {
        self + -other
    }
}

impl Mul for Wide {
    type Output = Wide;

    fn mul(self, other: Wide) -> Wide {
        let high = product(self.0, other.0);
        sum(high.0, high.1 + (self.0 * other.1 + self.1 * other.0))
    }
}

impl Div for Wide {
    type Output = Wide;

    fn div(self, other: Wide) -> Wide {
        let first = self.0 / other.0;
        let rest = self - other * first.into();
        let second = rest.0 / other.0;
        let rest = rest - other * second.into();
        sum(first, second) + Wide(rest.0 / other.0, 0.0)
    }
}

impl Wide {
    /// The number next to it, unless another one is almost as near.
    fn rounded(self) -> Option<f64> {
        let Wide(value, rest) = sum(self.0, self.1);
        if rest == 0.0 {
            return Some(value);
        }
        if !value.is_normal() {
            return None;
        }
        let bits = value.to_bits();
        let away = (rest > 0.0) == (value > 0.0);
        let next = f64::from_bits(if away { bits + 1 } else { bits - 1 });
        let part = rest / (next - value);
        (next.is_finite() && part < 0.5 - DOUBT).then_some(value)
    }

    fn exp(self) -> Wide {
        let count = (self.0 / LN_2.0).round();
        let rest = self - LN_2 * count.into();
        let (mut term, mut all) = (Wide::from(1.0), Wide::from(1.0));
        for index in 1..28 {
            term = term * rest / Wide::from(f64::from(index));
            all = all + term;
        }
        let scale = 2f64.powi(count as i32);
        Wide(all.0 * scale, all.1 * scale)
    }
}

fn logarithm(value: f64) -> Wide {
    let near = value.ln();
    let rest = Wide::from(value) * Wide::from(-near).exp() - Wide::from(1.0);
    Wide::from(near) + rest
}

/// What was seen for a few values. The library is not exact enough for others.
pub fn known(function: &str, value: f64) -> Option<f64> {
    if value == 0.0 && value.is_sign_negative() {
        return None;
    }
    let (is_zero, is_one) = (value == 0.0, value.abs() == 1.0);
    match function {
        "SIN" | "TAN" | "ATN" | "ASIN" if is_zero => Some(0.0),
        "COS" | "EXP" if is_zero => Some(1.0),
        "EXP" if value == 1.0 => Some(consts::E),
        "ATN" if is_one => Some(FRAC_PI_4.copysign(value)),
        "ASIN" if is_one => Some(FRAC_PI_2.copysign(value)),
        "ACOS" if is_zero => Some(FRAC_PI_2),
        "ACOS" if is_one => Some(if value > 0.0 { 0.0 } else { PI }),
        _ => None,
    }
}

pub fn ln(value: f64) -> Option<f64> {
    if value == 10.0 {
        return Some(consts::LN_10);
    }
    (value.is_normal() && value > 0.0).then(|| logarithm(value).rounded())?
}

/// Rounds to some decimals. What is almost in the middle counts as that.
pub fn round(value: f64, decimals: i32) -> Option<f64> {
    if !(-9..=9).contains(&decimals) {
        return None;
    }
    let scale = 10f64.powi(decimals.abs());
    let scaled = match decimals < 0 {
        true => value / scale,
        false => value * scale,
    };
    if scaled.abs() > 1e14 {
        return None;
    }
    let floor = scaled.floor();
    let rest = (scaled - floor - 0.5) / scaled.abs().max(1.0);
    let rounded = match rest.abs() {
        rest if rest < 1e-15 => floor + floor.rem_euclid(2.0),
        rest if rest < 1e-11 => return None,
        _ => floor + f64::from(u8::from(rest > 0.0)),
    };
    let rounded = match decimals < 0 {
        true => rounded * scale,
        false => rounded / scale,
    };
    Some(rounded.copysign(value))
}

pub fn power(value: f64, exponent: f64) -> Option<f64> {
    if !value.is_normal() || value < 0.0 {
        return None;
    }
    let exponent = logarithm(value) * exponent.into();
    (exponent.0.abs() <= MAX_EXPONENT).then(|| exponent.exp().rounded())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calculates_numbers_exactly() {
        assert_eq!(ln(2.0), Some(consts::LN_2));
        assert_eq!(ln(1.0), Some(0.0));
        assert_eq!(ln(-1.0), None);
        assert_eq!(power(2.0, 0.5), Some(consts::SQRT_2));
        assert_eq!(power(2.0, -1.0), Some(0.5));
        assert_eq!(power(1e300, 2.0), None);
        for value in [0.1, 3.0, 7.25, 12345.678] {
            let square = power(value, 2.0);
            assert!(square.is_none() || square == Some(value * value), "{value}");
        }
    }

    #[test]
    fn rounds_to_decimals() {
        for (value, decimals, expected) in [
            (2.5, 0, 2.0),
            (3.5, 0, 4.0),
            (-2.5, 0, -2.0),
            (2.345, 2, 2.34),
            (1250.0, -2, 1200.0),
            (1.26, 1, 1.3),
        ] {
            assert_eq!(round(value, decimals), Some(expected), "{value}");
        }
        assert_eq!(round(1.5, 20), None);
        assert_eq!(round(1e15, 1), None);
    }

    #[test]
    fn knows_only_a_few_results() {
        assert_eq!(known("SIN", 0.0), Some(0.0));
        assert_eq!(known("ATN", -1.0), Some(-FRAC_PI_4));
        assert_eq!(known("SIN", 1.0), None);
        assert_eq!(known("SIN", -0.0), None);
    }
}
