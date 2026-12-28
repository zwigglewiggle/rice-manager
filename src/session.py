"""Adapter for explicitly imported, trusted local Rice installations."""
import fcntl
import runpy
import sys
from pathlib import Path

helper, snapshot = map(Path, sys.argv[1:])
rice = runpy.run_path(str(helper))
base = rice["BASE"]
with (base / "lock").open("a") as lock:
    fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    if (base / "pending").exists():
        sys.exit("Run rice-manager recover first.")
    # Keep the old hotkeys, Vim and the service launcher on the same revision.
    original = rice["profile"](snapshot.name)
    if (original / "hashes.json").read_bytes() != (snapshot / "hashes.json").read_bytes():
        sys.exit("Profile changed. Review it and run rice-manager import-rice.")
    try:
        print(rice["use"](snapshot))
    except RuntimeError as error:
        sys.exit(str(error))
