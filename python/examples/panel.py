"""A list of tasks that some chats show as a small page, to tick there. The page is made of parts: there is no HTML."""

from dataclasses import asdict, dataclass, field
from typing import Annotated

from asobu_ia_port import Arg, Fail, Part, Port, Saved, data_folder


@dataclass
class Task:
    number: int
    title: str
    done: bool = False


@dataclass
class Tasks:
    tasks: list[Task] = field(default_factory=list)


port = Port("tasks", "1.0", Saved(data_folder("tasks") / "tasks.json", Tasks), guide="Tasks. Each one keeps its number.")


@port.read("list")
def all_tasks(app: Tasks):
    """All the tasks."""
    return {"tasks": app.tasks}


@port.change(destructive=False)
def add(app: Tasks, title: Annotated[str, Arg(min=1, max=120)]):
    """Adds a task."""
    app.tasks.append(Task(max((t.number for t in app.tasks), default=0) + 1, title))


@port.change(destructive=False)
def mark(app: Tasks, number: int, done: bool):
    """Says whether a task is done."""
    for t in app.tasks:
        if t.number == number:
            t.done = done
            return
    raise Fail("no_such_task", f"There is no task {number}.")


port.panel(
    "list",
    [
        Part.list("tasks", Part.check("mark", "done", label="{title}")),
        Part.field("add", "title", label="New task"),
    ],
)

if __name__ == "__main__":
    port.run(show=lambda app: [asdict(t) for t in app.tasks])
