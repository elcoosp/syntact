//! Criterion suite for the §7.6 rowan-compatible view: the
//! [`runtime_core::rowan::to_rowan`] conversion from our interned green
//! tree into a rowan `GreenNode` (the `ThinArc` representation the rowan
//! ecosystem consumes). Plan line pinned (docs/architecture-and-roadmap.md
//! §7.6): "a `ThinArc`-based rowan-compatible view is provided for
//! ecosystem compatibility". The suite guards the per-node conversion
//! cost over the pack's standard parse path and asserts the converted
//! tree stays byte-faithful.

use criterion::{Criterion, criterion_group, criterion_main};
use packs_json::parse;
use runtime_core::input::Source;
use runtime_core::rowan::to_rowan;

/// Convert a parsed JSON green tree into the rowan representation and
/// verify byte-faithfulness on every iteration (a conversion that
/// dropped trivia would show up immediately).
fn convert(source: &str) -> usize {
    let tree = parse(source).expect("parses");
    let src = Source::from_str_unchecked(source);
    let green = to_rowan(&tree, &src);
    debug_assert_eq!(green.to_string(), source);
    green.children().count()
}

fn rowan_view(c: &mut Criterion) {
    for (source, name) in [
        (bench::small_document(), "small"),
        (bench::medium_document(), "medium"),
        (bench::steady_state_document(), "steady"),
    ] {
        c.bench_function(&format!("rowan/to_rowan/{name}"), |b| {
            b.iter(|| convert(&source));
        });
    }
}

criterion_group!(benches, rowan_view);
criterion_main!(benches);
