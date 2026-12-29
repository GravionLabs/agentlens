//! The time of a scan and of the `cost` analysis over generated Claude Code homes:
//! `cargo bench -p agentlens-core --bench scan`. Not part of `cargo test`.

use std::time::{Duration, Instant};

use agentlens_core::adapter::{Adapter, SessionFilter};
use agentlens_core::adapters::claude_code::ClaudeCodeAdapter;
use agentlens_core::adapters::default_registry;
use agentlens_core::analyzers::cost::Grouping;
use agentlens_core::api::{self, Context, Filters};
use agentlens_core::env::Env;
use agentlens_core::model::Source;
use agentlens_core::pipeline::cost_run;
use agentlens_core::prices::PriceTable;
use criterion::{Criterion, SamplingMode, criterion_group, criterion_main};

#[path = "../tests/it/support/generate.rs"]
mod generate;

use generate::{HomeSpec, write_claude_home};

const SIZES: [usize; 2] = [100, 2_000];
const REQUESTS: usize = 20;
const SUBAGENTS: usize = 1;

fn scan(c: &mut Criterion) {
    let prices = PriceTable::bundled();
    for sessions in SIZES {
        let dir = tempfile::tempdir().expect("create temp dir");
        let spec = HomeSpec {
            sessions,
            requests: REQUESTS,
            subagents: SUBAGENTS,
        };
        let bytes = write_claude_home(dir.path(), spec).expect("write the home");
        let env = Env::for_home(dir.path());
        let filter = SessionFilter::default();

        measure(c, "scan", sessions, bytes, || {
            let read = ClaudeCodeAdapter
                .sessions(&env, &filter)
                .filter(Result::is_ok)
                .count();
            assert_eq!(read, sessions);
        });
        let registry = default_registry();
        measure(c, "cost", sessions, bytes, || {
            let run = cost_run(
                &registry,
                &env,
                &filter,
                &[Source::ClaudeCode],
                &[],
                &prices,
                Grouping::Model,
                None,
                &[],
                &jiff::tz::TimeZone::UTC,
            );
            assert!(run.errors.is_empty() && !run.report.rows.is_empty());
        });
        if sessions == SIZES[1] {
            // What a status line pays on every call: one session by its id, at most 300 ms.
            let ctx = Context {
                env: Env::for_home(dir.path()),
                registry: default_registry(),
            };
            let by_id = Filters {
                session: vec!["gen-001000".into()],
                ..Filters::default()
            };
            measure(c, "status", sessions, bytes, || {
                let answer = api::status(&ctx, &by_id, dir.path()).expect("status");
                assert!(answer.data.is_some());
            });
        }
    }
}

/// Runs one benchmark and prints its throughput in sessions and megabytes per second, over all
/// iterations criterion ran (nothing when the benchmark is filtered out).
fn measure(c: &mut Criterion, name: &str, sessions: usize, bytes: u64, mut run: impl FnMut()) {
    let mut group = c.benchmark_group(name);
    group.sample_size(10).sampling_mode(SamplingMode::Flat);
    let mut total = Duration::ZERO;
    let mut runs = 0u64;
    group.bench_function(format!("{sessions} sessions"), |b| {
        b.iter_custom(|iterations| {
            let start = Instant::now();
            for _ in 0..iterations {
                run();
            }
            let elapsed = start.elapsed();
            total += elapsed;
            runs += iterations;
            elapsed
        });
    });
    group.finish();
    if runs > 0 {
        let seconds = total.as_secs_f64() / runs as f64;
        let megabytes = bytes as f64 / 1e6;
        println!(
            "{name}/{sessions} sessions ({megabytes:.1} MB): {:.0} sessions/s, {:.0} MB/s",
            sessions as f64 / seconds,
            megabytes / seconds
        );
    }
}

criterion_group!(benches, scan);
criterion_main!(benches);
