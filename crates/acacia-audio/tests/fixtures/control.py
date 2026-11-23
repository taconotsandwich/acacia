import json
import os
import socket
import subprocess
import threading
import time


PATIENCE = 20.0


def wait_until(what, condition, patience=PATIENCE):
    deadline = time.monotonic() + patience
    while True:
        value = condition()
        if value:
            return value
        if time.monotonic() >= deadline:
            raise RuntimeError(what)
        time.sleep(0.001)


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


def run_fixture(server, binary, directory, test_filter='', environment=None, exact=False):
    stop = threading.Event()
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
                    [binary, test_filter, '--ignored', '--nocapture', *(['--exact', '--test-threads=1'] if exact else [])],
                    env=dict(os.environ, ACACIA_AUDIO_TEST_CONTROL=address, **(environment or {})), timeout=90,
                )
            finally:
                stop.set()
                worker.join(timeout=15)
                assert not worker.is_alive(), 'fixture control thread did not exit'
    except BaseException:
        log = directory / 'server.log'
        if log.exists():
            print(log.read_text(), flush=True)
        raise
    finally:
        server.stop()
    if result.returncode != 0:
        print((directory / 'server.log').read_text(), flush=True)
    assert result.returncode == 0, result.returncode
    print('Passed! Isolated audio backend scenarios', flush=True)
