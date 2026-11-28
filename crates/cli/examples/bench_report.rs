//! Example: the `syntact bench` budget report over two JSON fixtures.
//!
//! `syntact bench` (roadmap §9.1 row 4, §10.1 budgets, §10.2 artifacts)
//! measures per-document full-parse and events→green tree-build medians
//! and judges them against the §10.1 budget rows — release-gated, with
//! `--save-baseline` / `--baseline` report artifacts. This example
//! drives the library seam ([`cli::bench`]) directly over small
//! fixtures and prints the human report plus its JSON artifact.
//!
//! Run: `cargo run -p cli --example bench_report`

use cli::bench::{self, Doc};

fn main() {
    let docs = [
        Doc {
            name: "object.json".to_string(),
            source: r#"{"name": "syntact", "n": 42}"#.to_string(),
        },
        Doc {
            name: "array.json".to_string(),
            source: "  [ 1 , 2 ]  ".to_string(),
        },
    ];
    let entry = *pack_registry::PackRegistry::reference()
        .get("json")
        .expect("json pack is registered");

    // Measure (median of a few timed runs — the binary default is 20).
    let measured = bench::measure(&entry, &docs, 5);
    // Budgets are judged only in release builds; this example keeps the
    // rows informational either way.
    let report = bench::evaluate(&measured, &bench::plan_budgets(), measured.gated);

    print!("{}", bench::render_text(&report));
    println!("--- machine-readable artifact (§10.2) ---");
    print!("{}", bench::render_json(&report));
}
