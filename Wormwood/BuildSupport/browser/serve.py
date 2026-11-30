#!/usr/bin/env python3
from http.server import ThreadingHTTPServer, SimpleHTTPRequestHandler
from pathlib import Path
import os
import urllib.request, urllib.error
os.chdir(Path(__file__).resolve().parents[2]/'output/browser-game')
PORT=int(os.environ.get('MIRROR_BROWSER_PORT','8770'))
HOST_PORT=int(os.environ.get('MIRROR_LOCAL_HOST_PORT','18749'))
if not (1024<=PORT<=65535 and 1024<=HOST_PORT<=65535):raise ValueError('Invalid development port')
class Handler(SimpleHTTPRequestHandler):
    def bridge(self):
        endpoint=self.path.removeprefix('/host-bridge/')
        allowed={'status','audio','command','session','session-update','history'}
        if os.environ.get('MIRROR_LOCAL_PLUGIN_BRIDGE')=='1':allowed.update(('plugin-process','plugin-capabilities'))
        if endpoint in ('plugin-process','plugin-capabilities') and self.command!='POST':
            self.send_error(405);return
        if endpoint not in allowed:
            self.send_error(404);return
        if self.headers.get('Origin') not in (None,f'http://127.0.0.1:{PORT}'):
            self.send_error(403);return
        token=self.headers.get('Authorization','')
        if not token.startswith('Bearer ') or len(token)!=55:
            self.send_error(403);return
        size=int(self.headers.get('Content-Length','0'))
        if size>(72*1024*1024 if endpoint=='session-update' else 256*1024 if endpoint=='plugin-process' else 1024):self.send_error(413);return
        data=self.rfile.read(size) if self.command=='POST' else None
        request=urllib.request.Request(f'http://127.0.0.1:{HOST_PORT}/'+endpoint,data=data,headers={'Authorization':token,'Content-Type':'application/json'})
        try:
            with urllib.request.urlopen(request,timeout=65 if endpoint=='session-update' else 30) as response:
                limit=72*1024*1024 if endpoint=='session' else 512*1024 if endpoint=='plugin-process' else 256*1024
                payload=response.read(limit+1)
                if len(payload)>limit:raise ValueError('Host packet too large')
                self.send_response(200);self.send_header('Content-Type',response.headers.get('Content-Type','application/octet-stream'));self.send_header('Content-Length',str(len(payload)));self.end_headers();self.wfile.write(payload)
        except Exception:
            self.send_error(502,'Local host unavailable')
    def do_GET(self):
        if self.path.startswith('/host-bridge/'):self.bridge()
        else:super().do_GET()
    def do_POST(self):
        if self.path.startswith('/host-bridge/'):self.bridge()
        else:self.send_error(404)

    def end_headers(self):
        self.send_header('Cross-Origin-Opener-Policy','same-origin')
        self.send_header('Cross-Origin-Embedder-Policy','require-corp')
        self.send_header('Cache-Control','no-store')
        super().end_headers()
ThreadingHTTPServer(('127.0.0.1',PORT),Handler).serve_forever()
