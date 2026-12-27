# Commands

`ign --help` and `ign help <command>` print the same information for your installed version.

| Command | Does |
|---|---|
| `ign add <template>...` | add templates, `ai:<tool>` or `tool:<name>` IDs to an ignore file |
| `ign remove <id>...` | delete installed sections |
| `ign list` | list the IDs of installed sections |
| `ign list --all` | list the available templates |
| `ign list --ai` | list the bundled `ai:<tool>` IDs |
| `ign list --tools` | list the bundled `tool:<name>` IDs |
| `ign search <text>` | find templates whose name contains the text |
| `ign diff [template]...` | compare installed sections with the current templates |
| `ign status` | show the version, config, cache, target file and latest release |
| `ign update` | download the latest templates and update `ign` itself |
| `ign doctor` | look for problems with the installation |
| `ign init completions [shell]` | print or install a completion script |
| `ign init ai` | create ignore files for AI tools |
| `ign init tool <tool>...` | create ignore files for [Docker, npm and other tools](tool-ignore-files.md) |
| `ign completions <shell>` | print a completion script |
| `ign config init [--force]` | write a starter config file |
| `ign config show` | print the config file |
| `ign config path` | print its location |
| `ign config set-path <file>` | keep the config in another file |
| `ign config reset-path` | go back to the default location |
| `ign config aliases` | list built-in aliases and yours |
| `ign config set <key> <value>...` | change a setting |
| `ign config unset <key>` | remove a setting |
| `ign man <dir>` | write man pages (not shown in `--help`) |

## Options

`--offline` works with every command, before or after its name, and never uses the network.

### Choosing the file

`add`, `remove`, `list`, `diff`, `status` and `doctor` work on `./.gitignore` unless you pass one of these:

| Option | Does |
|---|---|
| `--file <path>` | use this file |
| `-g`, `--global` | use Git's global excludes file |

### `ign add`

| Option | Does |
|---|---|
| `-p`, `--print` | write to standard output only |
| `--append` | update an existing file without asking |
| `--force` | overwrite the file, discarding its contents |
| `--dry-run` | show the change without writing it |

### `ign remove`

| Option | Does |
|---|---|
| `--dry-run` | show the change without writing it |

### `ign list`

| Option | Does |
|---|---|
| `--all` | list the available templates |
| `--ai` | list `ai:<tool>` IDs; not with `--all` |
| `--tools` | list `tool:<name>` IDs; not with `--all` or `--ai` |

### `ign update`

| Option | Does |
|---|---|
| `--templates-only` | leave `ign` itself alone |
| `--self-only` | leave the templates alone |

### `ign doctor`

| Option | Does |
|---|---|
| `--network` | also check that GitHub Releases can be reached |

### `ign init completions`

| Option | Does |
|---|---|
| `--install` | write the script where the shell looks for it |
| `--dry-run` | with `--install`, show the change without writing it |
| `--force` | with `--install`, change files that already exist |

### `ign init ai`

| Option | Does |
|---|---|
| `--all` | create the files of every tool |
| `--tool <tool>` | create the file of one tool, such as `claude` or `ai:claude`; repeatable, not with `--all` |
| `--append` | update existing files without asking |
| `--force` | overwrite existing files, discarding their contents; not with `--append` |
| `--dry-run` | show the changes without writing them |

### `ign init tool`

| Option | Does |
|---|---|
| `--append` | update existing files without asking |
| `--force` | overwrite existing files, discarding their contents; not with `--append` |
| `--dry-run` | show the changes without writing them |

## Config keys

| Key | Value | Default |
|---|---|---|
| `offline` | `true` or `false` | `false` |
| `update.auto` | `true` or `false` | `true` |
| `update.max_age_days` | days, at least 1 | `7` |
| `update.check_self` | `true` or `false` | `true` |
| `update.self_auto` | `true` or `false` | `true` |
| `ai.tools` | one or more of `ai`, `claude`, `gemini`, `codeium`, `copilot`, `cursor` | all six |
| `aliases.<name>` | one template name, `ai:<tool>` or `tool:<name>` ID | |
| `bundles.<name>` | one or more template names, aliases, `ai:<tool>` or `tool:<name>` IDs | |

## Environment variables

| Variable | Effect |
|---|---|
| `IGN_NO_AUTO_UPDATE` | if not empty, no automatic refresh of templates |
| `IGN_NO_SELF_UPDATE` | if not empty, no release check or self-update |
| `XDG_CONFIG_HOME` | where the config is looked for |
| `XDG_CACHE_HOME` | where downloads are cached |
| `XDG_DATA_HOME` | where bash and zsh completions are installed |
| `HTTPS_PROXY` | proxy for downloads |
| `NO_COLOR` | if not empty, no colors |

## Output

Results go to standard output, and messages, warnings and errors to standard error. colors and columns are used only on
a terminal, so scripts get plain text with one name per line.

## Exit status

| Code | Meaning |
|---|---|
| 0 | success, including `ign diff` with differences |
| 1 | failure, such as a broken config or marker, a failed update, or an error found by `ign doctor` |
| 2 | usage error, such as `ign <template>`, or `ign init ai` without a selection in a script |
| 3 | template not found, or section not installed |
