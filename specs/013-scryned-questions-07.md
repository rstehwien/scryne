# 013-scryned questions 07

From the [questions 06](013-scryned-questions-06.md) fold and your target
environments: `scry` on Ubuntu and macOS, perhaps Windows; `scryned` on Ubuntu,
macOS and Podman on the Mac; the Windows machine available for testing only.
Answer each with `> Decision:` under it, then run `fold-questions` for this
file. `> Decision: accept recommendation` takes the recommendation as written.

## Platforms

Checked: spec R1.4 and R5.1 (all three operating systems have equal standing
and every in-scope row passes on each), `docs/daemon-architecture.md:310-317`,
`git remote -v` (GitHub). Your hardware: an x86-64 machine dual-booting Ubuntu
and Windows, an M4 Mac mini and a MacBook Air. Podman on the Mac runs arm64
Linux, so `scryned` in that container is the Linux arm64 evidence.

1. What does 013 require of native Windows?

   **Recommendation:** Windows keeps its daemon adapters (ConPTY, job objects,
   DACL storage) and the compile check, so the design stays portable. 013
   requires on Windows the native smoke test and `scry` as a client of the
   Ubuntu and Mac daemons over SSH and private WSS. Native Windows daemon rows
   run when you can; a row not run is recorded as an evidence gap and does not
   block closing 013. This replaces "equal standing" in R1.4 and R5.1 for
   acceptance, not for design. If wrong: Windows daemon defects surface when
   Windows becomes a real target, with the adapters already there to fix them.
   
   > Decision: accept recommendation with some notes though.  I can run scryned and scry on windows.  I don't do development there but I can certainly run the tools, start a terminal, type in some commands, edit a file, etc.  I can even install what is needed to build these tools.  Installing claude or codex cli isn't out of the question.  I'd just need a reasonable test plan and install prerequisites for me to run.  Windows might not be my preferred development environment but I can't discount everyone who has it for one and I should do at least some basic testing.

2. Does 013 add GitHub Actions CI?

   **Recommendation:** yes, in the platform-adapters phase: one workflow runs
   the `AGENTS.md` verification on `ubuntu-latest`, `macos-latest` (arm64) and
   `windows-latest` on every push. It gives Windows test evidence without
   booting the games machine, and catches macOS breakage between your manual
   runs. Interactive rows such as attach and resize stay manual, and the local
   Windows compile check stays. If wrong: on a private repository, macOS and
   Windows minutes are billed at a multiple of Linux minutes; dropping the
   workflow is deleting one file.

  > Decision: accept recommendation