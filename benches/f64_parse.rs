//! Benchmark f64 parsing approaches.
//!
//! Compares:
//! - std str::parse::<f64>()
//! - fast-float2 (Eisel-Lemire)
//! - serde_lexical (serde_json's vendored lexical, Huszagh)
//! - f64_parse (unrounded scaling, Cox 2026)

use divan::{Bencher, black_box};
use std::sync::LazyLock;

fn main() {
    divan::main();
}

fn decompress(compressed: &[u8]) -> Vec<u8> {
    let mut decompressed = Vec::new();
    brotli::BrotliDecompress(&mut std::io::Cursor::new(compressed), &mut decompressed)
        .expect("Failed to decompress fixture");
    decompressed
}

/// Extract all float-like tokens from JSON bytes.
fn extract_float_strings(json: &[u8]) -> Vec<String> {
    let mut results = Vec::new();
    let mut i = 0;
    while i < json.len() {
        let b = json[i];
        if b == b'-' || b.is_ascii_digit() {
            let start = i;
            i += 1;
            while i < json.len() {
                match json[i] {
                    b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-' => i += 1,
                    _ => break,
                }
            }
            let s = std::str::from_utf8(&json[start..i]).unwrap();
            if s.contains('.') || s.contains('e') || s.contains('E') {
                results.push(s.to_string());
            }
        } else {
            i += 1;
        }
    }
    results
}

static CANADA_FLOATS: LazyLock<Vec<String>> = LazyLock::new(|| {
    let compressed = include_bytes!("../fixtures/canada.json.br");
    let json = decompress(compressed);
    extract_float_strings(&json)
});

// Macro to avoid repeating the three-parser pattern for every benchmark group
macro_rules! bench_group {
    ($mod_name:ident, $data:expr $(, sample_size = $n:expr)?) => {
        #[divan::bench_group $(( sample_size = $n ))?]
        mod $mod_name {
            use super::*;

            #[divan::bench]
            fn std_parse(bencher: Bencher) {
                let data = $data;
                bencher.bench(|| {
                    let mut sum = 0.0f64;
                    for s in &data {
                        sum += black_box(s.parse::<f64>().unwrap());
                    }
                    black_box(sum)
                });
            }

            #[divan::bench]
            fn fast_float2(bencher: Bencher) {
                let data = $data;
                bencher.bench(|| {
                    let mut sum = 0.0f64;
                    for s in &data {
                        sum += black_box(fast_float2::parse::<f64, _>(s.as_bytes()).unwrap());
                    }
                    black_box(sum)
                });
            }

            #[divan::bench]
            fn serde_lexical(bencher: Bencher) {
                let data = $data;
                bencher.bench(|| {
                    let mut sum = 0.0f64;
                    for s in &data {
                        sum += black_box(f64_parse::serde_lexical::parse_bytes(s.as_bytes()).unwrap());
                    }
                    black_box(sum)
                });
            }

            #[divan::bench]
            fn uscale(bencher: Bencher) {
                let data = $data;
                bencher.bench(|| {
                    let mut sum = 0.0f64;
                    for s in &data {
                        sum += black_box(f64_parse::parse_bytes(s.as_bytes()).unwrap());
                    }
                    black_box(sum)
                });
            }
        }
    };
}

// ~111K floats from canada.json GeoJSON coordinates (16-17 significant digits each)
bench_group!(canada, CANADA_FLOATS.clone());

// Short numbers: 1-4 significant digits, common in JSON configs
bench_group!(
    short,
    vec![
        "0.0", "1.0", "3.14", "0.5", "100.0", "-1.5", "2.0", "0.01",
        "99.9", "-0.1", "1e3", "5.5", "0.001", "42.0", "7.77", "-3.0",
    ]
    .into_iter()
    .map(String::from)
    .collect::<Vec<_>>(),
    sample_size = 65536
);

// Small integers (exact representation, no dot or exponent)
bench_group!(
    integers,
    (0..1000)
        .map(|i| i.to_string())
        .collect::<Vec<_>>(),
    sample_size = 4096
);

// Numbers with many leading zeros after dot
bench_group!(
    leading_zeros,
    vec![
        "0.000001", "0.0000000001", "0.00000000000000001",
        "0.00000000000000000001", "0.000000000000000000001",
        "-0.000001", "-0.0000000001", "-0.00000000000000001",
        "1.00000000000000001", "100.0000000000000001",
    ]
    .into_iter()
    .map(String::from)
    .collect::<Vec<_>>(),
    sample_size = 65536
);

// Scientific notation with large exponents
bench_group!(
    scientific,
    vec![
        "1e10", "1e100", "1e308", "1e-10", "1e-100", "1e-308",
        "2.2250738585072014e-308", "1.7976931348623157e308",
        "5e-324", "1.23456789e15", "-9.876e-200", "6.022e23",
    ]
    .into_iter()
    .map(String::from)
    .collect::<Vec<_>>(),
    sample_size = 65536
);

// Long digit strings (> 8 digits, exercises SWAR path)
bench_group!(
    long_mantissa,
    vec![
        "123456789.123456789", "-987654321.987654321",
        "1234567890123456.0", "0.1234567890123456",
        "99999999999999999.0", "10000000000000000.0",
        "1.2345678901234568", "-6.5613616999999977e1",
    ]
    .into_iter()
    .map(String::from)
    .collect::<Vec<_>>(),
    sample_size = 65536
);
