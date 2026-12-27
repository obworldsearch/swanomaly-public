"""Lines over a socket that one thread reads while others write, plain or TLS.

A TLS socket must not be read and written from two threads at once (the two ends would stop answering each other now and then), so
every call into it is made under one lock and the waiting is done outside it."""

import select
import socket
import ssl
import threading
import time

_AGAIN = (BlockingIOError, InterruptedError, ssl.SSLWantReadError, ssl.SSLWantWriteError)


class Wire:
    def __init__(self, sock):
        sock.setblocking(False)
        self.sock = sock
        self.io = threading.Lock()  # one call into the socket at a time
        self.sending = threading.Lock()  # one line at a time
        self.buffer = bytearray()

    def send(self, data, timeout=60):
        deadline = time.monotonic() + timeout
        view = memoryview(data)
        with self.sending:
            while view:
                with self.io:
                    try:
                        view = view[self.sock.send(view):]
                        continue
                    except _AGAIN:
                        pass
                if time.monotonic() > deadline:
                    raise TimeoutError("the other end does not read")
                select.select([], [self.sock], [], 0.05)

    def line(self, limit, timeout=None):
        """The next line with its end, `b""` when the other end closed or sent more than `limit` bytes without one.
        Raises TimeoutError after `timeout` seconds without a whole line. Only one thread may call it."""
        deadline = None if timeout is None else time.monotonic() + timeout
        searched = 0
        while True:
            end = self.buffer.find(b"\n", searched)
            if end >= 0:
                line = bytes(self.buffer[:end + 1])
                del self.buffer[:end + 1]
                return line if len(line) <= limit else b""
            searched = len(self.buffer)
            if searched > limit:
                return b""
            with self.io:
                try:
                    data = self.sock.recv(65536)
                    if not data:
                        return b""
                    self.buffer += data
                    continue
                except _AGAIN:
                    pass
            if deadline is not None and time.monotonic() > deadline:
                raise TimeoutError("nothing was received")
            select.select([self.sock], [], [], 0.5)

    def close(self):
        """Wakes a reader and closes."""
        try:
            self.sock.shutdown(socket.SHUT_RDWR)
        except OSError:
            pass
        with self.io:
            try:
                self.sock.close()
            except OSError:
                pass
