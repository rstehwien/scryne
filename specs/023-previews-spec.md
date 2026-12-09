# Spec 023-previews: data files, archives, PDF and media in Preview

## Goal

Preview in `scry tui` shows more than Markdown, images and diagrams: JSON,
YAML and TOML formatted, CSV and TSV as tables, archives as listings, a PDF's
first page, and a video's frame and details, each on any workspace. A file
Preview cannot show says why in one line and offers Source or Open in
default app.

## Values

| Preview | Draw | Roles |
| --- | --- | --- |
| JSON, YAML, TOML | Formatted, highlighted text; folding markers `▸`/`▾` per object and array | syntax theme, `gutter` |
| CSV, TSV | Table: header row on `surface.strip`, one-cell column gaps, columns cut with `…` | `title`, `text`, `divider` |
| Archive | Tree of entries with size and date columns | tree rows as in the navigator |
| PDF, video | Image area, then a details block: pages or duration, size, codec | `text.muted` |
| Fallback | One line: icon, reason, then `[ Source ]` `[ Open in default app ]` | `text.muted`, `button` |

## Data files

1. JSON, YAML and TOML files show formatted with the file's own key order;
   objects and arrays fold with a click or Enter on their marker. A file
   that does not parse shows its first error's line and column, then its
   source.
2. CSV and TSV show as a table: the first row as the header, the first 1000
   rows, and a note with the total when there are more. Columns are as wide
   as their widest shown cell, up to a third of the view.
3. Formatted views are read-only; Source edits the file.
4. Above 16 MiB a data file is not formatted; the fallback says so.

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
   (`pdftoppm`, `ffmpeg` and `ffprobe`), caches them by revision under its
   state directory within a size budget, and returns `unsupported` naming
   the missing tool when one is absent.
3. Playing media is not part of Scry; Open in default app plays it.

## Fallbacks

1. Every file Preview cannot show gives one reason: too large, binary of an
   unknown type, a tool missing on the host (named), the terminal draws no
   images (with the half-block text shown instead), or a read error.
2. The reason fits one line at any width, cut with `…`, and the full reason
   shows in the status line on hover.

## Acceptance

1. Model tests format JSON, YAML and TOML fixtures, fold and unfold, show a
   parse error's position, lay out a CSV table with a long column and the
   1000-row note.
2. Daemon tests list each archive format, make a PDF page and a video frame
   with fixture files where the tools are installed, cache by revision, and
   return `unsupported` with the tool's name through a seam that hides it.
   CI installs `poppler-utils` and `ffmpeg` on its Linux runner and sets
   `SCRYNE_TEST_REQUIRE` for them there.
3. End-to-end tests open each fixture type in Preview on a temporary daemon,
   including a remote archive listed without being read whole.
4. The sandbox fixtures gain one file of each type, and review captures show
   each preview and a fallback.
