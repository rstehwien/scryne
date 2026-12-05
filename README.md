# Scryne

Scryne is an agent development environment for running existing agent CLIs,
reviewing Git changes, and editing code and documents across projects.

The Rust workspace is in [app/](app/README.md). It holds the per-user `scryned`
daemon, which is being rebuilt to serve protocol 0.2, and the crates it keeps.
The GPUI desktop client and protocol 0.1 were removed; the last commit that has
them is tagged `gpui-protocol-0.1-final`.

The target architecture gives each independent daemon a persistent workspace.
One client can present several workspaces and several clients can use one daemon.
Linux, macOS and native Windows have equal standing in that design; current
platform validation and unresolved owner checks are listed in the handoff.
Agents keep their own authentication, models and execution environments.

## Documentation

- [Build, run and test the application](app/README.md)
- [Current implementation and acceptance status](docs/handoff.md)
- [Workflow and requirements](docs/requirements.md)
- [Terminology](docs/glossary.md)
- [Decisions](docs/decisions.md) and [desktop design](docs/design.md)
- [Headless ADE architecture](docs/daemon-architecture.md)
- [Target WebSocket/JSON-RPC protocol](docs/scryned-protocol.md)
- [Platform testing on macOS and Windows](docs/platform-testing.md)
- [Client editing, recovery and previews](docs/client-editing.md)
- [Design readiness and acceptance matrix](specs/012-scryned-design-final-review.md)
- [Remaining work](TODO.md)

## License

[GPL-3.0-or-later](LICENSE). The trials under `prototypes/` keep the
[MIT license](prototypes/LICENSE) they were written under.
