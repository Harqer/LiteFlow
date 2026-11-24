# LiteFlow Rust 0.2 — CPU-only English dictation (Linux X11)

Native Rust daemon using Sherpa-ONNX streaming Zipformer 20M INT8, CPAL audio capture, a bounded lock-free SPSC ring buffer, preloaded/warmed ASR, greedy decoding and explicit stop. No generative LLM, cloud service, or Python in the dictation runtime. Python 3 is used only for installation verification and benchmark reporting. The three model files total about 44 MB. Setup downloads Rust dependencies and native inference libraries separately. This is an experimental source release, not a compiled or desktop-validated binary.

## Installation (Linux Mint XFCE, x86_64, X11)

1. Install stable Rust if needed: https://rustup.rs/ . Run `source ~/.cargo/env` after installing Rust.
2. Extract the ZIP, enter `liteflow-rust`, and run `bash install.sh` as your normal user. It requests sudo only for apt dependencies. Build jobs default to 2; set `CARGO_BUILD_JOBS=1` on a very low-memory machine.
3. The installer compiles, runs Rust unit tests, downloads the pinned model and human speech samples, and requires a nonempty real ASR result before installing. It creates an XFCE autostart entry and attempts to register Ctrl+Alt+D (without overwriting an existing binding). It starts the daemon if a desktop session is available.
4. If shortcut registration fails, open XFCE Settings > Keyboard > Application Shortcuts, add `/home/YOUR_USERNAME/.local/bin/liteflow-rust toggle` with your chosen key. `~/.local/bin` may need adding to PATH for terminal use.

## Dictation

Focus the intended app (e.g. Firefox or Zed), press Ctrl+Alt+D, speak, press Ctrl+Alt+D again. It copies the recognized text to the clipboard and sends Ctrl+V, only if the same top-level X11 window is active. If focus changes it copies only. Clipboard contents are replaced; clipboard managers may retain transcripts. The daemon does not store transcript text in logs. Avoid switching fields within the same window; the tool cannot identify a specific text field. No microphone is opened when idle. No GUI tray/recording indicator in this version. Use `status` to check. Ctrl+V works in ordinary editors; for terminals use manual paste or launch the daemon with `LITEFLOW_PASTE_KEY=ctrl+shift+v`. Wayland is not supported. Spoken punctuation commands: insert period, insert comma, insert question mark, insert exclamation mark, insert colon, insert new line. Punctuation/capitalization is deterministic, not grammar rewriting.

```bash
~/.local/bin/liteflow-rust status
~/.local/bin/liteflow-rust start
~/.local/bin/liteflow-rust stop
~/.local/bin/liteflow-rust cancel
~/.local/bin/liteflow-rust devices
~/.local/bin/liteflow-rust quit
```

`start` / `stop` run without needing the shortcut, but paste targets the initially focused window. To restart: `nohup ~/.local/bin/liteflow-rust-daemon >/dev/null 2>&1 &`. If the microphone fails with a fixed 20 ms buffer, restart with `LITEFLOW_DEFAULT_BUFFER=1 ~/.local/bin/liteflow-rust-daemon`. ALSA may require selecting an appropriate default device. Check `echo $XDG_SESSION_TYPE` (expected x11), `~/.local/bin/liteflow-rust devices`, and the daemon log. For input/output debugging: `tail -f "${XDG_STATE_HOME:-$HOME/.local/state}/liteflow-rust/daemon.log"`.

## Validate speed in milliseconds

```bash
~/.local/bin/liteflow-rust quit  # optional: free resident model memory during benchmarking
~/.local/bin/liteflow-rust-benchmark
```

The script tests 1 and 2 inference threads, in real-time-paced and unpaced WAV modes, three repetitions per WAV. It writes JSONL and summary.txt in a private state directory. Repetitions are useful for latency variance, not independent accuracy samples. Set `LITEFLOW_REPEATS=10` for more repetitions. For a fair accuracy comparison supply several distinct, human-recorded mono 16-bit PCM WAV files, including technical vocabulary, ordinary sentences, and varied microphone conditions. Provide a JSON mapping from WAV filename to manually checked reference transcript, e.g. `{"sample.wav":"The quick brown fox"}`:

```bash
~/.local/bin/liteflow-rust-benchmark --references references.json sample.wav another.wav
```

- `first_partial_ms`: elapsed from replay start or daemon start-command receipt to first nonempty ASR hypothesis. This includes leading silence and audio buffering, not speech-onset-to-word delay; it may first occur during finalization. `first_text_before_finalize` identifies streaming output before finalization. No live partial UI is implemented.
- `first_partial_audio_fed_ms`: amount of audio supplied when first hypothesis appears, not a measured latency.
- `stop_to_raw_final_ms`: paced WAV end (or daemon stop-command acceptance) to final recognized text, including decoder backlog and flush. Fast mode measures only end-of-feed flush. Upstream-style 300 ms zero padding is fed immediately, not slept through.
- `stop_to_dispatch_ms`: daemon stop-command acceptance to completion of clipboard/paste dispatch, not target app rendering confirmation. Terminal client also reports socket roundtrip. Keyboard shortcut processing and target app render time are outside daemon measurements.
- `asr_compute_ms`: accumulated wall time of feed/decode/finalization, not audio duration. `rtf_compute` divides that by audio duration. CPU percent is normalized to one logical core; it may exceed 100. `peak_rss_kib` is Linux process high-water mark including model warmup; child clipboard processes are excluded.
- Accuracy: WER only when reference text is provided; empty hypotheses fail the run rather than making it appear faster. Benchmark JSON contains transcripts; logs from live daemon contain metrics only.

After benchmark, start the daemon again. Then test the real keyboard shortcut in a text editor and inspect the log for live metrics. Targets to evaluate, not guaranteed: p95 stop-to-paste-dispatch <=200 ms, p95 first partial <=500 ms on clips with little leading silence, peak process RSS <=300 MiB. Record at least 20 diverse dictations for more useful tail statistics. Check that text actually appears; clipboard dispatch is not proof of insertion.

## Status of validation

The packaging environment lacked Rust/cargo and external network access. Source code was written against documented Sherpa-ONNX 2.0.3 and CPAL APIs; shell syntax checks and four benchmark-summary tests ran here. Rust compilation, Rust unit tests, audio capture, X11 insertion and real inference latency must be verified on target. Installer fails before installation if compilation/tests/inference fail. No measured performance results are claimed.

Upstream references: https://docs.rs/sherpa-onnx/2.0.3/sherpa_onnx/ ; https://github.com/k2-fsa/sherpa-onnx/tree/master/rust-api-examples ; https://huggingface.co/csukuangfj/sherpa-onnx-streaming-zipformer-en-20M-2023-02-17 ; https://docs.rs/cpal/0.15.3/cpal/ .
