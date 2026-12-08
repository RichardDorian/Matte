#!/usr/bin/env python3
"""Development-only phone remote and IPTV relay for a local TV OS VM."""

import argparse
import hmac
import json
import select
import shutil
import secrets
import socket
import subprocess
import threading
from http.server import BaseHTTPRequestHandler, HTTPServer, ThreadingHTTPServer
from urllib.parse import urlsplit

KEYS = {
    "up": "up", "down": "down", "left": "left", "right": "right",
    "ok": "ret", "back": "esc", "home": "h", "menu": "m",
}
GUEST_HOST = "10.0.2.2"

PAGE = """<!doctype html>
<html lang="en"><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>TV OS remote</title>
<style>
body {background:#15171a;color:white;font:1rem system-ui;max-width:22rem;margin:12vh auto;padding:1rem}
main {display:grid;grid-template-columns:repeat(3,1fr);gap:.5rem}
button {border:1px solid #657181;border-radius:.5rem;background:#272d35;color:white;
min-height:4rem;font:inherit;touch-action:manipulation}
[data-key=up] {grid-column:2} [data-key=left] {grid-column:1}
[data-key=down] {grid-column:2} [data-key=back] {grid-column:1}
</style>
<h1>TV OS remote</h1>
<main>{buttons}</main><p id="status" role="status"></p>
<script>
const status = document.getElementById('status');
const token = location.hash.slice(1);
if (!token) status.textContent = 'Open the pairing link printed on the QEMU host.';
document.querySelectorAll('button').forEach(button => {
  button.disabled = !token;
  button.addEventListener('click', async () => {
    try {
      const result = await fetch('/key/' + button.dataset.key, {
        method: 'POST', headers: {Authorization: 'Bearer ' + token}
      });
      status.textContent = result.ok ? '' : 'Command refused or VM unavailable.';
    } catch (_) { status.textContent = 'Remote disconnected.'; }
  });
});
</script></html>"""


def send_key(path, key):
    with socket.socket(socket.AF_UNIX) as qmp:
        qmp.settimeout(2)
        qmp.connect(path)
        with qmp.makefile("rwb") as stream:
            def read_message():
                return json.loads(stream.readline(65536))

            def execute(name, arguments=None):
                message = {"execute": name, "id": name}
                if arguments is not None:
                    message["arguments"] = arguments
                stream.write(json.dumps(message).encode() + b"\n")
                stream.flush()
                for _ in range(32):
                    reply = read_message()
                    if reply.get("id") == name:
                        if "return" in reply:
                            return
                        raise ValueError(f"{name} rejected by QEMU")
                raise ValueError(f"{name} missing QEMU reply")

            if "QMP" not in read_message():
                raise ValueError("Missing QMP greeting")
            execute("qmp_capabilities")
            execute("send-key", {
                "keys": [{"type": "qcode", "data": key}],
                "hold-time": 60,
            })


class Handler(BaseHTTPRequestHandler):
    def setup(self):
        super().setup()
        self.connection.settimeout(4)

    def log_message(self, *_):
        pass

    def reply(self, status, body=b"", content_type="text/plain"):
        self.send_response(status)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.send_header("Referrer-Policy", "no-referrer")
        self.send_header("X-Content-Type-Options", "nosniff")
        self.end_headers()
        if body:
            self.wfile.write(body)


class Remote(Handler):
    def do_GET(self):
        if self.path != "/":
            return self.reply(404)
        buttons = "".join(
            f'<button data-key="{key}">{key.title()}</button>' for key in KEYS
        )
        self.reply(200, PAGE.replace("{buttons}", buttons).encode(), "text/html; charset=utf-8")

    def do_POST(self):
        expected = f"Bearer {self.server.token}".encode()
        actual = self.headers.get("Authorization", "").encode()
        if not hmac.compare_digest(actual, expected):
            return self.reply(403)
        if self.headers.get("Transfer-Encoding") or self.headers.get("Content-Length", "0") != "0":
            return self.reply(400)
        key = KEYS.get(self.path.removeprefix("/key/")) if self.path.startswith("/key/") else None
        if key is None:
            return self.reply(404)
        try:
            send_key(self.server.qmp, key)
        except (OSError, ValueError):
            return self.reply(503)
        self.reply(204)


class Relay(Handler):
    def do_GET(self):
        if self.path == "/phone.m3u":
            url = f"http://{GUEST_HOST}:{self.server.server_port}/screen.ts"
            body = f'#EXTM3U\n#EXTINF:-1,Phone screen\n{url}\n'
            return self.reply(200, body.encode(), "audio/x-mpegurl")
        if self.path != "/screen.ts":
            return self.reply(404)

        if not self.server.stream_lock.acquire(blocking=False):
            return self.reply(503)
        try:
            self.stream_video()
        finally:
            self.server.stream_lock.release()

    def stream_video(self):
        command = [
            "ffmpeg", "-nostdin", "-hide_banner", "-loglevel", "error",
            *self.server.source, "-map", "0:v:0", "-an",
            "-vf", "scale=w='min(1280,iw)':h=-2:force_divisible_by=2",
            "-c:v", "libx264", "-pix_fmt", "yuv420p", "-preset", "ultrafast",
            "-tune", "zerolatency", "-g", "24", "-f", "mpegts", "pipe:1",
        ]
        with subprocess.Popen(command, stdout=subprocess.PIPE) as encoder:
            try:
                self.send_response(200)
                self.send_header("Content-Type", "video/mp2t")
                self.send_header("Cache-Control", "no-store")
                self.end_headers()
                while not self.server.stopping.is_set():
                    readable, _, _ = select.select([encoder.stdout, self.connection], [], [], 0.5)
                    if self.connection in readable:
                        break
                    if encoder.stdout in readable:
                        chunk = encoder.stdout.read1(16384)
                        if not chunk:
                            break
                        self.wfile.write(chunk)
            except OSError:
                pass
            finally:
                encoder.kill()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--qmp", required=True, help="Unix socket of the TV OS VM")
    parser.add_argument("--bind", default="127.0.0.1", help="host IPv4 address for the remote")
    parser.add_argument("--port", type=int, default=8765)
    parser.add_argument("--stream-port", type=int, default=8766)
    source = parser.add_mutually_exclusive_group()
    source.add_argument("--rtsp", help="RTSP Server URL displayed by ScreenStream on Android")
    source.add_argument("--demo", action="store_true", help="relay a generated test pattern")
    args = parser.parse_args()
    if args.rtsp:
        try:
            url = urlsplit(args.rtsp)
            valid = url.scheme == "rtsp" and url.hostname and not url.fragment
        except ValueError:
            valid = False
        if not valid:
            parser.error("--rtsp requires an rtsp:// URL")

    if (args.rtsp or args.demo) and not shutil.which("ffmpeg"):
        parser.error("ffmpeg is required for the video relay")

    with HTTPServer((args.bind, args.port), Remote) as remote:
        remote.token = secrets.token_urlsafe(24)
        remote.qmp = args.qmp
        if args.rtsp or args.demo:
            with ThreadingHTTPServer(("127.0.0.1", args.stream_port), Relay) as relay:
                relay.stream_lock = threading.Lock()
                relay.stopping = threading.Event()
                if args.demo:
                    relay.source = ["-re", "-f", "lavfi", "-i", "testsrc2=size=960x540:rate=24"]
                else:
                    relay.source = ["-rtsp_transport", "tcp", "-timeout", "5000000", "-i", args.rtsp]
                thread = threading.Thread(target=relay.serve_forever)
                thread.start()
                try:
                    print(f"IPTV playlist: http://{GUEST_HOST}:{relay.server_port}/phone.m3u", flush=True)
                    serve_remote(remote, args.bind)
                finally:
                    relay.stopping.set()
                    relay.shutdown()
                    thread.join()
        else:
            serve_remote(remote, args.bind)


def serve_remote(server, bind):
    print(f"Pairing link: http://{bind}:{server.server_port}/#{server.token}", flush=True)
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass


if __name__ == "__main__":
    main()
