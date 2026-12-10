# Spec 016-file-operations: file and folder operations and local draft recovery

## Goal

Every common file and folder operation (create, open, edit, save, rename, move,
copy, delete and search) works on any workspace from both `scry` and `scry tui`,
without starting a terminal session, and behaves as the same operation does in
a terminal. Editing drafts in `scry tui` survive a crash or quit and are
restored on the next launch.

## Scope

| Part | Delivers |
| --- | --- |
| `scryned` | `file.mkdir`, `file.rename`, `file.copy` and `file.delete` as mutations of the current protocol contract, documented in `docs/scryned-protocol.md` |
| `scry` client core | Copy and move between workspaces; a local recovery store for editing drafts |
| `scry` CLI | One subcommand per operation |
| `scry tui` | Each operation in the palette, menus and the navigator's context menus; draft recovery |

The protocol's existing methods, the light profile and the other subcommands
behave as before.

## Daemon operations

1. Each method is a mutation: it carries an operation ID, deduplicates by it,
   reports `unknown` when its outcome cannot be proved, and is found by
   `operation.get` after reconnect.
2. Every location involved lies inside a registered root. A final symlink is
   operated on as a link and never followed out of its root.
3. A destination that exists, including a dangling link, conflicts and leaves
   both entries unchanged, unless the request carries `replace`. With `replace`,
   the existing entry, checked against its expected revision when it is a file,
   goes to Trash before the operation publishes.
4. A rename whose destination is the same entry under the volume's case rules
   changes only the case and is not a conflict.
5. A regular file named as a source carries its `expectedRevision`. A changed
   file conflicts and nothing is changed.
6. Trash is the freedesktop Trash on Linux, which needs no desktop session, the
   macOS Trash and the Windows Recycle Bin. Where it is unavailable, a delete or
   replace fails `unsupported` and changes nothing; `permanent: true` deletes
   permanently instead. Scry does not list or restore items in the Trash.
7. Watches report each change with the existing event kinds. A rename or move
   reports `renamed` with `to`, so an open document follows it.

| Method | Parameters | Effect |
| --- | --- | --- |
| `file.mkdir` | `location` | Creates the folder and any missing parent folders. An existing folder succeeds with effect `unchanged`; an existing file conflicts |
| `file.rename` | `location`, `to`, `expectedRevision` for a file, `replace?` | Renames or moves a file or folder anywhere in the workspace. Within one filesystem it is atomic. Across filesystems it copies, then deletes the source permanently only after the copy completes; a failed copy removes its partial destination and leaves the source |
| `file.copy` | `location`, `to`, `expectedRevision` for a file, `replace?` | Copies a file, or a folder and its contents, as a cancellable job with progress. Cancellation or failure removes the partial destination |
| `file.delete` | `location`, `expectedRevision` for a file, `permanent?` | Moves a file or folder to Trash, or deletes it permanently with `permanent: true` |

## Between workspaces

1. Copy and move between two workspaces run in `scry`, since daemons never
   contact each other. `scry` reads each file from the source, creates its
   folders with `file.mkdir` and its files with create-if-absent saves in the
   destination, and checks each file's SHA-256.
2. A move deletes the source permanently, with `file.delete` and
   `permanent: true`, only after every file arrived and was checked.
3. An existing destination follows the same conflict and replace rules as
   within a workspace; replace sends it to Trash with `file.delete` first.
4. Entries that are neither files nor folders are skipped and listed; a move
   that skipped any keeps its source.
5. Transfers pass through the client's temporary storage, never the recovery
   store. An interrupted transfer leaves the source untouched and reports what
   arrived.

## CLI

1. `scry mkdir PATH`, `scry mv FROM TO`, `scry cp FROM TO` and `scry rm PATH`
   join the existing `locate`, `stat`, `ls-files`, `cat`, `get`, `put`, `watch`,
   `search` and `edit`.
2. `--to-connection PROFILE` on `mv` and `cp` names a destination in another
   workspace.
3. When TO is an existing folder, `mv` and `cp` move or copy into it, keeping
   the source's name. A TO ending in `/` that does not exist is refused. `cp`
   copies folders with or without `-r`.
4. An existing destination fails with exit 1 and names it, unless `--replace`
   is given; then it goes to Trash first.
5. `scry rm --permanent` deletes permanently.
6. `scry edit` keeps each edited copy with its workspace, path and downloaded
   revision until it is saved. `scry edit` with no path lists the kept copies
   with their file and age; `scry edit --resume ID` saves one at its recorded
   revision. Kept copies are not part of the TUI's recovery store.
7. A source file's revision is observed by the command itself unless `--rev`
   names it.
8. Output and exit status follow the existing subcommands: 0 success, 1 failure
   with no effect, 2 usage, 3 unknown outcome with the operation ID on standard
   output.

## TUI

1. Files and folders in the navigator, and the palette, offer New file, New
   folder, Rename, Move to…, Copy to…, Duplicate and Move to Trash. Each asks
   for what it needs in one dialog. Move to… and Copy to… pick a folder in
   Scry's own location browser, which steps through a connected workspace,
   one of its projects, then a folder in that project's Files tree.
2. New file accepts a name containing new folders and creates them.
3. Move to Trash names what goes and asks for confirmation. Where the host has
   no Trash, it offers Delete permanently with a second confirmation naming the
   item.
4. A conflict names the existing entry and offers Replace, which moves that
   entry to Trash first, or another name.
5. Open documents follow a rename or move. A deleted open document is marked
   Deleted on host, keeps its content and offers Save and restore.
6. Operations that may take long show progress and can be cancelled.

## Draft recovery

1. `scry tui` keeps a recovery record for each document in Editing draft: the
   workspace, location, encoding, base bytes and revision, the current draft and
   its generation, and any pending save. A record may have no location: it
   then holds a name and project instead, has no base or revision, and is
   restored without Review.
2. Records are committed atomically at least every two seconds while changes
   continue, at every state transition, and on orderly shutdown.
3. On launch, every record is restored as an open document in Editing draft,
   whether or not its workspace is connected. Restored drafts reconcile with the
   server file through Review, which offers Keep my draft, Take server text and
   Copy draft; Review has no merge.
4. A confirmed save of the current generation, or an explicit Discard, releases
   the record. Nothing else deletes one.
5. Records live in the client state directory within a 1 GiB budget. A write
   failure or a full budget keeps the last checkpoint, shows Recovery impaired
   on the affected documents and offers Save and export.
6. One running `scry tui` per machine holds the recovery store's lock. Another
   instance opens documents read-only and says that another instance holds the
   drafts.

## Acceptance

1. Daemon tests cover each method's success, conflict, replace, case-only
   rename, changed-revision, outside-root, unavailable-Trash and unknown-outcome
   cases, and the watch events each produces.
2. CLI tests run each new subcommand against a temporary daemon, including
   an existing folder as TO, refusal and `--replace`, and listing and resuming
   a kept `scry edit` copy; and copy and move a folder between two temporary
   daemons.
3. TUI tests cover each command's dialog, conflicts and Replace, document
   following on rename, Deleted on host, and the recovery store's checkpoint,
   restore, release and lock with a controllable clock, and a record with no
   location kept and restored.
4. A test kills `scry tui` mid-edit, restarts it and finds the draft restored.
5. The walkthrough gains a scenario per operation and a crash-recovery scenario.
