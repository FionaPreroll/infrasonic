# Profiling

```sh
cargo bench --profile profiling -p infrasonic-engine -p infrasonic-library --bench engine --bench library
                                                 # decoding, resampling, EQ, tempo, spectrum; library scan and grouping
scripts/preset-bench.sh [starter|full] [--limit 100] [--size 1920x1080] [--ahead]
                                                 # every preset rendered off screen, one CSV line each
samply record target/profiling/examples/preset_bench --limit 20
                                                 # the same under a sampling profiler (or perf record -g)
```

The `profiling` profile is the release build with line tables and symbols, so profilers show
functions and lines. The preset bench plays a fixed piece of music at a fixed clock and writes
per preset: the frames per second CPU and GPU reach side by side, the load, the first frame
(shaders compiled), the longest frame of the blend from the preset before, and the mean and 95th
percentile per frame of the CPU, of the wall clock from submit to done, and of the GPU's own time
from timestamp queries where the adapter has them. With `--ahead` it prepares each preset before
its load, as the app does outside the browser while the preset before plays (the time it took in
`prepare_ms`); load and first frame are then what is left for the switch. Criterion compares with a saved run:
`-- --save-baseline main` on one commit, `-- --baseline main` on the next.

The workflow "Profile" (started by hand under Actions) runs both on Linux (x86-64 and ARM),
macOS and Windows: the benches against a baseline on the same runner, the preset bench with
the starter or the full collection. Its runners have no GPU (lavapipe, the virtual Metal device,
WARP): compare its runs with each other, not with phones.
