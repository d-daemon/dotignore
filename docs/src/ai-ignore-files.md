# AI ignore files

AI coding tools can read an ignore file of their own, such as `.claudeignore`. `ign` comes with patterns for these
files, under the IDs `ai:<tool>`. They are part of `ign`, not of github/gitignore, so `ign list --ai` lists them and
`ign list --all` does not. Whether and how a tool uses its file is up to the tool.

| ID | File | Patterns |
|---|---|---|
| `ai:ai` | `.aiignore` | the shared baseline: secrets, local AI state, editor and system files |
| `ai:claude` | `.claudeignore` | local settings, projects and caches of Claude Code |
| `ai:gemini` | `.geminiignore` | settings, projects and caches of Gemini CLI |
| `ai:codeium` | `.codeiumignore` | local state of Codeium |
| `ai:copilot` | `.copilotignore` | local state of Copilot |
| `ai:cursor` | `.cursorignore` | local state of Cursor |

## Creating the files

```sh
ign init ai                       # choose from a list
ign init ai --all                 # all six files
ign init ai --tool claude         # one file; repeat --tool for more
ign init ai --all --dry-run       # show the changes as diffs
```

The list shows the six files, with those in the setting `ai.tools` ticked as a reminder. Type the numbers you want,
separated by spaces or commas, or `all` or `none`. Just pressing Enter is an error. In a script there is no terminal
to ask in, so pass `--all` or `--tool`.

A tool reads only its own file, so every file gets the baseline `ai:ai` as well as the tool's own section. A new
file starts with a comment that says where it came from.

If a file exists and would change, `ign` asks what to do. `--append` adds or refreshes the sections without asking,
and `--force` replaces the whole file, comment included. Nothing is written until every file is settled.

## Using the IDs

The IDs work wherever a template name does, and ignore case.

```sh
ign add --file .claudeignore ai:ai ai:claude
ign add ai:claude ai:cursor                  # to ./.gitignore
ign diff --file .claudeignore
ign remove --file .claudeignore ai:claude
ign config set aliases.mycl ai:claude
ign add mycl --file .claudeignore
```

The starter config has a bundle with all six, for tools that share one file:

```sh
ign config init                              # once, if you have no config file yet
ign add --file .aiignore ai
```

Unlike `ign init ai`, `ign add` adds only what you name, so include `ai:ai` for the baseline.

## The patterns

Files that teams commit, such as shared settings and rules, are left out on purpose.

### `ai:ai`

```gitignore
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
```

### `ai:claude`

```gitignore
.claude/settings.local.json
.claude/projects/
.claude/debug/
.claude/todos/
.claude/statsig/
.claude/shell-snapshots/
*.claude-cache
```

Leaves out `.claude/settings.json`, `commands/`, `agents/`, `skills/` and `hooks/`.

### `ai:gemini`

```gitignore
.gemini/settings.local.json
.gemini/projects/
.gemini/tmp/
.gemini/cache/
*.gemini-cache
```

Leaves out `.gemini/settings.json`.

### `ai:codeium`

```gitignore
.codeium/
*.codeium-cache
```

### `ai:copilot`

```gitignore
.copilot/
.copilotignore.local
*.copilot-cache
```

Leaves out `.github/copilot-instructions.md` and `.github/instructions/`.

### `ai:cursor`

```gitignore
# Ignore local .cursor/ state, but keep team-shared .cursor/rules/.
.cursor/*
!.cursor/rules/
*.cursor-cache
```

`.cursor/*` rather than `.cursor/`, because Git does not look inside an ignored directory and would miss the
exception for `rules/`.
