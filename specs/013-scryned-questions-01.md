# 013-scryned questions 01

Pre-spec questions asked in a side discussion after 012, with the developer's
decisions. Folded into [013-scryned-spec.md](013-scryned-spec.md).

## Product shape

1. Should one `scry` binary carry both the one-shot commands and the TUI?

   > Decision: yes

2. Is `scry` the reference client core that GPUI later reuses, or a separate
   implementation?

   > Decision: yes the client should be what GPUI and hopefully the Electron UI
   > use. GPUI required some compromises in html (and other) previews that
   > electron won't because it doesn't need to use some strange overlay.

3. Should a first TUI spec connect to several daemons at once? R1 allows it, but
   it adds scope.

   > Decision: Yes this acceptable scope because the whole point of moving to a
   > daemon is so we can connect to multiples. Rather than implementing part of
   > it in scry then updating the GPUI version, I'll try to make a complete scry
   > before I decide the path forward on GPUI and electron.

## Previews

4. Is HTML preview passive conversion only, or also an opt-in external viewer?

   > Decision: we can do a passive conversion and allow an `Open` for many/all
   > files to allow you to open it in the local OS default tool.

5. Should image support depend on the host terminal, with placeholders as an
   acceptable fallback?

   > Decision: yes depend on host terminal and have placeholder fallbacks
