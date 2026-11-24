# Analysis parity corpus

Reference data for the `foci-trace-analysis` port of the Python analyzer. The goldens were generated
from the Python baseline at commit `fbc8ee5` and stay as the parity oracle. The Python analyzer
(`python/foci_trace/`) and the scripts that produced the goldens (`dump_reference.py`,
`gen_rules.py`, `cut_capture.py`) are deleted from the tree; they live in git history at `fbc8ee5`.

| File | Purpose |
|---|---|
| `inventory.md`, `rules.toml` | Parity inventory of report fields and the comparison rules. |
| `fixtures.toml`, `selection.md` | Fixture manifest and the record of why each capture was chosen. |
| `real/*.cap`, `real/*.json` | Capture slices and their goldens. |
| `synthetic/*.cap`, `synthetic/*.json` | Generated captures for what no real capture shows, and their goldens. |

## Regenerating the goldens

The scripts are no longer in the tree. Restore them from `fbc8ee5` into a scratch checkout (or
temporarily into this one) and run them there:

```sh
git checkout fbc8ee5 -- python tests/corpus/analysis/dump_reference.py \
    tests/corpus/analysis/gen_rules.py tests/corpus/analysis/cut_capture.py
cargo build --release -p foci-trace           # decoder: target/release/foci-trace
export FOCI_TRACE_BIN=$PWD/target/release/foci-trace
export FOCI_TRACE_BIN_COMMIT=$(git rev-parse fbc8ee5)   # or pass --decoder-commit
cd tests/corpus/analysis
python dump_reference.py real/v22-row6-clean.cap real/v22-row6-alt-config.json \
    --fixture v22-row6-alt-config
```

The decoder at `fbc8ee5` is the one that produced the goldens; building the current `foci-trace`
may decode differently, so prefer a full checkout of `fbc8ee5` when exact reproduction matters.
Remove the restored files afterwards (`git rm -rf --cached` and delete, or `git checkout HEAD --`).

`--fixture NAME` takes the capture-specific thresholds and expectation from `fixtures.toml`; the
output is `real/NAME.json` by convention, and the capture is the fixture's `capture` entry. The
example above is the exact invocation for the `v22-row6-alt-config` golden; repeat it with each
fixture's own capture and name.

`provenance.decoder_commit` is the commit the decoder binary was built from, taken from
`--decoder-commit` or `FOCI_TRACE_BIN_COMMIT`. `provenance.decoder_sha256` identifies the binary
itself. `provenance.python_commit` is the last commit that touched `python/`.

## Rules for empty containers

`rules.toml` has a rule for each leaf field and for each list or dictionary element (`[]` paths).
A container that is empty in a golden has no leaf, so it has no `[]` row; only the container's own
path appears, and the comparison is simply that the Rust output is also empty there.

## cut_capture.py

The large real captures were sliced with `cut_capture.py` (from `fbc8ee5`):
`cut_capture.py CAPTURE OUT.cap --window A:B [--window C:D] [--keep-tail]` keeps the file header,
the device tables and the contiguous firmware records whose host receive time is within each window.
`selection.md` records the acceptance check for each slice.

## Synthetic captures

`synthetic/*.cap` are written by `foci-trace/tests/synthetic_corpus.rs` from the frame builders in
`foci-trace-analysis` (`test_support`); the test fails when a committed file differs from its
scenario, and `FOCI_REGENERATE_SYNTHETIC=1 cargo test -p foci-trace --test synthetic_corpus` rewrites
them. Frame layouts are the builders', checked against `proto::decode_frame`, `decode --jsonl` and the
firmware byte vectors by `synthetic_builders.rs` and `builder_decode.rs`.

Goldens next to each capture are of two kinds:

- Python goldens (`dump_reference.py ... --fixture NAME`, the same invocation as the real ones, run
  with the decoder built from the commit named in `provenance.decoder_commit`), for fixtures where the
  Python analyzer's behaviour is the expectation. Error fixtures (`expect = { error = ... }`) record
  the expected error kind and what Python did (`python_error`).
- Hand-written goldens (`hand_written = true` in `fixtures.toml`) for behaviour the port changes on
  purpose: duplicate and late frames, host loss, the sequence-gap fields and boot-aware commissioning.
  They hold a `reason` and an `expected` map from JSON pointers (into the Python-shaped report, with
  `/devices/N/duplicate_frames` and `/devices/N/host_loss/*` for the Rust-only counters) to exact values,
  plus `expected_contains` pointers whose array must hold a string with the given substring.
