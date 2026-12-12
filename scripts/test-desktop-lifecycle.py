#!/usr/bin/env python3
"""Isolated Xvfb integration: actual native F9, actual Parakeet, synthetic microphone pipe.
No physical microphone or desktop user's clipboard is accessed."""
import json
import os
from pathlib import Path
import shutil
import socket
import subprocess
import sys
import tempfile
import time
import wave

binary = Path(sys.argv[1]).resolve()
model = Path(sys.argv[2]).resolve()
wav = Path(sys.argv[3]).resolve()
root = Path(__file__).resolve().parent
with wave.open(str(wav), "rb") as w:
    assert (w.getnchannels(), w.getsampwidth(), w.getframerate()) == (1, 2, 16000)
    audio_seconds = w.getnframes() / w.getframerate()

with tempfile.TemporaryDirectory(prefix="liteflow-desktop-") as temp:
    tmp = Path(temp)
    home = tmp / "home"
    bindir = home / ".local/bin"
    mocks = tmp / "mocks"
    runtime = tmp / "runtime"
    for directory in (bindir, mocks, runtime):
        directory.mkdir(parents=True, mode=0o700)
    shutil.copy2(binary, bindir / "parrotflow-rust")
    exe = bindir / "parrotflow-rust"
    env = dict(os.environ, XDG_CURRENT_DESKTOP="XFCE", HOME=str(home), XDG_CONFIG_HOME=str(home/".config"),
               XDG_STATE_HOME=str(home/".local/state"), XDG_RUNTIME_DIR=str(runtime),
               LITEFLOW_MODEL=str(model), LITEFLOW_AUDIO_BACKEND="pulse",
               LITEFLOW_PULSE_SOURCE="liteflow-ci-mic", LITEFLOW_THREADS="1",
               LITEFLOW_NOTIFY="1", LITEFLOW_TEST_WAV=str(wav),
               LITEFLOW_TEST_LOG=str(tmp/"notifications"), LITEFLOW_TEST_BINDING=str(tmp/"binding"),
               PATH=str(mocks)+":"+os.environ["PATH"])
    env.pop("LITEFLOW_PASTE_KEY", None)
    def mock(name, text):
        p=mocks/name; p.write_text(text); p.chmod(0o755)
    mock("notify-send", '#!/bin/sh\nprintf "%s\\n" "$*" >> "$LITEFLOW_TEST_LOG"\n')
    mock("xfconf-query", """#!/bin/sh
while [ "$#" -gt 0 ]; do
    if [ "$1" = -s ]; then shift; printf '%s\\n' "$1" > "$LITEFLOW_TEST_BINDING"; exit 0; fi
    shift
done
cat "$LITEFLOW_TEST_BINDING" 2>/dev/null
""")
    mock("pactl", '#!/bin/sh\nprintf \'%s\\n\' \'[{"name":"liteflow-ci-mic","channel_map":"mono"}]\'\n')
    mock("parec", """#!/usr/bin/env python3
import os, sys, time, wave
with wave.open(os.environ["LITEFLOW_TEST_WAV"], "rb") as w:
    while True:
        data=w.readframes(320)
        if len(data)<640: data=data.ljust(640,b"\\0")
        sys.stdout.buffer.write(data); sys.stdout.buffer.flush()
        time.sleep(.02)
""")
    def run(*args, check=True, timeout=10):
        return subprocess.run([str(a) for a in args],env=env,check=check,
                              timeout=timeout,text=True,capture_output=True)
    def status():
        result=run(exe,"status",check=False,timeout=3)
        try: return json.loads(result.stdout)
        except json.JSONDecodeError: return {"state":"unavailable"}
    def await_state(expected, seconds=20):
        deadline=time.monotonic()+seconds
        while time.monotonic()<deadline:
            current=status()
            if current.get("state")==expected: return current
            time.sleep(.03)
        raise AssertionError(f"Expected {expected}, last status: {current}")
    log=home/".local/state/liteflow-rust/daemon.log"
    launcher=None
    try:
        run("bash",root/"install-desktop-controls")
        assert (tmp/"binding").read_text().strip()==str(bindir/"parrotflow-toggle")
        assert not (home/".config/autostart/liteflow-rust.desktop").exists()
        assert status()["state"]=="stopped"
        launcher=subprocess.Popen([str(bindir/"parrotflow-toggle")],env=env)
        await_state("loading",15)
        ready=await_state("ready",90)
        assert ready["keyboard"]=="F9" and ready["engine"]=="parakeet-unified-en-0.6b-int8"
        assert launcher.wait(timeout=15)==0
        for _ in range(100):
            if (tmp/"notifications").exists() and "ParrotFlow ready" in (tmp/"notifications").read_text(): break
            time.sleep(.05)
        assert "ParrotFlow ready" in (tmp/"notifications").read_text()
        windows=run("xdotool","search","--name","^ParrotFlow indicator$").stdout.strip().splitlines()
        assert len(windows)==1,windows
        window=windows[0]
        def position():
            fields=dict(line.split("=",1) for line in run("xdotool","getwindowgeometry","--shell",window).stdout.splitlines() if "=" in line)
            return int(fields["X"]),int(fields["Y"])
        old=position()
        run("xdotool","mousemove","--window",window,"26","26","mousedown","1","mousemove",str(old[0]-80+26),str(old[1]-80+26),"mouseup","1")
        time.sleep(.2)
        assert position()!=old,(old,position())
        duplicate=run(exe,"daemon",check=False)
        assert duplicate.returncode!=0 and "already running" in duplicate.stderr
        # Empty socket connection must be harmless.
        with socket.socket(socket.AF_UNIX) as s:
            s.connect(str(runtime/"liteflow-rust/control.sock"))
        assert status()["state"]=="ready"
        run("xdotool","keydown","F9")
        await_state("recording")
        time.sleep(audio_seconds+0.3)
        run("xdotool","keyup","F9")
        await_state("transcribing",10)
        # Status queries remain responsive while the actual model is decoding.
        await_state("ready",90)
        rows=[json.loads(line) for line in log.read_text().splitlines() if line.startswith("{")]
        observed=[r for r in rows if r.get("event")=="dictation"]
        assert len(observed)==1,rows
        assert observed[0]["status"] in ("clipboard_only_focus_changed","paste_dispatched"),observed
        assert observed[0]["engine"]=="parakeet-unified-en-0.6b-int8"
        assert run("xclip","-selection","clipboard","-o").stdout.strip()
        assert not any(r.get("error")=="unknown command" for r in rows)
        run(bindir/"parrotflow-toggle",timeout=30)
        assert status()["state"]=="stopped"
        assert (tmp/"notifications").read_text().count("ParrotFlow ready")==1
        assert len((tmp/"notifications").read_text().splitlines())==1
        assert run("xdotool","search","--name","^ParrotFlow indicator$",check=False).returncode!=0
        assert not (runtime/"liteflow-rust/control.sock").exists()
        # A new daemon must reclaim F9 after shutdown without a stale socket.
        run(bindir/"parrotflow-toggle",timeout=100)
        await_state("ready",90)
        run(bindir/"parrotflow-toggle",timeout=30)
        assert status()["state"]=="stopped"
        print("PASS: installer binding, loading, ready, duplicate lock, F9 press/release, inference, clipboard, shutdown, restart")
    except BaseException:
        if log.exists(): print(log.read_text(),file=sys.stderr)
        if (tmp/"notifications").exists(): print((tmp/"notifications").read_text(),file=sys.stderr)
        raise
    finally:
        run("xdotool","keyup","F9",check=False)
        if launcher is not None and launcher.poll() is None:
            launcher.terminate()
            launcher.wait(timeout=5)
        # Only this isolated socket is addressed, never a desktop user's daemon.
        run(exe,"quit",check=False)
