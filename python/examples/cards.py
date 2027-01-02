"""A board with cards to move, as a panel in the chat. There is no HTML here: the panel is made of parts. The cards are
invented."""

from dataclasses import dataclass, field
from typing import Annotated, Literal

from asobu_ia_port import Arg, Fail, Part, Port, Saved, data_folder

Stage = Literal["todo", "doing", "done"]


@dataclass
class Card:
    number: int
    title: str
    owner: str = "Nobody yet"
    stage: Stage = "todo"


def invented() -> list[Card]:
    return [
        Card(1, "Texts of the web", "Ana", "done"),
        Card(2, "Photos", "Leo", "doing"),
        Card(3, "Prices", "Ana", "doing"),
        Card(4, "Mail to the customers", "Assistant"),
        Card(5, "Video", "Leo"),
        Card(6, "Common questions", "Assistant"),
    ]


@dataclass
class Board:
    title: str = "Launch"
    cards: list[Card] = field(default_factory=invented)


port = Port(
    "cards-example",
    "1.0",
    Saved(data_folder("cards-example") / "cards.json", Board),
    guide="A board of work. A card keeps its number.",
)


@port.read
def board(app: Board):
    """All the cards. Some programs also show them as a panel."""
    done = sum(c.stage == "done" for c in app.cards)
    return {"title": app.title, "cards": app.cards, "done": done, "total": len(app.cards)}


@port.change(destructive=False)
def move_card(app: Board, number: int, stage: Stage):
    """Puts a card in another column."""
    for card in app.cards:
        if card.number == number:
            card.stage = stage
            return
    raise Fail("no_such_card", f"There is no card {number}.")


@port.change(destructive=False)
def add_card(app: Board, title: Annotated[str, Arg(min=1, max=120)]):
    """Adds a card to do."""
    app.cards.append(Card(max((c.number for c in app.cards), default=0) + 1, title))


port.panel(
    "board",
    [
        Part.heading("{title}"),
        Part.bar("done", max="total", label="{done} of {total} done"),
        Part.board(
            "cards",
            "stage",
            Part.text("{title}"),
            Part.text("{owner}", dim=True),
            options={"todo": "To do", "doing": "In progress", "done": "Done"},
            moves="move_card",
        ),
        Part.row(Part.field("add_card", "title", label="New card"), Part.button("undo", "Undo")),
    ],
)

if __name__ == "__main__":
    port.run()
