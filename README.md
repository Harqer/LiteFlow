# LiteFlow — Private, Offline AI Voice Dictation for Linux

**Speak anywhere you type.** LiteFlow is a system-wide English speech-to-text application for Linux desktops, written in Rust and powered by NVIDIA Parakeet Unified 0.6B. Dictate into your focused text editor, IDE, browser, AI chat, email composer or terminal without sending microphone audio to a cloud transcription service.

Unlike a hosted speech recognition API, LiteFlow runs automatic speech recognition (ASR) directly on your computer using a single quantized model and CPU inference. It preserves punctuation and capitalization, inserts text without pressing Enter, and requires no subscription, API key, Python inference environment, GPU or ongoing internet connection.

**Platform:** Linux x86-64, X11 (tested on Linux Mint XFCE). Wayland and other operating systems are not supported by this build. Text insertion requires an application that accepts the configured paste shortcut; secure fields and custom widgets may behave differently.

## Why Parakeet instead of Whisper or Moonshine?

Accuracy comes first, followed by response time and resource consumption. NVIDIA Parakeet Unified English 0.6B combines a FastConformer encoder with an RNN-T decoder. LiteFlow uses its offline INT8 ONNX export to decode complete utterances rather than sacrificing context for early partial text.

### Published English speech recognition benchmark (October 22, 2026)

| Model | Held-out audiobook WER ↓ | FLEURS WER ↓ | CPU real-time factor ↓ | Peak memory |
|---|---:|---:|---:|---:|
| **Parakeet Unified 0.6B** | **3.2%** | **6.3%** | 0.21 | 1.2 GB |
| Parakeet TDT 0.6B v3 | 3.8% | 9.0% | 0.11 | 1.1 GB |
| Whisper Small.en | 4.3% | 6.3% | 0.43 | 1.4 GB |
| Nemotron 3.5 Streaming 0.6B | 5.3% | 13.7% | 0.37 | 1.5 GB |
| Moonshine Base | 5.9% | 15.1% | 0.05 | 378 MB |
| Moonshine Tiny | 6.5% | 13.2% | 0.06 | 584 MB |
| Whisper Tiny | 8.3% | 11.7% | 0.07 | 521 MB |

Source: [QUILL real-speech benchmark, 2026-10-22](https://quillforall.org/docs/dictation-real-speech-benchmark-2026-10-22.html). One CPU thread, Windows 11, Intel Core Ultra 7 265H, 64 GB RAM; 101 held-out English audiobook recordings and 200 FLEURS English recordings. These are third-party measurements, not LiteFlow Linux measurements.

Parakeet Unified had about 51% fewer word errors than Moonshine Tiny on the held-out set, at the cost of more compute and memory. RTF is compute time divided by speech duration; below 1.0 means faster than the audio's duration, not necessarily instant text insertion.

NVIDIA's [official model card](https://huggingface.co/nvidia/parakeet-unified-en-0.6b) also reports offline WER of 5.91% versus 6.04% for Parakeet TDT v2 and 6.92% for Nemotron Speech Streaming on its OpenASR evaluation. Different datasets, runtimes and quantization can change rankings; no universal accuracy claim is made.

### Actual LiteFlow terminal benchmark (Linux Mint, December 2026)

One installation smoke test using the pinned Parakeet human-speech WAV and a single CPU inference thread produced the following observed results (rounded; paths and transcript omitted):

```text
Engine                  parakeet-unified-en-0.6b-int8
Mode                    offline-final
Audio duration          7.435 s
Model load + warmup     27.110 s
ASR compute             5.541 s
Stop-to-raw-final       5.541 s
Compute RTF             0.7453
Peak process RSS        867.7 MiB
CPU threads             1
Speech recognition      PASS (nonempty transcript)
```

A subsequent running-daemon status check reported approximately 795 MiB resident memory and 3.57 ms control-socket round-trip time. Socket latency is not transcription latency. The daemon keeps the model resident to avoid repeating cold initialization. The single-clip smoke test does not establish WER or a typical/p95 response time. Two-thread performance and accuracy on diverse live dictation remain to be measured.

## Install LiteFlow

The Parakeet implementation currently lives on [feat/parakeet-unified](https://github.com/Harqer/LiteFlow/tree/feat/parakeet-unified) ([PR #2](https://github.com/Harqer/LiteFlow/pull/2)). You need access to the repository, an X11 desktop, and Git. A prebuilt install also needs the authenticated GitHub CLI (`gh`). Run as a normal desktop user; the installer uses sudo only for missing system dependencies.

```bash
git clone --branch feat/parakeet-unified https://github.com/Harqer/LiteFlow.git
cd LiteFlow
```

Already have a checkout? From that directory:

```bash
git fetch origin feat/parakeet-unified
git switch feat/parakeet-unified
git pull --ff-only
```

### Option A: Prebuilt executable (recommended)

The [verified Linux CI run](https://github.com/Harqer/LiteFlow/actions/runs/48143527116) passed Rust tests, compilation and a real Parakeet inference smoke test. Use its executable to avoid large local Cargo build caches:

```bash
gh run download 48143527116 -R Harqer/LiteFlow \
  -n liteflow-parakeet-linux-x86_64 -D prebuilt
chmod +x prebuilt/liteflow-rust
LITEFLOW_PREBUILT="$PWD/prebuilt/liteflow-rust" bash install.sh
```

CI artifacts have a three-day retention period. If this artifact expires, use a newer successful Parakeet build matching your checkout or build from source below. Do not use an unrelated executable.

### Option B: Build from source

Install stable Rust via [rustup](https://rustup.rs/) if needed. Then:

```bash
CARGO_BUILD_JOBS=2 bash install.sh
```

The installer checks disk space, installs missing dependencies, runs locked Rust tests and compiles the release executable. Both installation paths download the same four pinned files directly, resume incomplete transfers, verify expected byte sizes and run a real speech smoke test before replacing the executable. Model weights total 663,043,117 bytes (632.3 MiB); the executable, test WAV and dependencies use additional space. No alternative models are downloaded. Source builds require substantially more temporary space.

## Start, stop and use voice dictation

### Start the application

The installer attempts to start LiteFlow and enables XFCE login autostart. Check the current daemon before launching a second instance:

```bash
~/.local/bin/liteflow-rust status
```

If it is not running, start it once:

```bash
LITEFLOW_THREADS=2 nohup ~/.local/bin/liteflow-rust-daemon >/dev/null 2>&1 &
```

Check the latest log until a new readiness event appears; Ctrl+C exits only the log viewer:

```bash
tail -n 5 -f ~/.local/state/liteflow-rust/daemon.log
```

Then run `~/.local/bin/liteflow-rust status`. A healthy daemon reports `"status":"idle"` and `"engine":"parakeet-unified-en-0.6b-int8"`. Two threads are a configurable starting point, not a measured optimum; default is one.

### Dictate into any compatible X11 text editor or application

1. Focus the text field where you want your words inserted.
2. Press **Ctrl+Alt+D** to start recording (the installer attempts to register this XFCE shortcut).
3. Speak naturally.
4. Press **Ctrl+Alt+D** again to transcribe and paste the result.

On an existing installation with the separately configured `liteflow-ptt` global listener, **hold F9, speak, release F9** instead. This listener is not bundled by the current Parakeet installer; a fresh install uses the toggle shortcut above. To configure F9 as a toggle on a fresh XFCE install, use Keyboard > Application Shortcuts and assign the absolute path of `~/.local/bin/liteflow-rust` followed by `toggle`. Avoid binding both toggle and push-to-talk to the same key.

### Stop the application and release model memory

```bash
~/.local/bin/liteflow-rust quit
```

### Optional F8 start/stop shortcut (XFCE)

Create a local launcher. This is an optional user setup step, not a bundled command:

```bash
cat > ~/.local/bin/liteflow-toggle <<'EOF'
#!/usr/bin/env bash
bin="$HOME/.local/bin/liteflow-rust"
if pgrep -u "$UID" -x liteflow-rust >/dev/null; then
    "$bin" quit >/dev/null 2>&1 &&
        notify-send "LiteFlow" "Dictation stopped"
else
    notify-send "LiteFlow" "Loading Parakeet..."
    LITEFLOW_THREADS=2 nohup "$HOME/.local/bin/liteflow-rust-daemon" </dev/null >/dev/null 2>&1 &
fi
EOF
chmod +x ~/.local/bin/liteflow-toggle

# Inspect the key first; don't overwrite another application's shortcut.
xfconf-query -c xfce4-keyboard-shortcuts -p /commands/custom/F8
```

If F8 is unassigned, register it:

```bash
xfconf-query -c xfce4-keyboard-shortcuts \
  -p /commands/custom/F8 -n -t string \
  -s "$HOME/.local/bin/liteflow-toggle"
```

If F8 is already assigned, choose another key in XFCE Settings. Press once to load, wait for readiness, and press again when idle to unload. Avoid repeated presses during initialization or inference. For manual startup only, disable login autostart:

```bash
rm -f ~/.config/autostart/liteflow-rust.desktop
```

### Terminal controls

```bash
~/.local/bin/liteflow-rust status
~/.local/bin/liteflow-rust toggle
~/.local/bin/liteflow-rust start
~/.local/bin/liteflow-rust stop
~/.local/bin/liteflow-rust cancel
~/.local/bin/liteflow-rust devices
~/.local/bin/liteflow-rust quit
```

Use global shortcuts for dictation into another application: manual start captures the currently focused window, and switching windows before stop causes clipboard-only output.

## Privacy and security

- All speech inference runs locally. No hosted ASR, external LLM, API key or subscription is used.
- Microphone capture opens only while dictating; audio is buffered in RAM rather than written to recordings on disk.
- The daemon listens on a permission-restricted local Unix socket, not a network port.
- Text is inserted only if the same top-level X11 window remains focused; otherwise it is copied for manual paste. The exact field within a window cannot be verified.
- Clipboard contents are replaced. Clipboard managers and receiving applications may retain or transmit the transcript; LiteFlow cannot control their privacy policies.
- Live daemon telemetry records timing and signal statistics, not transcript text. Explicit benchmark/probe commands can display or save transcripts locally.
- Downloads and system package installation need internet access; offline operation begins once setup completes.

## Developer architecture: how local voice-to-text works

```text
Global shortcut / CLI
    -> Local Unix socket -> persistent Rust daemon
    -> PulseAudio / PipeWire capture (CPAL fallback)
    -> Bounded SPSC ring buffer -> stable channel selection / gain
    -> In-memory utterance -> quiet-boundary segmentation if needed
    -> Sherpa-ONNX 2.0.3 -> native ONNX CPU inference
    -> Parakeet Unified INT8 -> punctuation-preserving text
    -> X11 focus check -> clipboard + paste shortcut
```

Rust handles orchestration and audio capture without a garbage-collected runtime. Sherpa-ONNX supplies native inference bindings; neural-network kernels are not reimplemented in Rust. This preserves the existing low-overhead desktop integration rather than claiming a language alone improves WER.

The decoder receives full utterances up to 30 seconds. Longer dictations split near a quieter boundary between 25 and 30 seconds; the session limit is 120 seconds, with explicit failure rather than silent truncation. The selected ONNX export is offline-final, not live streaming, despite the upstream model supporting both modes. No extra VAD or generative text rewriting model is installed. Terminal text is flattened and no Enter is sent.

### Reproduce terminal benchmarks

One lightweight inference check on the bundled human-speech fixture:

```bash
~/.local/bin/liteflow-rust quit
LITEFLOW_THREADS=1 ~/.local/bin/liteflow-rust bench --fast \
  "${XDG_DATA_HOME:-$HOME/.local/share}/liteflow-rust/samples/parakeet-0.wav"
```

Only run quit if the daemon is active. For a controlled accuracy/latency comparison, prepare multiple real WAV files and a JSON filename-to-reference transcript map, then:

```bash
LITEFLOW_REPEATS=1 ~/.local/bin/liteflow-rust-benchmark \
  --references references.json sample.wav another.wav
```

The benchmark script measures one and two threads, paced and unpaced replay, WER against supplied references, stop-to-final latency, CPU use and peak memory. Use more diverse recordings and repetitions for meaningful percentiles. Offline first-partial metrics describe the final hypothesis, not streaming response. Benchmark results are saved under the private XDG state directory. Restart the daemon afterward if needed.

### Troubleshooting

```bash
~/.local/bin/liteflow-rust status
pgrep -af 'liteflow-rust'
ss -xlp | grep liteflow
tail -n 20 ~/.local/state/liteflow-rust/daemon.log
pactl get-source-volume @DEFAULT_SOURCE@
```

If installation reports a readiness failure after successful inference, inspect the daemon status and log before launching again. A duplicate-daemon error may mean another instance already owns the control socket. Do not delete a live socket or redownload model weights unnecessarily. This startup race has been observed and is not yet fixed in the application.

If recognition is poor, check the selected microphone and input saturation; distorted audio cannot be recovered merely by switching models. `liteflow-rust probe 7` tests the microphone locally and prints recognized text. Use explicit audio source/channel settings when needed (see `src/main.rs`: `LITEFLOW_AUDIO_BACKEND`, `LITEFLOW_PULSE_SOURCE`, `LITEFLOW_PULSE_CHANNEL`, `LITEFLOW_INPUT_DEVICE`, `LITEFLOW_INPUT_CHANNEL`, `LITEFLOW_GAIN`).

## Upstream resources

- [NVIDIA Parakeet Unified English 0.6B model and license](https://huggingface.co/nvidia/parakeet-unified-en-0.6b) (NVIDIA Open Model License).
- [Pinned Sherpa-ONNX INT8 model files](https://huggingface.co/csukuangfj2/sherpa-onnx-nemo-parakeet-unified-en-0.6b-int8-non-streaming/tree/8c3a10fb13408c7a7054f6898958bf1c64a8d6c7).
- [Sherpa-ONNX](https://github.com/k2-fsa/sherpa-onnx) and [Rust API 2.0.3](https://docs.rs/sherpa-onnx/2.0.3/sherpa_onnx/).
- [QUILL real-speech benchmark](https://quillforall.org/docs/dictation-real-speech-benchmark-2026-10-22.html).
