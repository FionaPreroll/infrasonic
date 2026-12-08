// SPDX-License-Identifier: GPL-3.0-only
//! The local library at the size of a real one: the songs of `testdata/local` repeated in 100 folders, scanned into a
//! new index (tags read, database written), scanned again unchanged, and grouped. `cargo bench -p infrasonic-library`.

use std::hint::black_box;
use std::path::Path;

use criterion::{BatchSize, Criterion, Throughput, criterion_group, criterion_main};
use infrasonic_library::{Entry, Index, Library, walk};

const COPIES: usize = 100;

fn entries() -> (Vec<String>, Vec<Entry>) {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/local");
    let roots: Vec<String> = ["Collection", "Loose"].map(String::from).into();
    let found: Vec<Entry> = roots.iter().flat_map(|r| walk(&dir.join(r), r)).collect();
    let entries = (0..COPIES)
        .flat_map(|copy| {
            found.iter().map(move |e| Entry {
                path: format!("{copy:03}/{}", e.path),
                ..e.clone()
            })
        })
        .collect();
    (roots, entries)
}

fn library(c: &mut Criterion) {
    let (roots, entries) = entries();
    let open = |e: &Entry| std::fs::File::open(&e.location);
    let mut group = c.benchmark_group("library");
    group.sample_size(10);
    group.throughput(Throughput::Elements(entries.len() as u64));
    group.bench_function("scan_new", |b| {
        b.iter_batched(
            || tempfile::tempdir().expect("temporary folder"),
            |dir| {
                let mut index = Index::open(&dir.path().join("library.redb")).expect("index");
                black_box(index.scan(&roots, entries.clone(), 1, open).expect("scan"))
            },
            BatchSize::PerIteration,
        );
    });
    let dir = tempfile::tempdir().expect("temporary folder");
    let mut index = Index::open(&dir.path().join("library.redb")).expect("index");
    index.scan(&roots, entries.clone(), 1, open).expect("scan");
    group.bench_function("rescan_unchanged", |b| {
        b.iter(|| black_box(index.scan(&roots, entries.clone(), 2, open).expect("scan")));
    });
    group.bench_function("group", |b| {
        b.iter(|| black_box(Library::build(index.songs(), index.sidecars()).songs.len()));
    });
}

criterion_group!(benches, library);
criterion_main!(benches);
