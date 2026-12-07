# Performance profile

Measured with `cargo run --release -p ml-core --example profile` (≈99k events, 500 windows of ~200 events) on the
build sandbox (shared CPU, so treat as order-of-magnitude):

| Stage | Throughput | Per op |
|---|---|---|
| Template mining | ~3.9 M events/s | 255 ns |
| **Full engine** (mine + window + score) | **~2.6 M events/s** | 388 ns |
| Isolation Forest fit (100 trees, 60 samples) | 0.77 ms total | – |
| Isolation Forest score | ~1.2 M scores/s | 853 ns |
| Autoencoder train (300 epochs, 60 samples) | 10 ms total | – |
| Autoencoder inference | ~4.5 M/s | 220 ns |

Model scoring happens once per *window* (5 s by default), so detection cost is negligible next to ingestion;
the engine is bound by template mining and HashMap updates.

## Taking a CPU profile

```bash
cd rust
cargo build --profile profiling -p ml-core --example profile       # release opts + full debuginfo
perf record -g target/profiling/examples/profile 4000               # larger run for more samples
perf report                                                        # or: cargo install flamegraph && cargo flamegraph --profile profiling -p ml-core --example profile
```

Ideas if ingestion ever becomes the bottleneck: intern tokens in the template miner to avoid `String` clones,
shard the engine per service, and batch the server's mutex (`AppState::ingest` already takes it once per batch).
