# Creating ignore files

```sh
ign add python macos              # create or update ./.gitignore
ign add python --append           # update an existing file without the prompt
ign add -p vim                    # print only
ign add --dry-run node            # show the change as a diff
ign add -g macos                  # Git's global excludes file
ign add --file .aiignore ai:ai    # any other file
```

## Finding templates

```sh
ign list --all                    # every template
ign list --ai                     # bundled patterns for AI tools
ign list --tools                  # bundled patterns for Docker, npm and others
ign search jet                    # names containing "jet"
```

Names ignore case, and the part before a `/` may be left out: `jupyternotebooks` finds `Python/JupyterNotebooks`. If
a name could mean several templates, `ign` picks one and tells you about the others.

For the `ai:<tool>` IDs, see [AI ignore files](ai-ignore-files.md), and for `.dockerignore`, `.npmignore` and others,
[Docker, npm and other tools](tool-ignore-files.md).

## Existing files

Each template is written between two marker lines:

```text
# >>> ign: macOS >>>
.DS_Store
# <<< ign: macOS <<<
```

Running `ign add` again replaces what is between them and leaves everything else as it was. Don't edit the
marker lines: `ign` uses them to find the section. Put your own rules outside them.

When the file exists and would change, `ign` asks what to do:

| Choice | Result |
|---|---|
| append | add or refresh the sections |
| override | replace the whole file |
| print | show the current file, change nothing |
| cancel | change nothing |

In a script there is no terminal to ask, so pass `--append` or `--force`. `--force` discards the whole file.

If any name is unknown, nothing is written.

## Listing and removing sections

```sh
ign list                          # IDs of the installed sections, in file order
ign remove python                 # delete a section
ign remove --dry-run python       # show the change as a diff
```

`ign remove` deletes the section, its markers and the blank line before it, and leaves everything else as it
was. It takes IDs, template names, aliases and bundles. It does not ask first and never downloads templates.
If any section is not installed, nothing is removed and the exit status is 3.

## Comparing with the current templates

```sh
ign diff                          # every installed section
ign diff python                   # only this one
```

`ign diff` shows what `ign add` would change in each section, whether the template is newer or you edited the
section. It says so when all are current, and succeeds either way.

## Other files

`add`, `remove`, `list`, `diff`, `status` and `doctor` use `./.gitignore`. Pass `--file <path>` for another file
or `-g` for the global excludes file, not both.

## The global excludes file

`-g` writes to the file named by Git's `core.excludesFile`. If that isn't set, it uses
`~/.config/git/ignore`, or `$XDG_CONFIG_HOME/git/ignore`, which Git reads by default.
