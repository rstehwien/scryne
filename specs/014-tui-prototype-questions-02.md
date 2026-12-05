# 014-tui-prototype questions 02

Carried from [questions 01](014-tui-prototype-questions-01.md): the license
decision there covers "the crate and everything it pulls in", and the libraries
chosen in the same file pull in crates outside that list. The spec now applies
the list to the crates the TUI adds directly. Answer with `> Decision:` under
the question, then run `fold-questions` for this file.

Checked: a scratch crate depending on every library in the spec's Libraries
table, resolved with `cargo tree -e normal,build` for
`x86_64-unknown-linux-gnu`, `aarch64-apple-darwin` and `x86_64-pc-windows-gnu`
(December 4, 2026); `cargo tree -i unicode-ident` in `app/`.

## Licenses

1. Which licenses may crates pulled in by the TUI's dependencies carry?

   | License | Crates | Platforms | Pulled in by |
   | --- | --- | --- | --- |
   | Unicode-3.0 (alone, or with MIT/Apache) | `unicode-ident`, `yoke`, `zerofrom`, `zerovec`, `icu_*`, `litemap`, `tinystr`, `writeable`, `potential_utf`, `zerotrie` | all; `icu_*` on Linux and Windows | `proc-macro2`, already in the workspace; `url` and `idna` through `opener`'s `zbus` |
   | BSL-1.0 | `clipboard-win`, `error-code` | Windows | `arboard` |
   | Apache-2.0 OR BSL-1.0; Apache-2.0 OR GPL-2.0-only | `ryu`; `self_cell` | all | already satisfied by their Apache-2.0 side |

   **Recommendation:** pulled-in crates may carry anything the direct list
   allows, plus Unicode-3.0, Unicode-DFS-2016 and BSL-1.0; a license choice
   counts when one alternative is allowed. Unicode-3.0 covers Unicode data
   tables and is already in the workspace through `unicode-ident`. BSL-1.0 is
   the Boost license, which is permissive and asks no notice in binaries. Any
   other license found stops the phase for a decision. If wrong: excluding
   BSL-1.0 means replacing `arboard` on Windows with OSC 52 or Scry's own Win32
   clipboard code; Unicode-3.0 cannot be excluded without leaving Rust's
   procedural macros.

   > Decision: accept recommendation.