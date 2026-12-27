# Configuration

The config file is optional. It is `~/.config/dotignore/config.toml`, or under `$XDG_CONFIG_HOME` if set.
On Windows it is `%USERPROFILE%\.config\dotignore\config.toml`.

```toml
offline = false     # true: never use the network; must be above the tables

[update]
auto = true         # false: update only with `ign update`
max_age_days = 7    # days between automatic refreshes, at least 1
check_self = true   # false: never look for a newer ign
self_auto = true    # false: `ign update` leaves ign itself alone

[ai]                # files ticked in the list of `ign init ai`
tools = ["ai", "claude", "gemini", "codeium", "copilot", "cursor"]

[aliases]
tf = "Terraform"                               # new alias
nb = "Nikola"                                  # changes a built-in alias

[bundles]
desktop = ["windows", "macos", "linux", "vscode", "intellij"]
ai = ["ai:ai", "ai:claude", "ai:cursor", "ai:gemini", "ai:codeium", "ai:copilot"]
```

## Editing it

Edit the file by hand, or with `ign config`, which keeps your comments.

```sh
ign config init                       # write a starter file (--force replaces it)
ign config show                       # print the file
ign config path                       # print its location
ign config set offline true
ign config set update.auto false
ign config set update.max_age_days 14
ign config set update.check_self false
ign config set update.self_auto false
ign config set ai.tools ai claude cursor
ign config set aliases.tf Terraform
ign config set bundles.desktop windows macos linux vscode intellij
ign config set bundles.ai ai:ai ai:claude ai:cursor ai:gemini ai:codeium ai:copilot
ign config unset aliases.tf
```

`set` replaces the whole value, so list every member when changing a bundle. It refuses templates,
aliases and `ai:` or `tool:` IDs that don't exist. `ai.tools` needs at least one tool; case and repeats don't matter.

The update settings are explained in [Updates and offline use](updates.md), and `ai.tools` in
[AI ignore files](ai-ignore-files.md).

## Keeping it elsewhere

```sh
ign config set-path ~/dotfiles/ign.toml
ign config reset-path                 # back to the default location
```

`set-path` creates the file if needed and records its location in `config-path`, next to the default config
file. It does not copy your current settings. If the custom file goes missing, `ign` stops with an error
instead of running without your settings.

## Errors

Invalid TOML or an unknown key stops `add`, `remove`, `list`, `search`, `diff`, `status` and `update` with an
error, as well as `init ai` when it asks which files to create. `doctor` reports it and carries on. A broken
config is never ignored, since it may have said `offline = true`. `completions`, `init completions` and `man`
don't read it.
