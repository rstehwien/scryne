# 013-scryned questions 02

Answer each question with `> Decision:` under it, then run `fold-questions`.
`> Decision: accept recommendation` takes the recommendation as written.

## Cycle scope

Checked: `specs/012-scryned-design-final-review.md` (0.2 is design only; every
acceptance row is not run), `app/crates/scryned/src/scry/main.rs` (scry speaks
the 011 protocol), `app/crates/scryne-transport/src/paths.rs` (socket path is
per protocol level).

1. scry 0.2 needs a daemon that serves 0.2, which no cycle has built. How is
   that work split?

   **Recommendation:** 013 implements daemon 0.2 services, the shared core and
   the one-shot commands, validated against the 012 matrix. 014 is the TUI,
   previews and editing. One spec holding both exceeds the spec ceiling, and the
   TUI needs a working daemon to test against. If this is wrong, 013 stays
   unplannable until a daemon spec exists.
   
   > Decision: Accept recommendation

2. The GPUI desktop speaks 0.1 today. What does it talk to while scry moves to
   0.2?

   **Recommendation:** run both levels side by side, as the per-level socket
   path already allows. The desktop keeps the 0.1 daemon and its workspace;
   scry uses the 0.2 daemon and a separate workspace. No 0.1 compatibility goes
   into 0.2. If this is wrong, the desktop stops working until it migrates, or
   0.2 carries a second protocol.
   
   > Decision: I've never deployed a version of scryne or scryned; I'm still using the GPUI version before work on 011 spec and scryned began.  After the 010 spec/plan I realized the direction was wrong and the protocol was wrong for my ultimate goals and started work on 012.  We don't need to keep any of the 0.1 daemons running or worry about side by side work.  As far as I'm concerned the 011 work was almost a throw away prototype.

## Client core

Checked: `app/crates/scryne-client/src/lib.rs` (sans-I/O, keyed by workspace,
builds for `wasm32-unknown-unknown`).

3. How does an Electron UI run the shared core?

   **Recommendation:** compile the same Rust core to WebAssembly and implement
   transport and storage adapters in the Electron app. It reuses the existing
   wasm32 constraint and needs no native addon per platform. A Node native
   addon (napi) is the alternative if WASM performance falls short. The cost of
   being wrong is an adapter rewrite, not a core rewrite.
   
   > Decision: accept recommendation

## TUI

4. Which TUI stack?

   **Recommendation:** `ratatui` with `crossterm`. Both support native Windows
   consoles as well as Unix terminals, which the platform-equality rule needs.
   Choosing differently changes dependencies only; the core is unaffected.
   
   > Decision: accept recommendation

5. Does the TUI edit files itself, or only preview them?

   **Recommendation:** a minimal built-in text editor driven by the core's
   document state machine, with Save, merge, deletion restore and the 2-second
   recovery checkpoint. That proves the editing policy before GPUI or Electron
   depend on it. Preview-only scry leaves the riskiest shared code untested
   until a desktop UI exists.

   > Decision: accept recommendation.  ratatui-code-editor seems like a pretty drop in editor and would support any text file even though syntax highlighting is only for supported languages, that should be good enough for the MVP
   
6. Which terminal graphics protocols does image support cover?

   **Recommendation:** kitty graphics, iTerm2 inline images and sixel,
   detected at startup, through the `ratatui-image` crate. Those cover kitty,
   WezTerm, Ghostty, iTerm2, Windows Terminal and foot. Every other terminal
   gets the placeholder.
   
   > Decision: accept recommendation.   

7. How does the TUI show Mermaid blocks? The 012 Mermaid contract assumes a
   client that renders diagrams; no Rust renderer matches mermaid.js.

   **Recommendation:** show the source with a "Mermaid diagram" label and the
   Open action. Mermaid acceptance rows A44–A45 then apply only to GUI clients.
   Rendering it would need a JavaScript engine inside scry.
   
  > Decision: accept recommendation. ratatui-markdown displays mermaid diagrams in markdown.  I don't really use stand alone mermaid documents and could wrap them in markdown if I needed to.  Possible we could use boxmaid for stand alone mermaid documents or some other tool to convert them to an image ratatui-image could display.

## External open

8. Open hands the OS default application "a local copy". When the daemon runs
   on the same machine as scry, should Open use the real file instead?

   **Recommendation:** always open a copy, including on the local daemon. That
   is the one rule client-editing already states, and it keeps an external tool
   from writing past the conditional-save and recovery checks. The cost is that
   edits made in the external tool need an explicit import or save in scry.

  > Decision: accept recommendation
  
  
 > Note: If possible I'd like the TUI to be able to add a scratch file with an extension that the editor could recognize and do syntax highlighting.  I find myself always wanting a scratch file like I used to have easily in emacs and other IDEs to add notes, todos, just generally use as a scratch.  An option to actually save it somewhere is nice.