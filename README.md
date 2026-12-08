# LiteFlow — Private, Offline AI Voice Dictation for Linux

LiteFlow is a system-wide English speech-to-text application for Linux desktops, written in Rust and powered by NVIDIA Parakeet Unified 0.6B. Dictate into your focused text editor, IDE, browser, AI chat, email composer or terminal without sending microphone audio to a cloud transcription service.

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

## Install

Linux x86-64, X11, XFCE. Run as your desktop user (sudo is only used for missing apt dependencies).

```bash
git clone https://github.com/Harqer/LiteFlow.git
cd LiteFlow
bash install.sh
```

For a source build, install stable Rust via [rustup](https://rustup.rs/) first. To avoid a local compilation, download the `liteflow-parakeet-linux-x86_64` artifact from a successful **matching revision** of the [Linux build](https://github.com/Harqer/LiteFlow/actions), then:

```bash
gh run download RUN_ID -R Harqer/LiteFlow \
  -n liteflow-parakeet-linux-x86_64 -D prebuilt
chmod +x prebuilt/liteflow-rust
LITEFLOW_PREBUILT="$PWD/prebuilt/liteflow-rust" bash install.sh
```

Replace RUN_ID with the successful run ID. Artifacts expire after three days. The installer reuses existing model files of the expected sizes, smoke-tests inference, installs the executable and launchers, migrates the old F9 listener, and registers F8. It does not start the model at login. If F8 already belongs to another application, the installer reports the conflict rather than silently replacing that binding.

## Keyboard controls

| Key | Action |
|---|---|
| F8 | Start LiteFlow and load Parakeet; wait for the ready notification. |
| F9 (hold) | Record into the currently focused application. |
| F9 (release) | Transcribe locally and paste. |
| F8 again | Stop LiteFlow and release model memory and the F9 grab. |

F9 is registered natively by the Rust daemon, not by an external executable. It is available only while LiteFlow is running. Startup verifies the model, X11 key grab and floating indicator before issuing one readiness notification. The 52-pixel draggable circular indicator stays above the desktop without taking keyboard focus. Its five bars reflect actual microphone RMS while recording; an animated arc shows model loading or transcription; it returns to a static waveform after paste dispatch. A brief amber clipboard symbol indicates manual paste is needed, and a red exclamation indicates an error. Drag it to relocate it; the position is saved locally. F8 shutdown removes the indicator. Routine recording, transcription and shutdown do not generate desktop notifications. The default F8 launcher uses two CPU threads (configurable through LITEFLOW_THREADS). If the model is loading or transcribing, F8 leaves that operation intact; the indicator shows the busy state.

To check the current state or control the daemon manually:

```bash
~/.local/bin/liteflow-rust status
~/.local/bin/liteflow-toggle
~/.local/bin/liteflow-rust start
~/.local/bin/liteflow-rust stop
~/.local/bin/liteflow-rust cancel
~/.local/bin/liteflow-rust quit
```

Status reports loading, ready (idle), recording, transcribing, stopping or stopped. The optional Ctrl+Alt+D recording toggle from an older installation can coexist, but cannot interrupt a recording owned by F9. No terminal is needed for normal operation.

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
XFCE F8 -> launcher -> persistent Rust daemon
    -> X11 F9 key grab / local Unix socket control thread / native X11 indicator
    -> single model/audio worker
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

If installation reports a readiness failure after successful inference, inspect the daemon status and log before launching again. A duplicate-daemon error means the daemon ownership lock or an older live socket is in use. Do not remove a live socket or redownload model weights. The current daemon uses a lifetime lock and releases the X11 grab when it exits. If F9 is already grabbed by another app, startup fails explicitly.

If recognition is poor, check the selected microphone and input saturation; distorted audio cannot be recovered merely by switching models. `liteflow-rust probe 7` tests the microphone locally and prints recognized text. Use explicit audio source/channel settings when needed (see `src/main.rs`: `LITEFLOW_AUDIO_BACKEND`, `LITEFLOW_PULSE_SOURCE`, `LITEFLOW_PULSE_CHANNEL`, `LITEFLOW_INPUT_DEVICE`, `LITEFLOW_INPUT_CHANNEL`, `LITEFLOW_GAIN`).

## Upstream resources

- [NVIDIA Parakeet Unified English 0.6B model and license](https://huggingface.co/nvidia/parakeet-unified-en-0.6b) (NVIDIA Open Model License).
- [Pinned Sherpa-ONNX INT8 model files](https://huggingface.co/csukuangfj2/sherpa-onnx-nemo-parakeet-unified-en-0.6b-int8-non-streaming/tree/8c3a10fb13408c7a7054f6898958bf1c64a8d6c7).
- [Sherpa-ONNX](https://github.com/k2-fsa/sherpa-onnx) and [Rust API 2.0.3](https://docs.rs/sherpa-onnx/2.0.3/sherpa_onnx/).
- [QUILL real-speech benchmark](https://quillforall.org/docs/dictation-real-speech-benchmark-2026-10-22.html).
