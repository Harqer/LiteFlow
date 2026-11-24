#!/usr/bin/env bash
# Independent ASR comparison, without rebuilding or replacing the daemon.
set -euo pipefail
data="${XDG_DATA_HOME:-$HOME/.local/share}/liteflow-rust"
model="${LITEFLOW_MODEL:-$data/model}"
recording="${1:-/tmp/liteflow-test.wav}"
fixture="$data/samples/0.wav"
[[ -s "$recording" && -s "$fixture" ]] || { echo "Need saved microphone recording and reference WAV" >&2; exit 1; }
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
python3 -m venv "$tmp/venv"
py="$tmp/venv/bin/python"
"$py" -m pip install --disable-pip-version-check --no-cache-dir sherpa-onnx==2.0.3 numpy
echo "=== Official Sherpa Python API (same model, independent implementation) ==="
"$py" - "$model" "$fixture" "$recording" <<'PY'
import json, sys, wave, time
from pathlib import Path
import numpy as np
import sherpa_onnx
model = Path(sys.argv[1])
r = sherpa_onnx.OnlineRecognizer.from_transducer(
    tokens=str(model/"tokens.txt"),
    encoder=str(model/"encoder-epoch-99-avg-1.int8.onnx"),
    decoder=str(model/"decoder-epoch-99-avg-1.onnx"),
    joiner=str(model/"joiner-epoch-99-avg-1.int8.onnx"),
    num_threads=1, sample_rate=16000, feature_dim=80,
    enable_endpoint_detection=False, decoding_method="greedy_search",
    provider="cpu")
for path in sys.argv[2:]:
    with wave.open(path,"rb") as w:
        if w.getsampwidth()!=2:
            raise ValueError("Expected signed 16-bit PCM WAV")
        rate=w.getframerate()
        audio=np.frombuffer(w.readframes(w.getnframes()),dtype="<i2").reshape(-1,w.getnchannels())[:,0].astype(np.float32)/32768
    for variant in ("original","normalized") if path==sys.argv[-1] else ("original",):
        a=audio.copy()
        if variant=="normalized":
            a-=a.mean()
            peak=float(np.max(np.abs(a)))
            if peak>0: a*=min(16,0.8/peak)
        t=time.perf_counter()
        s=r.create_stream()
        s.accept_waveform(rate,a)
        s.accept_waveform(rate,np.zeros(int(.5*rate),dtype=np.float32))
        s.input_finished()
        while r.is_ready(s): r.decode_stream(s)
        print(json.dumps(dict(engine="upstream_sherpa",file=path,variant=variant,text=r.get_result(s),rms=float(np.sqrt(np.mean(a*a))),peak=float(np.max(np.abs(a))),decode_ms=(time.perf_counter()-t)*1000)),flush=True)
PY
echo "=== Independent Moonshine Tiny Streaming comparison ==="
"$py" -m pip install --disable-pip-version-check --no-cache-dir moonshine-voice
# Keep downloaded Moonshine model in its standard cache for reuse; temporary Python environment is removed.
"$py" - "$fixture" "$recording" <<'PY'
import json, sys, time, resource
from moonshine_voice import Transcriber, ModelArch, get_model_for_language, load_wav_file
path,arch=get_model_for_language("en",ModelArch.TINY_STREAMING)
r=Transcriber(model_path=path,model_arch=arch)
for f in sys.argv[1:]:
    a,rate=load_wav_file(f)
    t=time.perf_counter()
    result=r.transcribe_without_streaming(a,sample_rate=rate,flags=0)
    print(json.dumps(dict(engine="moonshine_tiny_streaming",file=f,text=" ".join(line.text for line in result.lines).strip(),decode_ms=(time.perf_counter()-t)*1000,peak_rss_kib=resource.getrusage(resource.RUSAGE_SELF).ru_maxrss)),flush=True)
PY
echo "Comparison complete. No changes to installed LiteFlow or F9."
