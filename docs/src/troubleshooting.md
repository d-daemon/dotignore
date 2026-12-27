# Troubleshooting

## Running `ign doctor`

```sh
ign doctor
ign doctor --network          # also check that GitHub Releases can be reached
ign doctor --file .aiignore   # check another file, or -g for the global one
```

It checks the binary and whether it can be replaced, the config, the markers and sections of the ignore file, the
template cache, and shell completions. Each line starts with `✓` (fine), `!` (warning) or `✗` (error). Every
check runs even if one fails, and the exit status is 1 if there was an error. `--network` can't be combined with `--offline` or
`offline = true`, and is skipped while the config has an error.

## `'python' is not a command`

`ign` needs a command first. To add a template, use `ign add python`.

## `ign` does something else

Run `type ign` (or `Get-Command ign` in PowerShell). A shell function with that name is usually defined in
your shell startup file; remove it so the binary on your `PATH` runs instead.

## `.gitignore already exists`

There is no terminal to ask in, as in a script or CI job. Choose one of the two: `ign add python --append` or
`ign add python --force`, which discards the file.

## `section ... has no end marker`

A marker line was removed or edited. Restore the matching `# >>> ign:` or `# <<< ign:` line, or delete both
and run `ign add` again.

The same goes for `is opened twice`, `is opened inside`, `is closed by` and `has an end marker but no start`. One
broken marker stops every change to that file, even to other sections, so that `ign` never edits the wrong lines.

## The same template appears twice

The older section's markers were changed, so `ign` could not find it and added a new one. Delete the old copy.

## A file is still tracked by Git

Ignore rules don't apply to files Git already tracks. Untrack it, keeping it on disk:

```sh
git rm --cached <file>
```

`git check-ignore -v <file>` shows which rule ignores a file.

## `could not refresh templates`

`ign` used the local copy. Check your connection or set `HTTPS_PROXY`. To stop trying, see
[Updates and offline use](updates.md).

## `ign update` does not update `ign`

If it says `ign` was installed by a package manager, upgrade it there. If it is in a system directory, or one you
can't write to, reinstall it in a directory of your own with `install.sh --bin-dir ~/.local/bin`. `ign` never uses
`sudo`.

To stop looking for new versions, set `IGN_NO_SELF_UPDATE=1` or run `ign config set update.check_self false`.

## `config file ... does not exist`

A custom config file set with `ign config set-path` has moved. Run `ign config init` to recreate it there, or
`ign config reset-path`.
