# Security

## Reporting a problem

Please do not open a public issue. Use **Report a vulnerability**, in the [Security tab](https://github.com/AAsobu/asobu-ia-port/security) of this repository: only the maintainer sees it.

Say what an assistant could do that it should not, with the smallest app that shows it. Leave real data and keys out. This is a personal project, so an answer may take some days.

Fixes go into the latest version.

## What counts

- An `ask` action that runs without the person's yes, or with a yes given for something else.
- A `person_only` action that runs, or a change through a `--read-only` connection.
- A secret marked with `.secret()` that ends in the port's files or in a request.
- Text from an assistant that shows the person something different from what they accept.

What the port [does not protect from](README.md#what-it-does-not-protect-from) is known and is not a fault of this kind.
