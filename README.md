# Scryne

Scryne is an agent development environment for running existing agent CLIs,
reviewing Git changes, and editing code and documents across projects.

`scryned` is a per-user daemon: it owns a workspace of projects, agents and
shells on its machine, in a container or on a remote host, and keeps them
running while no client is connected. `scry` is its client, a terminal UI and
a command line. One `scry` shows several workspaces, and several clients can
share one daemon. Linux, macOS and native Windows have equal standing. Agents
keep their own authentication, models and execution environments.

## Install and start

From a checkout, with Rust stable 1.96 or newer, on Linux or macOS:

```sh
scripts/install.sh
```

On Windows, in PowerShell:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\install.ps1
```

Both build `scry` and `scryned` and install them together into
`~/.local/bin` (`--prefix` or `-Prefix` names another directory; `--only scry` or
`-Only scryned` installs one of them). Then, in a terminal:

```sh
scry
```

`scry` starts this machine's daemon when none is running. To start it at
login instead, run `scryned service install`. The
[getting-started guide](docs/getting-started.md) goes from here to agents
working on your own projects, local and remote.

## Recommended setup

- A terminal with the kitty keyboard protocol and inline images: Ghostty,
  kitty, WezTerm or iTerm2. In another terminal Scry still runs, and says
  once at startup which keys will not arrive and what to press instead.
- A Nerd Font, such as `JetBrainsMono Nerd Font Mono`, for icons. The first
  start asks which glyphs your terminal shows.
- In tmux, these lines in `~/.tmux.conf`, so keys, copying and images reach
  Scry:

  ```
  set -g extended-keys on
  set -g set-clipboard on
  set -g allow-passthrough on
  ```

`scry tui --help` names the same.

## Documentation

- [Getting started](docs/getting-started.md)
- [Build, run and test the application](app/README.md)
- [Current implementation and acceptance status](docs/handoff.md)
- [Workflow and requirements](docs/requirements.md)
- [Terminology](docs/glossary.md)
- [Decisions](docs/decisions.md) and [desktop design](docs/design.md)
- [Headless ADE architecture](docs/daemon-architecture.md)
- [WebSocket/JSON-RPC protocol 0.4](docs/scryned-protocol.md)
- [Terminal UI design](docs/tui-design.md) and its [walkthrough](docs/tui-walkthrough.md)
- [Platform testing on macOS and Windows](docs/platform-testing.md)
- [Client editing, recovery and previews](docs/client-editing.md)
- [Design readiness and acceptance matrix](specs/012-scryned-design-final-review.md)
- [Remaining work](TODO.md)

The GPUI desktop client and protocol 0.1 were removed; the last commit that
has them is tagged `gpui-protocol-0.1-final`.

## License

[GPL-3.0-or-later](LICENSE). The trials under `prototypes/` keep the
[MIT license](prototypes/LICENSE) they were written under.
