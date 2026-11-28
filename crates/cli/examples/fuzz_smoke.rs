//! Example: the `syntact fuzz` invariant harness over two JSON seeds.
//!
//! `syntact fuzz` (roadmap §9.1 row 8, §11.1.5 a–d) runs the safety,
//! lexer-determinism, incremental-equivalence, losslessness, and
//! recovery-determinism invariants over mutated seed documents —
//! deterministically (fixed-seed xorshift, std-only). This example
//! drives the library seam ([`cli::fuzz`]) over small fixtures and
//! prints the report.
//!
//! Run: `cargo run -p cli --example fuzz_smoke`

use cli::fuzz::{self, Doc};

fn main() {
    let docs = [
        Doc {
            name: "object.json".to_string(),
            source: r#"{"name": "syntact", "n": 42}"#.to_string(),
        },
        Doc {
            name: "array.json".to_string(),
            source: "  [ 1 , 2 , 3 ]  ".to_string(),
        },
    ];
    let entry = *pack_registry::PackRegistry::reference()
        .get("json")
        .expect("json pack is registered");

    // 64 deterministic mutants over the two seeds.
    let report = fuzz::run(&entry, &docs, 64, 42);
    print!("{}", fuzz::render_text(&report));

    if report.violations.is_empty() {
        println!("--- machine-readable artifact ---");
        print!("{}", fuzz::render_json(&report));
    } else {
        // A violation here is a real pack bug — exit nonzero so CI
        // surfaces it (the binary does the same through cmd_fuzz).
        std::process::exit(1);
    }
}
