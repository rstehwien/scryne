# 013-scryned questions 04: review of the design page

The developer's review of [docs/scryned-design.html](../docs/scryned-design.html).
Add `> Note:` (an observation or a change) or `> Question:` (something to
explain) under the heading it concerns. Leave a heading empty if you have
nothing on it. Then run `fold-questions` for this file.

During the fold, each comment goes to one of three places:

| Comment is about | Goes to |
| --- | --- |
| The 0.2 design itself (protocol, architecture, client editing) | A correction in `docs/` and in the design page |
| What 013 builds: daemon services, the client core, `scry` command names and output | `013-scryned-spec.md` |
| How the TUI looks or behaves, and the interaction standard | The 014-scry-tui entry in `TODO.md`, as input to 014's first questions |

Comments that change a decision come back as numbered questions in the next
set, each with a recommendation. A `> Question:` gets an answer there.

## Design page

### 1–4. Summary, words, topology, who owns what

> Note: On the `3. Topology` section there is a heavy implication that the desktop is a linux desktop.  On the left the `Desktop` could note its Mac, Win, Linux; a separate section for `Laptop` isn't needed.  The point is the clients are a desktop app, a phone app (future), and a browser app (future).  Some of the clients would be lighter than others.  I expect I'd use the phone app to see when a prompt is done, look at a few files, and maybe give another prompt (possibly vocally).  On the right its about running the daemon on a desktop machine (mac, win, linux), a cloud machine (like ec2), or a docker/podman connection.

> Question: For `3. Topology` The docker/podman connection shows using ssh, is that needed because we moved to websockets or is there a way to connect to docker without needing ssh?  It isn't a show stopper for me if you have to install sshd on docker or something like that.  As far as I can tell though, you can just publish the websocket port directly `-p 8080:8080` from docker/podman and don't need ssh at all.  If that is the case the diagram is implying a need for ssh where there is none.  We just need a websocket connection and ssh is a method primarly for remote machines and not a container.

### 5–6. Connections and credentials

> Note: `6. Credentials` and `3. Topology` talk about viewers.  I'm honestly not sure what the point would be for something can only view.  It could tell you that you need to run back home and type in a prompt or something.  At the very least you would need to be able to give another prompt to an agent to have much value.  I don't expect the phone to be an visual file editor though.  Look at some files and the terminals and type in a command to the terminal.  Maybe some really simple editing like answering questions in markdown like I'm doing now.  This makes me wonder if there is a separate viewer credential.

> Note: I don't see the value in the decendants revoking I see in `Issue, list, revoke`.  The product is made for a single developer to work on multiple machines from one central location.  They aren't going to need to create a token for scry on laptop1, then scry makes a token for laptop2, which makes one from laptop 3 and unauthorizing laptop 2 unauthorizes laptop3.  They are all my laptop I can just specifically unauthorize the one I want and would find that unauthorizing a chain more of a bug than anything else.  Keep it simple, no chain of authentication.  I'm not even sure I care if I make one token with `scryned` and use it everywhere... but if we were planning on requring a unique token per client that is fine.

### 7–9. Wire format, operations, shared state

### 10. Workspace services

> Question: In `10. Workspace services` the `file.list` is marked with V indicating the viewer implements.  The viewer doesn't list files, the dameon does.  The viewer will display those files in some UX appropriate way.  The only files the client manages is the local copies it downloads for viewing/edting.

> Note: Eventually all `Removed behavior` will just be the behavior in the project.  Once we move wholly to the new scryned plus clients the old notes should no longer be visible except in git history.

> Note: On attention we have a defined way of knowing when an agent needs attention (I can't recall the protocol but thought the GPUI was watching some protocol).  There are also OSC (Operating System Command) escape sequences like OSC 9, OSC 777, OSC 99, OSC 7501, OSC 26.  Some programs might use BEL.  We can also addd a list of text to match that would indicate needing attention from some program/script like `Enter Password:` a custom shell that launches a program or script could indicate a list of regex strings to watch for for attention.

### 11. Terminals

### 12–14. Files, client editing, previews

### 15–17. Lifecycle, limits, acceptance

> Question: How to we transport around larger files that hit the limit?  Or a backlog on the terminal that hits the limit?

### Page format (STE writing, diagrams, interactive tools)

## scry playground

> Note: I realize there was a disconnect in what we expected from a a mockup.  What you made was good, its a mockup of the CLI commands that scry can perform and what it looks like to invoke those commands.  What I was expecting was to see what the TUI would look like.  How much would the TUI look like the current GPUI?  How would it show the inbox, the projects, editors, etc.  This sort of mockup can wait until the 014 spec... maybe it would be better to just implement something in ratatui with the actual widgets and such rather than mockup in html/js that won't look anthing like it.

> Question: Would you expect the scry commands to be able to list projects, then list the folders in the project, then list changed files in that project, then download one of the files, do local edits using some editor, and upload it back?  Basically anything you could do in a UI other than visually preview with commands.

### Command names, arguments and output (013)

### Scenarios and fault behavior

### What you expected from a TUI that the playground does not show (014)

## Anything else

> Note: I don't want to try and fix the current GPUI but I did notice something really annoying about the html preview.  Unlike the markdown where the preview is in the same place, it pops up the browser on the right (annoying but expected).  What I didn't expect is that when I closed that browser, it left an unclosable blank panel on the right taking up space forever.  This is an example of the compromises I found GPUI made me do to bring in the browser as an overlay rather than the integrated whole Electron could be.  I'd probably revisit the GPUI version as being a step up from the CLI client but not quite to the ideal client I want because of that overlay issue.