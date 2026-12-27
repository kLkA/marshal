"""Plays the releases of GitHub for install_test.sh: fake_github.py <folder> <file for the port>

<folder>/latest has the newest tag, and <folder>/<tag>/ has the files of a release.
"""

import http.server
import os
import pathlib
import socketserver
import sys

root, port_file = map(pathlib.Path, sys.argv[1:])


class GitHub(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        path = self.path.split("/releases/")[-1]
        if path == "latest":
            self.redirect("/releases/tag/" + (root / "latest").read_text().strip())
        elif path.startswith("tag/"):
            self.answer(b"a page")
        elif path.startswith("download/"):
            self.redirect("/files/" + path[len("download/"):])
        else:
            file = root / path[len("/files/"):]
            self.answer(file.read_bytes() if file.is_file() else None)

    do_HEAD = do_GET

    def redirect(self, path):
        self.send_response(302)
        self.send_header("Location", f"http://{self.headers['Host']}{path}")
        self.send_header("Content-Length", "0")
        self.end_headers()

    def answer(self, body):
        self.send_response(404 if body is None else 200)
        self.send_header("Content-Length", str(len(body or b"")))
        self.end_headers()
        if self.command == "GET":
            self.wfile.write(body or b"")

    def log_message(self, *_):
        pass


class Server(http.server.ThreadingHTTPServer):
    def server_bind(self):
        # The class above asks the system for the name of the address, and on a Mac that can take longer than the whole test.
        socketserver.TCPServer.server_bind(self)
        self.server_name, self.server_port = self.server_address


server = Server(("127.0.0.1", 0), GitHub)
port_file.with_suffix(".new").write_text(str(server.server_port))
os.rename(port_file.with_suffix(".new"), port_file)
server.serve_forever()
