# Spec 015-file-operations: file and folder operations and local draft recovery

## Goal

Every common file and folder operation (create, open, edit, save, rename, move,
copy, delete and search) works on any workspace from both `scry` and `scry tui`,
without starting a terminal session. Editing drafts in `scry tui` survive a
crash or quit and are restored on the next launch.

## Scope

| Part | Delivers |
| --- | --- |
| `scryned` | `file.mkdir`, `file.rename`, `file.copy` and `file.delete` as mutations of the current protocol contract, documented in `docs/scryned-protocol.md` |
| `scry` CLI | One subcommand per operation |
| `scry tui` | Each operation in the palette, menus and the navigator's context menus |
| `scry` client core | A local recovery store for editing drafts, used by `scry tui` |

The protocol's existing methods, the light profile and the other subcommands
behave as before.

## Daemon operations

1. Each method is a mutation: it carries an operation ID, deduplicates by it,
   reports `unknown` when its outcome cannot be proved, and is found by
   `operation.get` after reconnect.
2. Every location involved lies inside a registered root. A final symlink is
   operated on as a link and never followed out of its root.
3. No operation replaces an existing entry. A destination that exists, including
   a dangling link, conflicts and leaves both entries unchanged.
4. A regular file named as a source carries its `expectedRevision`. A changed
   file conflicts and nothing is changed.
5. Watches report each change with the existing event kinds. A rename or move
   reports `renamed` with `to`, so an open document follows it.

| Method | Parameters | Effect |
| --- | --- | --- |
| `file.mkdir` | `location` | Creates the folder and any missing parent folders. An existing folder succeeds with effect `unchanged`; an existing file conflicts |
| `file.rename` | `location`, `to`, `expectedRevision` for a file | Renames or moves a file or folder within one filesystem, atomically |
| `file.copy` | `location`, `to`, `expectedRevision` for a file | Copies a file, or a folder and its contents, as a cancellable job with progress |
| `file.delete` | `location`, `expectedRevision` for a file | Moves a file or folder to the host's Trash |

## CLI

1. `scry mkdir PATH`, `scry mv FROM TO`, `scry cp FROM TO` and `scry rm PATH`
   join the existing `locate`, `stat`, `ls-files`, `cat`, `get`, `put`, `watch`,
   `search` and `edit`.
2. A source file's revision is observed by the command itself unless `--rev`
   names it.
3. Output and exit status follow the existing subcommands: 0 success, 1 failure
   with no effect, 2 usage, 3 unknown outcome with the operation ID on standard
   output.

## TUI

1. Files and folders in the navigator, and the palette, offer New file, New
   folder, Rename, Move to…, Copy to…, Duplicate and Move to Trash. Each asks
   for what it needs in one dialog; Move to… and Copy to… pick a folder in any
   root of the same workspace.
2. New file accepts a name containing new folders and creates them.
3. Move to Trash names what goes and asks for confirmation.
4. A conflict names the existing entry and offers choosing another name.
5. Open documents follow a rename or move. A deleted open document is marked
   Deleted on host, keeps its content and offers Save and restore.
6. Operations that may take long show progress and can be cancelled.

## Draft recovery

1. `scry tui` keeps a recovery record for each document in Editing draft: the
   workspace, location, encoding, base bytes and revision, the current draft and
   its generation, and any pending save.
2. Records are committed atomically at least every two seconds while changes
   continue, at every state transition, and on orderly shutdown.
3. On launch, every record is restored as an open document in Editing draft,
   whether or not its workspace is connected. Restored drafts reconcile with the
   server file through the existing Review flow.
4. A confirmed save of the current generation, or an explicit Discard, releases
   the record. Nothing else deletes one.
5. Records live in the client state directory within a 1 GiB budget. A write
   failure or a full budget keeps the last checkpoint, shows Recovery impaired
   on the affected documents and offers Save and export.

## Acceptance

1. Daemon tests cover each method's success, conflict, changed-revision,
   outside-root and unknown-outcome cases, and the watch events each produces.
2. CLI tests run each new subcommand against a temporary daemon.
3. TUI tests cover each command's dialog, conflicts, document following on
   rename, Deleted on host, and the recovery store's checkpoint, restore and
   release with a controllable clock.
4. A test kills `scry tui` mid-edit, restarts it and finds the draft restored.
5. The walkthrough gains a scenario per operation and a crash-recovery scenario.
