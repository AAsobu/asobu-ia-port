"""Lets an app change the words that assistants see, with `Port(words=...)`: the names of the included actions, their
arguments, the keys of an answer and the codes. Inside, the keys and the codes are always the usual ones: they change only
on the way out. Adding a word to `KNOWN` can stop an app that already uses it as a name for something else, so say it in
the notes of that version."""

import re
from collections.abc import Mapping
from typing import Any

from ._action import good_name

KNOWN = (
    # Actions, and the command.
    "help", "status", "requests", "changes", "undo", "wait", "result", "follow",
    # Arguments.
    "revision", "reason", "seconds", "since", "id",
    # Every answer.
    "ok", "data", "warning", "error", "code", "message", "event", "at", "because",
    # What is inside, if the action came included.
    "phase", "can_now", "cannot_change_because", "unknown_because", "quiet", "app", "name", "version",
    "window_open", "waiting_for_person", "action", "answer", "asked_at", "by", "fields", "undone", "not_undone",
    "changed", "mark", "answered", "command_line", "guide", "classes", "rules", "actions", "class", "arguments",
    # Failures. `window_open` is above.
    "unknown_action", "unknown_argument", "missing_argument", "invalid_argument", "person_only",
    "read_only_connection", "not_allowed", "revision_changed", "revision_needed", "no_revision", "busy",
    "needs_person", "rejected_by_person", "window_closed", "too_many_requests", "cannot_ask", "not_answered",
    "stale_request", "cannot_undo", "cannot_save", "nothing_to_undo", "changed_since", "holds_secret",
    "invalid_setup", "bad_file", "io_error", "window_not_answering", "window_cut", "still_running", "no_such_call",
    "not_known", "action_failed", "secret_not_carried", "other_version",

)  # fmt: skip
"""Everything that can be called something else. One word is the same thing everywhere."""
LEFT_ALONE = ("data", "quiet", "guide", "arguments", "classes", "can_now")
"""What is under these is the app's, or a list of values and not of keys."""


class Words:
    def __init__(self, own: Mapping[str, str]):
        """Raises `ValueError` for a mistake in them."""
        self.own = dict(own)
        for old, new in self.own.items():
            if old not in KNOWN:
                raise ValueError(f"`{old}` is not a word of the port.")
            if not good_name(new) or new.startswith("-"):
                raise ValueError(f"`{new}` is not a good word.")
            # Two things with the same name could not be told apart.
            if any(w != old and self[w] == new for w in KNOWN):
                raise ValueError(f"`{new}` would mean two things.")

    def __getitem__(self, word: str) -> str:
        """How this app says it."""
        return self.own.get(word, word)

    def text(self, text: str) -> str:
        """A text of the port, where its words are between backticks. Not for a text of the app."""
        return re.sub("`([a-z_]+)`", lambda m: f"`{self[m[1]]}`", text) if self.own else text

    def said(self, v: Any) -> Any:
        """The data of an action that comes included. What the app put in it stays as it is."""
        if isinstance(v, list):
            return [self.said(x) for x in v]
        if not isinstance(v, dict):
            return v
        out = {}
        for k, x in v.items():
            if k == "code" and isinstance(x, str):
                x = self[x]
            elif k not in LEFT_ALONE:
                x = self.said(x)
            out[self[k]] = x
        return out

    def answer(self, out: dict[str, Any], included: bool) -> dict[str, Any]:
        """An answer as the assistant gets it."""
        if not self.own:
            return out
        inside = {"error": self.said} | ({"data": self.said} if included else {})
        return {self[k]: inside[k](v) if k in inside else v for k, v in out.items()}
