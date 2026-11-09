# Scryne

A flexible development workspace for working with AI agents, reviewing changes,
and editing code and documents.

Scryne is in the design stage. It will be built on GPUI (Rust), chosen after
two component trials: an Electron [FlexLayout trial](prototypes/flexlayout-trial/README.md)
and a Rust [GPUI trial](prototypes/gpui-trial/README.md). The GPUI prototype is
the starting point for the application.

The starting idea is a cross-platform desktop workspace that brings existing
agent CLIs, Markdown documents, Git reviews, and host terminals together in a
flexible layout. Agents keep their own authentication, subscriptions, models,
and execution environments. Scryne helps the person using them stay oriented
and know what needs attention.

## Design notes

`docs/` holds what Scryne will be and what has been decided:

- [Session handoff and current status](docs/handoff.md)
- [Workflow and requirements](docs/requirements.md)
- [Terminology](docs/glossary.md)
- [Decisions and direction](docs/decisions.md)
- [Design: attention-first workspace on GPUI](docs/design.md)
- [UI and persistent daemon architecture](docs/daemon-architecture.md)

Each prototype keeps its own trial results and research:
[prototypes/flexlayout-trial/docs](prototypes/flexlayout-trial/docs/) and
[prototypes/gpui-trial/docs](prototypes/gpui-trial/docs/).

## License

[MIT](LICENSE).
