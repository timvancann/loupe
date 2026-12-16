//! Load speed of a real project's artifacts. Ignored by default; run with
//!   LOUPE_BENCH_TARGET=/path/to/project/target cargo test --release --test load_bench -- --ignored --nocapture
//! Prints counts and timings only.

use loupe_lib::artifacts;
use loupe_lib::index::Index;
use std::time::Instant;

#[test]
#[ignore]
fn load_and_index_a_real_manifest() {
    let target = std::path::PathBuf::from(
        std::env::var("LOUPE_BENCH_TARGET").expect("set LOUPE_BENCH_TARGET"),
    );
    for round in 0..3 {
        let t0 = Instant::now();
        let a = artifacts::load(&target).unwrap();
        let t_load = t0.elapsed();
        let t1 = Instant::now();
        let ix = Index::build(a, "bench");
        let t_index = t1.elapsed();
        let t2 = Instant::now();
        let hits =
            ix.search("order", 50).len() + ix.search("id", 50).len() + ix.search("zzzq", 50).len();
        let t_search = t2.elapsed() / 3;
        let columns: usize = ix.nodes.iter().map(|n| n.columns.len()).sum();
        let counts = ix.counts();
        if round == 0 {
            println!(
                "nodes {} columns {} counts {:?} search hits {}",
                ix.nodes.len(),
                columns,
                counts,
                hits
            );
        }
        println!(
            "round {round}: parse artifacts {:?}, build index {:?}, total {:?}, one search {:?}",
            t_load,
            t_index,
            t_load + t_index,
            t_search
        );
        assert!(t_load + t_index < std::time::Duration::from_secs(1));
    }
}
