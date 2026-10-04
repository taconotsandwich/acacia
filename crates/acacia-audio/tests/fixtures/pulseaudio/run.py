import argparse
import json
import os
from pathlib import Path
import secrets
import subprocess
import sys
import tempfile
import time

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from control import run_fixture


class Server:
    def __init__(self, sysroot, directory):
        self.sysroot = sysroot
        self.directory = directory
        self.process = None
        self.output = None
        self.name = 'native'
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
        return subprocess.run(['pactl', *arguments],
                              env=dict(os.environ, PULSE_SERVER=self.address()),
                              capture_output=True, text=True, timeout=5)

    def inspect(self, pid):
        def objects(kind):
            result = self.command('-f', 'json', 'list', kind)
            result.check_returncode()
            return json.loads(result.stdout)
        clients = [client['index'] for client in objects('clients')
                   if client.get('properties', {}).get('application.name') == f'cpal-pulseaudio-{pid}']
        client_ids = {str(client) for client in clients}
        return {'clients': clients,
                'outputs': [stream for stream in objects('sink-inputs') if str(stream['client']) in client_ids],
                'inputs': [stream for stream in objects('source-outputs') if str(stream['client']) in client_ids]}

    def start(self, name='native', rate=48000):
        assert self.process is None
        assert '/' not in name
        self.name = name
        socket = self.runtime/name
        socket.unlink(missing_ok=True)
        script = self.directory/'server.pa'
        script.write_text(f'load-module module-native-protocol-unix socket={socket} auth-cookie={self.cookie}\n'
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
                return
            if self.process.poll() is not None or time.monotonic() >= deadline:
                self.stop()
                raise RuntimeError('private PulseAudio did not start: ' + result.stderr
                                   + '\n' + (self.directory/'server.log').read_text())
            time.sleep(0.02)

    def stop(self, crash=False):
        if self.process is not None:
            if self.process.poll() is None:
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
    arguments = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix='acacia-pulseaudio-') as temporary:
        directory = Path(temporary)
        server = Server(arguments.sysroot, directory)
        run_fixture(server, arguments.binary, directory, arguments.filter, arguments.expect_failure)


if __name__ == '__main__':
    main()
