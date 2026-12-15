"""Exercise both packaged ELF binaries with no public relay connections."""
import os
from pathlib import Path
import re
import sqlite3
import subprocess
import sys
import tempfile
import time

bundle = Path(sys.argv[1]).resolve()
with tempfile.TemporaryDirectory() as directory:
    data = Path(directory)
    db = data / 'cordn.sqlite'
    key = data / 'identity.hex'
    env = dict(os.environ, CORDN_DATA_DIR=directory, CORDN_RELAY_URLS='ws://127.0.0.1:1',
               CORDN_PUBLISH_PROFILE='false', CORDN_PUBLISH_RELAY_LIST='false', CORDN_ANNOUNCED='false')
    public_keys = []
    for arch in ('amd64', 'arm64'):
        binary = bundle / f'cordn-{arch}'
        if arch == 'arm64':
            wrapper = data / 'emulate'
            wrapper.write_text('#!/bin/sh\nexec qemu-aarch64-static -L "$ARM_SYSROOT" "$ARM_BINARY"\n')
            wrapper.chmod(0o700)
            env.update(ARM_BINARY=str(binary), CORDN_BIN=str(wrapper))
        else:
            env['CORDN_BIN'] = str(binary)
        with tempfile.TemporaryFile() as output:
            process = subprocess.Popen([bundle / 'run.sh'], env=env, stdout=output, stderr=subprocess.STDOUT)
            try:
                for _ in range(300):
                    if process.poll() is not None:
                        raise RuntimeError(f'{arch} exited during startup')
                    if b'nprofile1' in os.pread(output.fileno(), 65536, 0):
                        break
                    time.sleep(0.1)
                else:
                    raise TimeoutError(f'{arch} did not start')
            finally:
                process.terminate()
                try:
                    process.wait(timeout=20)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait()
                    raise
            output.seek(0)
            public_keys.append(re.search(rb'pubkey\s+([a-f0-9]{64})', output.read()).group(1))
        assert process.returncode == 0 and key.stat().st_mode & 0o777 == 0o600
        with sqlite3.connect(f'file:{db}?mode=ro', uri=True) as conn:
            assert conn.execute('PRAGMA integrity_check').fetchone() == ('ok',)
            conn.execute('SELECT cursor FROM group_messages LIMIT 1')
        conn.close()
    assert public_keys[0] == public_keys[1]
    key.unlink()
    result = subprocess.run([bundle / 'run.sh'], env=env, timeout=5, capture_output=True)
    assert result.returncode != 0 and b'Missing identity' in result.stderr and not key.exists()
    print('Verified AMD64 and ARM64 startup, stable identity, SQLite integrity and missing-key refusal')
