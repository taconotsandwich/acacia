import json
import time


class Graph:
    def __init__(self, server):
        self.server = server

    def command(self, name, *arguments):
        result = self.server.command(name, *arguments)
        assert result.returncode == 0, f'{name} {arguments}: {result.stderr}'
        return result.stdout

    def snapshot(self):
        return [
            {'id': entry['id'], 'type': entry['type'].removeprefix('PipeWire:Interface:'),
             'props': entry.get('info', {}).get('props', {})}
            for entry in json.loads(self.command('pw-dump'))
            if entry['type'] in ('PipeWire:Interface:Client', 'PipeWire:Interface:Node',
                                 'PipeWire:Interface:Port', 'PipeWire:Interface:Link')
        ]

    @staticmethod
    def owned_nodes(objects, pid):
        clients = {item['id'] for item in objects if item['type'] == 'Client'
                   and str(item['props'].get('application.process.id')) == str(pid)}
        return [item for item in objects if item['type'] == 'Node'
                and item['props'].get('client.id') in clients]

    @staticmethod
    def ports(objects, node, direction):
        return {item['props']['audio.channel']: item['id'] for item in objects
                if item['type'] == 'Port' and item['props'].get('node.id') == node
                and item['props'].get('port.direction') == direction
                and item['props'].get('audio.channel') in ('FL', 'FR')}

    def connect(self, pid):
        deadline = time.monotonic() + 5
        while True:
            objects = self.snapshot()
            streams = self.owned_nodes(objects, pid)
            if len(streams) == 2:
                break
            assert time.monotonic() < deadline, f'expected duplex streams: {streams}'
            time.sleep(0.01)
        sink = next(item for item in objects if item['type'] == 'Node'
                    and item['props'].get('node.name') == 'acacia_sink')
        for stream in streams:
            output = stream['props']['media.class'] == 'Stream/Output/Audio'
            direction = 'out' if output else 'in'
            if not self.ports(objects, stream['id'], direction):
                self.command('pw-cli', 'set-param', str(stream['id']), 'PortConfig', json.dumps({
                    'direction': 'Output' if output else 'Input', 'mode': 'dsp',
                    'format': {'mediaType': 'audio', 'mediaSubtype': 'raw', 'format': 'F32P',
                               'rate': 48000, 'channels': 2, 'position': ['FL', 'FR']},
                }))
            while True:
                objects = self.snapshot()
                ports = self.ports(objects, stream['id'], direction)
                if len(ports) == 2:
                    break
                assert time.monotonic() < deadline, f'stream ports were not configured: {objects}'
                time.sleep(0.01)
            sink_ports = self.ports(objects, sink['id'], 'in' if output else 'out')
            for channel in ('FL', 'FR'):
                source, target = (ports[channel], sink_ports[channel]) if output else (sink_ports[channel], ports[channel])
                self.command('pw-link', str(source), str(target))
        return {'streams': [item['id'] for item in streams]}
