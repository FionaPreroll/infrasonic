# Patched opus-decoder 0.1.1

Copy of [opus-decoder 0.1.1](https://crates.io/crates/opus-decoder)
(<https://github.com/TadeuszWolfGang/Rusopus>, MIT OR Apache-2.0) with two fixes, used through
`[patch.crates-io]` in the workspace `Cargo.toml`. Remove this directory and the patch entry
once a release upstream contains equivalent fixes.

1. `src/celt/mdct.rs`, `MdctBackward::backward`: the forward FFT was an O(n²) DFT
   (`flat_fft_forward` in `src/celt/kiss_fft.rs`, now removed), with a `sin_cos` and a modulo
   for every term. It now uses `rustfft` (already in the workspace through `rubato`): 30 s of
   stereo at 450 kbit/s decode in 0.15 s instead of 1.8 s (x86-64, release build; the original
   took about 7× longer still), and the output differs by at most 3e-5. With the DFT, a 32-bit
   ARM Fire TV decoded slower than real time.
2. `src/celt/vq.rs`, `extract_collapse_mask`: `1u8 << i` overflowed for `i >= 8` on malformed
   input (found by `fuzz/` target `decode`). Bits beyond the eighth are now dropped, as in
   libopus where the mask is truncated to `unsigned char`.

Only `src/`, `Cargo.toml` and `README.md` are copied; the crate's tests live upstream.
