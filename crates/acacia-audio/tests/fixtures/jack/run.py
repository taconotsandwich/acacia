import argparse
import ctypes
import json
import os
from pathlib import Path
import signal
import socket
import subprocess
import sys
import tempfile
import threading
import time


class Server:
    def __init__(self, executable, directory):
        self.executable = executable
        self.directory = directory
        self.process = None
        self.output = None
        self.client = None
        self.library = ctypes.CDLL('libjack.dylib' if sys.platform == 'darwin' else 'libjack.so.0')
        signatures = {
            'jack_client_open': (ctypes.c_void_p, [ctypes.c_char_p, ctypes.c_uint, ctypes.POINTER(ctypes.c_uint)]),
            'jack_client_close': (ctypes.c_int, [ctypes.c_void_p]),
            'jack_activate': (ctypes.c_int, [ctypes.c_void_p]),
            'jack_port_register': (ctypes.c_void_p, [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_char_p, ctypes.c_ulong, ctypes.c_ulong]),
            'jack_port_name': (ctypes.c_char_p, [ctypes.c_void_p]),
            'jack_get_ports': (ctypes.POINTER(ctypes.c_char_p), [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_char_p, ctypes.c_ulong]),
            'jack_port_by_name': (ctypes.c_void_p, [ctypes.c_void_p, ctypes.c_char_p]),
            'jack_port_connected_to': (ctypes.c_int, [ctypes.c_void_p, ctypes.c_char_p]),
            'jack_connect': (ctypes.c_int, [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_char_p]),
            'jack_set_buffer_size': (ctypes.c_int, [ctypes.c_void_p, ctypes.c_uint]),
            'jack_free': (None, [ctypes.c_void_p]),
        }
        for name, (result, arguments) in signatures.items():
            function = getattr(self.library, name)
            function.restype = result
            function.argtypes = arguments
        self.sentinel = None

    def start(self, rate=48000, frames=256):
        assert self.process is None
        self.output = (self.directory / 'server.log').open('a')
        self.process = subprocess.Popen(
            [self.executable, '--no-realtime', '--name', os.environ['JACK_DEFAULT_SERVER'],
             '-d', 'dummy', '-r', str(rate), '-p', str(frames)],
            stdout=self.output, stderr=subprocess.STDOUT,
        )
        deadline = time.monotonic() + 5
        while True:
            status = ctypes.c_uint()
            self.client = self.library.jack_client_open(b'acacia_fixture', 1, ctypes.byref(status))
            if self.client:
                break
            if self.process.poll() is not None or time.monotonic() > deadline:
                raise RuntimeError('isolated JACK server did not start')
            time.sleep(0.05)
        names = []
        for name, direction in [(b'sentinel_out', 2), (b'sentinel_in', 1)]:
            port = self.library.jack_port_register(self.client, name, b'32 bit float mono audio', direction, 0)
            assert port, 'could not register sentinel port'
            names.append(self.library.jack_port_name(port))
        assert self.library.jack_activate(self.client) == 0
        assert self.library.jack_connect(self.client, *names) == 0
        self.sentinel = names

    def stop(self):
        if self.client:
            self.library.jack_client_close(self.client)
            self.client = None
        if self.process:
            if self.process.poll() is None:
                self.process.send_signal(signal.SIGTERM)
                try:
                    self.process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    self.process.kill()
                    self.process.wait()
            self.process = None
        if self.output:
            self.output.close()
            self.output = None

    def ports(self, pid):
        values = self.library.jack_get_ports(self.client, None, None, 0)
        names = []
        try:
            if values:
                index = 0
                while values[index]:
                    name = values[index].decode()
                    if name.startswith(f'cpal_client_{pid}_'):
                        names.append(name)
                    index += 1
        finally:
            if values:
                self.library.jack_free(values)
        return names

    def dispatch(self, request):
        action = request['action']
        if action == 'restart':
            self.stop()
            time.sleep(0.1)
            self.start(request.get('rate', 48000), request.get('frames', 256))
        elif action == 'connect':
            ports = self.ports(request['pid'])
            for channel in range(request.get('channels', 2)):
                outputs = [name for name in ports if name.endswith(f':out_{channel}')]
                inputs = [name for name in ports if name.endswith(f':in_{channel}')]
                assert len(outputs) == len(inputs) == 1, ports
                source, destination = outputs[0].encode(), inputs[0].encode()
                port = self.library.jack_port_by_name(self.client, source)
                if not self.library.jack_port_connected_to(port, destination):
                    assert self.library.jack_connect(self.client, source, destination) == 0
        elif action == 'buffer':
            assert self.library.jack_set_buffer_size(self.client, request['frames']) == 0
        elif action == 'inspect':
            port = self.library.jack_port_by_name(self.client, self.sentinel[0])
            assert port and self.library.jack_port_connected_to(port, self.sentinel[1])
            return {'ports': self.ports(request['pid'])}
        else:
            raise ValueError(f'unknown fixture action {action}')
        return {}


def serve(listener, server, stop):
    while not stop.is_set():
        try:
            connection, _ = listener.accept()
        except TimeoutError:
            continue
        with connection:
            connection.settimeout(10)
            try:
                with connection.makefile('rb') as reader:
                    request = json.loads(reader.readline(8192))
                reply = {'ok': True, **server.dispatch(request)}
            except Exception as error:
                reply = {'ok': False, 'error': str(error)}
            connection.sendall(json.dumps(reply).encode() + b'\n')


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--jackd', required=True)
    parser.add_argument('--binary', required=True)
    parser.add_argument('--filter', default='')
    parser.add_argument('--expect-failure', action='store_true')
    arguments = parser.parse_args()
    os.environ['JACK_DEFAULT_SERVER'] = f'acacia-runtime-{os.getpid()}'
    with tempfile.TemporaryDirectory(prefix='acacia-jack-') as temporary:
        directory = Path(temporary)
        server = Server(arguments.jackd, directory)
        stop = threading.Event()
        worker = None
        try:
            server.start()
            with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as listener:
                address = str(directory / 'control.sock')
                listener.bind(address)
                listener.listen()
                listener.settimeout(0.2)
                worker = threading.Thread(target=serve, args=(listener, server, stop))
                worker.start()
                try:
                    result = subprocess.run(
                        [arguments.binary, arguments.filter, '--ignored', '--nocapture'],
                        env=dict(os.environ, ACACIA_JACK_TEST_CONTROL=address), timeout=90,
                    )
                finally:
                    stop.set()
                    worker.join(timeout=15)
                    assert not worker.is_alive(), 'fixture control thread did not exit'
        finally:
            server.stop()
        if result.returncode != 0:
            print((directory / 'server.log').read_text(), flush=True)
        assert result.returncode == (101 if arguments.expect_failure else 0), result.returncode
        print('Passed! Expected JACK lifecycle baseline failure' if arguments.expect_failure else 'Passed! Isolated JACK lifecycle scenarios', flush=True)


if __name__ == '__main__':
    main()
