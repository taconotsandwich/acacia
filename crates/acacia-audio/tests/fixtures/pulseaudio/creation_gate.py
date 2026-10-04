import select
import socket
import struct
import threading


class CreationGate:
    def __init__(self, path, upstream):
        self.path = path
        self.upstream = upstream
        self.stopping = threading.Event()
        self.released = threading.Event()
        self.lock = threading.Lock()
        self.held = 0
        self.errors = []
        self.workers = []
        self.listener = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self.listener.bind(str(path))
        self.listener.listen()
        self.listener.settimeout(0.1)
        self.worker = threading.Thread(target=self.accept)
        self.worker.start()

    def accept(self):
        while not self.stopping.is_set():
            try:
                client, _ = self.listener.accept()
            except TimeoutError:
                continue
            worker = threading.Thread(target=self.forward, args=(client,))
            self.workers.append(worker)
            worker.start()

    def forward(self, client):
        try:
            with client, socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as server:
                server.settimeout(1)
                server.connect(str(self.upstream))
                client.settimeout(1)
                buffered = bytearray()
                held = []
                while not self.stopping.is_set():
                    if self.released.is_set() and held:
                        for packet in held:
                            server.sendall(packet)
                        held.clear()
                    readable, _, _ = select.select([client, server], [], [], 0.02)
                    for source in readable:
                        block = source.recv(65536)
                        if not block:
                            return
                        if source is server:
                            client.sendall(block)
                            continue
                        buffered.extend(block)
                        while len(buffered) >= 20:
                            length, channel = struct.unpack_from('!II', buffered)
                            assert length <= 32 * 1024 * 1024, length
                            size = 20 + length
                            if len(buffered) < size:
                                break
                            packet = bytes(buffered[:size])
                            del buffered[:size]
                            command = None
                            if channel == 0xffffffff and length >= 5 and packet[20] == ord('L'):
                                command = struct.unpack_from('!I', packet, 21)[0]
                            if command in (3, 5) and not self.released.is_set():
                                held.append(packet)
                                with self.lock:
                                    self.held += 1
                            else:
                                server.sendall(packet)
        except (BrokenPipeError, ConnectionResetError):
            pass
        except Exception as error:
            with self.lock:
                self.errors.append(repr(error))

    def release(self):
        self.released.set()
        with self.lock:
            return self.held

    def close(self):
        self.stopping.set()
        self.worker.join(timeout=2)
        self.listener.close()
        assert not self.worker.is_alive(), 'creation gate listener did not stop'
        for worker in self.workers:
            worker.join(timeout=2)
            assert not worker.is_alive(), 'creation gate connection did not stop'
        self.path.unlink(missing_ok=True)
        assert not self.errors, self.errors
