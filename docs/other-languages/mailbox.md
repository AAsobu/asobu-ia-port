# The mailbox, version 1

How a process started by an assistant hands a call to the window of the same app, when the data exists only in the memory of that window. It uses only files in the port's folder: no network and no helper program. Written for whoever wants to do the same in another language.

## Words

- **Folder:** the port's folder, the same for every process of the app. Only its owner should be able to open it.
- **Window:** the process that has the data. There is one at a time.
- **Caller:** the process that an assistant started.
- **Id:** 32 lowercase hexadecimal digits that do not repeat.
- **Lock:** an exclusive lock of the system on a whole file, which the system lets go of if the process dies. `LockFileEx` on Windows, `flock` on Linux and macOS. Locked files are always empty.
- **Keep in mind** that on Windows any of these steps can be refused for an instant while an antivirus or a backup looks at the file. The caller tries for a while. The window does not wait: it tries again the next time.
- **Write whole:** write to `<id>.tmp`, close it, and rename it to its final name. Nobody sees half a file.

## Files

| File | Who writes it | What it is |
|---|---|---|
| `window.lock` | Window | Locked while the window is open. If it is not locked, there is no window |
| `window.json` | Window | `{"version": 1, "id": "<id>"}`. Another id each time a window opens |
| `calls/<id>.lock` | Caller | Locked while the caller waits |
| `calls/<id>.call` | Caller | A call that nobody has started |
| `calls/<id>.taken` | Window | The same file, renamed: the window is doing it |
| `calls/<id>.gone` | Caller | The same file, renamed: the caller took it back |
| `calls/<id>.answer` | Window | The answer |

Everything is UTF-8 JSON. Read and delete only names made of an id and one of these endings. Whatever else is in the folder belongs to somebody else.

## A call

```json
{"version": 1, "window": "<id of the window>", "kind": "call", "name": "what the assistant calls itself, or null",
 "via": "cli", "read_only": false, "action": "add", "args": {"text": "buy milk"}}
```

`action` and `args` have the names that the app gives them, also for the included ones if it changed them with `words`, and so does the `data` of the answer. Everything else has always the words written here. The caller and the window are the same app: if an update changes names, close the window first.

`kind` is `call`, or `look`: the same as `status`, but the window does not write it in its activity list, and the answer also has a `mark` that is different when anything has changed. Its `action` is always `status`, whatever the app calls it, and the window does not read it. It also has `answered`, a list of `{"id", "action", "answer"}` with what the person answered to the one who calls, and `pending`, which is true if something of theirs still waits. `wait` and `follow` use it, so it is always the caller who waits.

## An answer

```json
{"ok": true, "data": {}, "revision": "optional", "warning": "optional", "mark": "only for look", "answered": "only for look", "pending": "only for look"}
{"ok": false, "error": {"code": "needs_person", "message": "For reading."}}
```

## The caller

1. If there is no window, stop: `window_closed`. `help` needs none, and `status`, `wait` and `ai follow` answer with the phase `closed` and no data.
2. Refuse secret arguments, unless the author of the app allows them: they would go through the disk.
3. Create and lock `<id>.lock`. After that, write `<id>.call` whole.
4. Look for `<id>.answer` every few milliseconds. When it is there, read it, delete it and delete the lock.
5. **To take a call back, rename `.call` to `.gone`.** Only if the rename works is it certain that nothing was done.

| What happens | What to do |
|---|---|
| `.call` is still there after 5 seconds | Take it back: `window_not_answering`, nothing was done |
| `.call` is not there, and there is no answer after 45 seconds | `still_running`, with the id. The answer can be collected later |
| The window is not the same any more, and the call can be taken back, or `.call` is still there | `window_closed`, nothing was done |
| The window is not the same any more, and the call cannot be taken back | Look for the answer once more. If there is none, `window_cut`: it may have been done |
| The call cannot be taken back because another program has the file open | Keep trying. Never say that nothing was done. After those 5 and 45 seconds together, `not_known`, with the id |
| Something cannot be read now | It is not known yet. Keep looking |
| There is a window, but `window.json` is damaged | Before calling, `window_not_answering`: nothing was done. When asking for an answer later, `not_known`. The window looks at that file every second and puts it right, unless another version wrote it. If the file is not there, the window is just opening: a call says `window_closed` |

After taking a call back, delete `.gone`. After `window_cut`, delete `.taken`: it has the arguments. A caller never sends the same call again by itself.

### Collecting an answer later

With the id, and only if it is really an id:

1. If there is an `.answer`, that is it. Delete it.
2. If there is a `.taken`, compare the `window` inside it with `window.json`. The same one, and open: `still_running`. If not, look for the answer once more, and then `window_cut`.
3. If there is nothing, `no_such_call`.

## The window

1. Lock `window.lock`. Delete what earlier windows left in `calls`, except what a caller is still waiting for. Write `window.json` with a new id.
2. For each `.call`, oldest first:
   1. If its `.lock` is not there or is not locked, the caller is gone: delete the call. It is not done. If the lock cannot be looked at now, leave the call for the next time.
   2. **Rename `.call` to `.taken`.** If that does not work, for whatever reason, it is not done now. Try again the next time.
   3. Read it. If the version is not known, answer `other_version`; if it is for another window, `window_closed`; if the `kind` is not known, `other_version`.
   4. Do it, under the same rules as any other call.
   5. Write `<id>.answer` whole, and delete `.taken`. If the answer cannot be written, keep it and `.taken`, and try again soon, even if no other call comes. Do not do the call again. If the action fails without an answer of its own, put the data back and answer `action_failed`.
3. Delete the answers that nobody collected in ten minutes, and when closing.

The two renames start from the same name, so only one of them can work. That is what makes sure that a call is not done twice, nor done after the caller said that it was not.

## What it does not do

- It does not protect from other programs of the same user: whoever can write in the folder can make calls.
- Calls and answers are on the disk for a moment. Deleting a file does not always erase its content.
- It is not for folders shared between computers or synchronised with a cloud: locks and renames may not work there.
