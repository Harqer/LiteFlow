#!/usr/bin/env bash
set -euo pipefail
bin="${LITEFLOW_BIN:-$HOME/.local/bin/parrotflow-rust}"
data="${XDG_DATA_HOME:-$HOME/.local/share}/liteflow-rust"
state="${XDG_STATE_HOME:-$HOME/.local/state}/liteflow-rust"
mkdir -p "$state"; chmod 700 "$state"; umask 077
out=$(mktemp -d "$state/bench-XXXXXXXX")
refs=()
if [[ ${1:-} == --references ]]; then refs=(--references "$2"); shift 2; fi
if [[ $# == 0 ]]; then shopt -s nullglob; set -- "$data/samples/"*.wav; fi
[[ $# -gt 0 ]] || { echo 'Provide one or more WAV files.' >&2; exit 1; }
for f in "$@"; do [[ -f "$f" ]] || { echo "File missing: $f" >&2; exit 1; }; done
if [[ -x "$bin" ]]; then "$bin" status >/dev/null 2>&1 && echo 'Tip: quit idle daemon before benchmark for cleanest system memory conditions.' >&2 || true; fi
for t in 1 2; do
  for mode in paced fast; do
    flags=(); [[ $mode != fast ]] || flags=(--fast)
    echo "Running $mode, $t thread(s), ${LITEFLOW_REPEATS:-3} repetitions" >&2
    LITEFLOW_THREADS="$t" "$bin" bench "${flags[@]}" --repeat "${LITEFLOW_REPEATS:-3}" "$@" > "$out/$mode-$t.jsonl"
  done
done
python3 "$data/summarize.py" "${refs[@]}" "$out"/*.jsonl | tee "$out/summary.txt"
echo "Results: $out"
