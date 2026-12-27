# Aliases and bundles

## Aliases

An alias is another name for one template. Common ones are built in, such as `py`, `win` and `intellij`.

```sh
ign config aliases                      # list built-in aliases and yours
ign config set aliases.tf Terraform
ign config set aliases.nb Nikola        # change a built-in
ign config unset aliases.nb             # restore it
```

- Your aliases win over built-in aliases and template names.
- Alias names ignore case.
- A target is a template, an [`ai:<tool>`](ai-ignore-files.md) or [`tool:<name>`](tool-ignore-files.md)
  ID, or a built-in alias, not another of your aliases.
- Built-in aliases are not copied into your config file, so they stay current when you upgrade.

## Bundles

A bundle is a named set of templates.

```sh
ign config set bundles.desktop windows macos linux vscode intellij
ign add desktop python  # the five templates in desktop, then Python
```

- Members are templates, aliases, `ai:<tool>` or `tool:<name>` IDs, not other bundles. The starter config has a
  bundle `ai` with every `ai:<tool>` ID; `ign add ai` needs that file, so run `ign config init` first.
- A bundle's name wins over a template name, ignores case, and cannot also be an alias.
- Aliases and bundles are always used through a command, as in `ign add <name>`, so one may even be named after
  a command, such as `list`.
