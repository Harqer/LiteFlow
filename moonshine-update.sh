#!/usr/bin/env bash
# Build/activate the native Moonshine backend in place. The existing Rust
# Zipformer executable remains the socket client and a usable fallback.
set -euo pipefail
cd -- "$(dirname -- "${BASH_SOURCE[0]}")"
root="$PWD"
bin="$HOME/.local/bin/liteflow-rust"
launcher="$HOME/.local/bin/liteflow-rust-daemon"
wrapper="$HOME/.local/bin/liteflow-moonshine"
data="${XDG_DATA_HOME:-$HOME/.local/share}/liteflow-rust"
socket="${XDG_RUNTIME_DIR:?Run from your desktop session}/liteflow-rust/control.sock"
[[ -x "$bin" && -x "$launcher" ]] || { echo "Existing LiteFlow installation required." >&2; exit 1; }
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

ready() {
  local expected="$1" reply
  for _ in {1..25}; do
    if reply=$(timeout 3 "$bin" status 2>/dev/null) &&
      python3 -c 'import json,sys; r=json.loads(sys.argv[1]); assert r.get("status")=="idle"; assert r.get("engine", "zipformer-20m")==sys.argv[2]' "$reply" "$expected" 2>/dev/null; then
      printf '%s\n' "$reply"; return 0
    fi
    sleep .4
  done
  return 1
}
stop_daemon() {
  "$bin" quit >/dev/null 2>&1 || true
  for _ in {1..60}; do [[ ! -S "$socket" ]] && return 0; sleep .1; done
  echo "Daemon did not release its socket." >&2; return 1
}
switch_backend() {
  local name="$1" expected="$2"
  cp -p "$launcher" "$tmp/launcher.previous"
  python3 - "$launcher" "$tmp/launcher.new" "$name" <<'PY'
import pathlib, sys
source, dest, name=sys.argv[1:]
s=pathlib.Path(source).read_text()
old='exec "$HOME/.local/bin/liteflow-rust" daemon'
new='exec "$HOME/.local/bin/liteflow-moonshine" daemon'
if s.count(old)+s.count(new)!=1:
    raise SystemExit("Unexpected launcher layout: refusing to alter it.")
s=s.replace(new,old)
if name=="moonshine":
    s=s.replace(old,new)
pathlib.Path(dest).write_text(s)
PY
  stop_daemon
  install -m 755 "$tmp/launcher.new" "$launcher.new"
  mv -f "$launcher.new" "$launcher"
  nohup "$launcher" </dev/null >/dev/null 2>&1 &
  if ready "$expected"; then return 0; fi
  echo "Backend did not become ready. Restoring previous launcher." >&2
  stop_daemon || { echo "Cannot safely restore until the daemon stops." >&2; return 1; }
  install -m 755 "$tmp/launcher.previous" "$launcher.new"
  mv -f "$launcher.new" "$launcher"
  nohup "$launcher" </dev/null >/dev/null 2>&1 &
  return 1
}
if [[ ${1:-} == --zipformer ]]; then
  switch_backend zipformer zipformer-20m
  echo "Zipformer restored. F9 unchanged."
  exit 0
fi
[[ -s "$data/samples/0.wav" ]] || { echo "Existing speech fixture missing." >&2; exit 1; }
if ! command -v cargo >/dev/null && [[ -f "$HOME/.cargo/env" ]]; then source "$HOME/.cargo/env"; fi
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"
export RUSTFLAGS="${RUSTFLAGS:--C target-cpu=native}"
# Build outside the Git checkout and never link both ONNX runtimes together.
export CARGO_TARGET_DIR="$data/moonshine-build"
manifest="$root/moonshine/Cargo.toml"
if [[ ! -f "$root/moonshine/Cargo.lock" ]]; then
  cargo generate-lockfile --manifest-path "$manifest"
fi
cargo build --manifest-path "$manifest" --locked --release
candidate="$CARGO_TARGET_DIR/release/liteflow-moonshine"
[[ -x "$candidate" ]] || { echo "Missing candidate binary." >&2; exit 1; }
# Linux prebuilt Moonshine may link shared native libraries; keep its own
# search path isolated from the existing Sherpa executable.
libdirs=$(find "$CARGO_TARGET_DIR/release" \( -name 'libmoonshine.so*' -o -name 'libonnxruntime.so*' \) -printf '%h\n' | sort -u | paste -sd: -)
native_path="$CARGO_TARGET_DIR/release"
if [[ -n "$libdirs" ]]; then native_path="$native_path:$libdirs"; fi
export LD_LIBRARY_PATH="$native_path${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
if ldd "$candidate" | grep -q 'not found'; then
  ldd "$candidate" >&2; exit 1
fi
cargo test --manifest-path "$manifest" --locked --release
"$candidate" model-manifest > "$tmp/manifest.json"
# Resolve/download precisely the revision advertised by the linked native
# library. Reuse the upstream Python SDK cache when the same files exist.
model=$(python3 "$root/moonshine/fetch_model.py" "$tmp/manifest.json")
export LITEFLOW_MOONSHINE_MODEL="$model"
echo "=== Native Moonshine reference speech acceptance ==="
"$candidate" bench --fast "$data/samples/0.wav" | tee "$tmp/smoke.jsonl"
python3 - "$tmp/smoke.jsonl" <<'PY'
import json, re, sys
rows=[json.loads(line) for line in open(sys.argv[1]) if line.lstrip().startswith("{")]
ref="after early nightfall the yellow lamps would light up here and there the squalid quarter of the brothels".split()
def wer(s):
    words=re.findall(r"[a-z0-9']+",s.lower())
    row=list(range(len(words)+1))
    for i,a in enumerate(ref,1):
        nxt=[i]
        for j,b in enumerate(words,1):
            nxt.append(min(nxt[-1]+1,row[j]+1,row[j-1]+(a!=b)))
        row=nxt
    return row[-1]/len(ref)
scores=[wer(r.get("text","")) for r in rows if r.get("engine")=="moonshine-tiny-streaming"]
assert scores and min(scores)<=0.25, f"Reference WER acceptance failed: {scores}"
print(f"Reference WER: {min(scores):.1%}. Live speech accuracy still needs verification.")
PY
# Keep the native binary and its libraries in their persistent build directory;
# the small wrapper adds only Moonshine's own runtime paths.
{
  printf '#!/usr/bin/env bash\n'
  printf 'export LITEFLOW_MOONSHINE_MODEL=%q\n' "$model"
  printf 'export LD_LIBRARY_PATH=%q"${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"\n' "$native_path"
  printf 'exec %q "$@"\n' "$candidate"
} > "$tmp/wrapper"
install -m 755 "$tmp/wrapper" "$wrapper.new"
mv -f "$wrapper.new" "$wrapper"
# Native LD_LIBRARY_PATH must not leak into the existing Sherpa socket client.
unset LD_LIBRARY_PATH
switch_backend moonshine moonshine-tiny-streaming
echo "Moonshine Tiny Streaming active. Hold F9, speak, release. Enter remains manual."
echo "To restore Zipformer: bash update.sh --zipformer"
