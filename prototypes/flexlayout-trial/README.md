# FlexLayout component trial

An isolated, throwaway component trial for Scryne. It is not the start of the
application and its structure is not a proposed architecture. Results and their
interpretation are in [docs/results.md](docs/results.md).

It combines Electron, FlexLayout, xterm.js with node-pty, Monaco, and two tree
candidates (React Arborist and Headless Tree with TanStack Virtual) to check:

- moving panels between tabsets, splits, borders, and a multi-group "area";
- collapsing and revealing that area, including from an attention badge;
- crowded-tab overflow, duplicate filenames, and a searchable panel picker;
- saving and restoring layout JSON (in-session rebuild, renderer reload, restart);
- whether live terminal sessions and dirty documents survive all of the above;
- lazy loading, virtualization, reveal, external changes, and keyboard use in both trees;
- short repeated pastes, large pastes, and a background output flood.

## Docs

These are records of the Electron trial and the research around it. The current
plan is [docs/design.md](../../docs/design.md).

- [results.md](docs/results.md): what the trial observed and measured.
- [decision-history.md](docs/decision-history.md): Electron-era decisions and history.
- [research.md](docs/research.md): component and integration research.
- [component-selection.md](docs/component-selection.md): selection criteria and the evidence per component.
- [layout-alternatives.md](docs/layout-alternatives.md): FlexLayout and Dashfoo.
- [tree-alternatives.md](docs/tree-alternatives.md): tree component comparison.
- [open-questions.md](docs/open-questions.md): open questions and prototype checks.

## Run it

```bash
npm install
```

```bash
npm run fixture
```

```bash
npm start
```

`npm run fixture` writes a synthetic 200-repository tree (plus one 5000-file
directory) to `.fixture/`. No Git repositories are created. The file-system IPC
refuses paths outside the fixture.

Use **Panels…** (Ctrl/Cmd+K) to find any panel, **Toggle Utilities area** to
collapse or reveal the bottom area, and type `printf 'NEEDS_%s\n' INPUT` in a
terminal inside the hidden area to raise an attention badge. Explorer tabs are on
the left border; double-click or Enter on a file opens or focuses its panel.

## Automated trial

```bash
npm run trial
```

This builds the renderer, generates `trial-output/fixture`, drives the app with
Playwright's Electron support, and writes `trial-output/results.json` plus
screenshots. By default it runs with Chromium's headless Ozone backend so no
window appears. Set `TRIAL_VISIBLE=1` to use a real window on the current display.

The trial launches `bash --norc --noprofile` with a short prompt so that its
state checks are not affected by readline's resize redraw; see the results
document. `node scripts/experiments.mjs paste|redraw` reruns the two focused
experiments behind those findings.

## Layout of the code

| Path | Purpose |
| --- | --- |
| `electron/main.cjs` | PTYs, fixture listing/watching, layout persistence. Owns process lifetime. |
| `src/sessions/` | Terminal sessions and Monaco documents owned outside React panels; attention store. |
| `src/layout/model.ts` | Default layout, area helpers, reveal, open-or-focus document. |
| `src/panels/` | Thin panel components that borrow session/document state; panel picker; state probe. |
| `src/trees/` | The two explorer candidates behind one small API used by the app and trial. |
| `scripts/` | Fixture generator, automated trial, focused experiments. |

The Monaco package currently pulls in a `dompurify` version with open advisories
(`npm audit`); acceptable for a local trial with fixture content only.
