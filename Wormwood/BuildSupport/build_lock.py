"""One workspace build publisher shared by the app and live UI builds."""
from contextlib import contextmanager
from pathlib import Path
import fcntl

@contextmanager
def build_lock(root: Path):
    directory = root / 'output' / 'hot-reload'
    directory.mkdir(parents=True, exist_ok=True)
    with (directory / 'build.lock').open('a') as handle:
        fcntl.flock(handle, fcntl.LOCK_EX)
        try:
            yield
        finally:
            fcntl.flock(handle, fcntl.LOCK_UN)
