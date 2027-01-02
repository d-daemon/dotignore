<div align="center">

<img src="./media/banner.svg" alt="dotignore">

Create and manage `.gitignore` and other ignore files from ready-made templates.

[![crates.io](https://img.shields.io/crates/v/dotignore)](https://crates.io/crates/dotignore)
[![CI](https://github.com/d-daemon/dotignore/actions/workflows/ci.yml/badge.svg)](https://github.com/d-daemon/dotignore/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-MIT%20or%20Apache--2.0-blue)](#license)

[Documentation](https://d-daemon.github.io/dotignore/) ·
[Installation](https://d-daemon.github.io/dotignore/installation.html) ·
[Configuration](https://d-daemon.github.io/dotignore/configuration.html)

<img src="./media/create-dotignore.gif" alt="dotignore demo">

</div>

## Features

- **Offline:** [github/gitignore](https://github.com/github/gitignore) templates are built into the binary.
- **Safe to re-run:** only the sections `ign` manages are changed.
- **Reusable:** save your usual templates as a bundle.
- **Up to date:** templates refresh weekly, or only when you ask.
- **More than Git:** create [`.dockerignore`, `.npmignore`](https://d-daemon.github.io/dotignore/tool-ignore-files.html),
  [`.claudeignore`](https://d-daemon.github.io/dotignore/ai-ignore-files.html) and more.

## Install

```sh
# Homebrew
brew install d-daemon/tap/dotignore

# Install script (macOS, Linux)
curl -fsSL https://raw.githubusercontent.com/d-daemon/dotignore/main/install.sh | sh

# Python
uv tool install dotignore-cli

# Windows
winget install d-daemon.dotignore

# Cargo
cargo install dotignore --locked

# mise
mise use -g github:d-daemon/dotignore
```

For Scoop, Linux packages, and manual downloads, see
[Installation](https://d-daemon.github.io/dotignore/installation.html).

## Example Usage

```sh
ign config init           # create a configuration file in ~/.config/dotignore
ign add python macos      # create or update .gitignore
ign add node --dry-run    # preview the change
ign list                  # show installed sections
ign remove python         # remove a section
ign diff                  # compare with the latest templates
ign search lua            # find a template
ign init tool docker npm  # create .dockerignore and .npmignore
ign init ai               # create AI ignore files
ign update                # update templates and ign
```

See [all commands](https://d-daemon.github.io/dotignore/commands.html).

### Bundles and aliases

```sh
ign config set bundles.desktop windows macos linux
ign config set aliases.tf Terraform
ign add desktop tf python
```

See [Configuration](https://d-daemon.github.io/dotignore/configuration.html).

## Contributing

Bug reports and pull requests are welcome; see the
[contributing guide](https://d-daemon.github.io/dotignore/contributing.html). Send template changes to
[github/gitignore](https://github.com/github/gitignore).

## License

Licensed under either [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option. Templates from
github/gitignore are [CC0-1.0](https://github.com/github/gitignore/blob/main/LICENSE).

Unless you say otherwise, any contribution you submit for inclusion is licensed as above, with no extra terms.
