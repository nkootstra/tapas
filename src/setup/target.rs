use std::ffi::OsStr;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Target {
    Claude,
    Codex,
    Copilot,
    Cursor,
    Droid,
    Gemini,
    OpenCode,
}

impl Target {
    pub(crate) const ALL: [Self; 7] = [
        Self::Claude,
        Self::Codex,
        Self::Copilot,
        Self::Cursor,
        Self::Droid,
        Self::Gemini,
        Self::OpenCode,
    ];

    pub fn parse(value: &OsStr) -> Option<Self> {
        Self::parse_bytes(value.as_encoded_bytes())
    }

    pub(crate) fn parse_bytes(value: &[u8]) -> Option<Self> {
        match value {
            b"claude" => Some(Self::Claude),
            b"codex" => Some(Self::Codex),
            b"copilot" => Some(Self::Copilot),
            b"cursor" => Some(Self::Cursor),
            b"droid" => Some(Self::Droid),
            b"gemini" => Some(Self::Gemini),
            b"opencode" => Some(Self::OpenCode),
            _ => None,
        }
    }

    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Copilot => "copilot",
            Self::Cursor => "cursor",
            Self::Droid => "droid",
            Self::Gemini => "gemini",
            Self::OpenCode => "opencode",
        }
    }

    pub(super) const fn config_name(self) -> &'static str {
        match self {
            Self::Claude | Self::Gemini => "settings.json",
            Self::Codex | Self::Cursor | Self::Droid => "hooks.json",
            Self::Copilot => "tapas.json",
            Self::OpenCode => "tapas.js",
        }
    }

    pub(super) const fn supports_force(self) -> bool {
        matches!(self, Self::OpenCode)
    }

    pub(super) const fn grants_rewrite_permission(self) -> bool {
        matches!(self, Self::Codex)
    }

    /// The event that runs the hook, as named in the agent's configuration and
    /// in the hook's output. Copilot can replace the output of a finished
    /// command, so its hook runs after the call and never changes the command.
    pub(super) const fn hook_event(self) -> &'static [u8] {
        match self {
            Self::Copilot => b"postToolUse",
            Self::Cursor => b"preToolUse",
            Self::Gemini => b"BeforeTool",
            _ => b"PreToolUse",
        }
    }

    /// The matcher for the agent's shell tool, and ten seconds in the unit the
    /// agent uses for hook timeouts.
    pub(super) const fn hook_matcher_and_timeout(self) -> (&'static [u8], &'static [u8]) {
        match self {
            Self::Copilot => (b"bash", b"10"),
            Self::Cursor => (b"^Shell$", b"10"),
            Self::Droid => (b"Execute", b"10"),
            Self::Gemini => (b"^run_shell_command$", b"10000"),
            _ => (b"Bash", b"10"),
        }
    }

    /// These agents match their permission rules against the rewritten command.
    /// A rule that denies `git push` or `curl` would not match it behind the
    /// launcher, so only commands that read local files are rewritten, and the
    /// launcher is `tapas-read`, which runs nothing else.
    pub(super) const fn rewrites_local_reads_only(self) -> bool {
        matches!(self, Self::Cursor | Self::Droid | Self::Gemini)
    }

    /// Droid's `hooks.json` has the events at the top level. The other agents
    /// keep them in a `hooks` object.
    pub(super) const fn events_at_root(self) -> bool {
        matches!(self, Self::Droid)
    }

    /// Project files, relative to the working directory, that can hold hooks.
    pub(super) const fn project_configs(self) -> &'static [&'static str] {
        match self {
            Self::Claude => &[".claude/settings.json", ".claude/settings.local.json"],
            Self::Cursor => &[".cursor/hooks.json"],
            Self::Droid => &[
                ".factory/hooks.json",
                ".factory/settings.json",
                ".factory/settings.local.json",
            ],
            Self::Gemini => &[".gemini/settings.json"],
            Self::Codex | Self::Copilot | Self::OpenCode => &[],
        }
    }

    /// Whether the agent requires `"version":1` in its hook file.
    pub(super) const fn needs_version(self) -> bool {
        matches!(self, Self::Copilot | Self::Cursor)
    }

    /// The variable that moves the agent's configuration directory.
    pub(super) const fn home_variable(self) -> Option<&'static str> {
        match self {
            Self::Claude => Some("CLAUDE_CONFIG_DIR"),
            Self::Cursor | Self::Droid => None,
            Self::Codex => Some("CODEX_HOME"),
            Self::Copilot => Some("COPILOT_HOME"),
            Self::Gemini => Some("GEMINI_CLI_HOME"),
            Self::OpenCode => Some("XDG_CONFIG_HOME"),
        }
    }

    /// `moved` is the value of [`Self::home_variable`].
    pub(super) fn install_path(self, home: &Path, moved: Option<&Path>) -> PathBuf {
        let directory = match self {
            Self::Claude => moved.map_or_else(|| home.join(".claude"), Path::to_path_buf),
            Self::Codex => moved.map_or_else(|| home.join(".codex"), Path::to_path_buf),
            Self::Copilot => moved
                .map_or_else(|| home.join(".copilot"), Path::to_path_buf)
                .join("hooks"),
            Self::Cursor => home.join(".cursor"),
            Self::Droid => home.join(".factory"),
            Self::Gemini => moved.unwrap_or(home).join(".gemini"),
            Self::OpenCode => moved
                .map_or_else(|| home.join(".config"), Path::to_path_buf)
                .join("opencode/plugins"),
        };
        directory.join(self.config_name())
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::Target;

    #[test]
    fn target_install_paths_preserve_harness_conventions() {
        let home = Path::new("/home/tester");
        for (target, moved, expected) in [
            (Target::Claude, None, "/home/tester/.claude/settings.json"),
            (
                Target::Claude,
                Some("/client/claude"),
                "/client/claude/settings.json",
            ),
            (Target::Codex, None, "/home/tester/.codex/hooks.json"),
            (
                Target::Codex,
                Some("/client/codex"),
                "/client/codex/hooks.json",
            ),
            (
                Target::Copilot,
                None,
                "/home/tester/.copilot/hooks/tapas.json",
            ),
            (
                Target::Copilot,
                Some("/client/copilot"),
                "/client/copilot/hooks/tapas.json",
            ),
            (Target::Cursor, None, "/home/tester/.cursor/hooks.json"),
            (Target::Droid, None, "/home/tester/.factory/hooks.json"),
            (Target::Gemini, None, "/home/tester/.gemini/settings.json"),
            (
                Target::Gemini,
                Some("/client"),
                "/client/.gemini/settings.json",
            ),
            (
                Target::OpenCode,
                None,
                "/home/tester/.config/opencode/plugins/tapas.js",
            ),
            (
                Target::OpenCode,
                Some("/client/config"),
                "/client/config/opencode/plugins/tapas.js",
            ),
        ] {
            assert_eq!(
                target.install_path(home, moved.map(Path::new)),
                Path::new(expected)
            );
        }
    }
}
