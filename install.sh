#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "${BASH_SOURCE[0]}")"
if [[ $(uname -s) != Linux || $(uname -m) != x86_64 ]]; then echo 'Installer targets x86_64 Linux.' >&2; exit 1; fi
if [[ $EUID == 0 ]]; then echo 'Run as your desktop user, not root.' >&2; exit 1; fi
sudo apt-get update
sudo apt-get install -y build-essential pkg-config libasound2-dev curl ca-certificates bzip2 xclip xdotool python3
if ! command -v cargo >/dev/null; then
  if [[ -f "$HOME/.cargo/env" ]]; then source "$HOME/.cargo/env"; fi
fi
if ! command -v cargo >/dev/null; then
  echo 'Rust is required. Install via https://rustup.rs/ (stable, default profile), then rerun this installer.' >&2
  exit 1
fi
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"
export RUSTFLAGS="${RUSTFLAGS:--C target-cpu=native}"
# Compile & run source tests before replacing a working installation.
cargo test --release --jobs "$CARGO_BUILD_JOBS"
cargo build --release --jobs "$CARGO_BUILD_JOBS"
name=sherpa-onnx-streaming-zipformer-en-20M-2023-02-17
data="${XDG_DATA_HOME:-$HOME/.local/share}/liteflow-rust"
model="$data/model"
mkdir -p "$model" "$data/samples" "$HOME/.local/bin" "${XDG_CONFIG_HOME:-$HOME/.config}/autostart"
files=(encoder-epoch-99-avg-1.int8.onnx decoder-epoch-99-avg-1.int8.onnx joiner-epoch-99-avg-1.int8.onnx tokens.txt)
for f in "${files[@]}"; do
  if [[ ! -s "$model/$f" ]]; then
    curl -fL --retry 3 --connect-timeout 20 "https://huggingface.co/csukuangfj/$name/resolve/d42f2d9f7ca24806fb667456a18a9f1b60f70d16/$f" -o "$model/$f.part"
    mv "$model/$f.part" "$model/$f"
  fi
done
# Genuine human speech fixtures, fetched only once. Failure is surfaced separately.
for n in 0 1 2; do
  if [[ ! -s "$data/samples/$n.wav" ]]; then
    if curl -fL --retry 2 --connect-timeout 20 "https://huggingface.co/csukuangfj/$name/resolve/d42f2d9f7ca24806fb667456a18a9f1b60f70d16/test_wavs/$n.wav" -o "$data/samples/$n.wav.part"; then
      mv "$data/samples/$n.wav.part" "$data/samples/$n.wav"
    else rm -f "$data/samples/$n.wav.part"; echo "Optional sample $n unavailable" >&2; fi
  fi
done
# Validate actual inference, not just loading: a real WAV must produce nonempty text.
if [[ ! -s "$data/samples/0.wav" ]]; then echo 'Required smoke-test WAV unavailable; refusing to activate unverified installation.' >&2; exit 1; fi
LITEFLOW_MODEL="$model" target/release/liteflow-rust bench --fast "$data/samples/0.wav" | tee "$data/install-smoke.jsonl"
python3 - "$data/install-smoke.jsonl" <<'PY'
import json, sys
rows=[json.loads(s) for s in open(sys.argv[1]) if s.strip().startswith('{')]
assert any(r.get('text','').strip() and r.get('decode_steps',0)>0 for r in rows), 'Speech smoke test failed'
PY
bin="$HOME/.local/bin/liteflow-rust"
if [[ -x "$bin" ]]; then "$bin" quit >/dev/null 2>&1 || true; fi
install -m 755 target/release/liteflow-rust "$bin"
install -m 755 benchmark.sh "$HOME/.local/bin/liteflow-rust-benchmark"
install -m 755 summarize.py "$data/summarize.py"
# XFCE starts this shell script once per login. It does not open the mic until requested.
cat > "$HOME/.local/bin/liteflow-rust-daemon" <<'LAUNCH'
#!/usr/bin/env bash
set -eu
state="${XDG_STATE_HOME:-$HOME/.local/state}/liteflow-rust"
mkdir -p "$state"
chmod 700 "$state"
umask 077
exec "$HOME/.local/bin/liteflow-rust" daemon >> "$state/daemon.log" 2>&1
LAUNCH
chmod 755 "$HOME/.local/bin/liteflow-rust-daemon"
cat > "${XDG_CONFIG_HOME:-$HOME/.config}/autostart/liteflow-rust.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=LiteFlow Rust Dictation
Exec="$HOME/.local/bin/liteflow-rust-daemon"
Terminal=false
X-GNOME-Autostart-enabled=true
DESKTOP
# Don't overwrite an existing shortcut (including LiteFlow v1).
if command -v xfconf-query >/dev/null && [[ -n ${DISPLAY:-} ]]; then
  prop='/commands/custom/<Primary><Alt>d'
  existing=$(xfconf-query -c xfce4-keyboard-shortcuts -p "$prop" 2>/dev/null || true)
  if [[ -z "$existing" ]]; then
    xfconf-query -c xfce4-keyboard-shortcuts -p "$prop" -n -t string -s "$bin toggle" || echo 'Set Ctrl+Alt+D manually in XFCE Keyboard > Application Shortcuts.'
  elif [[ "$existing" != "$bin toggle" ]]; then
    echo "Ctrl+Alt+D already assigned; set a different shortcut to $bin toggle manually."
  fi
fi
if [[ -n ${DISPLAY:-} && -n ${XDG_RUNTIME_DIR:-} ]]; then
  nohup "$HOME/.local/bin/liteflow-rust-daemon" </dev/null >/dev/null 2>&1 &
  # The client status request waits until model initialization completes.
  ready=0
  for _ in {1..15}; do if "$bin" status; then ready=1; break; fi; sleep 1; done
  if [[ $ready == 0 ]]; then echo 'Daemon not ready; inspect ~/.local/state/liteflow-rust/daemon.log' >&2; exit 1; fi
fi
printf '\nInstalled: %s\nUse Ctrl+Alt+D twice (start/stop).\nBenchmark: %s\n' "$bin" "$HOME/.local/bin/liteflow-rust-benchmark"
