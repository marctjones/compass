#!/usr/bin/env bash
# Compass MVP painted loads and a live TCP switch in one open window.
# Usage: tests/mvp_loads.sh [output-directory]
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
out="${1:-$root/target/mvp-loads}"
mkdir -p "$out"

export CC="${CC:-gcc}"
export CXX="${CXX:-g++}"
export DISPLAY="${DISPLAY:-:1}"
if [ -z "${XDG_RUNTIME_DIR:-}" ]; then
    export XDG_RUNTIME_DIR="${TMPDIR:-/tmp}/runtime-${USER:-ubuntu}"
    mkdir -p "$XDG_RUNTIME_DIR"
fi
export XDG_CONFIG_HOME="${XDG_CONFIG_HOME:-$out/config-home}"
mkdir -p "$XDG_CONFIG_HOME"
stdc="$("$CXX" -print-file-name=libstdc++.so)"
if [ -f "$stdc" ]; then
    stdc_dir="$(cd "$(dirname "$stdc")" && pwd)"
    export LIBRARY_PATH="${stdc_dir}${LIBRARY_PATH:+:$LIBRARY_PATH}"
fi

cd "$root"
cargo build --release

bin="${CARGO_TARGET_DIR:-$root/target}/release/compass"
onion="https://duckduckgogg42xjoc72x3sjasowoarfbgcmvfimaftt6twagswzczad.onion/"

run_shot() {
    local name="$1"
    shift
    echo "=== ${name} ==="
    timeout 420 "$bin" "$@" \
        --screenshot "$out/${name}.png" \
        --report "$out/${name}.txt"
}

run_shot tcp-off-https "https://example.com/"
run_shot tcp-off-onion "$onion"
run_shot tcp-on-https --tcp "https://example.com/"
run_shot closed --closed "https://example.com/"

python3 - "$out" <<'PY'
import sys
from pathlib import Path

out = Path(sys.argv[1])

def counts(path):
    text = path.read_text().strip()
    fields = dict(item.split("=", 1) for item in text.split() if "=" in item)
    parsed = {key: int(fields[key]) for key in ("tcp", "tor", "unix", "file")}
    parsed["title"] = fields.get("title", "").replace("_", " ")
    parsed["chrome"] = fields.get("chrome", "").replace("_", " ")
    parsed["stored"] = fields.get("stored", "").replace("_", " ")
    parsed["egress"] = fields.get("egress", "")
    return parsed

def png_ok(path):
    data = path.read_bytes()
    if data[:8] != b"\x89PNG\r\n\x1a\n" or len(data) < 24:
        return False
    return path.stat().st_size > 1000

errors = []
tcp_off = counts(out / "tcp-off-https.txt")
onion = counts(out / "tcp-off-onion.txt")
tcp_on = counts(out / "tcp-on-https.txt")
closed = counts(out / "closed.txt")

if tcp_off["tcp"] != 0 or tcp_off["tor"] < 1 or tcp_off["title"] != "Example Domain" or not png_ok(out / "tcp-off-https.png"):
    errors.append(f"TCP-off https failed: {tcp_off}")
if tcp_off["chrome"] != "https::tor//example.com/" or tcp_off["stored"] != "https://example.com/" or tcp_off["egress"] != "tor":
    errors.append(f"TCP-off chrome lost the Tor egress: {tcp_off}")
if onion["tcp"] != 0 or onion["tor"] < 1 or "DuckDuckGo" not in onion["title"] or not png_ok(out / "tcp-off-onion.png"):
    errors.append(f"TCP-off onion failed: {onion}")
if tcp_on["tcp"] < 1 or tcp_on["title"] != "Example Domain" or not png_ok(out / "tcp-on-https.png"):
    errors.append(f"TCP-on https failed: {tcp_on}")
if tcp_on["chrome"] != "https::tcp//example.com/" or tcp_on["stored"] != "https://example.com/" or tcp_on["egress"] != "tcp":
    errors.append(f"TCP-on chrome lost the TCP egress: {tcp_on}")
if closed["tcp"] != 0 or closed["tor"] != 0 or closed["title"] == "Example Domain":
    errors.append(f"closed load did not fail: {closed}")

if errors:
    print("FAIL painted loads")
    for error in errors:
        print(error)
    sys.exit(1)
print("PASS painted loads")
print(tcp_off)
print(onion)
print(tcp_on)
print(closed)
PY

sock="${TMPDIR:-/tmp}/compass-mvp-$$.sock"
rm -f "$sock"
log="$out/window.log"
: > "$log"
"$bin" about:blank --control-socket "$sock" >"$log" 2>&1 &
pid=$!
cleanup() {
    if kill -0 "$pid" 2>/dev/null; then
        python3 - "$sock" <<'PY' || true
import socket, sys
s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
s.settimeout(5)
s.connect(sys.argv[1])
s.sendall(b"quit\n")
s.close()
PY
        kill "$pid" 2>/dev/null || true
        wait "$pid" 2>/dev/null || true
    fi
    rm -f "$sock"
}
trap cleanup EXIT

for _ in $(seq 1 120); do
    if [ -S "$sock" ]; then
        break
    fi
    if ! kill -0 "$pid" 2>/dev/null; then
        echo "Compass exited before the control socket appeared" >&2
        cat "$log" >&2
        exit 1
    fi
    sleep 0.5
done
if [ ! -S "$sock" ]; then
    echo "control socket did not appear" >&2
    cat "$log" >&2
    exit 1
fi

python3 - "$sock" "$out" <<'PY'
import socket
import sys
import time
from pathlib import Path

sock, out = sys.argv[1], Path(sys.argv[2])
onion = "https://duckduckgogg42xjoc72x3sjasowoarfbgcmvfimaftt6twagswzczad.onion/"

def send(line, wait=0.2):
    s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    s.settimeout(30)
    s.connect(sock)
    s.sendall((line + "\n").encode())
    data = b""
    deadline = time.time() + 5
    while time.time() < deadline:
        try:
            chunk = s.recv(4096)
        except TimeoutError:
            break
        if not chunk:
            break
        data += chunk
        if b"\n" in data:
            break
    s.close()
    time.sleep(wait)
    return data.decode().strip()

def status():
    text = send("status", wait=0)
    fields = dict(item.split("=", 1) for item in text.split() if "=" in item)
    counts = {key: int(fields[key]) for key in ("tcp", "tor", "udp", "fetches_tcp", "fetches_tor")}
    title = fields.get("title", "").replace("_", " ")
    return counts, title, text

def wait_page(timeout, title, fetches_tcp=None, fetches_tor=None, tcp=None):
    deadline = time.time() + timeout
    last = None
    stable_since = None
    stable_key = None
    while time.time() < deadline:
        counts, got_title, text = status()
        last = text
        ready = title in got_title
        if fetches_tcp is not None and counts["fetches_tcp"] < fetches_tcp:
            ready = False
        if fetches_tor is not None and counts["fetches_tor"] < fetches_tor:
            ready = False
        if tcp is not None and counts["tcp"] != tcp:
            ready = False
        key = (got_title, counts["fetches_tcp"], counts["fetches_tor"], counts["tcp"])
        if ready:
            if key == stable_key:
                if stable_since is not None and time.time() - stable_since >= 3:
                    return counts, text
            else:
                stable_key = key
                stable_since = time.time()
        else:
            stable_key = None
            stable_since = None
        time.sleep(1)
    raise SystemExit(f"timed out waiting for {title}: {last}")

errors = []
start, start_title, start_text = status()
(out / "live-start.txt").write_text(start_text + "\n")
if start["tcp"] != 0 or start["tor"] != 1:
    errors.append(f"window did not start with TCP off and Tor on: {start_text}")

send("reset")
send("navigate https://example.com/")
off, off_text = wait_page(300, "Example Domain", fetches_tor=1, tcp=0)
(out / "live-tcp-off.txt").write_text(off_text + "\n")
if off["fetches_tcp"] != 0:
    errors.append(f"TCP-off load used TCP: {off_text}")
if "chrome=https::tor//example.com/" not in off_text:
    errors.append(f"TCP-off chrome lost the Tor egress: {off_text}")
if "stored=https://example.com/" not in off_text:
    errors.append(f"TCP-off stored URL was rewritten: {off_text}")

send("tcp on")
on_status, _, on_status_text = status()
(out / "live-tcp-on-status.txt").write_text(on_status_text + "\n")
if on_status["tcp"] != 1:
    errors.append(f"live TCP on did not stick: {on_status_text}")

# Sticky host is on by default, so example.com stays on Tor after TCP is on.
send("reset")
send("navigate https://example.com/")
stuck, stuck_text = wait_page(300, "Example Domain", fetches_tor=1, tcp=1)
(out / "live-sticky-tor.txt").write_text(stuck_text + "\n")
if stuck["fetches_tcp"] != 0:
    errors.append(f"sticky host moved example.com onto TCP: {stuck_text}")
if "chrome=https::tor//example.com/" not in stuck_text:
    errors.append(f"sticky chrome lost the Tor egress: {stuck_text}")

send("sticky off")
send("reset")
send("navigate https://example.com/")
on, on_text = wait_page(180, "Example Domain", fetches_tcp=1, tcp=1)
(out / "live-tcp-on.txt").write_text(on_text + "\n")
if "chrome=https::tcp//example.com/" not in on_text:
    errors.append(f"TCP-on chrome lost the TCP egress: {on_text}")

send("reset")
send(f"navigate {onion}")
onion_counts, onion_text = wait_page(300, "DuckDuckGo", fetches_tor=1, tcp=1)
(out / "live-onion-tcp-on.txt").write_text(onion_text + "\n")

send("sticky on")
send("tcp off")
off_status, _, off_status_text = status()
(out / "live-tcp-off-again-status.txt").write_text(off_status_text + "\n")
if off_status["tcp"] != 0:
    errors.append(f"live TCP off did not stick: {off_status_text}")

# TCP off reloads the current page. Wait for that before the next navigation.
wait_page(300, "DuckDuckGo", fetches_tor=1, tcp=0)
send("reset")
send("navigate https://example.com/")
again, again_text = wait_page(300, "Example Domain", fetches_tor=1, tcp=0)
(out / "live-tcp-off-again.txt").write_text(again_text + "\n")
if again["fetches_tcp"] != 0:
    errors.append(f"TCP-off reload used TCP: {again_text}")

send("quit")
if errors:
    print("FAIL live switch")
    for error in errors:
        print(error)
    sys.exit(1)
print("PASS live switch")
print(start_text)
print(off_text)
print(on_text)
print(onion_text)
print(again_text)
PY
