# 023-previews questions 01

Answer with `> Decision:` under each question (`accept recommendation`, or your
own answer), then run `fold-questions` for this file.

## Scope and timing

Checked: `docs/tui-design.md` Previews and decision V8 (thumbnails made by
the daemon on request); `TODO.md` item 4 (previews are the first to move out
of the daily-use spec; daemon thumbnails are its largest risk); the 014
handoff library table (`image` caps, `ratatui-image` detection).

1. Does this spec run before or after daily use starts?

   **Recommendation:** after (017 question 1). Preview already covers
   Markdown, images and diagrams; the rest opens in a default app. If wrong:
   it runs before 022, and daily use starts one cycle later.

   > Decision: accept recommendation

2. Do the daemon's new preview methods ride in protocol 0.3 (021)?

   **Recommendation:** no; they make protocol 0.4 in this cycle. Folding them
   into 021 would put the riskiest part of previews ahead of daily use. If
   wrong: 021 adds `file.preview` for archives, PDF and media, and this spec
   is client-only.

   > Decision: accept recommendation.  The specs/022-getting-started-questions-01.md did have some commentary on versions

3. Which formats are in?

   **Recommendation:** JSON, YAML, TOML, CSV and TSV; zip and tar archives;
   PDF first page; video frame and audio details. Fonts, notebooks, SQLite,
   Parquet and office files stay candidates in `TODO.md`. If wrong: name
   the formats to add or drop.

   > Decision: accept recommendation.

## Data files

Checked: `tui/highlight.rs` (`syntect` with `two-face`); the Data files
backlog entry (paging and no whole-file loads for large data).

4. Is a data file formatted in Preview, or highlighted in Source only?

   **Recommendation:** both: Source shows the file as written, Preview
   formats and folds it. Minified JSON from an API is unreadable in Source.
   If wrong: Preview is unavailable for data files and Source stays the only
   view.

   > Decision: accept recommendation. as a note, we don't need to support `source` for binary files at this time unless a binary editor is cheap and easy.  If not cheap and easy, we can add a todo for binary source editor.  In practice I almost have never edited binary files.

5. How large a CSV does the table read?

   **Recommendation:** the first 1000 rows, with the total counted; paging
   through the rest waits for the Data files spec. If wrong: the table pages
   through the whole file, which needs the daemon to read ranges.

   > Decision: accept recommendation. be clear in the UI it was truncated

## Archives and media

Checked: `docs/scryned-protocol.md` (`file.read` limits; a whole-file read is
the only way to see an archive today).

6. Who reads an archive's listing?

   **Recommendation:** the daemon, so a remote 2 GiB archive is listed
   without crossing the network. Formats are those the `zip` and `tar`
   crates read, with gzip, xz and zstd. If wrong: the client downloads up to
   the read cap and lists what fits.

   > Decision: accept recommendation.

7. What does the daemon do when `pdftoppm` or `ffmpeg` is missing?

   **Recommendation:** return `unsupported` naming the tool; the fallback
   says which tool to install on that host. The daemon never installs
   anything. If wrong: bundle a PDF renderer in the daemon (a large
   dependency with its own license review).

   > Decision: accept recommendation.

8. How big is the daemon's preview cache?

   **Recommendation:** 256 MiB per workspace, least recently used first,
   keyed by file revision and view size. If wrong: no cache, and every
   reopen reruns `ffmpeg`.

   > Decision: accept recommendation.
