# Analysis parity corpus

Reference data for porting the Python analyzer (`python/foci_trace/{analyze,tracking_lag,contour,
commissioning}.py`) to `foci-trace-analysis`. Everything here is generated from the Python baseline
and exists until that Python is deleted; the generator scripts are deleted with it.

| File | Purpose |
|---|---|
| `dump_reference.py` | Runs `analyze_capture` over one capture and writes the golden JSON. |
| `cut_capture.py` | Cuts a slice out of a large capture (see below). |
| `gen_rules.py` | Generates `rules.toml` from `inventory.md`. |
| `inventory.md`, `rules.toml` | Parity inventory of report fields and the comparison rules. |
| `fixtures.toml`, `selection.md` | Fixture manifest and the record of why each capture was chosen. |
| `real/*.cap`, `real/*.json` | Capture slices and their goldens. |

## Regenerating the goldens

The goldens were generated with the Python analyzer and decoder as of commit `fbc8ee5`. Regenerate
from a checkout of that commit (or any commit with the same `python/` and decoder):

```sh
git checkout fbc8ee5
cargo build --release -p foci-trace           # decoder: target/release/foci-trace
export FOCI_TRACE_BIN=$PWD/target/release/foci-trace
export FOCI_TRACE_BIN_COMMIT=$(git rev-parse HEAD)   # or pass --decoder-commit
cd tests/corpus/analysis
python dump_reference.py real/v22-row6-clean.cap real/v22-row6-alt-config.json \
    --fixture v22-row6-alt-config
```

`--fixture NAME` takes the capture-specific thresholds and expectation from `fixtures.toml`; the
output is `real/NAME.json` by convention, and the capture is the fixture's `capture` entry. The
example above is the exact invocation for the `v22-row6-alt-config` golden; repeat it with each
fixture's own capture and name.

`provenance.decoder_commit` is the commit the decoder binary was built from, taken from
`--decoder-commit` or `FOCI_TRACE_BIN_COMMIT`. When neither is given the script records
`assumed:<repo HEAD>`, which is only correct if the binary was built from that HEAD.
`provenance.decoder_sha256` identifies the binary itself. `provenance.python_commit` is the last
commit that touched `python/`.

## Rules for empty containers

`rules.toml` has a rule for each leaf field and for each list or dictionary element (`[]` paths).
A container that is empty in a golden has no leaf, so it has no `[]` row; only the container's own
path appears, and the comparison is simply that the Rust output is also empty there.

## cut_capture.py

`cut_capture.py CAPTURE OUT.cap --window A:B [--window C:D] [--keep-tail]` keeps the file header,
the device tables and the contiguous firmware records whose host receive time is within each window,
in seconds after the first firmware record. Sequence numbers stay contiguous inside a window; two
windows leave one sequence gap at the junction (used only for the truncated-tail slice, whose 956 MB
source has its commissioning at the start and its truncated tail at the end). A slice must contain a
metadata frame and is accepted only when every required outcome of the full capture is still
non-empty in the slice's golden (`selection.md` records the check). Captures that are small enough
are committed whole.
