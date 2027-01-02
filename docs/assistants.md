# Which assistants were tried

The port should work with any assistant that can run a command or speak MCP. This is what was seen working with the examples of this repository, on Windows, in December 2026. "Not tried" says nothing good or bad.

| | Claude Code, in the Claude desktop app | GitHub Copilot desktop app | ChatGPT desktop app |
|---|---|---|---|
| Command line, `ai` | Works | Works | Works |
| MCP: reading and changing | Works | Works | Works |
| Undo | Works | Works | Works |
| A yes in the console | Works | Works | Works |
| Waits by itself for that yes | Works | Not tried | Works with the command line |
| [A yes in the chat](chat.md) | Works | Not tried | It cannot ask |
| The [panel](chat.md#a-panel-experimental) | Works on the computer | Works, an earlier one | Not shown |

Other assistants were not tried enough to say.

## What depends on the assistant's program

The port sends its answers. What the program does with them is not in its hands:

- **Whether a panel is shown.** The same conversation of Claude Code showed it on the computer and only text on a phone, through Remote Control. There, ask for things by writing.
- **Whether it can ask in the chat.** ChatGPT could not: the port answered `cannot_ask`, nothing was done, and ChatGPT said so and stopped. The yes in the console worked.
- **What it asks you to allow.** Copilot, set to always ask, did so for every click and every reading of the panel. Claude Code, in the mode that asks, did so for every change, but not for every reading. Copilot also does not load the `.mcp.json` of a folder until you trust that folder.
- **Whether the assistant waits.** The port tells it to, but cannot make it. If it does not, tell it in the chat once you have answered.

## What depends on the port

- **A yes typed as a message in the chat is not a yes.** This is on purpose: only an answer in the app counts, or one to the question that the port itself asks in the chat. With Copilot it was tried: the port asked again, until the person answered in the console.
- **Finding the command line.** With the console open, Claude Code tried `--help`, was only told that another window was open, and took a while to find `ai`. Now that message says how an assistant starts the program, but it has not been tried again with one.

## Not known yet

- **Why some clicks on a panel did not reach the app** in the Claude desktop app. With an earlier example, 4 of 18 were lost: the page sent them and the chat took them, but did not pass them on, and did not say why. Every reading arrived. With the panel of the library, in January 2027, 11 of 11 arrived at first. Then, with another app, none arrived in two conversations, 2 of 4 in a third and 1 of 3 in a fourth. The same action arrived once and not the other time, and whether it said that it deletes nothing did not explain it. All of them were in automatic mode, where the chat checks each call by itself. That this check stops them is likely, but not proven. In the mode that asks, the chat asked for permission for every change and for some of the readings, and with it all the clicks arrived. If one does not, the page says so, and [trying again is safe](panel.md#when-a-click-does-not-arrive).
- **The panel of the library in other chats.** It was tried in Claude Code, in the Claude desktop app. With the `editor` example: the sliders, moving clips, an export with its yes in the console, and a click while the assistant waited. With `sales` and `cards`, made of parts: reading, moving cards, adding one and undo. Copilot was tried with the earlier example.
