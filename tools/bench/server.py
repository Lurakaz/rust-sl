"""Starts either server and talks to its console.

original: SCPSL.x86_64 with -console<port>, the TCP protocol LocalAdmin speaks.
rust:     sl-server, commands on stdin and responses on stdout.
"""
import os
import queue
import re
import signal
import socket
import struct
import subprocess
import threading
import time

READY = re.compile(r"waiting for players", re.I)
ANSI = re.compile(r"\x1b\[[0-9;]*m")


class Server:
    def __init__(self, kind, install, binary=None, log=None, frames=None, port=7777):
        self.kind = kind
        self.lines = queue.Queue()
        self.ready = threading.Event()
        self.ready_at = None
        self.log = open(log, "w", buffering=1 << 16) if log else None
        self.sock = None
        self.tracer = None
        self.frames = frames
        env = dict(os.environ, SL_FRAMES=frames or "")
        self.started = time.monotonic()
        if kind == "original":
            listener = socket.create_server(("127.0.0.1", 0))
            listener.settimeout(60)
            console = listener.getsockname()[1]
            args = [f"{install}/SCPSL.x86_64", "-batchmode", "-nographics", f"-port{port}",
                    f"-console{console}", f"-id{os.getpid()}", "-logFile", "/dev/null"]
            self.proc = subprocess.Popen(args, cwd=install, env=env, stdin=subprocess.DEVNULL,
                                         stdout=subprocess.DEVNULL, stderr=subprocess.STDOUT)
            self.sock = listener.accept()[0]
            listener.close()
            target = self._read_socket
        else:
            args = [binary, f"-port{port}"]
            self.proc = subprocess.Popen(args, cwd=install, stdin=subprocess.PIPE,
                                         stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
            target = self._read_pipe
            if frames:
                # Server::late_update runs once per iteration of the main loop.
                self.tracer = subprocess.Popen(
                    ["bpftrace", "-B", "line", "-o", frames, "-e",
                     f'uprobe:{binary}:*Server11late_update* {{ printf("%llu\\n", nsecs); }}'], stdout=subprocess.DEVNULL)
        threading.Thread(target=target, daemon=True).start()

    def _line(self, text):
        now = time.monotonic()
        if self.log:
            self.log.write(f"{now - self.started:.3f} {text}\n")
        if not self.ready.is_set() and READY.search(text):
            self.ready_at = now - self.started
            self.ready.set()
        self.lines.put((now, text))

    def _read_socket(self):
        stream = self.sock.makefile("rb")
        while code := stream.read(1):
            # Codes from 16 are events without text.
            if code[0] < 16:
                size = struct.unpack("<i", stream.read(4))[0]
                self._line(stream.read(size).decode("utf-8", "replace"))

    def _read_pipe(self):
        for line in self.proc.stdout:
            self._line(ANSI.sub("", line.decode("utf-8", "replace")).rstrip("\n"))

    def send(self, command):
        data = command.encode()
        if self.sock:
            self.sock.sendall(struct.pack("<i", len(data)) + data)
        else:
            self.proc.stdin.write(data + b"\n")
            self.proc.stdin.flush()

    def drain(self):
        out = []
        while True:
            try:
                out.append(self.lines.get_nowait())
            except queue.Empty:
                return out

    def ask(self, command, pattern, timeout=5):
        """Sends a command and returns (regex match, seconds until the response)."""
        sent = time.monotonic()
        self.send(command)
        while (left := sent + timeout - time.monotonic()) > 0:
            try:
                at, text = self.lines.get(timeout=left)
            except queue.Empty:
                break
            if m := re.search(pattern, text):
                return m, at - sent
        return None, None

    def frame_times(self):
        """CLOCK_MONOTONIC seconds of every frame so far."""
        with open(self.frames, "rb") as f:
            data = f.read()
        if self.kind == "original":
            return [t / 1e9 for (t,) in struct.iter_unpack("<q", data[:len(data) // 8 * 8])]
        return [int(line) / 1e9 for line in data.split(b"\n")[:-1] if line]

    def stop(self):
        if self.tracer:
            self.tracer.send_signal(signal.SIGINT)
            self.tracer.wait()
        if self.proc.poll() is None:
            self.proc.send_signal(signal.SIGTERM)
            try:
                self.proc.wait(8)
            except subprocess.TimeoutExpired:
                self.proc.kill()
                self.proc.wait()
        if self.log:
            self.log.close()
