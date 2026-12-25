# Which assistants were tried

The port should work with any assistant that can run a command or speak MCP. This is what was seen working with the examples of this folder, on Windows, in December 2026. "Not tried" says nothing good or bad.

| | Claude Code, in the Claude desktop app | GitHub Copilot desktop app |
|---|---|---|
| Command line, `ai` | Not tried | Works |
| MCP: reading and changing | Works | Works, once you trust the folder |
| Undo | Not tried | Works |
| A yes in the console | Works | Works |
| Waits by itself for that yes | Works | Not tried |
| [A yes in the chat](chat.md) | Works | Not tried |
| The [panel](chat.md#a-panel-experimental) | Works. Some clicks were lost, and why is not known. On a phone only text was seen | Works, but it asked for permission for every click and every reading |

- **Other assistants** were not tried enough to say.
- **Waiting depends on the assistant.** The port tells it to wait, but cannot make it. If it does not, tell it in the chat once you have answered.
- **A yes written in the chat is not a yes.** With Copilot it was tried: the port asked again, until the person answered in the console.
