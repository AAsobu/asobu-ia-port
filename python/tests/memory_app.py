"""The app of `test_memory.py` as a program. Started by a person it is a window that serves; with `HUNG`, not until
there is a file `go`."""

import os
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parents[1] / "src"))
from test_memory import make

port = make(Path(os.environ["NOTES_FOLDER"]))
port.run_from_args()
with port.desk() as desk:
    print("open", flush=True)
    end = time.monotonic() + 120
    go = Path(os.environ["NOTES_FOLDER"]) / "go"
    while "HUNG" in os.environ and not go.exists() and time.monotonic() < end:
        time.sleep(0.01)
    while time.monotonic() < end:
        desk.serve()
        time.sleep(0.005)
