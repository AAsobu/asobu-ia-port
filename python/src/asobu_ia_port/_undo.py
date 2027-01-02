"""One change that can be undone."""

import dataclasses
from typing import Any

from ._diff import Field


@dataclasses.dataclass
class Undo:
    id: str
    at: float
    by: str
    person: bool
    action: str
    fields: list[Field]
    asked: bool
    """Something in it had needed the person, then or before."""
    via: str = ""
    """Only if it came from a page of the app: `panel`."""

    def to_json(self) -> dict[str, Any]:
        out = {f.name: getattr(self, f.name) for f in dataclasses.fields(self)}
        if not self.via:
            # Version 0.1 does not know it, and would leave the whole list aside.
            del out["via"]
        return out | {"fields": [f.to_json() for f in self.fields]}

    @classmethod
    def from_json(cls, v: Any) -> "Undo":
        out = cls(**(v | {"fields": [Field.from_json(f) for f in v["fields"]]}))
        if not all(isinstance(x, bool) for x in (out.person, out.asked)):
            raise ValueError("not a change")
        if not all(isinstance(x, str) for x in (out.id, out.by, out.action, out.via)):
            raise ValueError("not a change")
        return out
