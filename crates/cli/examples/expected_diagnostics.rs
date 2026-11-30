//! Example: the §7.5 expected-set diagnostics end to end — every error
//! event carries the expected set ("expected one of `;`, `}`, end of
//! input" — biome's `expected_token_any` format), a severity, and
//! repair provenance.
//!
//! The walk: parse a malformed JSON document through the pack's event
//! stream, resolve each `Event::Error`'s diagnostic index through the
//! pack's structured [`ErrorDetail`] table (severity, repair
//! provenance, expected set), render the enriched message, and print
//! the caret snippet from the runtime diag side table.
//!
//! Run: `cargo run -p cli --example expected_diagnostics`

use runtime_core::diagnostic::{DiagTable, ErrorDetail, render_expected};
use runtime_core::events::Event;
use runtime_core::input::Source;

fn main() {
    let broken = "{\"a\" 1}";
    println!("source: {broken}\n");

    let (events, ranges, errors) = packs_json::reference::parse_events(broken);
    println!("error count: {errors}");

    // One diag-table entry per error event, resolved through the pack's
    // structured §7.5 table. The offending region rides the ERROR token
    // the parser emits right after the error event (or end of source
    // when the failure is at EOF and no token follows).
    let source_len = u32::try_from(broken.len()).unwrap_or(u32::MAX);
    let mut table = DiagTable::default();
    let mut token_idx = 0_usize;
    let mut pending: Vec<(&'static ErrorDetail, u32)> = Vec::new();
    for event in &events {
        match *event {
            Event::Error { diag } => {
                let detail = packs_json::reference::error_detail(diag)
                    .expect("every emitted diag index resolves");
                pending.push((detail, diag));
            }
            Event::Token { .. } => {
                let range = ranges
                    .get(token_idx)
                    .map(|(_, r)| r.clone())
                    .unwrap_or(0..1);
                token_idx += 1;
                for (detail, diag) in pending.drain(..) {
                    let _ = (
                        diag,
                        table.push_with_detail(detail.base, range.clone(), detail),
                    );
                    println!(
                        "diag {}: {} ({:?}, {:?})",
                        diag, detail.message, detail.severity, detail.provenance
                    );
                }
            }
            _ => {}
        }
    }
    for (detail, diag) in pending.drain(..) {
        let _ = (
            diag,
            table.push_with_detail(detail.base, source_len..source_len, detail),
        );
        println!(
            "diag {}: {} ({:?}, {:?})",
            diag, detail.message, detail.severity, detail.provenance
        );
    }

    println!("\nclauses the pack's sites can render:");
    for detail in packs_json::reference::DIAG_DETAILS {
        let clause = render_expected(detail.expected, detail.at_eof);
        if !clause.is_empty() {
            println!("  {clause}");
        }
    }

    println!("\ncaret snippets:");
    let src = Source::from_str_unchecked(broken);
    for idx in 0..table.len() as u32 {
        if let Some(rendered) = table.render(idx, &src) {
            println!("{rendered}");
        }
    }
}
