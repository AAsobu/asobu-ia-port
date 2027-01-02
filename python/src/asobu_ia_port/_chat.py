"""A yes given in the assistant's own chat, for apps that turn it on with `yes_in_chat`. `_mcp.py` sends the question and
gets the answer, and `Gate.request` uses it. All of this stays in the memory of one conversation: if it were written
down, another program could use somebody else's yes."""

import dataclasses
import time
from typing import Any

from . import _json
from ._fail import Fail
from ._files import random_id
from ._requests import NOT_TAKEN, Request
from ._text import visible

QUESTION, FIELD = "permission", "answer"
"""Where the answer comes: a box, and only a tick in it is a yes."""
LETTERS = 3000
"""Longer than this, a program could cut what the person has to read."""
LATE = 3600.0
"""Seconds more that a question is remembered, for a no that comes late. Not for ever: it can have secrets."""
KEEP = 50
"""Questions without an answer yet, and refusals. Past this the oldest go, and it is asked again."""


@dataclasses.dataclass(repr=False)
class Question:
    """Exactly what was asked, with everything that a yes is tied to. It holds secrets, so it is never printed."""

    action: str
    args: dict[str, Any]
    summary: str
    details: Any
    says: list[str] | None

    def same(self, other: "Question") -> bool:
        return _json.same(list(vars(self).values()), list(vars(other).values()))


Dated = tuple[Question, float]


@dataclasses.dataclass(repr=False)
class Sent:
    id: str
    at: float
    name: str
    """The call that has to come back."""
    args: dict[str, Any]
    question: Question
    yes: list[Dated]
    """What this same call already has a yes for, and since when, if it asks more than once."""


class Asking:
    """One call that can ask in the chat."""

    def __init__(self, able: bool):
        self.able = able
        """Whether that program says that it can ask."""
        self.said: str | None = None
        """What the person did with the question, if it was not a yes."""
        self.yes: list[Dated] = []
        self.used: list[Dated] = []
        """The ones of `yes` that the call has needed. Only these go on to its next question."""
        self.refused: list[Question] = []
        self.question: tuple[Question, str] | None = None

    def request(self, app: str, args: dict[str, Any], r: Request) -> None:
        """Called with no window open. Comes back only with a yes to exactly this. `args` has the secret ones."""
        if not self.able:
            raise Fail(
                "cannot_ask",
                "Nothing was done. Only the person can allow this, and this program cannot ask them in the chat. If the "
                "app has a window or a console, they can open it and allow it there.",
            )
        question = Question(r.action, args, r.summary, r.details, r._says)
        if any(q.same(question) for q in self.refused):
            raise Fail("rejected_by_person", NOT_TAKEN)
        yes = next((y for y in self.yes if y[0].same(question)), None)
        if yes is not None:
            if yes not in self.used:
                self.used.append(yes)
            return
        if self.said == "no":
            raise Fail("rejected_by_person", NOT_TAKEN)
        if self.said == "nothing":
            raise Fail(
                "not_answered",
                "Nothing was done. The person closed the question, did not answer in time or sent it without a tick. Do "
                "not repeat it by yourself: ask them first.",
            )
        # Some programs show it all in one paragraph: who asks goes first, and what the assistant says, last and quoted.
        message = f"The app `{app}` asks before doing `{r.action}`: {r.text}"
        if r.reason:
            message += f"\nThe assistant says: {visible(_json.dumps(r.reason, ascii=False))}"
        if len(message) > LETTERS:
            raise Fail(
                "cannot_ask",
                "Nothing was done. What the person has to read is too long for a question in the chat. Ask for less at a "
                "time, or have them open the app if it has a window or a console.",
            )
        if self.question is None:
            self.question = question, message
        raise Fail("needs_person", "Nothing was done. The person has to answer first.")


class Chat:
    """What one conversation has asked. No other process, call or conversation can use an answer."""

    def __init__(self, lasts: float):
        self.lasts = lasts
        self.sent: list[Sent] = []
        self.refused: list[Dated] = []

    def _fresh(self, at: float) -> bool:
        return time.monotonic() - at <= self.lasts

    def call(self, able: bool, name: str, args: dict[str, Any], params: dict[str, Any]) -> Asking:
        """Starts a call. An answer counts only if this conversation asked, the call is the same one and it is still in
        time; a no counts also later, for an hour. Each question is good for one answer, whatever it is."""
        id = params.get("requestState")
        sent = next((s for s in self.sent if s.id == id), None)
        self.sent = [s for s in self.sent if s is not sent and time.monotonic() - s.at <= self.lasts + LATE]
        self.refused = [r for r in self.refused if self._fresh(r[1])]
        asking = Asking(able)
        if sent is not None and able and sent.name == name and _json.same(sent.args, args):
            asking.yes = [y for y in sent.yes if self._fresh(y[1])]
            answers = params.get("inputResponses")
            answer = answers.get(QUESTION) if isinstance(answers, dict) else None
            answer = answer if isinstance(answer, dict) else {}
            action, content = answer.get("action"), answer.get("content")
            if action == "accept" and isinstance(content, dict) and content.get(FIELD) is True:
                if self._fresh(sent.at):
                    asking.yes.append((sent.question, time.monotonic()))
            elif action == "decline":
                self.refused.append((sent.question, time.monotonic()))
                asking.said = "no"
            elif action in ("accept", "cancel"):
                # Without a tick it is not a no: that would stop the question for a while, and the person would not know.
                asking.said = "nothing"
        asking.refused = [q for q, _ in self.refused]
        return asking

    def ask(self, asking: Asking, name: str, args: dict[str, Any], out: dict[str, Any]) -> dict[str, Any] | None:
        """If the call failed after asking the person, what to send so that they are asked."""
        if asking.question is None or out["ok"]:
            return None
        question, message = asking.question
        id = random_id()
        self.sent.append(Sent(id, time.monotonic(), name, args, question, asking.used))
        # A program that never answers.
        self.sent, self.refused = self.sent[-KEEP:], self.refused[-KEEP:]
        box = {"type": "boolean", "title": "Yes, do it once", "description": "Without a tick, nothing is done."}
        # Without a default: accepting the form as it comes is not a yes.
        schema = {"type": "object", "properties": {FIELD: box}}
        form = {"mode": "form", "message": message, "requestedSchema": schema}
        return {
            "resultType": "input_required",
            "inputRequests": {QUESTION: {"method": "elicitation/create", "params": form}},
            "requestState": id,
        }


def able(capabilities: Any) -> bool:
    """Whether the program says, in this message, that it can show a form to the person."""
    form = capabilities.get("elicitation") if isinstance(capabilities, dict) else None
    # Empty means only forms.
    return isinstance(form, dict) and (not form or isinstance(form.get("form"), dict))
