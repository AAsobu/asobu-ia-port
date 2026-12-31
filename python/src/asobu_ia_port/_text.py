"""Text that somebody else wrote, made safe to show."""

# Characters that do not show, or that change the order of what is around them.
_SNEAKY = [
    (0x00, 0x1F), (0x7F, 0x9F), (0xAD, 0xAD), (0x34F, 0x34F), (0x61C, 0x61C), (0x115F, 0x1160), (0x17B4, 0x17B5),
    (0x180B, 0x180F), (0x200B, 0x200F), (0x2028, 0x202E), (0x2060, 0x206F), (0x2800, 0x2800), (0x3164, 0x3164),
    (0xD800, 0xDFFF), (0xFE00, 0xFE0F), (0xFEFF, 0xFEFF), (0xFFA0, 0xFFA0), (0xFFF0, 0xFFFB), (0x1BCA0, 0x1BCA3),
    (0x1D173, 0x1D17A), (0xE0000, 0xE0FFF),
]  # fmt: skip


def _sneaky(c: str) -> bool:
    n = ord(c)
    return any(a <= n <= b for a, b in _SNEAKY)


def visible(text: str) -> str:
    """Safe to print or draw on one line: what hides, reorders or controls is written out, like `\\u{202e}`."""
    return "".join(f"\\u{{{ord(c):x}}}" if _sneaky(c) else c for c in text)


def clip(text: str, most: int) -> str:
    """Nothing invisible, and at most `most` letters."""
    return "".join(c for c in text if not _sneaky(c))[:most].strip()
