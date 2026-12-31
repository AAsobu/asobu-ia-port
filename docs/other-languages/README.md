# The port in another language

These pages are only for whoever wants to write the port in a language that is not here yet, or without a library. To use it in a Rust or Python app you do not need them.

- [What every version does](protocol.md): what an assistant can count on, in any language.
- [The mailbox](mailbox.md): the files with which a call reaches a window that keeps its data only in memory.

How to know that a version is right: it has to pass the cases of [`conformance/`](../../conformance/README.md), in the repository. They are JSON files that any language can read.
