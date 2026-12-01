//! # cli — the `syntact` command line (issue 020)
//!
//! Subcommands over the real pipeline (everything that exists today, no
//! stubs):
//!
//! - `check <GRAMMAR.gir | DOCUMENT> [--pack <PACK>]` — grammar
//!   validation (KDL → IR) or a document parse check routed through the
//!   shared pack registry: the file extension picks the pack when
//!   `--pack` is absent (stdin defaults to JSON), and unknown
//!   extensions refuse with the registered pack list (issue 046).
//! - `build <GRAMMAR.gir> [-o <DIR>]` — compile the front half of the
//!   pipeline (KDL → IR, lexer compilation, LR(1) shadow automaton) and
//!   print the per-stage stats; with `-o <DIR>`, emit a standalone,
//!   compiling Rust parser crate (the codegen-rust descent backend,
//!   issue 045 / roadmap §6.1 pass 12 / §12.3 P0 "compiling crate" row).
//! - `conflicts <GRAMMAR.gir> [FILES…]` — the determinism report:
//!   per-rule backend classification plus every LL(1) conflict site;
//!   with corpus documents, the §6.2 ambiguity heatmap (per-rule
//!   conflict density over the corpus profile) rides along.
//! - `conformance <FILES…> [--pack <PACK>]` — run documents through a
//!   registered pack (default `json`) and gate byte-faithfulness
//!   (`render(parse(x)) == x`).
//! - `packs` — list the registered packs: name, language id, extensions
//!   (the pack-registry seam, issue 046).
//! - `trace <PACK> <FILE>` — per-region recovery events (offset, kind,
//!   repair ops, resync point) for every registered pack: JSON keeps
//!   the shadow-automaton CPCT+ repair loop, the other nine packs report
//!   their reference-parser recovery regions (issue 029, issue 046).
//! - `lsp` — the `.gir` grammar language server over stdio
//!   (JSON-RPC 2.0, LSP 3.17 subset; issue 041).
//! - `pack-lsp` — the pack language server over stdio: diagnostics,
//!   outline symbols, folding, semantic tokens, highlights, and
//!   selection ranges for the ten shipped pack languages (issue 042).
//! - `pgo <FILES…> [--pack <PACK>] --out <DIR>` — the PGO pipeline
//!   emission (roadmap §6.1 pass 13, ADR-014): a deterministic
//!   instrument → train → merge → use → bench artifact set over the
//!   profile corpus for any registered pack.
//! - `import <GRAMMAR.js> [-o <FILE>]` — the tree-sitter adoption wedge
//!   (roadmap §9.1, ADR-015): convert a `grammar.js` into gir-surface
//!   KDL through the importer (issue 037), gated to load back through
//!   `gir-syntax`, with the mapped/dropped/why conversion report.
//! - `test-all <GRAMMAR.gir> <FILES…>` — the cross-backend differential
//!   oracle (roadmap §7.4 "Cross-backend oracle", §11.1 #4): descent vs
//!   the table-driven LR(1) driver over the corpus; the backends must
//!   agree on every document (`--json` for machine-readable output).
//! - `playground [--host H] [--port P] [--max-request N]` — the local
//!   playground web UI (roadmap §9.1 row 10, §9.3, issue 038): serve
//!   the playground (`GET /` renders the self-contained page) and the
//!   registry-backed parse service (`GET /packs`, `POST /parse`) on a
//!   bound listener until stopped; the CLI consumer of the
//!   playground-server crate.
//!
//! [`run`] is a pure function from arguments to an exit code, so the
//! integration tests drive it directly.

use std::io::Read as _;

use clap::{Parser as ClapParser, Subcommand};
use gir_ir::Grammar;
use pack_registry::PackRegistry;
use runtime_core::input::Source;

pub mod bench;
pub mod fuzz;
pub mod import;
pub mod metrics;
pub mod pgo;
pub mod playground;
pub mod testall;
pub mod trace;

/// The `syntact` command line.
#[derive(Debug, ClapParser)]
pub struct Cli {
    /// The subcommand to run.
    #[command(subcommand)]
    pub command: Command,
}

/// The subcommands.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Validate a grammar (.gir KDL) or a document through the pack its
    /// extension selects (`--pack` overrides; `-` defaults to JSON).
    Check {
        /// The file to check (`-` reads stdin).
        #[arg(value_name = "FILE")]
        file: String,
        /// The pack to check through (default: the file extension's
        /// registered pack; stdin and extensionless input default to
        /// `json`).
        #[arg(short = 'p', long = "pack", value_name = "PACK")]
        pack: Option<String>,
    },
    /// Compile a grammar through the pipeline front half (loader, lexer,
    /// shadow automaton) and report the stats — or, with `-o <DIR>`, emit
    /// a standalone compiling Rust parser crate (the codegen-rust descent
    /// backend, issue 045 / roadmap §6.1 pass 12 / §12.3 P0 "compiling
    /// crate" row).
    Build {
        /// The .gir grammar file.
        #[arg(value_name = "GRAMMAR")]
        grammar: String,
        /// Emit the generated parser crate into this directory (created if
        /// missing). When omitted, the front-half stats are printed instead.
        #[arg(short = 'o', long = "out", value_name = "DIR")]
        out: Option<String>,
    },
    /// Print the determinism report: per-rule backends + conflict sites.
    /// With corpus documents, the §6.2 ambiguity heatmap rides along:
    /// per-rule conflict density over the corpus profile (the table
    /// driver's conflict-state decisions per document).
    Conflicts {
        /// The .gir grammar file.
        #[arg(value_name = "GRAMMAR")]
        grammar: String,
        /// Corpus documents to profile the conflict regions over
        /// (optional; each is scanned into the table machine's feed).
        #[arg(value_name = "FILES", num_args = 0..)]
        files: Vec<String>,
    },
    /// Run documents through a registered pack and gate
    /// byte-faithfulness.
    Conformance {
        /// Documents to check (`-` reads stdin once).
        #[arg(value_name = "FILE", num_args = 1..)]
        files: Vec<String>,
        /// The pack to run (default `json`).
        #[arg(short = 'p', long = "pack", value_name = "PACK")]
        pack: Option<String>,
    },
    /// The §11.3 per-pack conformance snapshot: every registered pack's
    /// embedded corpus through the four conformance gates — the table
    /// `docs/metrics/pack-metrics.md` is gated on.
    Metrics {
        /// Emit machine-readable JSON instead of the markdown table.
        #[arg(long)]
        json: bool,
    },
    /// List the registered packs: name, language id, extensions.
    Packs,
    /// Print per-region recovery events for a document through a pack.
    Trace {
        /// The pack to trace through (any registered pack name; see
        /// `syntact packs`).
        #[arg(value_name = "PACK")]
        pack: String,
        /// The document to trace (`-` reads stdin).
        #[arg(value_name = "FILE")]
        file: String,
        /// Emit machine-readable JSON instead of text.
        #[arg(long)]
        json: bool,
    },
    /// Serve the `.gir` grammar language server over stdio (issue 041).
    Lsp {
        /// Bound one framed inbound message at this many bytes.
        #[arg(long, default_value_t = lsp::transport::DEFAULT_MAX_MESSAGE)]
        max_message: usize,
    },
    /// Serve the pack language server over stdio (issue 042).
    PackLsp {
        /// Bound one framed inbound message at this many bytes.
        #[arg(long, default_value_t = lsp::transport::DEFAULT_MAX_MESSAGE)]
        max_message: usize,
    },
    /// Emit the PGO pipeline for a registered pack: instrument, train,
    /// merge, and profile-use scripts over the profile corpus (roadmap
    /// §6.1 pass 13, ADR-014).
    Pgo {
        /// Profile-corpus documents to train on (the §5.2 `profile/`
        /// idea; stdin (`-`) cannot be baked into the emitted pipeline).
        #[arg(value_name = "FILE", num_args = 1..)]
        files: Vec<String>,
        /// The pack to drive (default `json`).
        #[arg(short = 'p', long = "pack", value_name = "PACK")]
        pack: Option<String>,
        /// Directory for the emitted artifacts (created if missing).
        #[arg(short = 'o', long = "out", value_name = "DIR")]
        out: Option<String>,
        /// Emit machine-readable JSON instead of text.
        #[arg(long)]
        json: bool,
    },
    /// Import a tree-sitter `grammar.js` into the gir surface (roadmap
    /// §9.1, ADR-015): the converted KDL goes to stdout or `-o <FILE>`,
    /// with the conversion report (mapped/dropped/why).
    Import {
        /// The tree-sitter grammar.js file (`-` reads stdin).
        #[arg(value_name = "GRAMMAR_JS")]
        file: String,
        /// Write the converted KDL grammar here instead of stdout.
        #[arg(short = 'o', long = "out", value_name = "FILE")]
        out: Option<String>,
        /// Print the conversion report as JSON instead of the grammar.
        #[arg(long)]
        json: bool,
    },
    /// Measure pack parse performance over documents and report the
    /// §10.1 budget rows — the §9.1 "budget report" artifact, with
    /// `--save-baseline`/`--baseline` report artifacts (roadmap §10.2).
    /// Budgets are judged only in release builds; a `.gir` grammar is a
    /// named refusal (budgets are per-pack numbers).
    Bench {
        /// Documents to measure (`-` reads stdin once).
        #[arg(value_name = "FILE", num_args = 1..)]
        files: Vec<String>,
        /// The pack to drive (default: the first file's extension's
        /// registered pack; stdin defaults to `json`).
        #[arg(short = 'p', long = "pack", value_name = "PACK")]
        pack: Option<String>,
        /// Median over this many timed parse runs per document.
        #[arg(long, default_value_t = 20)]
        iters: u32,
        /// Write the §10.2 report artifact into this directory.
        #[arg(long, value_name = "DIR")]
        save_baseline: Option<String>,
        /// Compare against a saved baseline report (path to
        /// `bench-report.json`).
        #[arg(long, value_name = "FILE")]
        baseline: Option<String>,
        /// Emit machine-readable JSON instead of text.
        #[arg(long)]
        json: bool,
    },
    /// Fuzz the §11.1.5 invariants (safety, lexer determinism,
    /// incremental equivalence, losslessness, recovery determinism)
    /// over mutated seed documents through a registered pack — the §9.1
    /// `fuzz` command, deterministic (fixed-seed), std-only.
    Fuzz {
        /// Seed documents to mutate (`-` reads stdin once).
        #[arg(value_name = "FILE", num_args = 1..)]
        files: Vec<String>,
        /// The pack to drive (default: the first file's extension's
        /// registered pack; stdin defaults to `json`).
        #[arg(short = 'p', long = "pack", value_name = "PACK")]
        pack: Option<String>,
        /// Mutants to generate (one per case).
        #[arg(long, default_value_t = 128)]
        cases: u32,
        /// The xorshift seed (same seed → same mutants → same report).
        #[arg(long, default_value_t = 42)]
        seed: u64,
        /// Emit machine-readable JSON instead of text.
        #[arg(long)]
        json: bool,
    },
    /// Differential-test the descent engine against the table-driven
    /// LR(1) backend over a corpus through one grammar (roadmap §7.4
    /// "Cross-backend oracle", §11.1 #4): the backends must agree on
    /// every document.
    TestAll {
        /// The .gir grammar file.
        #[arg(value_name = "GRAMMAR")]
        grammar: String,
        /// Corpus documents to differential-test (`-` reads stdin once).
        #[arg(value_name = "FILE", num_args = 1..)]
        files: Vec<String>,
        /// Emit machine-readable JSON instead of text.
        #[arg(long)]
        json: bool,
    },
    /// Serve the local playground (roadmap §9.1 row 10, §9.3, issue
    /// 038): bind `--host`:`--port`, print the ready banner, and serve
    /// `GET /` (the page), `GET /packs`, and `POST /parse` through the
    /// shared pack registry until stopped — the CLI consumer of the
    /// playground-server crate.
    Playground {
        /// Bind address (loopback — a local web UI, not a daemon).
        #[arg(long, default_value_t = playground::DEFAULT_HOST.to_owned())]
        host: String,
        /// Bind port (`0` picks a free port; the banner reports it).
        #[arg(long, default_value_t = playground::DEFAULT_PORT)]
        port: u16,
        /// Maximum accepted request `Content-Length` (413 beyond).
        #[arg(long, default_value_t = playground::DEFAULT_MAX_REQUEST)]
        max_request: usize,
        /// Print the ready banner as JSON instead of text.
        #[arg(long)]
        json: bool,
    },
}

/// Exit codes: 0 ok, 1 negative verdict, 2 usage/IO error.
pub const OK: i32 = 0;
/// Negative verdict (check failed, conflicts exist, conformance
/// failures).
pub const FAIL: i32 = 1;
/// Usage or IO error (bad arguments, unreadable file).
pub const USAGE: i32 = 2;

/// Run the CLI; returns the process exit code.
///
/// # Errors
/// Argument-parse failures come back as `Err` (the binary formats them
/// through clap's help machinery).
pub fn run<I, T>(args: I) -> Result<i32, String>
where
    I: IntoIterator<Item = T>,
    T: Into<std::ffi::OsString> + Clone,
{
    let cli = Cli::try_parse_from(
        std::iter::once(std::ffi::OsString::from("syntact"))
            .chain(args.into_iter().map(Into::into)),
    )
    .map_err(|error| error.to_string())?;
    Ok(match cli.command {
        Command::Check { file, pack } => cmd_check(&file, pack.as_deref()),
        Command::Build { grammar, out } => cmd_build(&grammar, out.as_deref()),
        Command::Conflicts { grammar, files } => cmd_conflicts(&grammar, &files),
        Command::Conformance { files, pack } => cmd_conformance(&files, pack.as_deref()),
        Command::Metrics { json } => cmd_metrics(json),
        Command::Packs => cmd_packs(),
        Command::Trace { pack, file, json } => cmd_trace(&pack, &file, json),
        Command::Lsp { max_message } => cmd_lsp(max_message),
        Command::PackLsp { max_message } => cmd_pack_lsp(max_message),
        Command::Pgo {
            files,
            pack,
            out,
            json,
        } => cmd_pgo(&files, pack.as_deref(), out.as_deref(), json),
        Command::Import { file, out, json } => cmd_import(&file, out.as_deref(), json),
        Command::Bench {
            files,
            pack,
            iters,
            save_baseline,
            baseline,
            json,
        } => cmd_bench(
            &files,
            pack.as_deref(),
            iters,
            save_baseline.as_deref(),
            baseline.as_deref(),
            json,
        ),
        Command::Fuzz {
            files,
            pack,
            cases,
            seed,
            json,
        } => cmd_fuzz(&files, pack.as_deref(), cases, seed, json),
        Command::TestAll {
            grammar,
            files,
            json,
        } => cmd_testall(&grammar, &files, json),
        Command::Playground {
            host,
            port,
            max_request,
            json,
        } => playground::run(&host, port, max_request, json),
    })
}

/// The shared reference registry for command dispatch.
fn registry() -> PackRegistry {
    PackRegistry::reference()
}

/// Serve the grammar language server over stdin/stdout.
fn cmd_lsp(max_message: usize) -> i32 {
    use std::io::BufReader;
    let mut stdin = std::io::stdin().lock();
    let mut stdout = std::io::stdout().lock();
    lsp::transport::serve(&mut BufReader::new(&mut stdin), &mut stdout, max_message)
}

/// Serve the pack language server over stdin/stdout.
fn cmd_pack_lsp(max_message: usize) -> i32 {
    use std::io::BufReader;
    let mut stdin = std::io::stdin().lock();
    let mut stdout = std::io::stdout().lock();
    lsp::pack::server::serve(&mut BufReader::new(&mut stdin), &mut stdout, max_message)
}

/// Emit the PGO pipeline for a pack over its profile corpus (roadmap
/// §6.1 pass 13, ADR-014): plan (registry-routed, named refusals), then
/// write `manifest.kdl` + `pgo.sh` into the out dir.
fn cmd_pgo(files: &[String], pack: Option<&str>, out: Option<&str>, json: bool) -> i32 {
    if files.is_empty() {
        eprintln!("pgo: no corpus documents given");
        return USAGE;
    }
    let Some(out_dir) = out else {
        eprintln!("pgo: --out <DIR> is required (the artifacts have to land somewhere)");
        return USAGE;
    };
    // Stdin has no path to bake into the emitted train phase, and every
    // corpus file must exist now: the plan hardcodes the paths.
    if files.iter().any(|file| file.as_str() == "-") {
        eprintln!(
            "pgo: corpus `-` (stdin) cannot be baked into the emitted pipeline; pass file paths"
        );
        return USAGE;
    }
    for file in files {
        if std::fs::metadata(file).is_err() {
            eprintln!("{file}: unreadable");
            return USAGE;
        }
    }
    let plan = match pgo::plan(pack.unwrap_or("json"), files, out_dir) {
        Ok(plan) => plan,
        Err(error) => {
            eprintln!("{error}");
            return USAGE;
        }
    };
    match pgo::emit(&plan) {
        Ok(artifacts) => {
            if json {
                print!("{}", pgo::render_json(&plan));
            } else {
                println!(
                    "emitted the pgo pipeline for `{}` → {} ({})",
                    plan.pack,
                    plan.out_dir,
                    artifacts.files.join(", ")
                );
                println!("phases: {}", plan.phases.join(" → "));
                println!(
                    "train on {} corpus document(s); next: sh {}/pgo.sh instrument",
                    plan.corpus.len(),
                    plan.out_dir
                );
            }
            OK
        }
        Err(error) => {
            eprintln!("{}: {error}", plan.out_dir);
            USAGE
        }
    }
}

/// Differential-test the descent engine against the table-driven LR(1)
/// backend over a corpus (roadmap §7.4): the seam plans and runs, the
/// command reads the grammar and the corpus documents and renders the
/// verdict — OK when every document agrees on an independent second
/// run and every §5.2 `corpus/` case's tolerated-error budget holds.
///
/// The documents come from the command line's FILE arguments when they
/// are given; otherwise a §5.2 package's declared `corpus/` files
/// supply them (*"corpus/ — conformance cases (+ expectations)"*),
/// each case's `tolerated N` line riding along as its budget (issue
/// 017's corpus format). A grammar without a declared corpus and no
/// FILE arguments stays the *"no corpus documents given"* usage
/// refusal.
fn cmd_testall(grammar_path: &str, files: &[String], json: bool) -> i32 {
    // The grammar input is the same seam every grammar-consuming
    // command shares (`check`/`build`/`conflicts`): a directory is a
    // §5.2 package, a file the single document. The oracle itself runs
    // on surface text, so the package's canonical merged document is
    // what feeds it.
    let loaded = match load_grammar_input(grammar_path) {
        Ok(loaded) => loaded,
        Err(GrammarInputError::Usage(error)) => {
            eprintln!("{error}");
            return USAGE;
        }
        Err(GrammarInputError::Verdict(error)) => {
            eprintln!("{error}");
            return FAIL;
        }
    };
    let mut corpus = Vec::new();
    if files.is_empty() {
        // §5.2's declared corpus: the package's `corpus/` files parse
        // through the harness's corpus format (issue 017) — the case
        // rows carry their `tolerated` budget as the expectation. A
        // format refusal is content-shaped (the file was readable),
        // so it names the file and stays exit 1.
        for file in &loaded.corpus {
            let cases = match harness::corpus::Corpus::parse(&file.text) {
                Ok(parsed) => parsed,
                Err(error) => {
                    eprintln!("corpus/{}: {error}", file.name);
                    return FAIL;
                }
            };
            for case in cases.cases() {
                corpus.push(testall::CorpusDoc {
                    name: format!("corpus/{}#{}", file.name, case.name),
                    source: case.source.clone(),
                    tolerated: Some(case.tolerated),
                });
            }
        }
        if corpus.is_empty() {
            eprintln!("test-all: no corpus documents given");
            return USAGE;
        }
    } else {
        for file in files {
            match read_input(file) {
                Ok(source) => corpus.push(testall::CorpusDoc {
                    name: if file == "-" {
                        "stdin".to_owned()
                    } else {
                        file.clone()
                    },
                    source,
                    tolerated: None,
                }),
                Err(error) => {
                    eprintln!("{error}");
                    return USAGE;
                }
            }
        }
    }
    match testall::run(&loaded.text, &corpus) {
        Ok(report) => {
            if json {
                print!("{}", testall::render_json(&report));
            } else {
                println!(
                    "test-all: grammar `{}` — descent vs table (LR(1)) over {} document(s)",
                    report.grammar,
                    report.documents.len()
                );
                for document in &report.documents {
                    let over_budget = document
                        .tolerated
                        .is_some_and(|budget| document.descent_errors > budget);
                    let verdict = if document.agree && !over_budget {
                        "ok  "
                    } else {
                        "FAIL"
                    };
                    print!(
                        "{verdict} {:<24} {:>5} B {:>4} tokens  ",
                        document.name, document.bytes, document.tokens
                    );
                    if document.descent_valid && document.lr_accepted {
                        println!("both accept");
                    } else if !document.descent_valid && !document.lr_accepted {
                        print!(
                            "both reject (descent {} error(s); table: ",
                            document.descent_errors
                        );
                        match &document.lr_error {
                            Some(error) => println!(
                                "expected {} at byte {})",
                                error.expected.join(" "),
                                error.offset
                            ),
                            None => println!("rejected)"),
                        }
                    } else {
                        println!(
                            "DISAGREE (descent errors={}, table accepted={})",
                            document.descent_errors, document.lr_accepted
                        );
                    }
                    if over_budget {
                        println!(
                            "       budget {} descent error(s) > tolerated {} (§5.2 corpus/ case)",
                            document.descent_errors,
                            document.tolerated.unwrap_or_default(),
                        );
                    }
                }
                println!(
                    "verdict: {}/{} agree, {}, {} — the backends {} each other honest",
                    report.agreements,
                    report.documents.len(),
                    if report.deterministic {
                        "deterministic"
                    } else {
                        "NON-DETERMINISTIC"
                    },
                    if report.budget_exceeded == 0 {
                        "budgets met"
                    } else {
                        "BUDGETS EXCEEDED"
                    },
                    if report.disagreements == 0 && report.budget_exceeded == 0 {
                        "keep"
                    } else {
                        "do NOT keep"
                    }
                );
            }
            if report.disagreements == 0 && report.deterministic && report.budget_exceeded == 0 {
                OK
            } else {
                FAIL
            }
        }
        Err(error) => {
            eprintln!("{error}");
            USAGE
        }
    }
}

/// Fuzz the §11.1.5 invariants over mutated seed documents (the §9.1
/// `fuzz` command): deterministic, std-only, violations exit FAIL.
/// Grammar files are a named refusal — the invariants gate the shipped
/// packs' surfaces, and generated crates run their own emitted gates.
fn cmd_fuzz(files: &[String], pack: Option<&str>, cases: u32, seed: u64, json: bool) -> i32 {
    if files.is_empty() {
        eprintln!("fuzz: no seed documents given");
        return USAGE;
    }
    for file in files {
        let is_grammar = std::path::Path::new(file)
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("gir"));
        if is_grammar {
            eprintln!(
                "fuzz: `{file}` is a grammar — the §11.1.5 invariants run over pack \
                 documents; generated crates gate themselves (emitted tests)"
            );
            return USAGE;
        }
    }
    let registry = registry();
    let Some(entry) = resolve_pack(&registry, pack, &files[0]) else {
        return USAGE;
    };
    let mut docs = Vec::with_capacity(files.len());
    for file in files {
        match read_input(file) {
            Ok(source) => docs.push(fuzz::Doc {
                name: if file == "-" {
                    "stdin".to_owned()
                } else {
                    file.clone()
                },
                source,
            }),
            Err(error) => {
                eprintln!("{error}");
                return USAGE;
            }
        }
    }

    let report = fuzz::run(entry, &docs, cases, seed);
    if json {
        print!("{}", fuzz::render_json(&report));
    } else {
        print!("{}", fuzz::render_text(&report));
    }
    if report.violations.is_empty() {
        OK
    } else {
        FAIL
    }
}

/// Measure pack performance over documents and report the §10.1 budget
/// rows (the §9.1 "budget report"; the §10.2 `--save-baseline` /
/// `--baseline` artifacts).
///
/// The pack resolves like `conformance` (explicit `--pack`, else the
/// first file's extension, else `json`). Grammar files are a named
/// refusal: the §10.1 budget rows are per-pack numbers, and generated
/// crates are benched through the bench crate's suites, not here.
fn cmd_bench(
    files: &[String],
    pack: Option<&str>,
    iters: u32,
    save_baseline: Option<&str>,
    baseline: Option<&str>,
    json: bool,
) -> i32 {
    if files.is_empty() {
        eprintln!("bench: no documents given");
        return USAGE;
    }
    if iters == 0 {
        eprintln!("bench: --iters must be at least 1");
        return USAGE;
    }
    for file in files {
        let is_grammar = std::path::Path::new(file)
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("gir"));
        if is_grammar {
            eprintln!(
                "bench: `{file}` is a grammar — budgets are per-pack numbers (§10.1); \
                 drive documents through `--pack`, and bench generated crates \
                 through `cargo bench -p bench`"
            );
            return USAGE;
        }
    }
    let registry = registry();
    let Some(entry) = resolve_pack(&registry, pack, &files[0]) else {
        return USAGE;
    };
    let mut docs = Vec::with_capacity(files.len());
    for file in files {
        match read_input(file) {
            Ok(source) => docs.push(bench::Doc {
                name: if file == "-" {
                    "stdin".to_owned()
                } else {
                    file.clone()
                },
                source,
            }),
            Err(error) => {
                eprintln!("{error}");
                return USAGE;
            }
        }
    }

    let measured = bench::measure(entry, &docs, iters);
    let mut report = bench::evaluate(&measured, &bench::plan_budgets(), measured.gated);
    if let Some(baseline_path) = baseline {
        match bench::load_baseline(std::path::Path::new(baseline_path)) {
            Ok(loaded) => report.deltas = bench::compare(&report, &loaded),
            Err(error) => {
                eprintln!("{error}");
                return USAGE;
            }
        }
    }
    if let Some(dir) = save_baseline {
        match bench::save_baseline(&report, std::path::Path::new(dir)) {
            Ok(path) => println!("baseline: {path}"),
            Err(error) => {
                eprintln!("{error}");
                return USAGE;
            }
        }
    }

    if json {
        print!("{}", bench::render_json(&report));
    } else {
        print!("{}", bench::render_text(&report));
    }
    let failed = report
        .budgets
        .iter()
        .filter(|budget| budget.pass == Some(false))
        .count();
    let broken = report.documents.iter().filter(|doc| !doc.lossless).count();
    if failed == 0 && broken == 0 { OK } else { FAIL }
}

/// Read a file (or stdin for `-`).
fn read_input(path: &str) -> Result<String, String> {
    if path == "-" {
        let mut buffer = String::new();
        std::io::stdin()
            .read_to_string(&mut buffer)
            .map_err(|error| format!("stdin: {error}"))?;
        Ok(buffer)
    } else {
        std::fs::read_to_string(path).map_err(|error| format!("{path}: {error}"))
    }
}

fn cmd_check(file: &str, pack: Option<&str>) -> i32 {
    let is_grammar = std::path::Path::new(file).is_dir()
        || std::path::Path::new(file)
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("gir"));
    if is_grammar {
        let loaded = match load_grammar_input(file) {
            Ok(loaded) => loaded,
            Err(GrammarInputError::Usage(error)) => {
                eprintln!("{error}");
                return USAGE;
            }
            Err(GrammarInputError::Verdict(error)) => {
                eprintln!("{error}");
                return FAIL;
            }
        };
        let grammar = loaded.grammar;
        println!(
            "grammar `{}` v{}: {} tokens, {} rules — ok",
            grammar.name,
            grammar.version,
            grammar.tokens.len(),
            grammar.rules.len()
        );
        // The §9.1 check row's "full analysis: conflicts,
        // determinism score" half: the §6.2 aggregate rides the
        // load verdict (the load verdict stays the exit code —
        // `syntact conflicts` is the negative-verdict command).
        let report = gir_analysis::DeterminismReport::compute(&grammar);
        println!("{}", report.score());
        let conflicts = report.conflicts.len();
        if conflicts > 0 {
            println!("{conflicts} LL(1) conflict site(s) — `syntact conflicts` details them");
        }
        return OK;
    }
    let Ok(text) = read_input(file) else {
        return USAGE;
    };
    // Document check through the registry (issue 046): `--pack` wins,
    // else the file extension's registered pack; `-` (stdin) has no
    // extension, so it keeps the historical JSON default. Unknown
    // extensions refuse with the registered list instead of guessing a
    // parser.
    let registry = registry();
    let Some(entry) = resolve_pack(&registry, pack, file) else {
        return USAGE;
    };
    // The pack recovers, so the verdict is the syntax-error count from
    // parse_events, not the Result.
    let (_events, _ranges, errors) = (entry.parse_events)(&text);
    if errors == 0 {
        println!("document ok: {} bytes", text.len());
        OK
    } else {
        eprintln!("document invalid: {errors} syntax error(s)");
        FAIL
    }
}

/// Resolve the pack for a document command: explicit `--pack` first,
/// then the file extension, then the `json` default for stdin. Prints
/// the named refusal and returns `None` when nothing resolves.
fn resolve_pack<'r>(
    registry: &'r PackRegistry,
    pack: Option<&str>,
    file: &str,
) -> Option<&'r pack_registry::PackEntry> {
    if let Some(name) = pack {
        let Some(entry) = registry.get(name) else {
            eprintln!(
                "unknown pack `{name}` (registered: {})",
                registry.names().join(", ")
            );
            return None;
        };
        return Some(entry);
    }
    if file == "-" {
        // Stdin carries no extension; keep the historical JSON default.
        return registry.get("json");
    }
    let extension = std::path::Path::new(file)
        .extension()
        .and_then(|extension| extension.to_str());
    let Some(extension) = extension else {
        eprintln!(
            "no extension on `{file}`; pass --pack (registered: {})",
            registry.names().join(", ")
        );
        return None;
    };
    let Some(entry) = registry.for_extension(extension) else {
        eprintln!(
            "unknown document extension `.{extension}` (registered: {})",
            registry.names().join(", ")
        );
        return None;
    };
    Some(entry)
}

fn cmd_build(grammar_path: &str, out: Option<&str>) -> i32 {
    // The refusals are named (the CLI never exits silently): each
    // stage's error says what stopped the build.
    let loaded = match load_grammar_input(grammar_path) {
        Ok(loaded) => loaded,
        Err(GrammarInputError::Usage(error)) => {
            eprintln!("{error}");
            return USAGE;
        }
        Err(GrammarInputError::Verdict(error)) => {
            eprintln!("{error}");
            return FAIL;
        }
    };
    let grammar = loaded.grammar;
    // Stage 2: lexer compilation (regex → NFA → DFA).
    let scanner = match lexgen::compile(&grammar) {
        Ok(scanner) => scanner,
        Err(error) => {
            eprintln!("lexer refused: {error}");
            return FAIL;
        }
    };
    // Stage 3: LR(1) shadow automaton.
    let automaton = lr_shadow::Automaton::build(&grammar);
    // Stage 4: determinism classification, with the §6.2 ambiguity
    // marks attributed from the automaton's recorded conflicts.
    let report = gir_analysis::DeterminismReport::compute_with_ambiguities(&grammar, &automaton);

    // When `-o <DIR>` is given, emit the compiling parser crate (issue 045,
    // roadmap §6.1 pass 12 / §12.3 P0 "compiling crate" row). Lowering
    // refusals surface as named FAIL diagnostics — the compiler never
    // silently skips emission.
    if let Some(out_dir) = out {
        let lowered = match descent_lower::lower(&grammar) {
            Ok(lowered) => lowered,
            Err(error) => {
                eprintln!("lowering refused: {error}");
                return FAIL;
            }
        };
        let crate_ =
            match codegen_rust::emit_crate(&lowered, &scanner, &grammar.name, &grammar.version) {
                Ok(crate_) => crate_,
                Err(error) => {
                    eprintln!("emission refused: {error}");
                    return FAIL;
                }
            };
        let root = std::path::Path::new(out_dir);
        if let Err(error) = std::fs::create_dir_all(root) {
            eprintln!("{out_dir}: {error}");
            return USAGE;
        }
        for file in &crate_.files {
            let path = root.join(&file.path);
            if let Some(parent) = path.parent() {
                if let Err(error) = std::fs::create_dir_all(parent) {
                    eprintln!("{}: {error}", path.display());
                    return USAGE;
                }
            }
            if let Err(error) = std::fs::write(&path, &file.contents) {
                eprintln!("{}: {error}", path.display());
                return USAGE;
            }
        }
        println!(
            "emitted `{}` v{} → {} ({} files, crate `{}`)",
            grammar.name,
            grammar.version,
            root.display(),
            crate_.files.len(),
            crate_.name,
        );
        return OK;
    }

    // No `-o`: keep today's stats output (the front-half summary).
    println!(
        "grammar `{}`: {} tokens, {} rules",
        grammar.name,
        grammar.tokens.len(),
        grammar.rules.len()
    );
    println!("lexer: {} DFA states", scanner.dfa_len());
    println!(
        "shadow: {} LR(1) states, {} conflicts",
        automaton.states.len(),
        automaton.conflicts.len()
    );
    // Token-class inference (roadmap §6.1 pass 7): the never-
    // distinguished grouping over the resolved table — declared tokens
    // no reachable state acts on (dead/reserved tokens) collapse here.
    let classes = lr_shadow::TokenClasses::compute(&automaton, &grammar);
    println!(
        "token classes: {} tokens -> {} classes ({} never distinguished)",
        classes.token_count(),
        classes.len(),
        classes.merged(),
    );
    let reachable = report
        .verdicts
        .iter()
        .filter(|verdict| verdict.reachable)
        .count();
    println!("determinism: {reachable} reachable rules classified");
    // Ambiguity marks (roadmap §6.2, ADR-007): regions the shadow
    // automaton resolved by policy, with the island candidates the
    // `@allow_ambiguous` annotation accepted.
    let islands = report
        .ambiguities
        .iter()
        .filter(|ambiguity| ambiguity.allowed)
        .count();
    if !report.ambiguities.is_empty() {
        println!(
            "ambiguities: {} region(s) recorded; islands: {} accepted (@allow_ambiguous)",
            report.ambiguities.len(),
            islands
        );
    }
    OK
}

fn cmd_conflicts(grammar_path: &str, files: &[String]) -> i32 {
    let loaded = match load_grammar_input(grammar_path) {
        Ok(loaded) => loaded,
        Err(GrammarInputError::Usage(error)) => {
            eprintln!("{error}");
            return USAGE;
        }
        Err(GrammarInputError::Verdict(error)) => {
            // The refusal is named (the CLI never exits silently).
            eprintln!("{error}");
            return FAIL;
        }
    };
    let grammar = loaded.grammar;
    // The report rides the automaton so ambiguity marks (roadmap §6.2,
    // ADR-007) render with their two counter-example derivations.
    let automaton = lr_shadow::Automaton::build(&grammar);
    let report = gir_analysis::DeterminismReport::compute_with_ambiguities(&grammar, &automaton);
    print!("{report}");

    // The §6.2 ambiguity heatmap rides the corpus: per-rule conflict
    // density over the corpus profile (the table driver's
    // conflict-state decisions, attributed to rules). The profile's
    // documents come from the FILE arguments when they are given,
    // otherwise from the §5.2 package's declared `corpus/` files
    // (*"corpus/ — conformance cases (+ expectations)"*), one
    // document per parsed corpus case.
    let mut documents: Vec<(String, String)> = Vec::new();
    if files.is_empty() {
        for file in &loaded.corpus {
            match harness::corpus::Corpus::parse(&file.text) {
                Ok(cases) => {
                    for case in cases.cases() {
                        documents.push((
                            format!("corpus/{}#{}", file.name, case.name),
                            case.source.clone(),
                        ));
                    }
                }
                Err(error) => {
                    eprintln!("corpus/{}: {error}", file.name);
                    return FAIL;
                }
            }
        }
    } else {
        for file in files {
            match read_input(file) {
                Ok(text) => documents.push((file.clone(), text)),
                Err(message) => {
                    eprintln!("{message}");
                    return USAGE;
                }
            }
        }
    }
    if !documents.is_empty() {
        match conflicts_profile(&grammar, &automaton, &documents) {
            Ok(profile) => {
                let heatmap = gir_analysis::AmbiguityHeatmap::compute(&report, &grammar, &profile);
                print!("{heatmap}");
            }
            Err(message) => {
                eprintln!("{message}");
                return USAGE;
            }
        }
    }

    let islands = report
        .ambiguities
        .iter()
        .filter(|ambiguity| ambiguity.allowed)
        .count();
    if islands > 0 {
        println!("island candidates: {islands} region(s) accepted (@allow_ambiguous)");
    }
    if report.all_deterministic() {
        println!("all reachable rules deterministic (descent/pratt)");
        OK
    } else {
        println!("table fallback present");
        FAIL
    }
}

/// The corpus profile behind `conflicts`' heatmap: every document
/// scanned into the table machine's feed (one `Look` per non-trivia
/// token; scanning stops at the first unmatched character, so the
/// machine sees the prefix up to it) and run through
/// [`lr_shadow::driver`], the backend that parses conflicting grammars —
/// the descent lowering refuses them. The documents arrive as
/// (display name, source) pairs — the FILE arguments' texts or the §5.2
/// package corpus's parsed cases.
fn conflicts_profile(
    grammar: &Grammar,
    automaton: &lr_shadow::Automaton,
    documents: &[(String, String)],
) -> Result<gir_analysis::ConflictProfile, String> {
    let scanner = lexgen::compile(grammar).map_err(|error| format!("lexer refused: {error}"))?;
    let mut feeds: Vec<Vec<lr_shadow::Look>> = Vec::with_capacity(documents.len());
    for (_, text) in documents {
        let mut feed: Vec<lr_shadow::Look> = Vec::new();
        for lexeme in scanner.scan(text) {
            match lexeme {
                lexgen::Lexeme::Token { kind, trivia, .. } => {
                    if !trivia {
                        feed.push(lr_shadow::Look::token(gir_ir::TokenId(kind)));
                    }
                }
                lexgen::Lexeme::Error { .. } => break,
            }
        }
        feeds.push(feed);
    }
    Ok(gir_analysis::heatmap::profile(automaton, &feeds))
}

fn cmd_conformance(files: &[String], pack: Option<&str>) -> i32 {
    if files.is_empty() {
        eprintln!("conformance: no documents given");
        return USAGE;
    }
    // The pack comes from the registry (issue 046): default `json`,
    // `--pack <NAME>` picks any registered pack; unknown names refuse
    // with the registered list.
    let registry = registry();
    let name = pack.unwrap_or("json");
    let Some(entry) = registry.get(name) else {
        eprintln!(
            "unknown pack `{name}` (registered: {})",
            registry.names().join(", ")
        );
        return USAGE;
    };
    let mut failures = 0;
    for file in files {
        let Ok(text) = read_input(file) else {
            eprintln!("{file}: unreadable");
            failures += 1;
            continue;
        };
        let (_, _ranges, errors) = (entry.parse_events)(&text);
        let faithful = (entry.parse)(&text).is_ok_and(|tree| {
            let input = Source::from_str_unchecked(&text);
            tree.render(&input) == text
        });
        let verdict = errors == 0 && faithful;
        if verdict {
            println!("{file}: ok");
        } else {
            println!("{file}: FAIL (parse or byte-faithfulness)");
            failures += 1;
        }
    }
    if failures == 0 { OK } else { FAIL }
}

/// The §11.3 coverage snapshot: every registered pack's embedded corpus
/// through the four conformance gates. Text mode prints the same
/// markdown table `docs/metrics/pack-metrics.md` is gated
/// byte-for-byte on; `--json` emits the machine-readable snapshot. Exit
/// FAIL when any pack misses a gate or cannot publish — the command is
/// the drift alarm the snapshot file backs.
fn cmd_metrics(json: bool) -> i32 {
    let covers = match metrics::run() {
        Ok(covers) => covers,
        Err(error) => {
            eprintln!("metrics: {error}");
            return FAIL;
        }
    };
    if json {
        print!("{}", metrics::render_json(&covers));
        if covers.iter().all(|cover| cover.all_green) {
            OK
        } else {
            FAIL
        }
    } else {
        print!("{}", harness::coverage::render_snapshot(&covers));
        for cover in covers.iter().filter(|cover| !cover.all_green) {
            for case in cover.cases.iter().filter(|case| !case.pass) {
                let lossless_note: &str = if case.lossless { "" } else { ", NOT LOSSLESS" };
                eprintln!(
                    "{}: {} — {} recovered error(s), tolerated {}{lossless_note}",
                    cover.name, case.name, case.errors, case.tolerated,
                );
            }
        }
        if covers.iter().all(|cover| cover.all_green) {
            println!("all {} packs green", covers.len());
            OK
        } else {
            FAIL
        }
    }
}

/// List the registered packs: one line per pack in registration order
/// (deterministic), sourced from the pack-registry seam (issue 046).
fn cmd_packs() -> i32 {
    let registry = registry();
    println!("registered packs ({}):", registry.len());
    for entry in registry.entries() {
        let extensions = entry
            .extensions
            .iter()
            .map(|extension| format!(".{extension}"))
            .collect::<Vec<_>>()
            .join(", ");
        println!(
            "  {:<10} language `{:<10}` extensions: {}",
            entry.name, entry.language_id, extensions
        );
    }
    OK
}

fn cmd_trace(pack: &str, file: &str, json: bool) -> i32 {
    let Ok(text) = read_input(file) else {
        return USAGE;
    };
    match trace::trace(pack, &text) {
        Ok(output) => {
            if json {
                print!("{}", trace::render_json(&output));
            } else {
                print!("{}", trace::render_text(&output));
            }
            if output.ok { OK } else { FAIL }
        }
        Err(error) => {
            eprintln!("{error}");
            USAGE
        }
    }
}

/// Import a tree-sitter `grammar.js` (roadmap §9.1, ADR-015): convert
/// through the importer (issue 037), gate the surface through
/// `gir-syntax`, then print or write the KDL with its conversion
/// report.
fn cmd_import(file: &str, out: Option<&str>, json: bool) -> i32 {
    let Ok(text) = read_input(file) else {
        return USAGE;
    };
    let imported = match import::import_document(&text) {
        Ok(imported) => imported,
        Err(error) => {
            eprintln!("{error}");
            return FAIL;
        }
    };
    if json {
        print!("{}", import::render_json(&imported.report));
        return OK;
    }
    if let Some(out_path) = out {
        if let Err(error) = std::fs::write(out_path, &imported.kdl) {
            eprintln!("{out_path}: {error}");
            return USAGE;
        }
        print!("{}", imported.report);
        println!("wrote {out_path} ({} bytes)", imported.kdl.len());
        return OK;
    }
    print!("{}", imported.kdl);
    print!("{}", imported.report);
    OK
}

/// Load a grammar from the KDL surface (issue 004 loader), printing the
/// load's non-fatal findings to stderr — roadmap §5.1 principle 5's
/// *"unknown sections are warnings"* forward-compat contract. Every
/// grammar-consuming command (`check`, `build`, `conflicts`) surfaces
/// the same record: the compiler never silently skips a section it does
/// not model, and the verdict/exit code is unchanged.
fn load_grammar(text: &str) -> Result<Grammar, String> {
    let (grammar, warnings) = gir_syntax::load_grammar_with_warnings(text)
        .map_err(|error| format!("grammar: {error}"))?;
    for warning in &warnings {
        eprintln!("warning: {warning}");
    }
    Ok(grammar)
}

/// A loaded grammar input: the canonical IR plus the surface text the
/// text-shaped consumers (the test-all oracle) re-parse — the merged
/// document for a package, the file text otherwise — plus the §5.2
/// package's declared `corpus/` files (empty for a single-file load).
struct GrammarInput {
    grammar: Grammar,
    text: String,
    corpus: Vec<gir_syntax::PackageCorpus>,
}

/// A grammar-input refusal with its exit-code class (the CLI's
/// documented discipline: 2 for usage/IO errors, 1 for a negative
/// verdict).
enum GrammarInputError {
    /// IO-shaped: the input cannot be read, or a required §5.2 package
    /// file is missing.
    Usage(String),
    /// Content-shaped: the readable input refuses to load.
    Verdict(String),
}

/// Load the grammar input for the grammar-consuming commands
/// (`check`/`build`/`conflicts`/`test-all`): a directory is a §5.2
/// package ([`gir_syntax::load_package`], roadmap §5.2 *"Package
/// layout (v2)"*), a file the single `.gir` document. Package mode
/// prints the manifest identity line (name, version, opt-level,
/// capabilities, file/query counts) and both warning streams to
/// stderr — the merged document's forward-compat findings plus the
/// package-structure misplacements — with the load verdict unchanged.
/// The package's `queries/*.scm-q` patterns validate against the
/// grammar at load time (§7.8's build-time bullet).
///
/// # Errors
/// [`GrammarInputError::Usage`] for IO-shaped refusals,
/// [`GrammarInputError::Verdict`] for content ones.
fn load_grammar_input(path: &str) -> Result<GrammarInput, GrammarInputError> {
    if !std::path::Path::new(path).is_dir() {
        let text = read_input(path).map_err(GrammarInputError::Usage)?;
        let grammar = load_grammar(&text).map_err(GrammarInputError::Verdict)?;
        return Ok(GrammarInput {
            grammar,
            text,
            corpus: Vec::new(),
        });
    }
    let package = gir_syntax::load_package(std::path::Path::new(path)).map_err(|error| {
        use gir_syntax::PackageError;
        match error {
            PackageError::NotADirectory { .. }
            | PackageError::Read { .. }
            | PackageError::MissingFile { .. } => GrammarInputError::Usage(error.to_string()),
            _ => GrammarInputError::Verdict(error.to_string()),
        }
    })?;
    println!(
        "package `{}` v{} — opt-level {}, capabilities [{}]; {} package file(s), {} query file(s), {} corpus file(s)",
        package.manifest.name,
        package.manifest.version,
        package.manifest.opt_level.as_str(),
        package.manifest.capabilities.join(","),
        package.layout.len(),
        package.queries.len(),
        package.corpus.len(),
    );
    for warning in &package.package_warnings {
        eprintln!("warning: {warning}");
    }
    for warning in &package.doc.warnings {
        eprintln!("warning: {warning}");
    }
    // §7.8's build-time bullet: *"every pattern in `queries/*.scm-q`
    // is validated against the grammar (unknown node kinds/fields are
    // build errors — DX win over tree-sitter where query typos surface
    // at runtime)"*. Each pattern compiles against the package's own
    // kind name space (the packs' `KIND_NAMES` convention) — the first
    // refusal names the file and the byte, the verdict stays exit 1.
    for query_file in &package.queries {
        if let Err(error) = query::compile(&query_file.text, &package.kind_resolver()) {
            return Err(GrammarInputError::Verdict(format!(
                "queries/{}.scm-q: {} at byte {}",
                query_file.name, error.message, error.span.start
            )));
        }
    }
    let grammar = package
        .to_grammar()
        .map_err(|error| GrammarInputError::Verdict(error.to_string()))?;
    let text = gir_syntax::render(&package.doc);
    let corpus = package.corpus;
    Ok(GrammarInput {
        grammar,
        text,
        corpus,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lsp_subcommand_parses_with_the_default_bound() {
        let cli = Cli::try_parse_from(["syntact", "lsp"]).expect("parses");
        match cli.command {
            Command::Lsp { max_message } => {
                assert_eq!(max_message, lsp::transport::DEFAULT_MAX_MESSAGE);
            }
            _ => panic!("expected the lsp subcommand"),
        }
    }

    #[test]
    fn lsp_subcommand_accepts_a_custom_message_bound() {
        let cli = Cli::try_parse_from(["syntact", "lsp", "--max-message", "4096"]).expect("parses");
        match cli.command {
            Command::Lsp { max_message } => assert_eq!(max_message, 4096),
            _ => panic!("expected the lsp subcommand"),
        }
    }

    #[test]
    fn pack_lsp_subcommand_parses_with_the_default_bound() {
        let cli = Cli::try_parse_from(["syntact", "pack-lsp"]).expect("parses");
        match cli.command {
            Command::PackLsp { max_message } => {
                assert_eq!(max_message, lsp::transport::DEFAULT_MAX_MESSAGE);
            }
            _ => panic!("expected the pack-lsp subcommand"),
        }
    }

    #[test]
    fn pack_lsp_subcommand_accepts_a_custom_message_bound() {
        let cli =
            Cli::try_parse_from(["syntact", "pack-lsp", "--max-message", "2048"]).expect("parses");
        match cli.command {
            Command::PackLsp { max_message } => assert_eq!(max_message, 2048),
            _ => panic!("expected the pack-lsp subcommand"),
        }
    }

    #[test]
    fn playground_subcommand_parses_with_defaults() {
        let cli = Cli::try_parse_from(["syntact", "playground"]).expect("parses");
        match cli.command {
            Command::Playground {
                host,
                port,
                max_request,
                json,
            } => {
                assert_eq!(host, playground::DEFAULT_HOST);
                assert_eq!(port, playground::DEFAULT_PORT);
                assert_eq!(max_request, playground::DEFAULT_MAX_REQUEST);
                assert!(!json);
            }
            _ => panic!("expected the playground subcommand"),
        }
    }

    #[test]
    fn playground_subcommand_accepts_overrides() {
        let cli = Cli::try_parse_from([
            "syntact",
            "playground",
            "--host",
            "0.0.0.0",
            "--port",
            "8080",
            "--max-request",
            "1024",
            "--json",
        ])
        .expect("parses");
        match cli.command {
            Command::Playground {
                host,
                port,
                max_request,
                json,
            } => {
                assert_eq!(host, "0.0.0.0");
                assert_eq!(port, 8080);
                assert_eq!(max_request, 1024);
                assert!(json);
            }
            _ => panic!("expected the playground subcommand"),
        }
    }
}
