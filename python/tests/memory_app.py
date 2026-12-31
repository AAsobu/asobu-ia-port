"""The app of `test_memory.py` as a program. Started by a person it is a window that serves; `SLEEP` makes it hang a while
first."""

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
    time.sleep(float(os.environ.get("SLEEP", 0)))
    end = time.monotonic() + 120
    while time.monotonic() < end:
        desk.serve()
        time.sleep(0.005)
