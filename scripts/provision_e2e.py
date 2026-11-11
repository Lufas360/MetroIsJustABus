"""NFR-07: provision an isolated PostgreSQL server twice, preserving data and owners."""
import subprocess
import time
import uuid
from pathlib import Path


def main():
    name = 'metro-provision-' + uuid.uuid4().hex[:12]
    subprocess.run(['docker', 'run', '-d', '--name', name, '-e', 'POSTGRES_USER=metro',
                    '-e', 'POSTGRES_PASSWORD=metro', '-e', 'POSTGRES_DB=core',
                    'postgres:17-alpine'], check=True, capture_output=True)
    try:
        for _ in range(120):
            # The image's temporary init server listens only on a Unix socket.
            # Probe SQL over TCP so initialization has finished before provisioning.
            result = subprocess.run(['docker', 'exec', '-e', 'PGPASSWORD=metro', name, 'psql', '-h', '127.0.0.1',
                                     '-U', 'metro', '-d', 'postgres', '-tAc', 'SELECT 1'],
                                    capture_output=True, text=True)
            if result.returncode == 0:
                break
            time.sleep(.25)
        else:
            raise AssertionError(f'isolated PostgreSQL did not start: {result.stderr}')

        def sql(text, database='postgres', check=True):
            return subprocess.run(['docker', 'exec', '-i', name, 'psql', '-U', 'metro', '-d', database,
                                   '-v', 'ON_ERROR_STOP=1', '-tAc', text], capture_output=True, text=True, check=check)

        def provision(check=True):
            content = (Path(__file__).resolve().parents[1] / 'deploy/postgres/provision.sql').read_text()
            result = subprocess.run(['docker', 'exec', '-i', name, 'psql', '-U', 'metro', '-d', 'postgres',
                                    '-v', 'ON_ERROR_STOP=1'], input=content, capture_output=True, text=True)
            if check and result.returncode:
                raise AssertionError(f'provisioning failed ({result.returncode}): {result.stderr}')
            return result

        provision()
        sql('CREATE TABLE retained(value integer); INSERT INTO retained VALUES (42)', 'simulator')
        provision()
        assert sql('SELECT value FROM retained', 'simulator').stdout.strip() == '42'
        sql('CREATE ROLE unexpected_owner; ALTER DATABASE simulator OWNER TO unexpected_owner')
        result = provision(False)
        assert result.returncode != 0 and 'unexpected owner' in result.stderr
        assert sql('SELECT value FROM retained', 'simulator').stdout.strip() == '42'
        print('Provisioning E2E passed: repeated runs preserve data and reject wrong ownership')
    finally:
        # This container was created exclusively for this test; no user volume is mounted.
        subprocess.run(['docker', 'rm', '-f', name], check=True, capture_output=True)


if __name__ == '__main__':
    main()
