# Shell setup

Homebrew installs completions for bash, zsh and fish. See
[Homebrew's shell completion guide](https://docs.brew.sh/Shell-Completion) if they don't load. For other
installs, let `ign` install them or use the steps for your shell below.

## `ign init completions`

```sh
ign init completions --install            # for the shell in $SHELL
ign init completions zsh --install        # for another one
ign init completions --install --dry-run  # show the changes as a diff
```

| Shell | File |
|---|---|
| bash | `$XDG_DATA_HOME/bash-completion/completions/ign.bash`, or under `$BASH_COMPLETION_USER_DIR` if set |
| zsh | `$XDG_DATA_HOME/zsh/site-functions/_ign` |
| fish | `$XDG_CONFIG_HOME/fish/completions/ign.fish` |
| Elvish | `$XDG_CONFIG_HOME/elvish/lib/ign.elv`, and a section with `use ign` in `elvish/rc.elv` |
| PowerShell | a section in `Microsoft.PowerShell_profile.ps1`, in `$XDG_CONFIG_HOME/powershell`; on Windows in `Documents/PowerShell`, or `Documents/WindowsPowerShell` if the first does not exist |

`XDG_DATA_HOME` defaults to `~/.local/share` and `XDG_CONFIG_HOME` to `~/.config`.

- bash needs the bash-completion package.
- zsh needs the directory in `fpath` before `compinit` runs: `fpath=(~/.local/share/zsh/site-functions $fpath)`.

Installing again changes nothing unless the script is different. If a file exists and would change, `ign` stops
with exit status 1; pass `--force` to go ahead. In `rc.elv` and the PowerShell profile only the section between the
`ign` markers is changed, and the file keeps its encoding.

Without `--install`, the script goes to standard output, the same as `ign completions <shell>`, so
`eval "$(ign init completions)"` works too.

## zsh

After `compinit` in `~/.zshrc`:

```sh
source <(ign completions zsh)
```

### Oh My Zsh

For completions, you can use the plugin in this repository: copy `shell/dotignore.plugin.zsh` to
`$ZSH_CUSTOM/plugins/dotignore/` and add `dotignore` to `plugins=(...)`.

## bash

```sh
source <(ign completions bash)
```

## fish

```sh
ign completions fish > ~/.config/fish/completions/ign.fish
```

## PowerShell

Add to `$PROFILE`:

```powershell
ign completions powershell | Out-String | Invoke-Expression
```

## Elvish

`ign completions elvish` prints a script to load from `rc.elv`.

## Man pages

Homebrew installs them, so `man ign` works. Otherwise:

```sh
ign man ./man
man ./man/ign.1
```
