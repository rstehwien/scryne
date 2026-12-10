# 020-editing questions 03

Answer with `> Decision:` under each question (`accept recommendation`, or your
own answer), then run `fold-questions` for this file.

Questions 1–6 of [questions 02](020-editing-questions-02.md) are folded. Your
answer to its question 1 is in the spec as Selection 7–9 and Clipboard 2, with
two places where a terminal view cannot behave exactly like an editor. Both are
written into the spec as below; these two questions ask you to confirm them.

## Keys in a terminal view

Checked: `tui/app/keys.rs` (`history_key`: on the live screen every key but
Ctrl+K goes to the program); [tui-design](../docs/tui-design.md#terminal-emulator-collisions)
(Ghostty, Konsole and others keep some Shift keys for themselves); the
Candidate entry in `TODO.md` on pasting images into agents.

Some words first. A terminal view has two states. The *live screen* is the
program running now (a shell, an agent, vim), and it receives your keys. The
*history view* is what you get when you scroll back (Shift+PageUp, the wheel,
or Scroll history): you are reading old output, and keys no longer go to the
program until you type or press Escape.

1. Where does selecting with the keyboard start in a terminal view?

   On the live screen, Shift+arrows belong to the program: vim, editors and
   some agent prompts use them. So the spec says: on the live screen,
   Shift+arrows go to the program unless you already have a selection (made
   with the mouse), which they then extend, as Windows Terminal and Ghostty
   do. To select with the keyboard alone, scroll back; a cursor appears on
   the bottom line, the arrows, Page keys and Ctrl+Home/End move it as in an
   editor, Shift extends the selection, and Ctrl+C copies it. No select mode
   is added.

   **Recommendation:** accept this. It is the editor behaviour everywhere
   except the live screen, where the program has to keep its keys. If wrong:
   Shift+arrows on the live screen always start a selection, and programs
   that use Shift+arrows never receive them inside Scry.

   > Decision: accept recommdndation

2. Should Ctrl+V in a terminal view paste, or go to the program?

   The spec sends Ctrl+V to the program. Agent CLIs such as Claude Code use
   Ctrl+V to paste an image, and shells use it to type the next key
   literally. Text still pastes with the terminal's own paste (Ctrl+Shift+V
   on Linux, Cmd+V on macOS), which works today. Ctrl+C follows your answer:
   with a selection it copies (and clears the selection); without one it
   interrupts the program, as in Windows Terminal and VS Code.

   **Recommendation:** keep Ctrl+V going to the program. If wrong: Ctrl+V
   pastes this machine's clipboard text into the program, as Windows
   Terminal does, agent CLIs lose Ctrl+V image paste inside Scry, and over
   SSH, where Scry has no clipboard of its own, Ctrl+V only shows a hint.

   > Decision: accept recommendation.  I've been trained that terminal windows need Ctrl+Shift+C/V to copy and paste.  On the mac the Apple+C/V still works fine in the terminal.  Wish it was common to use the WindowsKey+C/V for copy paste on windows and others using a windows keyboard.

## How to Answer

Every question needs an explicit decision, placed directly under the question
it answers: `> Decision: accept recommendation`, your own answer after
`> Decision:`, or `> Question:` to defer it.

## User gate

- answer this file, then run `fold-questions`
- example prompt: `Use the human-gated-spec-driven-ai-development skill to fold-questions from 020-editing-questions-03.md into 020-editing-spec.md`
