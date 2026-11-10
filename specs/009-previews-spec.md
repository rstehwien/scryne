# Spec 009-previews: web and media previews

## Goal

Scryne opens local HTML mockups, web pages, video and audio alongside project
work, with predictable focus, recoverable failures and external-app fallback.
Linux uses X11, including XWayland within a Wayland desktop session. Project
creation and single-folder agent launches require fewer repeated choices;
terminal output supports draggable scrollbars and clearing for focused inspection.

## Requirements

### R1 Platforms and engines

1. Linux application startup explicitly selects X11. A missing X11 display
   produces an actionable startup error. macOS retains its native startup path.
2. Web previews and local media use `gpui-webview` with the platform engine:
   WebKitGTK on Linux, WKWebView on macOS. Media plays in the engine's HTML
   video and audio elements. Dependencies share GPUI Kit's GPUI types and
   backend features.
3. Build and installation documentation identifies the required WebKitGTK,
   GStreamer plugin and codec packages on Ubuntu; macOS needs no extra packages.
   Playback availability is reported from actual decoding results, not inferred
   from an extension alone. macOS does not play `.mkv`, `.flv` or `.ogv`.
4. Browser and media resources are created only when used and released when
   closed. Rendering or decoding work does not block terminal input or editing.

### R2 Routing and document identity

1. Local paths retain one document identity across editor, preview and diff.
   Opening an already-visible file focuses its existing surface. Explicit
   HTML Source and Preview actions navigate between associated surfaces
   without duplicating the editable buffer.
2. The normal Projects file-open action selects the following surface.
   Changed-only navigation retains its existing text-diff behavior.

| Input | Surface | Additional actions |
| --- | --- | --- |
| `.html`, `.htm` | Web preview | Source, applicable text diff, Reload, Open externally |
| HTTP/HTTPS URL | Web preview | Address, Back, Forward, Reload, Open externally |
| `.mp4`, `.m4v`, `.mov`, `.webm`, `.mkv`, `.flv`, `.ogv` | Video in the browser panel | Playback controls, Open externally |
| `.wav`, `.mp3`, `.m4a`, `.aac`, `.ogg`, `.oga`, `.opus`, `.flac` | Audio in the browser panel | Playback controls, Open externally |
| Existing text, Markdown and images | Their existing surfaces | Existing applicable modes |
| Unsupported binary file | Informative unsupported-file surface | Open externally, Copy path |

3. Binary assets do not enter the UTF-8 editor or offer a meaningless text
   diff. Missing files and decode/load failures show the path or URL, a useful
   error and a retry or external-open action.
4. Browser ownership, including media, retains its originating project and
   file or URL independently of its native view. Restored media is paused.

### R3 Web previews

1. One reusable Browser Preview panel occupies the right utility dock; source
   opens in the center. The browser is not draggable into ordinary tab groups.
   Opening another page replaces its content. Its path or URL and loading/error
   state remain visible.
2. The browser opens selected HTML files and explicitly entered HTTP/HTTPS
   URLs, including running local development servers. It does not start a
   development server or execute a build command.
3. Local previews support JavaScript, WebGL and document-relative scripts,
   styles, images and linked HTML. HTTP/HTTPS assets, including CDN scripts
   and fonts, follow browser origin rules and the document's content policy.
   Offline or blocked resources do not crash the application.
4. Local asset resolution uses the containing project folder as its access
   root, or the file's parent when outside a project folder. Canonical paths,
   including symlink targets, remain within that root. An inaccessible linked
   asset reports the limitation rather than expanding access silently.
5. Local previews and external pages receive no privileged shell, filesystem
   or application-command bridge. New-window requests open externally;
   non-web application links require an explicit external-open action.
6. HTML preview displays saved disk contents, including linked assets. A dirty
   source buffer displays “Previewing saved file” in its associated preview.
   Rendering never saves buffers implicitly or overlays unsaved scripts/styles
   on saved assets.
7. Native webview bounds and visibility follow the browser panel. The native
   view hides while application menus, dialogs or the picker could overlap it,
   and returns when unobstructed. Hidden or closed views receive no input and
   cover no other UI.
8. Keyboard focus transfers between browser, source and terminals. Browser
   typing is not sent to a terminal. Workspace navigation remains reachable
   through its established alternate shortcuts or visible controls.
9. Local Markdown preview retains relative image and Markdown-link handling.
   Opening linked HTML uses the common file router. Mermaid rendering is not
   added or replaced by this cycle.
10. Media follows the browser panel's visibility, placement and input
    constraints; native child webviews never enter ordinary editor tab groups.
11. Explicit Reload refreshes HTML and its linked assets without a stale cache.
    Saving the main HTML source in Scryne refreshes its open preview. External
    changes appear on Reload; neither whole-tree watching nor automatic external
    reload resets the page's interactive state.
12. In focus mode, switching away from the browser's owning project hides it
    without navigation or reload. Returning reveals the same page. Source and
    Preview actions focus their associated center and right-dock surfaces.

### R4 Media and external applications

1. Media opens paused with the engine's standard controls: play/pause, seek,
   elapsed/duration, volume and mute. Video preserves aspect ratio; audio shows
   controls without a video frame. Closing the browser panel or replacing its
   content stops playback and releases the file.
2. Playback uses bounded buffering rather than loading the entire asset into
   memory. File replacement, deletion and unavailable codecs produce a usable
   error/reload path. Reload and restoration never start playback automatically.
3. Open in default app is available on file-row context menus and file/viewer
   surfaces, including unsupported `.blend` files. Paths are passed as arguments,
   never interpolated into shell commands. Launch failures are reported.
4. External opening uses saved disk contents and indicates when the source
   buffer has unsaved edits. Opening externally never discards or saves them.
5. Hiding the browser panel, including under an overlay or for a project switch
   in focus mode, pauses its media. Revealing it leaves it paused at the same
   position. Opening, restoring and reloading media remain paused.

### R5 Small workflow improvements

1. Successfully creating a project makes it current before its initial session
   is displayed. Focus mode therefore shows the new project's tabs. Cancelling
   creation leaves the current project unchanged.
2. Choosing an agent profile for a project containing exactly one existing
   folder item and no other items launches in that folder without a directory
   prompt. Other project shapes retain directory selection and existing target
   precedence. An explicit Choose directory action remains available.
3. Terminal and agent scrollbar thumbs support pointer dragging through retained
   output without selecting text or forwarding mouse input to the running
   application. Incoming output does not force a scrolled-up view to the bottom;
   returning to the bottom resumes following output. Wheel scrolling remains usable.
4. Each terminal's hamburger menu includes **Clear Terminal**. It clears that
   session's visible screen except the cursor's line, which moves to the top,
   and its retained scrollback and selection, returning to the live bottom. The process and connection remain running; no command or control
   input is sent. Subsequent output appears normally, including application redraws.

## Acceptance

- An HTML mockup with inline code and a fixture with relative CSS, JavaScript,
  images and linked HTML both render; reload reflects changed linked assets.
- Unsaved HTML shows the saved-file notice. Saving its source refreshes the
  preview; external edits wait for Reload. Source/Preview actions use the center
  and reusable right panel without duplicate buffers.
- A three.js fixture renders and accepts interaction; unavailable CDN content
  leaves browser controls usable. A local dev-server URL opens without a build.
- Required decoding fixtures play and seek: MP4/H.264/AAC and WAV/PCM on both
  platforms, MKV/VP9/Opus on Ubuntu; on macOS an MKV shows the decode failure.
  Unsupported encoding, missing paths and external-open failure are exercised
  explicitly.
- Native-window checks cover resize, scaling, menus, dialogs, picker, focus,
  hide/show, close/reopen and project switching on Ubuntu XWayland and macOS.
  Platform evidence remains separate from automated/headless results.
- Closing every viewer releases its resources while existing sessions continue;
  hiding media pauses it and revealing retains the paused position. Switching
  projects hides the browser without reloading it. Relaunch restores media
  paused. Text editing, Markdown, images and Git review retain their behavior.
- A new project becomes current in focus mode; a single-folder agent launch
  skips directory selection; multi-folder, file-only and missing-folder projects
  still ask. Explicit directory selection works in the single-folder case.
- Terminal and agent scrollbar dragging reaches older output and the live bottom
  during streaming. Clear Terminal removes earlier output from view and scrollback;
  a subsequent event appears in the same running session, with other sessions unchanged.

## Scope boundary

Daemon extraction, remote files, browser automation, PDF/data viewers, a browser
profile manager, media editing and a general dock redesign are outside this
cycle. XWayland support does not constitute a fix for intermittent graphics
artifacts; normal typing and streaming observations are recorded separately.
