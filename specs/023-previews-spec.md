# Spec 023-previews: data files, archives, PDF and media in Preview

## Goal

Preview in `scry tui` shows more than Markdown, images and diagrams: JSON,
YAML and TOML formatted, CSV and TSV as tables, archives as listings, a PDF's
first page, and a video's frame and details, each on any workspace.
`scryned` and `scry` speak protocol 0.4, which adds the daemon's archive
listings and PDF and media previews. A file Preview cannot show says why in
one line and offers Source, for a text file, or Open in default app.

## Values

| Preview | Draw | Roles |
| --- | --- | --- |
| JSON, YAML, TOML | Formatted, highlighted text; folding markers `▸`/`▾` per object and array | syntax theme, `gutter` |
| CSV, TSV | Table: header row on `surface.strip`, one-cell column gaps, columns cut with `…` | `title`, `text`, `divider` |
| CSV, TSV cut short | Last row spanning every column: `Showing 1,000 of 48,213 rows · Source shows all` | `text.muted` |
| Archive | Tree of entries with size and date columns | tree rows as in the navigator |
| PDF, video | Image area, then a details block: pages or duration, size, codec | `text.muted` |
| Fallback | One line: icon, reason, then `[ Source ]` (text files only) `[ Open in default app ]` | `text.muted`, `button` |

## Protocol 0.4

1. The daemon's archive listing and its PDF, video and audio previews are
   protocol 0.4 methods, documented in `docs/scryned-protocol.md`.
2. The Node conformance clients and the WebAssembly host speak 0.4.

## Data files

1. JSON, YAML and TOML files show formatted with the file's own key order;
   objects and arrays fold with a click or Enter on their marker. A file
   that does not parse shows its first error's line and column, then its
   source.
2. CSV and TSV show as a table: the first row as the header and the first
   1000 rows after it. Columns are as wide as their widest shown cell, up
   to a third of the view.
3. A table with more rows than it shows ends with a notice row spanning
   every column that names the rows shown and the file's total, as in
   Values; scrolling to the table's end always reaches it.
4. Formatted views are read-only; Source shows and edits the file as
   written.
5. Above 16 MiB a data file is not formatted; the fallback says so.

## Binary files

1. A file is binary when a NUL byte appears in its first 8000 bytes.
2. Source is unavailable for a binary file: the presentation switch shows
   Source unavailable, with the reason `binary file` in the status line on
   hover, and the file shows in Preview, which draws its preview or the
   fallback. Diff of a binary file says there is no text to compare.

## Archives

1. `.zip`, `.tar`, `.tar.gz`, `.tgz`, `.tar.xz` and `.tar.zst` show their
   entries as a tree, folders first, with sizes and dates; the daemon reads
   the listing, so a remote archive is never downloaded whole.
2. Entries cannot be opened or extracted from Preview.

## PDF and media

1. A PDF shows its first page as an image with its page count. A video shows
   a frame from about a tenth of its length, with duration, resolution and
   codec. Audio shows duration, codec and tags.
2. The daemon makes these on request with the tools on its host
   (`pdftoppm`, `ffmpeg` and `ffprobe`) and returns `unsupported` naming the
   missing tool when one is absent. It never installs anything.
3. The daemon caches what it makes under its state directory, keyed by file
   revision and view size, up to 256 MiB per workspace, evicting the least
   recently used first.
4. Playing media is not part of Scry; Open in default app plays it.

## Fallbacks

1. Every file Preview cannot show gives one reason: too large, binary of an
   unknown type, a tool missing on the workspace's host (naming the tool to
   install there), the terminal draws no images (with the half-block text
   shown instead), or a read error.
2. The reason fits one line at any width, cut with `…`, and the full reason
   shows in the status line on hover.

## Acceptance

1. Model tests format JSON, YAML and TOML fixtures, fold and unfold, show a
   parse error's position, and lay out a CSV table with a long column. A
   1001-row CSV ends with the notice row naming 1,000 of 1,001 rows and
   scrolling reaches it; a 1000-row CSV has none.
2. Model tests open a binary file: Source is unavailable with its reason,
   the file shows in Preview, and an unknown binary type shows the fallback
   with Open in default app and no Source.
3. Daemon tests list each archive format, make a PDF page and a video frame
   with fixture files where the tools are installed, cache by revision and
   view size, evict past the budget, and return `unsupported` with the
   tool's name through a seam that hides it. CI installs `poppler-utils`
   and `ffmpeg` on its Linux runner and sets `SCRYNE_TEST_REQUIRE` for them
   there.
4. The Node conformance clients and the WebAssembly host pass against 0.4.
5. End-to-end tests open each fixture type in Preview on a temporary daemon,
   including a remote archive listed without being read whole.
6. The sandbox fixtures gain one file of each type, and review captures show
   each preview, a cut-short CSV table and a fallback.
