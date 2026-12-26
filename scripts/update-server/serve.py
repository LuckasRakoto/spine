#!/usr/bin/env python3
"""Spine's update and install server, for its owner only.

- The app and the install scripts send the update token
  (Authorization: Bearer <token>).
- A browser logs in with the password (HTTP Basic, any user name) and gets a
  landing page with downloads and one-line install commands.
- Anyone can read /about and /privacy (and the icon they show): Google asks
  for a public home page and privacy policy to let Spine sign people in.
- For everything else, anyone else gets a login prompt and nothing more.

It listens on localhost only; the Cloudflare tunnel puts it online. The
release workflow uploads each version into public/<version>/ and then
replaces public/latest.json, signed with minisign (latest.json.minisig).
"""

import base64
import hmac
import html
import json
import os
import sys
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer

HERE = os.path.dirname(os.path.abspath(__file__))
PUBLIC = os.path.join(HERE, "public")
PORT = int(os.environ.get("SPINE_UPDATE_PORT", "8787"))
BASE_URL = os.environ.get("SPINE_UPDATE_URL", "https://spine.luckas.online")


def secret(name):
    with open(os.path.join(HERE, name), encoding="utf-8") as f:
        value = f.read().strip()
    if len(value) < 16:
        sys.exit(f"{name} file is missing or too short")
    return value


# Pages anyone can read, without logging in.
OPEN_PAGES = {"/about": "about.html", "/privacy": "privacy.html"}

TOKEN = secret("token")
PASSWORD = secret("password")


def same(a, b):
    return hmac.compare_digest(a.encode(), b.encode())


def template(name):
    """An install script with the server's address, the token and the latest
    release filled in (empty when nothing is released yet)."""
    m = manifest() or {}
    assets = m.get("assets", {})
    values = {"BASE_URL": BASE_URL, "TOKEN": TOKEN, "VERSION": m.get("version", "")}
    for key, prefix in (("macos-universal", "MAC"), ("windows-x64", "WIN"), ("linux-x64", "LINUX")):
        a = assets.get(key, {})
        values[f"{prefix}_FILE"] = a.get("file", "")
        values[f"{prefix}_SHA256"] = a.get("sha256", "")
    with open(os.path.join(HERE, name), encoding="utf-8") as f:
        text = f.read()
    for k, v in values.items():
        text = text.replace(f"@{k}@", str(v))
    return text


def manifest():
    try:
        with open(os.path.join(PUBLIC, "latest.json"), encoding="utf-8") as f:
            return json.load(f)
    except (OSError, ValueError):
        return None


class Handler(SimpleHTTPRequestHandler):
    server_version = "spine-updates"
    sys_version = ""

    def __init__(self, *args, **kwargs):
        super().__init__(*args, directory=PUBLIC, **kwargs)

    def auth(self):
        """'token', 'password' or None."""
        got = self.headers.get("Authorization", "")
        if got.startswith("Bearer ") and same(got[7:].strip(), TOKEN):
            return "token"
        if got.startswith("Basic "):
            try:
                _, _, pw = base64.b64decode(got[6:].strip()).decode().partition(":")
            except (ValueError, UnicodeDecodeError):
                return None
            if same(pw, PASSWORD):
                return "password"
        return None

    def challenge(self):
        self.send_response(401)
        self.send_header("WWW-Authenticate", 'Basic realm="Spine", charset="UTF-8"')
        self.send_header("Content-Length", "0")
        self.end_headers()

    def send_text(self, body, content_type):
        data = body.encode()
        self.send_response(200)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(data)

    def route(self):
        path = self.path.split("?", 1)[0]
        if path in OPEN_PAGES:
            with open(os.path.join(HERE, OPEN_PAGES[path]), encoding="utf-8") as f:
                self.send_text(f.read(), "text/html; charset=utf-8")
            return
        if path != "/icon.png" and self.auth() is None:
            self.challenge()
            return
        if path in ("/", "/index.html"):
            self.send_text(landing_page(), "text/html; charset=utf-8")
        elif path == "/install.sh":
            self.send_text(template("install.sh"), "text/x-shellscript; charset=utf-8")
        elif path == "/install.ps1":
            self.send_text(template("install.ps1"), "text/plain; charset=utf-8")
        elif path == "/icon.png":
            if not os.path.exists(os.path.join(HERE, "icon.png")):
                self.send_error(404)
                return
            with open(os.path.join(HERE, "icon.png"), "rb") as f:
                data = f.read()
            self.send_response(200)
            self.send_header("Content-Type", "image/png")
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            if self.command != "HEAD":
                self.wfile.write(data)
        else:
            super().do_GET() if self.command == "GET" else super().do_HEAD()

    do_GET = route
    do_HEAD = route

    # No folder listings.
    def list_directory(self, path):
        self.send_error(404)
        return None

    def end_headers(self):
        self.send_header("Cache-Control", "no-store")
        if getattr(self, "path", "").split("?", 1)[0] not in OPEN_PAGES:
            self.send_header("X-Robots-Tag", "noindex")
        super().end_headers()

    def log_message(self, format, *args):  # noqa: A002 (the base class's name)
        # Cloudflare connects from localhost; log the visitor it reports.
        who = self.headers.get("CF-Connecting-IP", self.client_address[0]) if getattr(self, "headers", None) else "-"
        sys.stderr.write(f"{self.log_date_time_string()} {who} {format % args}\n")


def landing_page():
    m = manifest()
    esc = html.escape
    if m:
        version = esc(m.get("version", "?"))
        date = esc(m.get("date", "")[:10])
        rows = []
        labels = {"macos-universal": "macOS (Apple Silicon and Intel)", "windows-x64": "Windows (64-bit)", "linux-x64": "Linux (x86-64)"}
        for key, label in labels.items():
            a = m.get("assets", {}).get(key)
            if a:
                mb = a.get("size", 0) / 1e6
                rows.append(f'<li><a href="/{esc(a["file"])}">{label}</a> <span class="muted">{mb:.0f} MB</span></li>')
        downloads = "<ul>" + "".join(rows) + "</ul>"
        status = f"Latest version <b>{version}</b> <span class=\"muted\">· {date}</span>"
    else:
        downloads = "<p class=\"muted\">No release has been published yet. Push a version tag to build one.</p>"
        status = "No release yet"
    sh = f'curl -fsSL -H "Authorization: Bearer {TOKEN}" {BASE_URL}/install.sh | sh'
    ps = f"irm {BASE_URL}/install.ps1 -Headers @{{Authorization='Bearer {TOKEN}'}} | iex"
    return f"""<!DOCTYPE html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="robots" content="noindex"><title>Spine</title><link rel="icon" href="/icon.png">
<style>
:root {{ color-scheme: light dark; --bg:#f6f4ef; --fg:#22232b; --muted:#6b6f7b; --card:#fff; --line:#e2ded5; --accent:#5b6cff; }}
@media (prefers-color-scheme: dark) {{ :root {{ --bg:#1b1c22; --fg:#e8e8ee; --muted:#9a9cab; --card:#24262e; --line:#33363f; --accent:#8b97ff; }} }}
* {{ box-sizing: border-box; }}
body {{ margin:0; font:16px/1.55 -apple-system, "Segoe UI", system-ui, sans-serif; background:var(--bg); color:var(--fg); }}
main {{ max-width:760px; margin:0 auto; padding:56px 24px; }}
header {{ display:flex; align-items:center; gap:18px; margin-bottom:28px; }}
header img {{ width:72px; height:72px; }}
h1 {{ margin:0; font-size:30px; }} h2 {{ font-size:17px; margin:0 0 10px; }}
.muted {{ color:var(--muted); }}
section {{ background:var(--card); border:1px solid var(--line); border-radius:12px; padding:20px 22px; margin:16px 0; }}
pre {{ margin:8px 0 0; padding:12px 14px; border-radius:8px; background:var(--bg); border:1px solid var(--line); overflow-x:auto; font:13px/1.5 ui-monospace, Menlo, Consolas, monospace; white-space:pre-wrap; word-break:break-all; }}
button {{ margin-top:8px; font:inherit; font-size:14px; padding:5px 12px; border-radius:7px; border:1px solid var(--line); background:var(--card); color:var(--fg); cursor:pointer; }}
a {{ color:var(--accent); }} ul {{ margin:6px 0 0; padding-left:20px; }} li {{ margin:4px 0; }}
</style></head><body><main>
<header><img src="/icon.png" alt=""><div><h1>Spine</h1><div>{status}</div></div></header>
<section><h2>macOS and Linux</h2>
<div class="muted">Paste in Terminal. On a Mac it installs Spine.app in Applications; on Linux in ~/.local, with a menu entry.</div>
<pre id="sh">{esc(sh)}</pre><button type="button" onclick="copyCommand('sh', this)">Copy</button></section>
<section><h2>Windows</h2>
<div class="muted">Paste in PowerShell. It installs Spine for your user, with a Start menu entry and an uninstaller in Settings &gt; Apps.</div>
<pre id="ps">{esc(ps)}</pre><button type="button" onclick="copyCommand('ps', this)">Copy</button></section>
<section><h2>Downloads</h2>{downloads}
<p class="muted">The commands above are easier: a Mac blocks apps downloaded with a browser until you allow them in System Settings &gt; Privacy &amp; Security.</p></section>
<p class="muted">Once installed, Spine updates itself: Settings &gt; Help &gt; Check for updates.</p>
</main><script>
// Copy during the click itself, with the older copy command: the clipboard
// API can be missing, refused, or never answer, and a copy made after waiting
// for it may no longer count as part of the click. The API is the backup, with
// a time limit. If both fail, the command stays selected for Ctrl+C / Cmd+C.
function copyCommand(id, button) {{
  const pre = document.getElementById(id);
  const sel = window.getSelection();
  const done = (ok) => {{
    if (ok) sel.removeAllRanges();
    const keys = /Mac|iPhone|iPad/.test(navigator.platform) ? "Cmd+C" : "Ctrl+C";
    button.textContent = ok ? "Copied" : "Selected: press " + keys;
    clearTimeout(button.reset);
    button.reset = setTimeout(() => button.textContent = "Copy", 2500);
  }};
  const range = document.createRange();
  range.selectNodeContents(pre);
  sel.removeAllRanges();
  sel.addRange(range);
  let ok = false;
  try {{ ok = document.execCommand("copy"); }} catch (e) {{}}
  if (ok || !navigator.clipboard) {{
    done(ok);
    return;
  }}
  const timeout = new Promise((_, reject) => setTimeout(reject, 1000));
  Promise.race([navigator.clipboard.writeText(pre.textContent), timeout])
    .then(() => done(true), () => done(false));
}}
</script></body></html>
"""


if __name__ == "__main__":
    os.makedirs(PUBLIC, exist_ok=True)
    ThreadingHTTPServer(("127.0.0.1", PORT), Handler).serve_forever()
