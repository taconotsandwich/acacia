import argparse
import json
import os
from pathlib import Path
import secrets
import signal
import socket
import subprocess
import sys
import tempfile
import time

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from control import run_fixture
from creation_gate import CreationGate


class Server:
    def __init__(self, sysroot, directory):
        self.sysroot = sysroot
        self.directory = directory
        self.process = None
        self.output = None
        self.name = 'native'
        self.modules = {}
        self.creation_gate = None
        self.runtime = directory/'runtime'
        self.state = directory/'state'
        config = directory/'config'
        for path in [self.runtime, self.state, config/'pulse']:
            path.mkdir(mode=0o700, parents=True)
        (config/'pulse/client.conf').write_text('autospawn = no\n')
        self.cookie = directory/'cookie'
        self.cookie.write_bytes(secrets.token_bytes(256))
        libraries = [str(sysroot/path) for path in ['lib64/pulseaudio', 'lib64/pulseaudio/modules', 'lib64']]
        libraries.append(os.environ.get('LD_LIBRARY_PATH', ''))
        os.environ.update(LD_LIBRARY_PATH=':'.join(libraries),
                          PULSE_RUNTIME_PATH=str(self.runtime), PULSE_STATE_PATH=str(self.state),
                          PULSE_COOKIE=str(self.cookie), PULSE_SERVER=self.address(),
                          XDG_RUNTIME_DIR=str(self.runtime), XDG_CONFIG_HOME=str(config))
        os.environ.pop('DBUS_SESSION_BUS_ADDRESS', None)

    def address(self):
        return f'unix:{self.runtime/self.name}'

    def command(self, *arguments):
        return subprocess.run([os.environ.get('ACACIA_AUDIO_PACTL', 'pactl'), *arguments],
                              env=dict(os.environ, PULSE_SERVER=self.address()),
                              capture_output=True, text=True, timeout=5)

    def objects(self, kind):
        result = self.command('-f', 'json', 'list', kind)
        result.check_returncode()
        return json.loads(result.stdout)

    def inspect(self, pid):
        clients = [client['index'] for client in self.objects('clients')
                   if client.get('properties', {}).get('application.name') == f'cpal-pulseaudio-{pid}']
        client_ids = {str(client) for client in clients}
        return {'clients': clients,
                'outputs': [stream for stream in self.objects('sink-inputs') if str(stream['client']) in client_ids],
                'inputs': [stream for stream in self.objects('source-outputs') if str(stream['client']) in client_ids]}

    def create_sink(self, name, rate):
        assert name not in self.modules
        result = self.command('load-module', 'module-null-sink', f'sink_name={name}',
                              f'rate={rate}', 'channels=2', 'channel_map=front-left,front-right')
        result.check_returncode()
        self.modules[name] = result.stdout.strip()

    def cli(self, command):
        with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as connection:
            connection.settimeout(5)
            connection.connect(str(self.runtime/'cli'))

            def reply():
                data = b''
                while not data.endswith(b'>>> '):
                    block = connection.recv(4096)
                    assert block and len(data) < 65536, data
                    data += block
                return data[:-4]

            connection.sendall(b'hello\n')
            reply()
            connection.sendall((command + '\n').encode())
            result = reply()
            assert not result.strip(), result.decode()

    def kill(self, pid, stream):
        before = self.inspect(pid)
        for kind, command in [('outputs', 'kill-sink-input'), ('inputs', 'kill-source-output')]:
            self.cli(f"{command} {before[kind][stream]['index']}")
        after = self.inspect(pid)
        for kind in ['outputs', 'inputs']:
            expected = [item['index'] for index, item in enumerate(before[kind]) if index != stream]
            assert [item['index'] for item in after[kind]] == expected, after
        return after

    def move(self, pid, name, stream=0):
        before = self.inspect(pid)
        assert len(before['outputs']) == len(before['inputs']) > stream, before
        for kind, destination in [('outputs', name), ('inputs', name + '.monitor')]:
            command = 'move-sink-input' if kind == 'outputs' else 'move-source-output'
            self.command(command, str(before[kind][stream]['index']), destination).check_returncode()
        after = self.inspect(pid)
        for kind, entities, field, destination in [
                ('outputs', 'sinks', 'sink', name),
                ('inputs', 'sources', 'source', name + '.monitor')]:
            target = next(device for device in self.objects(entities) if device['name'] == destination)
            assert len(after[kind]) == len(before[kind]), after
            for index, (old, new) in enumerate(zip(before[kind], after[kind])):
                expected = target['index'] if index == stream else old[field]
                assert str(new[field]) == str(expected), after
                assert new['index'] == old['index'], after
        assert after['clients'] == before['clients'], after
        return after

    def start(self, name='native', rate=48000):
        assert self.process is None
        self.modules.clear()
        assert '/' not in name
        self.name = name
        socket = self.runtime/name
        socket.unlink(missing_ok=True)
        script = self.directory/'server.pa'
        script.write_text(f'load-module module-native-protocol-unix socket={socket} auth-cookie={self.cookie}\n'
                          f'load-module module-cli-protocol-unix socket={self.runtime / "cli"}\n'
                          f'load-module module-null-sink sink_name=acacia_sink rate={rate} channels=2 channel_map=front-left,front-right\n'
                          'set-default-sink acacia_sink\n'
                          'set-default-source acacia_sink.monitor\n')
        self.output = (self.directory/'server.log').open('a')
        self.process = subprocess.Popen([
            str(self.sysroot/'bin/pulseaudio'), '--daemonize=no', '--use-pid-file=no',
            '--exit-idle-time=-1', '--realtime=no', '--high-priority=no', '--disable-shm=yes',
            '--log-target=stderr', '--log-level=warning',
            '--dl-search-path=' + str(self.sysroot/'lib64/pulseaudio/modules'), '-n', '-F', str(script),
        ], stdout=self.output, stderr=subprocess.STDOUT)
        deadline = time.monotonic() + 5
        while True:
            result = self.command('list', 'short', 'sinks')
            if result.returncode == 0 and 'acacia_sink' in result.stdout:
                modules = self.command('list', 'short', 'modules')
                modules.check_returncode()
                module = next(fields for line in modules.stdout.splitlines()
                              if (fields := line.split('\t'))[1] == 'module-null-sink'
                              and 'sink_name=acacia_sink' in fields[2].split())
                self.modules['acacia_sink'] = module[0]
                return
            if self.process.poll() is not None or time.monotonic() >= deadline:
                self.stop()
                raise RuntimeError('private PulseAudio did not start: ' + result.stderr
                                   + '\n' + (self.directory/'server.log').read_text())
            time.sleep(0.02)

    def stop(self, crash=False):
        if self.creation_gate is not None:
            self.creation_gate.close()
            self.creation_gate = None
        if self.process is not None:
            if self.process.poll() is None:
                self.process.send_signal(signal.SIGCONT)
                if crash:
                    self.process.kill()
                else:
                    self.process.terminate()
                try:
                    self.process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    self.process.kill()
                    self.process.wait()
            self.process = None
        if self.output is not None:
            self.output.close()
            self.output = None

    def dispatch(self, request):
        action = request['action']
        if action == 'start':
            self.start(request.get('name', 'native'), request.get('rate', 48000))
        elif action == 'stop':
            self.stop(request.get('crash', False))
        elif action == 'inspect':
            return self.inspect(request['pid'])
        elif action == 'create_sink':
            self.create_sink(request['name'], request.get('rate', 48000))
        elif action == 'remove_sink':
            self.command('unload-module', self.modules.pop(request['name'])).check_returncode()
        elif action == 'move':
            return self.move(request['pid'], request['name'], request.get('stream', 0))
        elif action == 'kill':
            return self.kill(request['pid'], request['stream'])
        elif action == 'freeze':
            self.process.send_signal(signal.SIGSTOP)
            deadline = time.monotonic() + 2
            while True:
                state = next(line for line in Path(f'/proc/{self.process.pid}/status').read_text().splitlines()
                             if line.startswith('State:'))
                if state.split()[1] == 'T':
                    break
                assert time.monotonic() < deadline, state
                time.sleep(0.005)
        elif action == 'thaw':
            self.process.send_signal(signal.SIGCONT)
        elif action == 'suspend_sink':
            result = self.command('suspend-sink', 'acacia_sink',
                                  '1' if request['suspended'] else '0')
            assert result.returncode == 0, result.stderr
        elif action == 'gate_creation':
            assert self.creation_gate is None
            self.creation_gate = CreationGate(self.runtime/'creation-gate', self.runtime/self.name)
            return {'server': f'unix:{self.creation_gate.path}'}
        elif action == 'release_creation':
            return {'held': self.creation_gate.release()}
        elif action == 'close_creation_gate':
            self.creation_gate.close()
            self.creation_gate = None
        elif action == 'connect':
            state = self.inspect(request['pid'])
            assert len(state['outputs']) == len(state['inputs']) == 1, state
            return state
        else:
            raise ValueError(f'unknown fixture action {action}')
        return {'server': self.address()}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--sysroot', required=True, type=Path)
    parser.add_argument('--binary', required=True)
    parser.add_argument('--filter', default='')
    parser.add_argument('--expect-failure', action='store_true')
    parser.add_argument('--exact', action='store_true')
    arguments = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix='acacia-pulseaudio-') as temporary:
        directory = Path(temporary)
        server = Server(arguments.sysroot, directory)
        run_fixture(server, arguments.binary, directory, arguments.filter, arguments.expect_failure, exact=arguments.exact)


if __name__ == '__main__':
    main()
