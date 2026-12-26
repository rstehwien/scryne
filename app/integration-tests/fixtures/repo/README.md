# Atlas

A fixture repository for the Scry TUI sandbox (`scripts/tui-sandbox.sh`).
Every file here exists to exercise a part of the prototype: images, Mermaid
diagrams, comments, checkboxes, highlighted Rust and Python source
(`src/routes.rs`, `tools/tasks.py`) and Git changes.

![A checkerboard](images/checker.png)

![The routing diagram, as SVG](images/routes.svg)

An external image, which is never fetched:

![Remote badge](https://example.com/badge.png)

## Flow

```mermaid
flowchart LR
    Navigator --> Documents
    Navigator --> Agents
    Agents -->|attention| Navigator
```

## Tasks

- [x] Start two sandbox daemons
- [ ] Open this file in Edit
- [ ] Toggle this checkbox from Edit

> **Question:** Should Changes list files by folder?
>
> > **Reply:** Flat for now; the prototype measures it.

## Code

```rust
fn main() {
    println!("hello from the fixture");
}
```
