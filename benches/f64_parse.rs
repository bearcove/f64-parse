//! Benchmark f64 parsing approaches.
//!
//! Compares:
//! - std str::parse::<f64>()
//! - fast-float2 (Eisel-Lemire)
//! - f64_parse (unrounded scaling, Cox 2026)
//!
//! Uses float strings extracted from canada.json (GeoJSON coordinates).

use divan::{Bencher, black_box};
use std::sync::LazyLock;

fn main() {
    divan::main();
}

// =============================================================================
// Test data: extract float strings from canada.json
// =============================================================================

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

// =============================================================================
// Benchmarks: parse all floats from canada.json
// =============================================================================

#[divan::bench_group]
mod canada_floats {
    use super::*;

    #[divan::bench]
    fn std_parse(bencher: Bencher) {
        let floats = &*CANADA_FLOATS;
        bencher.bench(|| {
            let mut sum = 0.0f64;
            for s in floats {
                sum += black_box(s.parse::<f64>().unwrap());
            }
            black_box(sum)
        });
    }

    #[divan::bench]
    fn fast_float2(bencher: Bencher) {
        let floats = &*CANADA_FLOATS;
        bencher.bench(|| {
            let mut sum = 0.0f64;
            for s in floats {
                sum += black_box(fast_float2::parse::<f64, _>(s.as_bytes()).unwrap());
            }
            black_box(sum)
        });
    }

    #[divan::bench]
    fn uscale(bencher: Bencher) {
        let floats = &*CANADA_FLOATS;
        bencher.bench(|| {
            let mut sum = 0.0f64;
            for s in floats {
                sum += black_box(f64_parse::parse_bytes(s.as_bytes()).unwrap());
            }
            black_box(sum)
        });
    }
}

// =============================================================================
// Benchmarks: single representative float
// =============================================================================

#[divan::bench_group(sample_size = 65536)]
mod single_float {
    use super::*;

    const SAMPLE: &str = "-65.613616999999977";

    #[divan::bench]
    fn std_parse(bencher: Bencher) {
        bencher.bench(|| black_box(black_box(SAMPLE).parse::<f64>().unwrap()));
    }

    #[divan::bench]
    fn fast_float2(bencher: Bencher) {
        bencher.bench(|| {
            black_box(fast_float2::parse::<f64, _>(black_box(SAMPLE.as_bytes())).unwrap())
        });
    }

    #[divan::bench]
    fn uscale(bencher: Bencher) {
        bencher.bench(|| {
            black_box(f64_parse::parse_bytes(black_box(SAMPLE.as_bytes())).unwrap())
        });
    }
}
