#!/usr/bin/env python3
"""Configure Cinnamon's F8 shortcut without resetting existing keybindings."""
import ast
import os
import shlex
import subprocess
import sys

ROOT = "org.cinnamon.desktop.keybindings"
CUSTOM = ROOT + ".custom-keybinding"
PREFIX = "/org/cinnamon/desktop/keybindings/custom-keybindings/"

def run(*args):
    return subprocess.check_output(["gsettings", *args], text=True).strip()

def value(raw):
    if raw.startswith("@as "):
        raw = raw[4:]
    return ast.literal_eval(raw)

def schema(slot):
    return CUSTOM + ":" + PREFIX + slot + "/"

def is_f8(bindings):
    return any(x.lower() == "f8" for x in bindings)

def configure(command):
    legacy = shlex.quote(os.path.join(os.path.dirname(command), "liteflow-toggle"))
    command = shlex.quote(command)
    slots = value(run("get", ROOT, "custom-list"))
    owned = []
    for slot in slots:
        if slot == "__dummy__":
            continue
        binding = value(run("get", schema(slot), "binding"))
        current = value(run("get", schema(slot), "command"))
        if current in (command, legacy):
            owned.append((slot, is_f8(binding)))
        elif is_f8(binding):
            raise RuntimeError("F8 already belongs to " + current)
    # Check Cinnamon's built-in keybindings too.
    for line in run("list-recursively", ROOT).splitlines():
        parts = line.split(None, 2)
        if len(parts) != 3 or parts[1] == "custom-list":
            continue
        try:
            bindings = value(parts[2])
        except (ValueError, SyntaxError):
            continue
        if isinstance(bindings, list) and is_f8(bindings):
            raise RuntimeError("F8 already belongs to " + parts[0] + " " + parts[1])
    active = [slot for slot, has_f8 in owned if has_f8]
    if len(active) > 1:
        raise RuntimeError("Multiple ParrotFlow F8 bindings; remove the duplicate in Keyboard settings.")
    slot = active[0] if active else (owned[0][0] if owned else None)
    if slot is None:
        slot = next("custom" + str(i) for i in range(len(slots)+1) if "custom" + str(i) not in slots)
    key = schema(slot)
    run("set", key, "name", "'ParrotFlow'")
    run("set", key, "command", repr(command))
    current_bindings = value(run("get", key, "binding"))
    if not is_f8(current_bindings):
        run("set", key, "binding", repr(current_bindings + ["F8"]))
    if slot not in slots:
        run("set", ROOT, "custom-list", repr(slots + [slot]))
    if slot not in value(run("get", ROOT, "custom-list")) or not is_f8(value(run("get", key, "binding"))) or value(run("get", key, "command")) != command:
        raise RuntimeError("Cinnamon F8 registration could not be verified")
    print("Cinnamon F8 configured. F9 is registered by the daemon.")

if __name__ == "__main__":
    try:
        configure(os.path.abspath(sys.argv[1]))
    except (RuntimeError, subprocess.CalledProcessError, ValueError, SyntaxError) as e:
        print("ParrotFlow shortcut setup failed: " + str(e), file=sys.stderr)
        sys.exit(1)
