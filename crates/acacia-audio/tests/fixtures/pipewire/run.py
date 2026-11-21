import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from control import run_fixture
from graph import Graph


class Server:
    def __init__(self, binaries, directory):
        self.binaries = binaries
        self.directory = directory
        self.process = None
        self.output = None
        self.name = 'pipewire-0'
        self.graph = Graph(self)

    def command(self, name, *arguments):
        return subprocess.run(
            [str(self.binaries/name), *arguments],
            env=dict(os.environ, PIPEWIRE_REMOTE=self.name),
            capture_output=True, text=True, timeout=5,
        )

    def start(self, name='pipewire-0', rate=48000):
        assert self.process is None
        self.name = name
        config = Path(__file__).with_name('server.conf').read_text()
        config = config.replace('core.name = pipewire-0', f'core.name = {json.dumps(name)}')
        config = config.replace('default.clock.rate = 48000', f'default.clock.rate = {rate}')
        path = self.directory/'server.conf'
        path.write_text(config)
        self.output = (self.directory/'server.log').open('a')
        self.process = subprocess.Popen(
            [str(self.binaries/'pipewire'), '-c', str(path)],
            stdout=self.output, stderr=subprocess.STDOUT,
        )
        deadline = time.monotonic() + 5
        while True:
            result = self.command('pw-dump')
            if result.returncode == 0:
                objects = json.loads(result.stdout)
                if any(entry.get('info', {}).get('props', {}).get('node.name') == 'acacia_sink' for entry in objects):
                    return
            if self.process.poll() is not None or time.monotonic() > deadline:
                self.stop()
                raise RuntimeError('private PipeWire server did not start: ' + result.stderr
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
            self.start(request.get('name', 'pipewire-0'), request.get('rate', 48000))
        elif action == 'stop':
            self.stop(request.get('crash', False))
        elif action == 'inspect':
            objects = self.graph.snapshot()
            return {'nodes': self.graph.owned_nodes(objects, request['pid'])}
        elif action == 'connect':
            return self.graph.connect(request['pid'])
        elif action == 'buffer':
            self.graph.command('pw-metadata', '-n', 'settings', '0', 'clock.force-quantum', str(request['frames']))
        elif action == 'rate':
            return self.graph.set_rate(request['rate'])
        elif action == 'create_sink':
            self.graph.create_sink(request['name'])
        elif action == 'remove_sink':
            self.graph.remove_sink(request['name'])
        elif action == 'default':
            return self.graph.move_default(request['pid'], request['name'])
        else:
            raise ValueError(f'unknown fixture action {action}')
        return {}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--binaries', required=True, type=Path)
    parser.add_argument('--binary', required=True)
    parser.add_argument('--filter', default='')
    parser.add_argument('--expect-failure', action='store_true')
    parser.add_argument('--exact', action='store_true')
    arguments = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix='acacia-pipewire-') as temporary:
        directory = Path(temporary)
        os.environ.update(PIPEWIRE_RUNTIME_DIR=str(directory), XDG_RUNTIME_DIR=str(directory), PIPEWIRE_REMOTE='pipewire-0')
        os.environ.pop('DBUS_SESSION_BUS_ADDRESS', None)
        server = Server(arguments.binaries, directory)
        run_fixture(server, arguments.binary, directory, arguments.filter, arguments.expect_failure, exact=arguments.exact)


if __name__ == '__main__':
    main()
