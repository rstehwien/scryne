# Scryne

Scryne is an agent development environment for running existing agent CLIs,
reviewing Git changes, and editing code and documents across projects.

The Rust application is in [app/](app/README.md). It includes a GPUI desktop
client, the per-user `scryned` terminal daemon and the `scry` CLI. Local terminal
sessions outlive the UI. Project/file/Git functionality still lives in the desktop
application; the broader headless workspace design is not implemented yet.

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
- [Client editing, recovery and previews](docs/client-editing.md)
- [Design readiness and acceptance matrix](specs/012-scryned-design-final-review.md)
- [Remaining work](TODO.md)

## License

[MIT](LICENSE).
