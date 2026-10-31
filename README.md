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

These notes capture the initial discussion. They are not an approved
implementation specification or a promise of the final feature set.

- [Session handoff and current status](docs/handoff.md)
- [Brainstorm and workflow](docs/brainstorm.md)
- [Terminology](docs/glossary.md)
- [Decisions and direction](docs/decisions.md)
- [Design: attention-first workspace on GPUI](docs/design.md)
- [Component selection criteria](docs/component-selection.md)
- [Component and integration research](docs/research.md)
- [Layout alternatives: FlexLayout and Dashfoo](docs/layout-alternatives.md)
- [Tree alternatives: Arborist, RCT, react-vtree, and Headless Tree](docs/tree-alternatives.md)
- [Open questions and prototype checks](docs/open-questions.md)
- [FlexLayout integration trial results](docs/trials/flexlayout-trial.md)
- [GPUI integration trial results](docs/trials/gpui-trial.md)

## License

[MIT](LICENSE).
