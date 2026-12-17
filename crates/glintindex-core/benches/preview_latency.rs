//! Benchmark: preview selection and decoration latency.

mod common;

use std::path::Path;

use criterion::{Criterion, criterion_group, criterion_main};

use glintindex_core::preview::{PreviewConfig, PreviewService, bounded_preview_slice};

use common::criterion_config;

fn synthetic_source(lines: usize) -> String {
    let filler = "    let value = compute_something(alpha, beta, gamma); // filler filler filler\n";
    let target = "    let needle = find_me_here(alpha);\n";
    let mut content = String::with_capacity(lines * filler.len());
    for i in 0..lines {
        if i == lines / 2 {
            content.push_str(target);
        } else {
            content.push_str(filler);
        }
    }
    content
}

fn bench_plain_preview(_c: &mut Criterion) {
    common::write_metadata();
    let mut criterion = criterion_config();
    let mut group = criterion.benchmark_group("preview_plain");
    let path = Path::new("/bench/source.rs");

    for (name, lines) in [("100kb", 1_000), ("1mb", 15_000)] {
        let content = synthetic_source(lines);
        let service = PreviewService::new(PreviewConfig {
            syntax_highlighting: false,
            ..Default::default()
        });
        let prefix = bounded_preview_slice(&content, service.config().max_file_size);
        let original_size = content.len();

        group.bench_function(format!("cold_{name}"), |b| {
            b.iter(|| {
                service.clear_cache();
                service.generate_preview_prefix(prefix, original_size, path, "find_me_here")
            });
        });
        group.bench_function(format!("cached_{name}"), |b| {
            service.clear_cache();
            service.generate_preview_prefix(prefix, original_size, path, "find_me_here");
            b.iter(|| service.generate_preview_prefix(prefix, original_size, path, "find_me_here"));
        });
    }
    group.finish();
}

criterion_group!(benches, bench_plain_preview);
criterion_main!(benches);
