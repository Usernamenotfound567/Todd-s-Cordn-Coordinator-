"""Exercise both web consoles against a loopback relay, without public announcements."""
import http.client
import json
import os
from pathlib import Path
import secrets
import socket
import sqlite3
import subprocess
import sys
import tempfile
import time
import urllib.parse

bundle = Path(sys.argv[1]).resolve()
with tempfile.TemporaryDirectory() as directory:
    data = Path(directory)
    env = dict(os.environ, CORDN_DATA_DIR=directory, CORDN_RELAY_URLS='ws://127.0.0.1:1',
               CORDN_PUBLISH_PROFILE='false', CORDN_PUBLISH_RELAY_LIST='false', CORDN_ANNOUNCED='false')
    env.pop('CORDN_WEB_SOCKET', None)
    with socket.socket() as s:
        s.bind(('127.0.0.1', 0))
        port = s.getsockname()[1]
    env['CORDN_WEB_BIND'] = f'127.0.0.1:{port}'
    unix = data / 'admin.sock'
    headers = {'X-Cordn': 'console'}

    def request(path, body=None, status=200, mime='application/json', auth=True):
        conn = http.client.HTTPConnection('127.0.0.1', port, timeout=90)
        if 'CORDN_WEB_SOCKET' in env:
            conn.sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
            conn.sock.settimeout(90)
            conn.sock.connect(str(unix))
        if isinstance(body, dict):
            body = json.dumps(body)
        conn.request('POST' if body is not None else 'GET', path, body,
                     {'Content-Type': mime, **(headers if auth else {})})
        response = conn.getresponse()
        payload = response.read()
        conn.close()
        assert response.status == status, (path, response.status, status)
        if status == 200 and path.startswith('/api/'):
            return json.loads(payload)
        return payload

    config = dict(serverName='Local test', relayUrls=['ws://127.0.0.1:1'], isAnnounced=False, maxAgeDays=30)
    for arch in ('amd64', 'arm64'):
        binary = bundle / f'cordn-{arch}'
        if arch == 'arm64':
            wrapper = data / 'emulate'
            wrapper.write_text('#!/bin/sh\nexec qemu-aarch64-static -L "$ARM_SYSROOT" "$ARM_BINARY"\n')
            wrapper.chmod(0o700)
            env.update(ARM_BINARY=str(binary), CORDN_BIN=str(wrapper), CORDN_WEB_SOCKET=str(unix))
            headers.pop('X-Cordn-Key')
        else:
            env['CORDN_BIN'] = str(binary)
        process = subprocess.Popen([bundle / 'run.sh'], env=env)
        try:
            for _ in range(400):
                if process.poll() is not None:
                    raise RuntimeError(f'{arch} failed to launch')
                try:
                    assert b'Cordn Coordinator' in request('/')
                    break
                except (FileNotFoundError, ConnectionRefusedError):
                    time.sleep(0.1)
            else:
                raise TimeoutError('Console not ready')
            assert b'confirmImport' in request('/console.js') and b'@media' in request('/console.css')
            request('/api/status', status=401, auth=False)
            if arch == 'amd64':
                request('/api/status', status=401)
                assert (data / 'admin.token').stat().st_mode & 0o777 == 0o600
                headers['X-Cordn-Key'] = (data / 'admin.token').read_text()
                ident = request('/api/command', dict(action='add', name='Home', config=config))['id']
                request('/api/command', dict(action='start', id=ident))
                row = request('/api/status')['instances'][0]
                assert row['running'] and row['nprofile'].startswith('nprofile1')
                public = row['publicKey']
                request('/api/export', dict(passphrase='test'), 409)
                request('/api/command', dict(action='stop', id=ident))
                password = secrets.token_hex(20)
                ticket = request('/api/export', dict(passphrase=password))
                args = ('/download', urllib.parse.urlencode(ticket))
                archive = request(*args, mime='application/x-www-form-urlencoded')
                request(*args, status=403, mime='application/x-www-form-urlencoded')
                assert archive.startswith(b'age-encryption.org/')
                boundary = secrets.token_hex(20)
                body = (f'--{boundary}\r\nContent-Disposition: form-data; name="passphrase"\r\n\r\n{password}\r\n'
                        f'--{boundary}\r\nContent-Disposition: form-data; name="archive"; filename="test.age"\r\n\r\n').encode()
                preview = request('/api/inspect', body + archive + f'\r\n--{boundary}--\r\n'.encode(),
                                  mime='multipart/form-data; boundary=' + boundary)
                assert preview['free'] == 4 and preview['manifest']['count'] == 1
                assert len(request('/api/status')['instances']) == 1
                request('/api/command', dict(action='confirm', ticket=preview['ticket']))
                request('/api/command', dict(action='start', id=ident))
            else:
                assert unix.stat().st_mode & 0o777 == 0o660
                first, second = request('/api/status')['instances']
                assert first['running'] and not second['running']
                assert first['publicKey'] == public == second['publicKey']
                assert first['info']['id'] != second['info']['id']
                request('/api/command', dict(action='stop', id=ident))
                request('/api/command', dict(action='delete', id=second['info']['id']))
                request('/api/command', dict(action='save', id=ident, config=dict(config, maxAgeDays=45)))
                assert request('/api/status')['instances'][0]['config']['maxAgeDays'] == 45
        finally:
            process.terminate()
            try:
                process.wait(timeout=30)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()
                raise
        assert process.returncode == 0
    folder = data / 'instances' / ident
    assert (folder / 'cordn-identity.json').stat().st_mode & 0o777 == 0o600
    with sqlite3.connect(f'file:{folder}/cordn.sqlite?mode=ro', uri=True) as conn:
        assert conn.execute('PRAGMA integrity_check').fetchone() == ('ok',)
        conn.execute('SELECT cursor FROM group_messages LIMIT 1')
    print('Verified both console transports, authentication, encrypted transfers, SQLite and restart behavior')
