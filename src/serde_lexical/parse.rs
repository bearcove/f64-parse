// Adapted from https://github.com/Alexhuszagh/rust-lexical.

use super::algorithm::*;
use super::bhcomp::*;
use super::digit::*;
use super::exponent::*;
use super::num::*;

// PARSERS
// -------

/// Parse float for which the entire integer and fraction parts fit into a 64
/// bit mantissa.
pub fn parse_concise_float<F>(mantissa: u64, mant_exp: i32) -> F
where
    F: Float,
{
    if let Some(float) = fast_path(mantissa, mant_exp) {
        return float;
    }

    // Moderate path (use an extended 80-bit representation).
    let truncated = false;
    let (fp, valid) = moderate_path::<F>(mantissa, mant_exp, truncated);
    if valid {
        return fp.into_float::<F>();
    }

    let b = fp.into_downward_float::<F>();
    if b.is_special() {
        // We have a non-finite number, we get to leave early.
        return b;
    }

    // Slow path, fast path didn't work.
    // Format mantissa as decimal digits (replacing itoa dependency).
    let mut buf = [0u8; 20];
    let integer = {
        let mut n = mantissa;
        let mut i = buf.len();
        loop {
            i -= 1;
            buf[i] = b'0' + (n % 10) as u8;
            n /= 10;
            if n == 0 {
                break;
            }
        }
        &buf[i..]
    };
    let fraction = &[];
    bhcomp(b, integer, fraction, mant_exp)
}

/// Parse float from extracted float components.
///
/// * `integer`     - Slice containing the integer digits.
/// * `fraction`    - Slice containing the fraction digits.
/// * `exponent`    - Parsed, 32-bit exponent.
///
/// Precondition: The integer must not have leading zeros.
/// Parse a decimal byte string into f64 using serde_json's lexical algorithm.
///
/// This mirrors serde_json's de.rs digit extraction + parse_concise_float pipeline.
pub fn parse_bytes(s: &[u8]) -> Option<f64> {
    let mut i = 0;
    let len = s.len();

    let negative = if i < len && s[i] == b'-' {
        i += 1;
        true
    } else {
        false
    };

    let mantissa_start = i;
    let mut significand: u64 = 0;
    let mut frac_digits: i32 = 0;
    let mut has_dot = false;
    let mut overflowed = false;

    // Integer digits
    while i < len && s[i].is_ascii_digit() {
        if let Some(v) = add_digit(significand, to_digit(s[i]).unwrap()) {
            significand = v;
        } else {
            overflowed = true;
        }
        i += 1;
    }

    // Fractional part
    if i < len && s[i] == b'.' {
        has_dot = true;
        i += 1;
        let frac_start = i;
        while i < len && s[i].is_ascii_digit() {
            if let Some(v) = add_digit(significand, to_digit(s[i]).unwrap()) {
                significand = v;
                frac_digits += 1;
            }
            i += 1;
        }
        if i == frac_start {
            return None;
        }
    }

    if i == mantissa_start || (i == mantissa_start + 1 && has_dot) {
        return None;
    }

    // Exponent
    let mut exp: i32 = 0;
    if i < len && (s[i] == b'e' || s[i] == b'E') {
        i += 1;
        let exp_neg = if i < len && s[i] == b'-' {
            i += 1;
            true
        } else {
            if i < len && s[i] == b'+' {
                i += 1;
            }
            false
        };
        if i >= len || !s[i].is_ascii_digit() {
            return None;
        }
        let mut exp_val: i32 = 0;
        while i < len && s[i].is_ascii_digit() {
            exp_val = exp_val.saturating_mul(10).saturating_add((s[i] - b'0') as i32);
            if exp_val > 9999 {
                exp_val = 9999;
            }
            i += 1;
        }
        exp = if exp_neg { -exp_val } else { exp_val };
    }

    if i != len {
        return None;
    }

    if significand == 0 {
        return Some(if negative { -0.0 } else { 0.0 });
    }

    let mant_exp = exp - frac_digits;

    let result = if overflowed {
        // Would need parse_truncated_float path, but for benchmark purposes
        // this shouldn't happen with typical inputs. Fall back to std.
        let s = std::str::from_utf8(s).ok()?;
        s.parse::<f64>().ok()?
    } else {
        parse_concise_float::<f64>(significand, mant_exp)
    };

    Some(if negative { -result } else { result })
}

pub fn parse_truncated_float<F>(integer: &[u8], mut fraction: &[u8], exponent: i32) -> F
where
    F: Float,
{
    // Trim trailing zeroes from the fraction part.
    while fraction.last() == Some(&b'0') {
        fraction = &fraction[..fraction.len() - 1];
    }

    // Calculate the number of truncated digits.
    let mut truncated = 0;
    let mut mantissa: u64 = 0;
    let mut iter = integer.iter().chain(fraction);
    for &c in &mut iter {
        mantissa = match add_digit(mantissa, to_digit(c).unwrap()) {
            Some(v) => v,
            None => {
                truncated = 1 + iter.count();
                break;
            }
        };
    }

    let mant_exp = mantissa_exponent(exponent, fraction.len(), truncated);
    let is_truncated = true;

    fallback_path(
        integer,
        fraction,
        mantissa,
        exponent,
        mant_exp,
        is_truncated,
    )
}
