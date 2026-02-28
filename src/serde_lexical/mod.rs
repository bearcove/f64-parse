// The code in this module is derived from the `lexical` crate by @Alexhuszagh
// which the author condensed into this minimal subset for use in serde_json.
// For the serde_json use case we care more about reliably round tripping all
// possible floating point values than about parsing any arbitrarily long string
// of digits with perfect accuracy, as the latter would take a high cost in
// compile time and performance.
//
// Dual licensed as MIT and Apache 2.0 just like the rest of serde_json, but
// copyright Alexander Huszagh.
//
// Vendored from serde_json 1.0.149 for benchmarking purposes.

//! Fast, minimal float-parsing algorithm.

// MODULES
pub mod algorithm;
mod bhcomp;
mod bignum;
mod cached;
mod cached_float80;
mod digit;
mod errors;
pub mod exponent;
pub mod float;
mod large_powers;
pub mod math;
pub mod num;
pub mod parse;
pub mod rounding;
mod shift;
mod small_powers;

// Only 64-bit targets (this is a benchmark-only module)
mod large_powers64;

// API
pub use self::parse::{parse_bytes, parse_concise_float, parse_truncated_float};
