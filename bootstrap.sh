#!/usr/bin/env bash
# Download the project source and invoke its canonical desktop setup.
set -euo pipefail
main() {
    if [[ $(uname -s) != Linux || $(uname -m) != x86_64 ]]; then
        printf '%s\n' 'Native setup requires x86-64 Linux. Use the web app: https://harqer.github.io/LiteFlow/' >&2
        return 1
    fi
    if [[ $EUID == 0 || -z ${DISPLAY:-} || ${XDG_SESSION_TYPE:-x11} == wayland ]]; then
        echo 'Run as your regular user in an X11 desktop session.' >&2
        return 1
    fi
    local desktop="${XDG_CURRENT_DESKTOP:-}"
    case "${desktop,,}" in *xfce*|*cinnamon*) ;; *) echo 'Native setup requires XFCE or Cinnamon.' >&2; return 1;; esac
    command -v apt-get >/dev/null || { echo 'Native setup requires an apt-based distribution.' >&2; return 1; }
    work=$(mktemp -d)
    trap 'rm -rf -- "$work"' EXIT
    curl -fL --retry 3 'https://github.com/Harqer/LiteFlow/archive/refs/heads/feat/parrotflow-rebrand.tar.gz' -o "$work/source.tar.gz"
    mkdir "$work/source"
    tar -xzf "$work/source.tar.gz" --strip-components=1 -C "$work/source"
    bash "$work/source/scripts/install-and-run"
}
main "$@"
