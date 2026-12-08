# LiteFlow — compact offline English dictation (Linux X11)

Native Rust daemon, Sherpa-ONNX 2.0.3, and one pinned Moonshine Tiny English quantized model (2026-02-27). The model has about 44.2 MB of required files; the native runtime and compiler caches are separate. No Python inference, cloud service, secondary model, or generative rewrite. Audio stays in memory.

## Install on Linux Mint XFCE (x86_64)

Run `bash install.sh` as your normal desktop user. The script checks free space, installs missing system dependencies only, runs locked Rust tests and release build, downloads just the required model files and one speech fixture if needed, and requires a real nonempty inference result before replacing the installed executable. It retains the previous model directory for rollback. A source build needs significantly more temporary space than the model itself; the free-space floor is not a guaranteed maximum.

The installer retains the existing shortcut and attempts to register Ctrl+Alt+D without overwriting an existing binding. To use another key, configure XFCE Keyboard > Application Shortcuts to run `~/.local/bin/liteflow-rust toggle` using the full absolute path. Existing external push-to-talk scripts may use `start` and `stop`.

## Dictation

Focus the intended text field, start recording, speak, then stop. The full utterance is decoded only after stop, with native capitalization and punctuation preserved. Utterances longer than 30 seconds are split near a relatively quiet boundary between 25 and 30 seconds. Maximum recording length is 120 seconds; exceeding the bound fails rather than silently losing audio. No live partial text is produced. The model remains loaded and warmed in the daemon.

Text is pasted only if the same top-level X11 window is still active; otherwise it is copied to the clipboard. This cannot verify the exact focused text field within a window. Terminal text is flattened and never auto-submitted. Clipboard managers may retain text; live daemon telemetry does not store transcripts. No microphone opens when idle. Wayland is not supported.

```bash
~/.local/bin/liteflow-rust status
~/.local/bin/liteflow-rust start
~/.local/bin/liteflow-rust stop
~/.local/bin/liteflow-rust cancel
~/.local/bin/liteflow-rust devices
~/.local/bin/liteflow-rust quit
```

If capture fails, inspect `~/.local/state/liteflow-rust/daemon.log` (or XDG_STATE_HOME), check the desktop microphone, and run `~/.local/bin/liteflow-rust probe 7`. The daemon uses the selected desktop PulseAudio/PipeWire source where available and falls back to CPAL. Explicit device/channel selection is supported by the existing environment variables. Default gain is unity. No destructive noise suppression or additional VAD model is installed.

## Accuracy and latency

```bash
~/.local/bin/liteflow-rust-benchmark --references references.json sample.wav another.wav
```

Provide manually checked reference text for each WAV in a JSON filename-to-transcript map. Compare word error rate on actual technical dictation and typical room noise. The benchmark reports stop-to-final latency, CPU/memory and inference real-time factor; first-partial metrics are retained for compatibility but offline decoding has no pre-final hypothesis. Benchmark output contains transcripts; live telemetry does not. Nonempty smoke inference alone is not an accuracy benchmark.

This exact February quantized export has not been shown to beat the previous Zipformer on your voice. Do not claim the July 2026 streaming-model benchmark for this offline export. The old model is retained only for rollback and may be removed after the new binary is accepted. Do not delete unrelated caches or models. After verifying the new daemon, `cargo clean` removes this project's compiler output (not the installed binary).

Model: https://huggingface.co/csukuangfj2/sherpa-onnx-moonshine-tiny-en-quantized-2026-02-27/tree/d1e6c30921780b8508d04b492dfb3ce8a51605d4
Rust API: https://github.com/k2-fsa/sherpa-onnx/blob/master/rust-api-examples/examples/moonshine_v2.rs
