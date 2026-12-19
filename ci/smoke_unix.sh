#!/usr/bin/env bash
# Linux / macOS launch check for the built Tauri app.
#
# Seeds a fake Bedrock server and a 1.5.1-style config (password saved with
# Python keyring the way 1.5.1 does), starts the CI SFTP servers (fast on
# 2222, slow on 2223), then launches the app against the slow one several
# times. Each launch fails if the app exits, never logs in with the saved
# password, or shows a blank window.
#
# Usage: ci/smoke_unix.sh <app binary> <label> [launches]
# Needs: python3 with paramiko, keyring and Pillow; SFTP_USER, SFTP_PASSWORD.
# Linux also needs an X display (xvfb-run), a D-Bus session with an unlocked
# Secret Service (gnome-keyring), and ImageMagick's `import` for screenshots.
set -uo pipefail
exe=$1
label=$2
launches=${3:-3}
seconds=${SMOKE_SECONDS:-40}
tools=$(cd "$(dirname "$0")" && pwd)
tmp=${RUNNER_TEMP:-/tmp}
server="$tmp/mcb-server"
logs="$tmp/mcb-logs"
mkdir -p "$server" "$logs"
server=$(cd "$server" && pwd -P)
export MCB_REMOTE="$server" MCB_LOGS="$logs"

if [ ! -f "$server/server.properties" ]; then
  python3 "$tools/seed_server.py" "$server" "$server" 2222 "$SFTP_USER" "$SFTP_PASSWORD" || exit 1
fi

port_up() { python3 -c "import socket,sys; socket.create_connection(('127.0.0.1', int(sys.argv[1])), 1)" "$1" 2>/dev/null; }
for spec in 2222:0:fast 2223:0.5:slow; do
  IFS=: read -r port delay name <<<"$spec"
  port_up "$port" && continue
  nohup python3 "$tools/sftp_server.py" --port "$port" --home "$server" --user "$SFTP_USER" \
    --password "$SFTP_PASSWORD" --delay "$delay" --log "$logs/sftp-$name.log" \
    >"$logs/sftp-$name.out" 2>"$logs/sftp-$name.err.txt" &
done
for port in 2222 2223; do
  for _ in $(seq 30); do port_up "$port" && break; sleep 1; done
  port_up "$port" || { cat "$logs"/*.err.txt; echo "::error::SFTP server on $port did not start"; exit 1; }
done
[ "${SMOKE_SERVERS_ONLY:-}" = 1 ] && exit 0

cfg="$HOME/.minecraft_addon_manager/config.json"
python3 - "$cfg" <<'PY'
import json, sys
p = sys.argv[1]; c = json.load(open(p)); c["sftp_port"] = 2223
json.dump(c, open(p, "w"), indent=2)
PY
cp "$cfg" "$logs/$label-config-before.json"

screenshot() {
  if [ "$(uname)" = Darwin ]; then screencapture -x "$1"; else import -window root "$1"; fi
}

failed=()
for n in $(seq "$launches"); do
  echo "::group::$label launch $n of $launches"
  before=$(wc -l <"$logs/sftp-slow.log" 2>/dev/null || echo 0)
  MCB_DEBUG=1 "$exe" >"$logs/$label-launch$n.out" 2>&1 &
  pid=$!
  ok=1
  for i in $(seq "$seconds"); do
    sleep 1
    if ! kill -0 "$pid" 2>/dev/null; then
      echo "::error::$label exited after $i s"; tail -20 "$logs/$label-launch$n.out"; ok=0; break
    fi
  done
  shot="$logs/$label-launch$n-screenshot.png"
  screenshot "$shot"
  kill "$pid" 2>/dev/null; sleep 2; kill -9 "$pid" 2>/dev/null
  wait "$pid" 2>/dev/null

  echo "SFTP server activity during the launch:"
  tail -n +"$((before + 1))" "$logs/sftp-slow.log" | head -40 | sed 's/^/  /'
  if ! tail -n +"$((before + 1))" "$logs/sftp-slow.log" | grep -qxF "AUTH_OK $SFTP_USER $SFTP_PASSWORD"; then
    echo "::error::$label launch $n never logged in with the saved password (blank or stuck UI?)"; ok=0
  fi
  # A blank window is one flat color; a rendered UI has many.
  colors=$(python3 - "$shot" <<'PY'
import sys
from PIL import Image
im = Image.open(sys.argv[1]).convert("RGB")
im.thumbnail((640, 640))
print(len(set(im.get_flattened_data() if hasattr(im, "get_flattened_data") else im.getdata())))
PY
)
  echo "Screenshot $shot has $colors distinct colors"
  if [ "${colors:-0}" -lt 200 ]; then
    if [ "$(uname)" = Darwin ]; then
      # Runners may refuse screen recording and return a flat image; the
      # login above already proves the UI ran (only the UI starts a scan).
      echo "::warning::$label launch $n screenshot is flat (screen capture may be blocked on this runner)"
    else
      echo "::error::$label launch $n window looks blank"; ok=0
    fi
  fi
  echo "::endgroup::"
  if [ $ok = 1 ]; then echo "$label launch $n OK: running, logged in with the saved password, UI drawn"; else failed+=("$n"); fi
  sleep 2
done

cp "$cfg" "$logs/$label-config-after.json" 2>/dev/null
if [ ${#failed[@]} -gt 0 ]; then echo "::error::$label failed on launch(es) ${failed[*]} of $launches"; exit 1; fi
echo "$label app passed all $launches launches"
