# Analysis parity corpus

Reference data for porting the Python analyzer (`python/foci_trace/{analyze,tracking_lag,contour,
commissioning}.py`) to `foci-trace-analysis`. Everything here is generated from the Python baseline
and exists until that Python is deleted; the generator scripts are deleted with it.

| File | Purpose |
|---|---|
| `dump_reference.py` | Runs `analyze_capture` over one capture and writes the golden JSON. |
| `cut_capture.py CAPTURE OUT.cap --window A:B [--window C:D] [--keep-tail]` keeps the file header, the
device tables and the contiguous firmware records whose host receive time is within each window, in
seconds after the first firmware record. Sequence numbers stay contiguous inside a window; two windows
leave one sequence gap at the junction (used only for the truncated-tail slice, whose 956 MB source has
its commissioning at the start and its truncated tail at the end). A slice must contain a metadata frame
and is accepted only when every required outcome of the full capture is still non-empty in the slice's
golden (`selection.md` records the check). Captures that are small enough are committed whole.
