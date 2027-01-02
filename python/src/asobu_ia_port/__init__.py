"""Lets AI assistants use your desktop app, within the limits that its owner sets. The guide is in the README."""

from ._action import Arg, Call
from ._desk import Activity, Change, Connection, Desk, HistoryEntry
from ._fail import Fail
from ._follow import Follow
from ._port import Caller, Port
from ._part import Part
from ._requests import Request, Show
from ._state import Memory, Saved, State, Status, data_folder
from ._text import visible

__version__ = "0.2.0"
__all__ = [
    "Activity",
    "Arg",
    "Call",
    "Caller",
    "Change",
    "Connection",
    "Desk",
    "Fail",
    "Follow",
    "HistoryEntry",
    "Memory",
    "Part",
    "Port",
    "Request",
    "Saved",
    "Show",
    "State",
    "Status",
    "data_folder",
    "visible",
]
