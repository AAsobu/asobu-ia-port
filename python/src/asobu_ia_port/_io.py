"""The input and output of the program when an assistant started it. They are for the answers only: what the app
prints, or a program that it starts, goes to the error output and cannot get mixed with them."""

import os
import sys
from typing import BinaryIO


class Pipes:
    def __init__(self, input: BinaryIO | None, output: BinaryIO | None):
        self.input, self.output = input, output

    def write(self, line: str) -> None:
        if self.output is None:
            raise OSError("There is nowhere to answer.")
        self.output.write(line.encode("ascii") + b"\n")
        self.output.flush()


_taken: Pipes | None = None


def _std(number: int, mode: str) -> BinaryIO | None:
    """A copy that is only ours. Without a console, as with `pythonw`, there is still one if somebody reads it."""
    try:
        return os.fdopen(os.dup(number), mode)
    except OSError:
        pass
    if sys.platform == "win32":
        import ctypes
        import msvcrt

        get = ctypes.WinDLL("kernel32").GetStdHandle
        get.restype = ctypes.c_void_p
        handle = get(ctypes.c_ulong(-10 - number & 0xFFFFFFFF))
        if handle not in (None, 0, ctypes.c_void_p(-1).value):
            try:
                return os.fdopen(msvcrt.open_osfhandle(handle, 0), mode)
            except OSError:
                pass
    return None


def take() -> Pipes:
    """From here on, `print` goes to the error output and `input` finds nothing. Once for each program."""
    global _taken
    if _taken is not None:
        return _taken
    for stream in (sys.stdout, sys.stderr):
        if stream is not None:
            try:
                stream.flush()
            except (OSError, ValueError):
                pass
    _taken = Pipes(_std(0, "rb"), _std(1, "wb"))
    nothing = os.open(os.devnull, os.O_RDWR)
    try:
        os.fstat(2)
        error = 2
    except OSError:
        error = nothing
    for number, instead in ((0, nothing), (1, error)):
        try:
            os.dup2(instead, number)
        except OSError:
            pass
    # Whatever they were: without a console they are None, and a `print` of the app would do nothing, or fail.
    if sys.stderr is None:
        sys.stderr = open(os.devnull, "w", encoding="utf-8")
    sys.stdout = sys.stderr
    sys.stdin = open(os.devnull, encoding="utf-8")
    for stream in (sys.stderr,):
        if hasattr(stream, "reconfigure"):
            stream.reconfigure(errors="backslashreplace")
    return _taken
