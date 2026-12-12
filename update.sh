#!/usr/bin/env bash
# Update the existing desktop installation without apt, shortcut changes or a new project.
set -euo pipefail
cd -- "$(dirname -- "${BASH_SOURCE[0]}")"
# Keep a single update entry point; do not switch an active backend implicitly.
case "${1:-}" in
  --moonshine|--zipformer) exec bash moonshine-update.sh "$1";;
esac
if [[ $# == 0 ]] && grep -q 'exec "$HOME/.local/bin/liteflow-moonshine" daemon' "$HOME/.local/bin/liteflow-rust-daemon" 2>/dev/null; then
  exec bash moonshine-update.sh --moonshine
fi
if [[ $EUID == 0 ]]; then echo "Run as your desktop user." >&2; exit 1; fi
if ! command -v cargo >/dev/null && [[ -f "$HOME/.cargo/env" ]]; then source "$HOME/.cargo/env"; fi
bin="$HOME/.local/bin/parrotflow-rust"
launcher="$HOME/.local/bin/liteflow-rust-daemon"
data="${XDG_DATA_HOME:-$HOME/.local/share}/liteflow-rust"
model="${LITEFLOW_MODEL:-$data/model}"
[[ -x "$bin" && -x "$launcher" ]] || { echo "Existing installation not found." >&2; exit 1; }
[[ -s "$data/samples/0.wav" ]] || { echo "Existing speech fixture missing." >&2; exit 1; }
export RUSTFLAGS="${RUSTFLAGS:--C target-cpu=native}"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"
export LITEFLOW_MODEL="$model"
decoder=decoder-epoch-99-avg-1.onnx
if [[ ! -s "$model/$decoder" ]]; then
  curl -fL --retry 2 --connect-timeout 20 "https://huggingface.co/csukuangfj/sherpa-onnx-streaming-zipformer-en-20M-2023-02-17/resolve/d42f2d9f7ca24806fb667456a18a9f1b60f70d16/$decoder" -o "$model/$decoder.part"
  mv "$model/$decoder.part" "$model/$decoder"
fi
cargo test --locked --offline --release
cargo build --locked --offline --release
candidate="$PWD/target/release/parrotflow-rust"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
echo "=== Official mixed precision speech regression ==="
LITEFLOW_DECODER=fp32 LITEFLOW_DECODING=greedy_search LITEFLOW_BENCH_CHUNK_MS=20 "$candidate" bench --fast "$data/samples/0.wav" | tee "$tmp/smoke.jsonl"
python3 - "$tmp/smoke.jsonl" <<'PY'
import json, sys, re
rows=[json.loads(line) for line in open(sys.argv[1]) if line.lstrip().startswith("{")]
# This fixture's reference is the upstream 20M example; the expected phrase
# checks actual word content, not merely a nonempty result.
assert any("YELLOW LAMPS" in re.sub(r"\s+", " ", row.get("text","").upper()) and row.get("decode_steps",0)>0 for row in rows), "Speech regression failed"
PY
recording="${1:-}"
if [[ -n "$recording" && -s "$recording" ]]; then
  echo "=== Model / streaming matrix (same saved recording; no microphone required) ==="
  for precision in int8 fp32; do
    if [[ $precision == int8 && ! -s "$model/decoder-epoch-99-avg-1.int8.onnx" ]]; then continue; fi
    for method in greedy_search modified_beam_search; do
      for chunk in 20 200 120000; do
        echo "decoder=$precision method=$method chunk_ms=$chunk"
        if ! LITEFLOW_DECODER="$precision" LITEFLOW_DECODING="$method" LITEFLOW_BENCH_CHUNK_MS="$chunk" "$candidate" bench --fast "$recording" | tee -a "$tmp/matrix.jsonl"; then
          echo "Configuration failed; continuing with the remaining tests." >&2
        fi
      done
    done
  done
  python3 - "$tmp/matrix.jsonl" <<'PY'
import json, sys
rows=[json.loads(line) for line in open(sys.argv[1]) if line.lstrip().startswith("{")]
valid=sum(bool(r.get("text","").strip()) for r in rows)
print(f"Recognized nonempty speech in {valid}/{len(rows)} completed configurations.")
if not valid:
    print("SAVED RECORDING ACCEPTANCE FAILED: no text. Updating reference configuration only; live dictation is not validated.")
PY
else
  echo "Skipping optional model matrix. Live dictation still requires verification."
fi
# Preserve the desktop launcher and device selection, but retire the old
# calibration's fixed 4x boost. Keep a rollback copy of both files.
cp -p "$launcher" "$tmp/launcher.previous"
cp -p "$bin" "$tmp/previous"
"$bin" quit >/dev/null 2>&1 || true
socket="${XDG_RUNTIME_DIR:?Use your desktop login session}/liteflow-rust/control.sock"
for _ in {1..50}; do [[ ! -S "$socket" ]] && break; sleep .1; done
[[ ! -S "$socket" ]] || { echo "Daemon socket remains; refusing to replace binary." >&2; exit 1; }
python3 - "$launcher" <<'PY'
import pathlib, re, sys
p=pathlib.Path(sys.argv[1])
old=p.read_text()
new=re.sub(r"""(?m)^[ \t]*(?:export[ \t]+)?LITEFLOW_GAIN=['"]?4(?:\.0+)?['"]?[ \t]*(?:#.*)?$""","export LITEFLOW_GAIN=1",old)
if new!=old:
    p.write_text(new)
    print("Removed obsolete 4x software gain; using unity gain.")
PY
install -m 755 "$candidate" "$bin.new"
mv -f "$bin.new" "$bin"
nohup "$launcher" </dev/null >/dev/null 2>&1 &
for _ in {1..20}; do
  if "$bin" status 2>/dev/null; then
    echo "Updated existing installation. F9 unchanged. Test live transcription; no automatic message submission."
    exit 0
  fi
  sleep .5
done
"$bin" quit >/dev/null 2>&1 || true
for _ in {1..50}; do [[ ! -S "$socket" ]] && break; sleep .1; done
install -m 755 "$tmp/previous" "$bin.new"
mv -f "$bin.new" "$bin"
cp -p "$tmp/launcher.previous" "$launcher"
nohup "$launcher" </dev/null >/dev/null 2>&1 &
echo "New daemon did not become ready; previous binary restored." >&2
exit 1
