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
             'props': entry.get('info', {}).get('props', entry.get('props', {})),
             'metadata': entry.get('metadata', []),
             'endpoints': {key: value for key, value in entry.get('info', {}).items()
                           if key in ('output-node-id', 'input-node-id', 'output-port-id', 'input-port-id')}}
            for entry in json.loads(self.command('pw-dump'))
            if entry['type'] in ('PipeWire:Interface:Client', 'PipeWire:Interface:Node',
                                 'PipeWire:Interface:Port', 'PipeWire:Interface:Link',
                                 'PipeWire:Interface:Metadata')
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

    def link(self, source, target):
        def connected():
            return any(item['type'] == 'Link'
                       and item['endpoints'].get('output-port-id') == source
                       and item['endpoints'].get('input-port-id') == target
                       for item in self.snapshot())
        if connected():
            return
        result = self.server.command('pw-link', str(source), str(target))
        # A retained capture stream or a concurrent server-side route can
        # already own this exact link. Verify the endpoints before accepting it.
        assert result.returncode == 0 or connected(), f'pw-link {source} {target}: {result.stderr}'

    def connect(self, pid):
        deadline = time.monotonic() + 5
        while True:
            objects = self.snapshot()
            streams = self.owned_nodes(objects, pid)
            if len(streams) == 2:
                break
            assert time.monotonic() < deadline, f'expected duplex streams: {streams}'
            time.sleep(0.01)
        metadata = next(item for item in objects if item['type'] == 'Metadata'
                        and item['props'].get('metadata.name') == 'default')
        default = next(item['value']['name'] for item in metadata['metadata']
                       if item['key'] == 'default.audio.sink')
        expected_links = []
        for stream in streams:
            target = stream['props'].get('target.object')
            sink = next(item for item in objects if item['type'] == 'Node' and
                        (item['props'].get('object.serial') == target if target is not None
                         else item['props'].get('node.name') == default))
            output = stream['props']['media.class'] == 'Stream/Output/Audio'
            expected_links.extend([(stream['id'], sink['id']) if output
                                   else (sink['id'], stream['id'])] * 2)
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
                self.link(source, target)
        owned = {item['id'] for item in streams}
        links = [item['endpoints'] for item in self.snapshot() if item['type'] == 'Link'
                 and (item['endpoints'].get('output-node-id') in owned
                      or item['endpoints'].get('input-node-id') in owned)]
        actual_links = [(link['output-node-id'], link['input-node-id']) for link in links]
        assert sorted(actual_links) == sorted(expected_links), (actual_links, expected_links)
        return {'streams': [item['id'] for item in streams]}

    def create_sink(self, name):
        self.command('pw-cli', 'create-node', 'adapter', json.dumps({
            'factory.name': 'support.null-audio-sink', 'node.name': name,
            'node.description': name, 'media.class': 'Audio/Sink', 'object.linger': True,
            'audio.position': ['FL', 'FR'],
            'adapter.auto-port-config': {'mode': 'dsp', 'monitor': True, 'position': 'preserve'},
        }))

    def set_rate(self, rate):
        self.command('pw-metadata', '-n', 'settings', '0', 'clock.force-rate', str(rate))
        deadline = time.monotonic() + 3
        while True:
            objects = json.loads(self.command('pw-dump'))
            sink = next(item for item in objects
                        if item.get('info', {}).get('props', {}).get('node.name') == 'acacia_sink')
            formats = sink['info']['params']['Format']
            if len(formats) == 1 and formats[0].get('rate') == rate:
                return {'format': formats[0]}
            assert time.monotonic() < deadline, f'sink did not negotiate {rate} Hz: {formats}'
            time.sleep(0.01)

    def remove_sink(self, name):
        node = next(item for item in self.snapshot() if item['type'] == 'Node'
                    and item['props'].get('node.name') == name)
        self.command('pw-cli', 'destroy', str(node['id']))

    def move_default(self, pid, name):
        objects = self.snapshot()
        assert any(item['type'] == 'Node' and item['props'].get('node.name') == name
                   for item in objects)
        self.command('pw-metadata', '-n', 'default', '0', 'default.audio.sink',
                     json.dumps({'name': name}), 'Spa:String:JSON')
        owned = {item['id'] for item in self.owned_nodes(objects, pid)}
        for item in objects:
            if item['type'] == 'Link' and (item['endpoints'].get('output-node-id') in owned
                                         or item['endpoints'].get('input-node-id') in owned):
                self.command('pw-link', '-d', str(item['id']))
        return self.connect(pid)
