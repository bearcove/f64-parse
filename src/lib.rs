// Unrounded scaling: decimal-to-float conversion without bignum fallback.
//
// Based on Russ Cox, "Floating-Point Printing and Parsing Can Be Simple And Fast",
// https://research.swtch.com/fp, January 2026.
//
// Reference implementation: https://github.com/rsc/fpfmt (Go, BSD-3-Clause)

mod pow10tab;

use pow10tab::{POW10_MAX, POW10_MIN, POW10_TAB};

/// Unrounded value: `⟨x⟩ = ⌊4x⌋ | (4x ≠ ⌊4x⌋)`
///
/// Bottom 2 bits encode quarter-integer part, bit 0 is sticky (non-zero fractional).
#[derive(Clone, Copy)]
struct Unrounded(u64);

impl Unrounded {
    /// Round to nearest, half-to-even (IEEE 754 default).
    #[inline(always)]
    fn round(self) -> u64 {
        // Add 1 (half) + odd bit for round-to-even, then shift right 2
        (self.0 + 1 + ((self.0 >> 2) & 1)) >> 2
    }

    /// Minimum unrounded that rounds to x.
    #[inline(always)]
    fn unmin(x: u64) -> Self {
        Unrounded(x.wrapping_shl(2).wrapping_sub(2))
    }
}

/// Precomputed scaling constants for a given (e, p) pair.
struct Scaler {
    pm_hi: u64,
    pm_lo: u64,
    s: u32, // shift count
}

/// 64×64→128 multiply, returning (hi, lo).
#[inline(always)]
fn mul128(a: u64, b: u64) -> (u64, u64) {
    let wide = (a as u128) * (b as u128);
    ((wide >> 64) as u64, wide as u64)
}

/// `log₂(10^p)` via fixed-point approximation: `⌊p * log₂(10)⌋`.
#[inline(always)]
fn log2_pow10(p: i32) -> i32 {
    // log₂ 10 ≈ 3.32192809489 ≈ 108853 / 2^15
    ((p as i64 * 108853) >> 15) as i32
}

/// Build scaling constants from exponent e and power-of-10 p.
#[inline(always)]
fn prescale(e: i32, p: i32, lp: i32) -> Scaler {
    let idx = (p - POW10_MIN) as usize;
    let (hi, lo) = POW10_TAB[idx];
    Scaler {
        pm_hi: hi,
        pm_lo: lo,
        s: (-(e + lp + 3)) as u32,
    }
}

/// Compute `⟨x * 2^e * 10^p⟩` (unrounded scaling).
///
/// x must be left-justified (high bit set).
#[inline(always)]
fn uscale(x: u64, c: &Scaler) -> Unrounded {
    let (hi, mid) = mul128(x, c.pm_hi);
    let mut sticky: u64 = 1;
    let mut hi = hi;

    // Carry-bit optimization: only compute low product if needed
    let mask = (1u64 << (c.s & 63)).wrapping_sub(1);
    if hi & mask == 0 {
        let (mid2, _) = mul128(x, c.pm_lo);
        sticky = if mid.wrapping_sub(mid2) > 1 { 1 } else { 0 };
        if mid < mid2 {
            hi -= 1;
        }
    }

    Unrounded((hi >> c.s) | sticky)
}

/// Pack mantissa m and exponent e into IEEE 754 f64 bits.
///
/// m is a 53-bit mantissa, e is the binary exponent such that value = m * 2^e.
#[inline(always)]
fn pack64(m: u64, e: i32) -> f64 {
    if m & (1 << 52) == 0 {
        // Subnormal: exponent field is 0, mantissa encodes the value directly
        f64::from_bits(m)
    } else {
        // Normal: strip implicit bit, encode biased exponent in bits 52..62
        f64::from_bits((m & !(1u64 << 52)) | ((1075 + e) as u64) << 52)
    }
}

/// Convert `d * 10^p` to the nearest f64 (round-to-nearest-even).
///
/// d must have at most 19 decimal digits. p is the power-of-10 exponent.
/// Returns the correctly-rounded IEEE 754 double.
#[inline(always)]
pub fn parse(d: u64, p: i32) -> f64 {
    if d == 0 {
        return 0.0;
    }

    let b = 64 - d.leading_zeros() as i32; // bit length of d
    let lp = log2_pow10(p);
    let e = (1074i32).min(53 - b - lp);
    let u = uscale(d << (64 - b), &prescale(e - (64 - b), p, lp));

    // Branch-free overflow handling:
    // if u.round() >= 2^53, shift right by 1 and decrement exponent
    let s = if u.0 >= Unrounded::unmin(1u64 << 53).0 {
        1
    } else {
        0
    };
    let u = Unrounded((u.0 >> s) | (u.0 & 1));
    let e = e - s;

    pack64(u.round(), -e)
}

/// Check if all 8 bytes in a u64 are ASCII digits.
#[inline(always)]
fn is_8digits(v: u64) -> bool {
    let a = v.wrapping_add(0x4646_4646_4646_4646);
    let b = v.wrapping_sub(0x3030_3030_3030_3030);
    (a | b) & 0x8080_8080_8080_8080 == 0
}

/// Parse 8 ASCII digit bytes (packed as little-endian u64) into a decimal value.
#[inline(always)]
fn parse_8digits(mut v: u64) -> u64 {
    const MASK: u64 = 0x0000_00FF_0000_00FF;
    const MUL1: u64 = 0x000F_4240_0000_0064;
    const MUL2: u64 = 0x0000_2710_0000_0001;
    v -= 0x3030_3030_3030_3030;
    v = (v * 10) + (v >> 8);
    let v1 = (v & MASK).wrapping_mul(MUL1);
    let v2 = ((v >> 16) & MASK).wrapping_mul(MUL2);
    ((v1.wrapping_add(v2) >> 32) as u32) as u64
}

/// Try to read a u64 from `s[i..]` if there are at least 8 bytes remaining.
#[inline(always)]
fn try_read_u64(s: &[u8], i: usize) -> Option<u64> {
    if i + 8 <= s.len() {
        let mut buf = [0u8; 8];
        buf.copy_from_slice(&s[i..i + 8]);
        Some(u64::from_le_bytes(buf))
    } else {
        None
    }
}

/// Parse a decimal byte string into f64.
///
/// Accepts: optional leading '-', digits, optional '.', optional 'e'/'E' exponent.
/// Returns `None` on malformed input or inputs with >19 significant digits.
pub fn parse_bytes(s: &[u8]) -> Option<f64> {
    let mut i = 0;
    let len = s.len();

    // Optional sign
    let negative = if i < len && s[i] == b'-' {
        i += 1;
        true
    } else {
        false
    };

    const MAX_DIGITS: usize = 19;
    let mut d: u64 = 0;
    let mut nd: usize = 0;
    let mut frac: i32 = 0;
    let start = i;

    // SWAR: parse 8 digits at a time from integer part
    while let Some(v) = try_read_u64(s, i) {
        if !is_8digits(v) {
            break;
        }
        d = d.wrapping_mul(1_0000_0000).wrapping_add(parse_8digits(v));
        i += 8;
        nd += 8;
    }

    // Remaining integer digits one at a time
    while i < len && s[i].is_ascii_digit() {
        d = d * 10 + (s[i] - b'0') as u64;
        nd += 1;
        i += 1;
    }

    if i < len && s[i] == b'.' {
        i += 1;

        // SWAR: parse 8 digits at a time from fractional part
        while let Some(v) = try_read_u64(s, i) {
            if !is_8digits(v) {
                break;
            }
            d = d.wrapping_mul(1_0000_0000).wrapping_add(parse_8digits(v));
            i += 8;
            nd += 8;
            frac += 8;
        }

        // Remaining fractional digits one at a time
        while i < len && s[i].is_ascii_digit() {
            d = d * 10 + (s[i] - b'0') as u64;
            nd += 1;
            frac += 1;
            i += 1;
        }
    }

    if nd == 0 || nd > MAX_DIGITS {
        return None;
    }

    // Read exponent
    let mut p: i32 = 0;
    if i < len && (s[i] == b'e' || s[i] == b'E') {
        i += 1;
        let exp_sign: i32 = if i < len && s[i] == b'-' {
            i += 1;
            -1
        } else if i < len && s[i] == b'+' {
            i += 1;
            1
        } else {
            1
        };

        if i >= len {
            return None;
        }

        let mut exp_val: i32 = 0;
        let exp_start = i;
        while i < len && s[i].is_ascii_digit() {
            exp_val = exp_val * 10 + (s[i] - b'0') as i32;
            i += 1;
        }
        if i == exp_start || i - exp_start > 4 {
            return None;
        }
        p = exp_val * exp_sign;
    }

    if i != len {
        return None;
    }

    if start == i && !negative {
        return None;
    }

    let p = p - frac;

    if d == 0 {
        return Some(if negative { -0.0 } else { 0.0 });
    }

    if p > POW10_MAX + 19 {
        return Some(if negative {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        });
    }
    if p < POW10_MIN - 19 {
        return Some(if negative { -0.0 } else { 0.0 });
    }

    let result = parse(d, p);
    Some(if negative { -result } else { result })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn basic_values() {
        let cases: &[(&[u8], f64)] = &[
            (b"0.0", 0.0),
            (b"1.0", 1.0),
            (b"-1.0", -1.0),
            (b"3.14", 3.14),
            (b"1e10", 1e10),
            (b"1.5e2", 150.0),
            (b"-65.613616999999977", -65.613616999999977),
            (b"2.2250738585072014e-308", 2.2250738585072014e-308), // min normal
            (b"1.7976931348623157e308", f64::MAX),
        ];
        for (input, expected) in cases {
            let got = parse_bytes(input).unwrap();
            assert_eq!(
                got.to_bits(),
                expected.to_bits(),
                "parse_bytes({:?}) = {got:?}, expected {expected:?}",
                std::str::from_utf8(input).unwrap()
            );
        }
    }

    #[test]
    fn matches_std_on_canada_floats() {
        let compressed = include_bytes!("../fixtures/canada.json.br");
        let mut json = Vec::new();
        brotli::BrotliDecompress(&mut std::io::Cursor::new(compressed), &mut json).unwrap();

        let mut mismatches = 0;
        let mut total = 0;
        let mut i = 0;
        while i < json.len() {
            if json[i] == b'-' || json[i].is_ascii_digit() {
                let start = i;
                i += 1;
                while i < json.len() {
                    match json[i] {
                        b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-' => i += 1,
                        _ => break,
                    }
                }
                let s = &json[start..i];
                if s.contains(&b'.') || s.contains(&b'e') || s.contains(&b'E') {
                    total += 1;
                    let std_val: f64 = std::str::from_utf8(s).unwrap().parse().unwrap();
                    let our_val = parse_bytes(s).unwrap();
                    if std_val.to_bits() != our_val.to_bits() {
                        if mismatches < 10 {
                            eprintln!(
                                "MISMATCH: {:?} → std={std_val:?} ours={our_val:?}",
                                std::str::from_utf8(s).unwrap()
                            );
                        }
                        mismatches += 1;
                    }
                }
            } else {
                i += 1;
            }
        }
        eprintln!("{total} floats checked, {mismatches} mismatches");
        assert_eq!(mismatches, 0, "{mismatches}/{total} values differ from std");
    }
}
