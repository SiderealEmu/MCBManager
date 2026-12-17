"""Report what the Tauri app's WebView2 page is doing, over DevTools.

The app must have been started with
WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222.
Prints the page state, then reloads it and prints console messages, uncaught
errors and failed requests for a few seconds. Diagnostics only: always exits 0.
"""

import json
import sys
import time
import urllib.request

import websocket  # websocket-client

PORT = int(sys.argv[1]) if len(sys.argv) > 1 else 9222
STATE_JS = """JSON.stringify({
  url: location.href,
  title: document.title,
  tauri: '__TAURI_INTERNALS__' in window,
  rootChildren: document.getElementById('root') ? document.getElementById('root').childElementCount : null,
  bodyText: document.body ? document.body.innerText.slice(0, 600) : null,
  resources: performance.getEntriesByType('resource').map(e => e.name + ' ' + Math.round(e.duration) + 'ms'),
})"""


def show_webview_processes():
    import subprocess
    ps = (
        "Get-CimInstance Win32_Process | Where-Object { $_.Name -match 'msedgewebview2|mcbmanager' } | "
        "ForEach-Object { '{0} {1} {2}' -f $_.ProcessId, $_.Name, $_.CommandLine }"
    )
    out = subprocess.run(["powershell", "-NoProfile", "-Command", ps], capture_output=True, text=True)
    lines = out.stdout.strip().splitlines()
    print(f"WebView/app processes ({len(lines)}):")
    for line in lines[:15]:
        print("  " + line[:1500 if "--embedded-browser-webview=1" in line and "--type=" not in line else 300])
    ps = (
        "Get-ChildItem $env:LOCALAPPDATA -Directory | Where-Object { $_.Name -match 'mcbmanager' } | "
        "ForEach-Object { $_.FullName; Get-ChildItem $_.FullName -Name }"
    )
    out = subprocess.run(["powershell", "-NoProfile", "-Command", ps], capture_output=True, text=True)
    print("App data folders:\n  " + "\n  ".join(out.stdout.strip().splitlines()[:20]))


def main():
    show_webview_processes()
    try:
        targets = json.load(urllib.request.urlopen(f"http://127.0.0.1:{PORT}/json", timeout=5))
    except Exception as e:
        print(f"WebView DevTools not reachable on {PORT}: {e}")
        return
    pages = [t for t in targets if t.get("type") == "page"]
    print("DevTools targets:", [(t.get("type"), t.get("url")) for t in targets])
    if not pages:
        return
    ws = websocket.create_connection(pages[0]["webSocketDebuggerUrl"], timeout=10)
    next_id = [0]

    def send(method, params=None):
        next_id[0] += 1
        ws.send(json.dumps({"id": next_id[0], "method": method, "params": params or {}}))
        return next_id[0]

    def wait_for(msg_id, timeout=10):
        end = time.time() + timeout
        while time.time() < end:
            msg = json.loads(ws.recv())
            if msg.get("id") == msg_id:
                return msg
        return None

    r = wait_for(send("Runtime.evaluate", {"expression": STATE_JS, "returnByValue": True}))
    try:
        state = json.loads(r["result"]["result"]["value"])
        print("Page state before reload:")
        print(json.dumps(state, indent=2, ensure_ascii=False))
    except Exception:
        print("Page state: could not evaluate:", r)

    for m in ("Runtime.enable", "Log.enable", "Network.enable", "Page.enable"):
        wait_for(send(m))
    send("Page.reload", {"ignoreCache": True})
    print("Events after reload (15 s):")
    ws.settimeout(1)
    end = time.time() + 15
    while time.time() < end:
        try:
            msg = json.loads(ws.recv())
        except websocket.WebSocketTimeoutException:
            continue
        method = msg.get("method", "")
        p = msg.get("params", {})
        if method == "Runtime.consoleAPICalled":
            args = " ".join(str(a.get("value", a.get("description", ""))) for a in p.get("args", []))
            print(f"  console.{p.get('type')}: {args[:500]}")
        elif method == "Runtime.exceptionThrown":
            d = p.get("exceptionDetails", {})
            desc = d.get("exception", {}).get("description") or d.get("text")
            print(f"  UNCAUGHT: {str(desc)[:800]}")
        elif method == "Log.entryAdded":
            e = p.get("entry", {})
            print(f"  log.{e.get('level')}: {e.get('text', '')[:500]} {e.get('url', '')}")
        elif method == "Network.loadingFailed":
            print(f"  request failed: {p.get('errorText')} {p.get('blockedReason', '')}")
        elif method == "Network.responseReceived":
            resp = p.get("response", {})
            print(f"  {resp.get('status')} {resp.get('url', '')[:200]}")
    ws.settimeout(10)
    r = wait_for(send("Runtime.evaluate", {"expression": STATE_JS, "returnByValue": True}))
    try:
        print("Page state after reload:")
        print(json.dumps(json.loads(r["result"]["result"]["value"]), indent=2, ensure_ascii=False))
    except Exception:
        print("Page state after reload: could not evaluate:", r)


if __name__ == "__main__":
    try:
        main()
    except Exception as e:
        print(f"probe error: {e!r}")
    sys.exit(0)
