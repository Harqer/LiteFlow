#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "${BASH_SOURCE[0]}")"
if [[ $(uname -s) != Linux || $(uname -m) != x86_64 ]]; then echo 'Installer targets x86_64 Linux.' >&2; exit 1; fi
if [[ $EUID == 0 ]]; then echo 'Run as your desktop user, not root.' >&2; exit 1; fi
# Fail early instead of filling the home partition with compiler artifacts.
# This is a conservative floor, not a guarantee of total build size.
data="${XDG_DATA_HOME:-$HOME/.local/share}/liteflow-rust"
mkdir -p "$data"
check_space() {
  local path="$1" required="$2" available
  mkdir -p "$path"
  available=$(df -Pk "$path" | awk 'END {print $4}')
  if [[ ! "$available" =~ ^[0-9]+$ ]] || (( available < required )); then
    printf 'Insufficient free space at %s (need at least %s KiB). No installation performed.\n' "$path" "$required" >&2
    exit 1
  fi
}
check_space "$data" 131072
packages=(curl ca-certificates xclip xdotool python3 pulseaudio-utils libnotify-bin libasound2t64)
if [[ -z ${LITEFLOW_PREBUILT:-} ]]; then
  check_space "${CARGO_TARGET_DIR:-$PWD/target}" 2097152
  check_space "${CARGO_HOME:-$HOME/.cargo}" 2097152
  packages+=(build-essential pkg-config libasound2-dev bzip2)
else
  [[ -f "$LITEFLOW_PREBUILT" && -x "$LITEFLOW_PREBUILT" ]] || { echo 'LITEFLOW_PREBUILT must be an executable from a trusted build.' >&2; exit 1; }
fi
missing=()
for pkg in "${packages[@]}"; do
  if ! dpkg-query -W -f='${Status}' "$pkg" 2>/dev/null | grep -qx 'install ok installed'; then missing+=("$pkg"); fi
done
if (( ${#missing[@]} )); then
  sudo apt-get update
  sudo apt-get install --no-install-recommends -y "${missing[@]}"
fi
if [[ -n ${LITEFLOW_PREBUILT:-} ]]; then
  candidate="$LITEFLOW_PREBUILT"
else
  if ! command -v cargo >/dev/null; then
    if [[ -f "$HOME/.cargo/env" ]]; then source "$HOME/.cargo/env"; fi
  fi
  if ! command -v cargo >/dev/null; then
    echo 'Rust is required. Install via https://rustup.rs/ (stable, default profile), then rerun this installer.' >&2
    exit 1
  fi
  export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"
  export RUSTFLAGS="${RUSTFLAGS:--C target-cpu=native}"
  export CARGO_INCREMENTAL=0
  # Compile & run source tests before replacing a working installation.
  cargo test --locked --release --jobs "$CARGO_BUILD_JOBS"
  cargo build --locked --release --jobs "$CARGO_BUILD_JOBS"
  candidate="${CARGO_TARGET_DIR:-target}/release/liteflow-rust"
fi
name=sherpa-onnx-moonshine-tiny-en-quantized-2026-02-27
revision=d1e6c30921780b8508d04b492dfb3ce8a51605d4
base="https://huggingface.co/csukuangfj2/$name/resolve/$revision"
model="$data/moonshine-tiny-en-2026-02-27"
mkdir -p "$model" "$data/samples" "$HOME/.local/bin" "${XDG_CONFIG_HOME:-$HOME/.config}/autostart"
# Fetch only the three required files, without a second archive or model variants.
download() {
  local remote="$1" dest="$2"
  if [[ ! -s "$dest" ]]; then
    rm -f -- "$dest.part"
    if ! curl -fL --retry 3 --connect-timeout 20 "$base/$remote" -o "$dest.part"; then
      rm -f -- "$dest.part"; return 1
    fi
    if [[ ! -s "$dest.part" ]]; then rm -f -- "$dest.part"; return 1; fi
    mv -- "$dest.part" "$dest"
  fi
}
for f in encoder_model.ort decoder_model_merged.ort tokens.txt; do
  download "$f" "$model/$f"
done
download LICENSE "$model/LICENSE"
# Reuse the existing speech fixture if present. Otherwise download only one WAV.
download test_wavs/0.wav "$data/samples/0.wav"
# Validate actual inference, not just loading: a real WAV must produce nonempty text.
if [[ ! -s "$data/samples/0.wav" ]]; then echo 'Required smoke-test WAV unavailable; refusing to activate unverified installation.' >&2; exit 1; fi
LITEFLOW_MODEL="$model" "$candidate" bench --fast "$data/samples/0.wav" | tee "$data/install-smoke.jsonl"
python3 - "$data/install-smoke.jsonl" <<'PY'
import json, sys
rows=[json.loads(s) for s in open(sys.argv[1]) if s.strip().startswith('{')]
assert any(r.get('text','').strip() and r.get('decode_steps',0)>0 for r in rows), 'Speech smoke test failed'
PY
bin="$HOME/.local/bin/liteflow-rust"
if [[ -x "$bin" ]]; then "$bin" quit >/dev/null 2>&1 || true; fi
install -m 755 "$candidate" "$bin.new"
mv -f -- "$bin.new" "$bin"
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
printf '\nInstalled: %s\nModel: %s\nUse Ctrl+Alt+D twice (start/stop).\nBenchmark: %s\n' "$bin" "$model" "$HOME/.local/bin/liteflow-rust-benchmark"
du -sh "$model"
if [[ -d "$data/model" ]]; then
  printf 'Previous Zipformer directory retained for rollback: %s\n' "$data/model"
fi
if [[ -z ${LITEFLOW_PREBUILT:-} ]]; then printf 'Build artifacts remain in %s; remove only this project build output with cargo clean after successful desktop verification if desired.\n' "${CARGO_TARGET_DIR:-$PWD/target}"; fi
