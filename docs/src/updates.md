# Updates and offline use

`ign` has a copy of the templates built in. Newer ones are downloaded from
[github/gitignore](https://github.com/github/gitignore) and cached. `ign` uses whichever of the two is newer.

## Automatic refresh

When the templates are more than 7 days old, `ign add`, `diff`, `search` and `list --all` first check for new
ones. If that fails, `ign` prints a warning and carries on with the local copy. A failed check still counts, so the next
automatic try is one interval later. `ign update` tries at once.

## `ign update`

`ign update` downloads the latest templates, then updates `ign` itself. Pass `--templates-only` or `--self-only`
for one of the two. If the templates were updated but `ign` could not be, the new templates stay and the exit
status is 1.

## Controlling it

| Setting | Automatic refresh | `ign update` | Release check in `ign status` |
|---|---|---|---|
| default | yes | templates and `ign` | yes |
| `update.auto = false` | no | templates and `ign` | yes |
| `update.self_auto = false` | yes | templates; `ign` only with `--self-only` | yes |
| `update.check_self = false` | yes | templates; `--self-only` is refused | no |
| `offline = true` | no | refused | no |

```sh
ign config set update.max_age_days 14
ign config set update.auto false
ign config set update.self_auto false
ign config set update.check_self false
ign config set offline true
```

For a single run, use `ign --offline add python`, or put the flag after the command: `ign add --offline python`.

`IGN_NO_AUTO_UPDATE=1` turns off the automatic refresh of templates only. `IGN_NO_SELF_UPDATE=1` turns off release
checks and self-updates only, like `update.check_self = false`.

With `offline = true`, templates change only when you upgrade `ign`, apart from any already cached. It is a
personal preference, not an enforced policy.

## `ign status`

`ign status` shows what is in use. It never downloads templates.

| Line | Shows |
|---|---|
| Version | the version of `ign` |
| Templates | how many are in use, the github/gitignore commit they are from, when a newer one was last looked for, and whether a refresh is due |
| Updates | what the settings on this page allow |
| Config | the config file |
| Cache | where downloads are kept |
| File | the ignore file, its sections, and how many differ from the current templates |
| Release | whether there is a newer version of `ign` |

The release line comes from GitHub and is left out when a setting above forbids the check. The answer is reused
for 24 hours. If GitHub can't be reached, `ign` prints a warning and still succeeds.

## How `ign` updates itself

1. It asks GitHub for the latest release and stops unless that is newer.
2. It downloads the archive for your system and `SHA256SUMS`, over HTTPS and from this repository's releases only.
3. It compares the archive with its checksum, and with the digest GitHub reports.
4. It takes only `ign` out of the archive and runs `ign --version` with the new binary.
5. Only then does it replace the old binary. A symbolic link to it keeps working on macOS and Linux.

If any step fails, the old binary stays.

`SHA256SUMS` proves integrity, not authenticity: it shows that the download is intact, not who built it. To check
that, download the archive yourself and run `gh attestation verify <archive> --repo d-daemon/dotignore`; see
[Installation](installation.md#check-a-download).

### When it leaves the binary alone

`ign` does not replace itself, and says what to do instead, when it was installed by Homebrew, Cargo, mise,
Scoop, WinGet, a Python installer, or a Linux package, or is in a system directory or one you can't write to.
Upgrade it with the package manager, or reinstall with `install.sh --bin-dir <dir>`. Templates are still updated, and `ign status` names the right command when there is a
new version.

### Rate limits

GitHub limits how often an address may ask without signing in. `ign` asks only whether anything changed since last
time, and when refused tells you how long to wait. It does not retry by itself.

## The cache

Downloads are kept in `$XDG_CACHE_HOME/dotignore`, else `%LOCALAPPDATA%\dotignore` on Windows,
else `~/.cache/dotignore`. It is safe to delete.
For releases of `ign` it holds the last version seen, never a download address or checksum.

## Where the built-in templates come from

The archive in the binary is made with `git archive` from a commit of `github/gitignore`; `ign --version`
shows which. Every change to it is compared with that commit by CI, and a scheduled job proposes a newer one
each quarter.
