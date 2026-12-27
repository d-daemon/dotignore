//! Curated ignore patterns for AI tools, bundled as `ai:<tool>` sections.
//!
//! They live outside `index::Store`, which holds github/gitignore templates only,
//! so refreshing the snapshot cannot change or drop them.
//!
//! `ai:ai` is the shared baseline. The other sections hold only what is specific
//! to their tool and never ignore configuration that teams commit. The patterns
//! are documented in `docs/src/ai-ignore-files.md`; keep the two in step.

use crate::writer::{self, normalized_body};
use clap::ValueEnum;

/// Secrets, local AI state and editor noise that no tool should read.
const BASELINE: &str = "\
# Local secrets and keys
.env
.env.*
!.env.example
*.pem
*.key
*.p12
id_rsa*
# Local AI state and caches
.ai/
.aider*
.continue/
*.ai-cache
# Editor and OS noise
.DS_Store
Thumbs.db
*.swp
*~
";

/// Leaves `.claude/settings.json`, `commands/`, `agents/`, `skills/` and `hooks/`.
const CLAUDE_PATTERNS: &str = "\
.claude/settings.local.json
.claude/projects/
.claude/debug/
.claude/todos/
.claude/statsig/
.claude/shell-snapshots/
*.claude-cache
";

/// Leaves `.gemini/settings.json`, the settings of the project.
const GEMINI_PATTERNS: &str = "\
.gemini/settings.local.json
.gemini/projects/
.gemini/tmp/
.gemini/cache/
*.gemini-cache
";

/// Codeium local state.
const CODEIUM_PATTERNS: &str = "\
.codeium/
*.codeium-cache
";

/// Leaves `.github/copilot-instructions.md` and `.github/instructions/`.
const COPILOT_PATTERNS: &str = "\
.copilot/
.copilotignore.local
*.copilot-cache
";

/// `.cursor/*` rather than `.cursor/`: Git does not descend into an ignored
/// directory, which would make the exception for `rules/` ineffective.
const CURSOR_PATTERNS: &str = "\
# Ignore local .cursor/ state, but keep team-shared .cursor/rules/.
.cursor/*
!.cursor/rules/
*.cursor-cache
";

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
#[value(rename_all = "lower")]
pub enum AiTool {
    Ai,
    Claude,
    Gemini,
    Codeium,
    Copilot,
    Cursor,
}

pub const BUNDLED_TOOLS: &[AiTool] = &[
    AiTool::Ai,
    AiTool::Claude,
    AiTool::Gemini,
    AiTool::Codeium,
    AiTool::Copilot,
    AiTool::Cursor,
];

pub const DEFAULT_TOOLS: &[&str] = &["ai", "claude", "gemini", "codeium", "copilot", "cursor"];

impl AiTool {
    /// Canonical lowercase tool name.
    pub fn name(self) -> &'static str {
        match self {
            AiTool::Ai => "ai",
            AiTool::Claude => "claude",
            AiTool::Gemini => "gemini",
            AiTool::Codeium => "codeium",
            AiTool::Copilot => "copilot",
            AiTool::Cursor => "cursor",
        }
    }

    /// Canonical section ID (`ai:<tool>`).
    pub fn id(self) -> &'static str {
        match self {
            AiTool::Ai => "ai:ai",
            AiTool::Claude => "ai:claude",
            AiTool::Gemini => "ai:gemini",
            AiTool::Codeium => "ai:codeium",
            AiTool::Copilot => "ai:copilot",
            AiTool::Cursor => "ai:cursor",
        }
    }

    /// Ignore filename for this tool.
    pub fn filename(self) -> &'static str {
        match self {
            AiTool::Ai => ".aiignore",
            AiTool::Claude => ".claudeignore",
            AiTool::Gemini => ".geminiignore",
            AiTool::Codeium => ".codeiumignore",
            AiTool::Copilot => ".copilotignore",
            AiTool::Cursor => ".cursorignore",
        }
    }
}

/// Case-insensitive tool parser for `--tool` and `ai.tools`.
/// Accepts both bare (`claude`) and prefixed (`ai:claude`) forms.
pub fn parse_tool(s: &str) -> Option<AiTool> {
    let lower = s.trim().to_ascii_lowercase();
    let name = lower.strip_prefix("ai:").unwrap_or(&lower);
    AiTool::from_str(name, true).ok()
}

/// Canonical lowercase `ai:<tool>` body, normalized to match installed bodies.
/// Returns `None` for unknown or non-`ai:` ids.
pub fn body_for_id(id: &str) -> Option<String> {
    let lower = id.trim().to_ascii_lowercase();
    let name = lower.strip_prefix("ai:")?;
    let tool = AiTool::from_str(name, true).ok()?;
    Some(normalized_body(patterns(tool)))
}

/// Resolve an `ai:<tool>` query to its canonical managed section.
/// Case-insensitive; canonicalizes the id to lowercase. Requires the `ai:` prefix
/// so bare names never bypass `index::Store` / aliases.
pub fn resolve(query: &str) -> Option<writer::Section> {
    let lower = query.trim().to_ascii_lowercase();
    let name = lower.strip_prefix("ai:")?;
    let tool = AiTool::from_str(name, true).ok()?;
    Some(render_section(tool))
}

/// Sorted canonical IDs for `list --ai`:
/// ["ai:ai", "ai:claude", "ai:codeium", "ai:copilot", "ai:cursor", "ai:gemini"].
pub fn ids() -> Vec<String> {
    let mut out: Vec<String> = BUNDLED_TOOLS.iter().map(|t| t.id().to_string()).collect();
    out.sort();
    out
}

/// Render a tool's canonical section (LF body, trailing `\n`).
pub fn render_section(tool: AiTool) -> writer::Section {
    writer::Section {
        id: tool.id().to_string(),
        body: patterns(tool).to_string(),
    }
}

/// Interactive menu entries for `init ai`, in `BUNDLED_TOOLS` order.
pub fn files() -> Vec<(&'static AiTool, &'static str)> {
    BUNDLED_TOOLS.iter().map(|t| (t, t.filename())).collect()
}

fn patterns(tool: AiTool) -> &'static str {
    match tool {
        AiTool::Ai => BASELINE,
        AiTool::Claude => CLAUDE_PATTERNS,
        AiTool::Gemini => GEMINI_PATTERNS,
        AiTool::Codeium => CODEIUM_PATTERNS,
        AiTool::Copilot => COPILOT_PATTERNS,
        AiTool::Cursor => CURSOR_PATTERNS,
    }
}
