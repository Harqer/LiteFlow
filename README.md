# LiteFlow — Parakeet offline English dictation (Linux X11)

Native Rust daemon, Sherpa-ONNX 2.0.3, and one pinned NVIDIA Parakeet Unified English 0.6B INT8 model. The model has 663,043,117 bytes (632.3 MiB) of required files; the native runtime and compiler caches are separate. No Python inference, cloud service, secondary model, or generative rewrite. Audio stays in memory.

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

This exact quantized export has not been evaluated on your voice. The selected Sherpa export supports offline recognition only. The old model is retained only for rollback and may be removed after the new binary is accepted. Do not delete unrelated caches or models. After verifying the new daemon, `cargo clean` removes this project's compiler output (not the installed binary).

Model: https://huggingface.co/csukuangfj2/sherpa-onnx-nemo-parakeet-unified-en-0.6b-int8-non-streaming/tree/8c3a10fb13408c7a7054f6898958bf1c64a8d6c7
Rust API: https://github.com/k2-fsa/sherpa-onnx/blob/master/rust-api-examples/examples/nemo_parakeet.rs

## Low-storage setup using a prebuilt executable

After the Parakeet Linux build passes, download its `liteflow-parakeet-linux-x86_64` artifact from the matching branch's GitHub Actions run. Extract it, make it executable, and run `LITEFLOW_PREBUILT=/absolute/path/to/liteflow-rust bash install.sh` from this branch's checkout. This avoids building locally. Only one model is downloaded; no Python environment is required. Installer smoke testing is still mandatory. Keep the previous installation until desktop dictation is verified.
