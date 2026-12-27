import argparse
import ctypes
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile
import time
import threading


sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from control import PATIENCE, run_fixture, wait_until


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
        self.port_changed = threading.Condition()
        self.port_revision = 0
        callback = ctypes.CFUNCTYPE(None, ctypes.c_uint, ctypes.c_int, ctypes.c_void_p)

        def registered(_port, _registered, _argument):
            with self.port_changed:
                self.port_revision += 1
                self.port_changed.notify_all()

        self.registration_callback = callback(registered)
        self.library.jack_set_port_registration_callback.argtypes = [ctypes.c_void_p, callback, ctypes.c_void_p]
        self.library.jack_set_port_registration_callback.restype = ctypes.c_int

    def start(self, rate=48000, frames=256):
        assert self.process is None
        self.output = (self.directory / 'server.log').open('a')
        self.process = subprocess.Popen(
            [self.executable, '--no-realtime', '--name', os.environ['JACK_DEFAULT_SERVER'],
             '-d', 'dummy', '-r', str(rate), '-p', str(frames)],
            stdout=self.output, stderr=subprocess.STDOUT,
        )
        def ready():
            status = ctypes.c_uint()
            client = self.library.jack_client_open(b'acacia_fixture', 1, ctypes.byref(status))
            if not client and self.process.poll() is not None:
                raise RuntimeError('isolated JACK server exited before readiness')
            return client

        self.client = wait_until('isolated JACK server did not start', ready)
        assert self.library.jack_set_port_registration_callback(self.client, self.registration_callback, None) == 0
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
            time.sleep(request.get('downtime_ms', 100) / 1000)
            self.start(request.get('rate', 48000), request.get('frames', 256))
        elif action == 'connect':
            deadline = time.monotonic() + PATIENCE
            while True:
                with self.port_changed:
                    observed = self.port_revision
                ports = self.ports(request['pid'])
                pairs = [([name for name in ports if name.endswith(f':out_{channel}')],
                          [name for name in ports if name.endswith(f':in_{channel}')])
                         for channel in range(request.get('channels', 2))]
                if all(len(outputs) == len(inputs) == 1 for outputs, inputs in pairs):
                    break
                if time.monotonic() >= deadline:
                    raise RuntimeError(f'capture/playback ports did not recover: {ports}')
                with self.port_changed:
                    assert self.port_changed.wait_for(
                        lambda: self.port_revision != observed,
                        timeout=max(0, deadline - time.monotonic()),
                    ), f'capture/playback ports did not recover: {ports}'
            for outputs, inputs in pairs:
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


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--jackd', required=True)
    parser.add_argument('--binary')
    parser.add_argument('--filter', default='')
    faults = parser.add_mutually_exclusive_group()
    faults.add_argument('--activation-failure', action='store_true')
    faults.add_argument('--connection-failure', action='store_true')
    faults.add_argument('--native-lifecycle', action='store_true')
    arguments = parser.parse_args()
    if bool(arguments.binary) == arguments.native_lifecycle:
        parser.error('provide either --binary or --native-lifecycle')
    os.environ['JACK_DEFAULT_SERVER'] = f'acacia-runtime-{os.getpid()}'
    with tempfile.TemporaryDirectory(prefix='acacia-jack-') as temporary:
        directory = Path(temporary)
        server = Server(arguments.jackd, directory)
        environment = {}
        if arguments.native_lifecycle:
            repo_root = Path(__file__).resolve().parents[5]
            build = subprocess.check_output(
                [
                    'cargo', 'test', '--locked', '--no-run', '--message-format=json',
                    '-p', 'acacia-audio', '--features', 'jack', '--test', 'jack_native_lifecycle',
                ],
                cwd=repo_root,
                text=True,
            )
            executable = None
            for line in build.splitlines():
                message = json.loads(line)
                if (
                    message.get('reason') == 'compiler-artifact'
                    and message.get('target', {}).get('name') == 'jack_native_lifecycle'
                    and message.get('executable')
                ):
                    executable = message['executable']
                    break
            if not executable:
                raise RuntimeError('cargo test returned no jack_native_lifecycle executable')
            arguments.binary = executable
            if not arguments.filter:
                arguments.filter = 'reopen'
        if arguments.activation_failure or arguments.connection_failure:
            if sys.platform != 'linux' or ctypes.sizeof(ctypes.c_void_p) != 8:
                raise RuntimeError('client fault injection requires 64-bit Linux with glibc')
            fault = 'activation' if arguments.activation_failure else 'connection'
            library = directory / f'{fault}_failure.so'
            subprocess.run([
                os.environ.get('RUSTC', 'rustc'),
                '--edition=2024',
                '--crate-type=cdylib',
                '-C', 'panic=abort',
                '-O',
                '-D', 'warnings',
                str(Path(__file__).with_name(f'{fault}_failure.rs')),
                '-o', str(library),
            ], check=True)
            environment = {'LD_AUDIT': str(library), f'ACACIA_JACK_{fault.upper()}_FAULTS': '2' if arguments.activation_failure else '1'}
            if not arguments.filter:
                arguments.filter = 'rejected_activations' if arguments.activation_failure else 'failed_connection'
        run_fixture(server, arguments.binary, directory, arguments.filter, environment=environment)


if __name__ == '__main__':
    main()
