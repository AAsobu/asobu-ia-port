"""The one exception of the library."""


class Fail(Exception):
    """Something was refused or could not be done.

    Raise it in your actions: `raise Fail("no_such_note", "There is no note 7.")`. The assistant gets both, and
    nothing is saved. It decides by `code`, so keep it short and stable; `message` is only for reading.
    """

    def __init__(self, code: str, message: str = ""):
        super().__init__(code, message)
        self.code = str(code)
        self.message = str(message) or self.code

    def __str__(self) -> str:
        return f"{self.code}: {self.message}"


class Said(Fail):
    """Of the port itself: what its message has between backticks are words that the app can change."""
