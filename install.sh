#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "${BASH_SOURCE[0]}")"
launch=1
if [[ ${1:-} == --no-launch ]]; then launch=0; shift; fi
if (( $# )); then echo "Usage: bash install.sh [--no-launch]" >&2; exit 1; fi
if [[ $(uname -s) != Linux || $(uname -m) != x86_64 ]]; then echo 'Native setup requires x86-64 Linux. Use the web app: https://harqer.github.io/LiteFlow/' >&2; exit 1; fi
if [[ $EUID == 0 ]]; then echo 'Run as your desktop user, not root.' >&2; exit 1; fi
if [[ -z ${DISPLAY:-} || ${XDG_SESSION_TYPE:-x11} == wayland ]]; then echo 'An X11 desktop session is required.' >&2; exit 1; fi
desktop="${XDG_CURRENT_DESKTOP:-}"
case "${desktop,,}" in *xfce*|*cinnamon*) ;; *) echo 'Supported desktops: XFCE or Cinnamon.' >&2; exit 1;; esac
command -v apt-get >/dev/null || { echo "An apt-based distribution is required." >&2; exit 1; }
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
check_space "$data" 1048576
alsa=libasound2t64
if ! apt-cache show "$alsa" 2>/dev/null | grep '^Package:' >/dev/null; then alsa=libasound2; fi
packages=(curl ca-certificates xclip xdotool python3 pulseaudio-utils libnotify-bin "$alsa" libx11-6 libxext6 x11-utils util-linux procps)
if [[ -z ${LITEFLOW_PREBUILT:-} ]]; then
  check_space "${CARGO_TARGET_DIR:-$PWD/target}" 2097152
  check_space "${CARGO_HOME:-$HOME/.cargo}" 2097152
  packages+=(build-essential pkg-config libasound2-dev libx11-dev libxext-dev bzip2)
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
    rustup_script=$(mktemp)
    trap 'rm -f -- "$rustup_script"' EXIT
    echo 'Installing Rust (stable, minimal profile).'
    curl --proto '=https' --tlsv1.2 -fsSL https://sh.rustup.rs -o "$rustup_script"
    sh "$rustup_script" -y --profile minimal --default-toolchain stable
    source "$HOME/.cargo/env"
  fi
  export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"
  export RUSTFLAGS="${RUSTFLAGS:--C target-cpu=native}"
  export CARGO_INCREMENTAL=0
  # Compile & run source tests before replacing a working installation.
  cargo test --locked --release --jobs "$CARGO_BUILD_JOBS"
  cargo build --locked --release --jobs "$CARGO_BUILD_JOBS"
  candidate="${CARGO_TARGET_DIR:-target}/release/parrotflow-rust"
fi
name=sherpa-onnx-nemo-parakeet-unified-en-0.6b-int8-non-streaming
revision=8c3a10fb13408c7a7054f6898958bf1c64a8d6c7
base="https://huggingface.co/csukuangfj2/$name/resolve/$revision"
model="$data/parakeet-unified-en-0.6b-int8"
mkdir -p "$model" "$data/samples" "$HOME/.local/bin" "${XDG_CONFIG_HOME:-$HOME/.config}/autostart"
# Download exactly one pinned model. Validate exact published byte counts;
# keep a partially downloaded file for resumption rather than fetching twice.
download() {
  local remote="$1" dest="$2" expected="$3" actual
  actual=$(stat -c %s "$dest" 2>/dev/null || echo 0)
  if [[ "$actual" == "$expected" ]]; then return 0; fi
  actual=$(stat -c %s "$dest.part" 2>/dev/null || echo 0)
  if (( actual > expected )); then rm -f -- "$dest.part"; actual=0; fi
  if (( actual < expected )); then
    curl -fL --retry 3 --connect-timeout 20 -C - "$base/$remote" -o "$dest.part"
  fi
  [[ $(stat -c %s "$dest.part") == "$expected" ]] || { echo "Incorrect size: $remote" >&2; return 1; }
  mv -f -- "$dest.part" "$dest"
}
download encoder.int8.onnx "$model/encoder.int8.onnx" 654040552
download decoder.int8.onnx "$model/decoder.int8.onnx" 7257753
download joiner.int8.onnx "$model/joiner.int8.onnx" 1735860
download tokens.txt "$model/tokens.txt" 8952
download test_wavs/0.wav "$data/samples/parakeet-0.wav" 237964
# Validate actual inference, not just loading: a real WAV must produce nonempty text.
if [[ ! -s "$data/samples/parakeet-0.wav" ]]; then echo 'Required smoke-test WAV unavailable; refusing to activate unverified installation.' >&2; exit 1; fi
LITEFLOW_MODEL="$model" "$candidate" bench --fast "$data/samples/parakeet-0.wav" | tee "$data/install-smoke.jsonl"
python3 - "$data/install-smoke.jsonl" <<'PY'
import json, sys
rows=[json.loads(s) for s in open(sys.argv[1]) if s.strip().startswith('{')]
assert any(r.get('engine')=='parakeet-unified-en-0.6b-int8' and r.get('text','').strip() and r.get('decode_steps',0)>0 for r in rows), 'Parakeet speech smoke test failed'
PY
bin="$HOME/.local/bin/parrotflow-rust"
# Stop the previous daemon before replacing its executable; never kill unrelated processes.
for old_name in liteflow-rust parrotflow-rust; do
  old_bin="$HOME/.local/bin/$old_name"
  if pgrep -u "$UID" -x "$old_name" >/dev/null; then
    [[ -x "$old_bin" ]] || { echo "Running daemon has no installed command: $old_name" >&2; exit 1; }
    if ! timeout 15s "$old_bin" quit >/dev/null 2>&1; then
        echo "Previous daemon busy or unavailable. Stop it, then rerun install." >&2; exit 1
    fi
    for ((i=0;i<150;i++)); do
        pgrep -u "$UID" -x "$old_name" >/dev/null || break
        sleep 0.1
    done
    if pgrep -u "$UID" -x "$old_name" >/dev/null; then
        echo "Previous daemon did not exit. No executable replaced." >&2; exit 1
    fi
  fi
done
bash scripts/install-desktop-controls
install -m 755 "$candidate" "$bin.new"
mv -f -- "$bin.new" "$bin"
install -m 755 scripts/parrotflow "$HOME/.local/bin/parrotflow"
install -m 755 benchmark.sh "$HOME/.local/bin/parrotflow-rust-benchmark"
install -m 755 summarize.py "$data/summarize.py"
# Old command names remain compatible with existing scripts and shortcuts.
for suffix in "" -rust -toggle -rust-daemon -rust-benchmark; do
    ln -sfn -- "parrotflow$suffix" "$HOME/.local/bin/liteflow$suffix"
done
printf '\nInstalled: %s\nModel: %s\nPress F8 to load Parakeet; wait for Ready; hold F9 to dictate. Press F8 again to stop.\nBenchmark: %s\n' "$bin" "$model" "$HOME/.local/bin/parrotflow-rust-benchmark"
printf 'Model files: 663043117 bytes (about 632 MiB)\n'
if [[ -d "$data/model" ]]; then
  printf 'Obsolete model files detected (not used by ParrotFlow): %s\n' "$data/model"
fi
if [[ -z ${LITEFLOW_PREBUILT:-} ]]; then printf 'Build artifacts remain in %s; remove only this project build output with cargo clean after successful desktop verification if desired.\n' "${CARGO_TARGET_DIR:-$PWD/target}"; fi

if (( launch )); then "$HOME/.local/bin/parrotflow"; fi
