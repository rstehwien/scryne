//! The catalog of agents and shells the daemon detects on the login `PATH`.
//! It ships with the daemon build; nothing downloads it. An entry's ID is
//! its command. Each agent's `resume*` and `restore` are the ones its CLI
//! documents for resuming a conversation, with the page cited; an agent
//! whose resume flags could not be confirmed there has none.
//!
//! `resume` is typed when the session recorded a conversation ID (the
//! launch command made one with `{agent_session}`), `resumeFallback` when it
//! did not (`resumeLatest` when there is no fallback); `resumePick` opens the CLI's own list of conversations and
//! `resumeLatest` continues the most recent one.

use scryne_protocol::rows::{ProfileKind, Restore};

/// One catalog entry.
#[derive(Clone, Copy, Debug)]
pub struct Entry {
    /// The profile ID and the command looked up.
    pub id: &'static str,
    /// A command that must be found too.
    pub also: Option<&'static str>,
    pub name: &'static str,
    pub kind: ProfileKind,
    /// The command typed into the login shell to start an agent.
    pub command: Option<&'static str>,
    pub resume: Option<&'static str>,
    pub resume_fallback: Option<&'static str>,
    pub resume_pick: Option<&'static str>,
    pub resume_latest: Option<&'static str>,
    pub restore: Restore,
}

/// An agent with no documented resume: typed by its command, asked about
/// when it ends.
const fn agent(id: &'static str, name: &'static str) -> Entry {
    Entry {
        id,
        also: None,
        name,
        kind: ProfileKind::Agent,
        command: Some(id),
        resume: None,
        resume_fallback: None,
        resume_pick: None,
        resume_latest: None,
        restore: Restore::Ask,
    }
}

/// A shell: its program is the one found.
const fn shell(id: &'static str, name: &'static str) -> Entry {
    Entry {
        id,
        also: None,
        name,
        kind: ProfileKind::Shell,
        command: None,
        resume: None,
        resume_fallback: None,
        resume_pick: None,
        resume_latest: None,
        restore: Restore::Ask,
    }
}

/// An agent that continues its latest conversation with `latest` and lists
/// them with `pick`; a restored session continues the latest.
const fn resumable(id: &'static str, name: &'static str, latest: &'static str, pick: Option<&'static str>) -> Entry {
    Entry {
        resume_fallback: Some(latest),
        resume_latest: Some(latest),
        resume_pick: pick,
        restore: Restore::Resume,
        ..agent(id, name)
    }
}

/// A [`resumable`] agent that starts each conversation with an ID it is
/// given (`launch`), and resumes that one (`resume`).
const fn identified(entry: Entry, launch: &'static str, resume: &'static str) -> Entry {
    Entry { command: Some(launch), resume: Some(resume), ..entry }
}

/// The agents, then the shells, in the order detection lists them. Each
/// agent's resume commands cite its own documentation, read 2026-12-11.
pub const ENTRIES: &[Entry] = &[
    // https://code.claude.com/docs/en/cli-reference: `--session-id` "Use a
    // specific session ID for the conversation (must be a valid UUID)";
    // `--resume` "Resume a specific session by ID or name, or show an
    // interactive picker"; `--continue` "Load the most recent conversation in
    // the current directory".
    identified(
        resumable("claude", "Claude Code", "claude --continue", Some("claude --resume")),
        "claude --session-id {agent_session}",
        "claude --resume {agent_session}",
    ),
    // https://learn.chatgpt.com/docs/developer-commands?surface=cli: `codex
    // resume` continues "an interactive session by ID or resume the most
    // recent chat"; `--last` "Skip the picker and resume the most recent chat
    // from the current working directory".
    resumable("codex", "Codex", "codex resume --last", Some("codex resume")),
    // https://antigravity.google/docs/cli/conversations.md: "`agy -c` / `agy
    // --continue` to resume threads based on your active workspace"; the
    // picker is `/resume` inside a session.
    resumable("agy", "Antigravity CLI", "agy --continue", None),
    // https://docs.github.com/en/copilot/reference/copilot-cli-reference/cli-command-reference:
    // `--continue` "Resume the most recent session for the current repository
    // and branch"; `--resume` chooses a session, or takes "a session ID, ID
    // prefix, or session name"; `--session-id` creates a session "only when
    // the value is a valid UUID".
    identified(
        resumable("copilot", "GitHub Copilot CLI", "copilot --continue", Some("copilot --resume")),
        "copilot --session-id {agent_session}",
        "copilot --resume={agent_session}",
    ),
    // https://cursor.com/install links both `agent` and `cursor-agent` to one
    // program. Its CLI pages now redirect elsewhere, so no resume flag could
    // be confirmed.
    Entry { also: Some("cursor-agent"), ..agent("agent", "Cursor CLI") },
    // https://ampcode.com/docs/threads documents only `amp threads continue
    // T-…` by a thread's ID, which a launch cannot choose.
    agent("amp", "Amp"),
    // https://docs.factory.com/reference/cli-reference.md: `droid --resume`
    // "Resume a session (defaults to last modified)".
    resumable("droid", "Factory Droid", "droid --resume", None),
    // https://github.com/deepseek-ai/deepseek-harness apps/cli/README.md
    // documents `--resume <session>` by ID only, which a launch cannot
    // choose.
    agent("dsh", "DeepSeek Harness"),
    // https://qwenlm.github.io/qwen-code-docs/1.x/en/users/cli-reference/:
    // `--continue` "Continue the most recent session"; `--resume` "Resume a
    // specific session (or choose interactively)".
    resumable("qwen", "Qwen Code", "qwen --continue", Some("qwen --resume")),
    // https://www.kimi.com/code/docs/en/kimi-code-cli/reference/kimi-command.html:
    // `--continue` "Continue the most recent session in the current working
    // directory"; `--session` "without an ID, enters an interactive
    // selector".
    resumable("kimi", "Kimi Code CLI", "kimi --continue", Some("kimi --session")),
    // https://kiro.dev/docs/cli/chat/session-management/: `chat --resume`
    // "selects the newest session"; `chat --resume-picker` "Shows a list of
    // sessions to choose from".
    resumable("kiro-cli", "AWS Kiro CLI", "kiro-cli chat --resume", Some("kiro-cli chat --resume-picker")),
    // https://kilo.ai/docs/code-with-ai/platforms/cli-reference: `--continue`
    // "continue the last session".
    resumable("kilo", "Kilo CLI", "kilo --continue", None),
    // https://docs.cline.bot/cline-cli/cli-reference.md documents `--id` to
    // resume by ID only, which a launch cannot choose.
    agent("cline", "Cline CLI"),
    // https://opencode.ai/v1/docs/cli.md: `--continue` "Continue the last
    // session".
    resumable("opencode", "OpenCode", "opencode --continue", None),
    // https://github.com/charmbracelet/crush internal/cmd/root.go:
    // `--continue` "Continue the most recent session".
    resumable("crush", "Crush", "crush --continue", None),
    // https://goose-docs.ai/docs/guides/goose-cli-commands: `session
    // --resume` "Resume a previous session".
    resumable("goose", "Goose", "goose session --resume", None),
    // https://hermesagent.com/docs/reference/cli-commands: `--continue`
    // resumes "the most recent session"; `sessions browse` is an
    // "Interactive session picker with search and resume".
    resumable("hermes", "Hermes Agent", "hermes --continue", Some("hermes sessions browse")),
    // https://github.com/earendil-works/pi packages/coding-agent/docs/cli.md:
    // `--session-id` "Opens the current directory's existing session with
    // the ID, or creates it otherwise"; `--session` "Opens a session by file
    // path or full/partial ID"; `--continue` "Continues the most recent
    // session for the current directory"; `--resume` "Opens the session
    // selector".
    identified(
        resumable("pi", "pi", "pi --continue", Some("pi --resume")),
        "pi --session-id {agent_session}",
        "pi --session {agent_session}",
    ),
    // https://aider.chat/docs/config/options.html: `--restore-chat-history`
    // "Restore the previous chat history messages".
    resumable("aider", "Aider", "aider --restore-chat-history", None),
    shell("bash", "Bash"),
    shell("zsh", "Zsh"),
    shell("fish", "Fish"),
    shell("nu", "Nushell"),
    shell("pwsh", "PowerShell"),
    shell("powershell", "Windows PowerShell"),
    shell("cmd", "Command Prompt"),
];

#[cfg(test)]
mod tests {
    use scryne_protocol::types::Id;

    use super::*;

    #[test]
    fn the_spec_s_nineteen_agents_and_seven_shells() {
        let agents: Vec<&str> =
            ENTRIES.iter().filter(|entry| entry.kind == ProfileKind::Agent).map(|entry| entry.id).collect();
        assert_eq!(
            agents,
            [
                "claude", "codex", "agy", "copilot", "agent", "amp", "droid", "dsh", "qwen", "kimi", "kiro-cli",
                "kilo", "cline", "opencode", "crush", "goose", "hermes", "pi", "aider"
            ]
        );
        let shells: Vec<&str> =
            ENTRIES.iter().filter(|entry| entry.kind == ProfileKind::Shell).map(|entry| entry.id).collect();
        assert_eq!(shells, ["bash", "zsh", "fish", "nu", "pwsh", "powershell", "cmd"]);
        let needs: Vec<(&str, &str)> = ENTRIES.iter().filter_map(|entry| Some((entry.id, entry.also?))).collect();
        assert_eq!(needs, [("agent", "cursor-agent")]);
    }

    /// Every ID is a profile ID, none is the login shell's, and an entry
    /// that restores by resuming has the command a restore types.
    #[test]
    fn every_entry_is_a_profile_a_restore_can_resume() {
        for entry in ENTRIES {
            assert!(Id::new(entry.id).is_ok() && entry.id != crate::detect::LOGIN_SHELL, "{}", entry.id);
            let names_a_conversation = entry.command.is_some_and(|command| command.contains("{agent_session}"));
            if entry.restore == Restore::Resume {
                let typed = if names_a_conversation { entry.resume } else { entry.resume_fallback };
                assert!(typed.is_some(), "{} restores by resuming but has nothing to type", entry.id);
            }
            if entry.resume.is_some() {
                assert!(names_a_conversation, "{}: resume needs a conversation ID from the launch", entry.id);
            }
            assert_eq!(entry.command.is_some(), entry.kind == ProfileKind::Agent, "{}", entry.id);
        }
    }
}
