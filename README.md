# foci-trace

Records the FOCI firmware's USB trace stream and decodes it offline.

Part of the [FOCI](https://github.com/foci-rs/foci) project, a Klipper/Kalico-compatible
MCU firmware family for STM32 boards with TMC4671 servo controllers.

## Status

Pre-1.0. The capture file format and the analyzer's output change without notice. This is
a development tool for the FOCI firmware, not a supported product.

## Capture

`foci-trace` is a Rust binary. It reads the trace interface that the FOCI firmware
exposes over USB, and writes the frames to a capture file.

```sh
cargo build --release
foci-trace list
foci-trace record --output capture.bin --duration-s 60
```

`--duration-s 0`, the default, records until SIGINT or SIGTERM. The recorder then drains
frames still in flight for `--drain-s` seconds (default 0.5) and flushes the file. Use
`--serial` to pick a board when several are attached, and `--ready-file` to get a marker
file once capture has started.

On most systems the recorder needs root to open the USB device. Without it the capture
may not start, and the output file can come out empty.

## Decode

`foci-trace decode --jsonl capture.bin` writes one JSON object per frame, for ad-hoc inspection
with `jq` or scripts.

## Analyze

```sh
foci-trace analyze capture.bin
```

It prints a summary of the capture: motion segments, tracking lag, contour error, and the
commissioning runs. Run it with `--help` for the full option list, including the CoreXY motor
selectors and the JSON output switch. Exit status is 0 on success, 1 when the analysis fails
(protocol below v20, or a device selector that matches no or several devices) and 2 for unreadable
input or a usage error.

The analyzer lives in the `foci-trace-analysis` crate. The earlier Python analyzer and the scripts
that produced the parity goldens in `tests/corpus/analysis/` are in git history at commit
`fbc8ee5`; see `tests/corpus/analysis/README.md` to regenerate the goldens.

## Tests

```sh
cargo test --workspace
```

## License

Licensed under either of [Apache License 2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT), at
your option.
