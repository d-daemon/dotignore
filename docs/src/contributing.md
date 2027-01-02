# Contributing and releasing

Bug reports and pull requests are welcome on
[GitHub](https://github.com/d-daemon/dotignore).

## Development

```sh
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
mdbook serve docs     # preview this site
```

Template content belongs upstream: send changes to
[github/gitignore](https://github.com/github/gitignore).

## Templates

`vendor/templates.tar.gz` is a `git archive` of `github/gitignore`, released under CC0.

```sh
./scripts/update-templates.sh    # rebuild from upstream main
./scripts/verify-templates.sh    # compare with the upstream commit it names
```

Never edit the archive by hand. CI rejects anything that differs from upstream.

A workflow runs the update each quarter and opens a pull request. CI on that pull request waits until you
choose **Approve workflows to run**. GitHub switches off scheduled workflows in public repositories after 60
days without activity, so re-enable it, or run it by hand, if the project has been quiet.

## Releasing

1. Set `version` in `Cargo.toml`, run `cargo check` to update `Cargo.lock`, and merge to `main`.
2. Tag that commit and push the tag:

   ```sh
   git tag v0.2.0
   git push origin v0.2.0
   ```

The release workflow tests and builds the six binaries, the Linux packages and the Python wheels. Only when all of
them work does it create the GitHub release and publish to:

| Channel | Job | Pre-releases |
|---|---|---|
| crates.io | `publish` | yes |
| PyPI, as `dotignore-cli` | `pypi` | yes |
| Homebrew tap | `homebrew` | no |
| Scoop bucket | `scoop` | no |
| AUR, as `dotignore-bin` | `aur` | no |
| WinGet, as `d-daemon.dotignore` | `winget` | no |

A version such as `v0.2.0-rc.1` becomes a pre-release. The version is set in `Cargo.toml` only.

The channels do not depend on each other. If one fails, fix the cause and choose **Re-run failed jobs**; what is
already published is skipped. The WinGet job opens a pull request, which Microsoft reviews.

To try the builds without releasing, run the **Release** workflow by hand from the Actions tab.

The package manifests are generated from `SHA256SUMS` by scripts. To check them:

```sh
./scripts/test-generators.sh
```

## First-time setup

1. Create the public repositories `dotignore` and `homebrew-tap`, and push both.
2. In **Settings → Pages**, set the source to **GitHub Actions**.
3. In **Settings → Actions → General**, allow GitHub Actions to create pull requests.
4. Create a fine-grained token with **Contents: read and write** on `homebrew-tap` only. Save it in this
   repository as the secret `HOMEBREW_TAP_TOKEN`. Renew it before it expires.
5. Run the **Release** workflow by hand to check all six builds.
6. Publish the first version yourself with `cargo publish`, which crates.io requires for a new crate.
7. In the crate's settings on crates.io, add a Trusted Publisher: repository `d-daemon/dotignore`,
   workflow `release.yml`.
8. Tag `v0.1.0` and push the tag.

### Package managers

PyPI is always published to, so set it up before the next tag. The others stay off until their variable is `true`,
under **Settings → Secrets and variables → Actions → Variables**.

**PyPI**

1. Create the environment `pypi` and limit it to tags matching `v*`.
2. On PyPI, under **Publishing**, add a pending publisher: project `dotignore-cli`, repository
   `d-daemon/dotignore`, workflow `release.yml`, environment `pypi`.

A pending publisher does not reserve the name, so release soon after. No token is needed.

**Scoop** (`PUBLISH_SCOOP`)

1. Create the public repository `scoop-bucket` with a first commit.
2. Create a fine-grained token with **Contents: read and write** on `scoop-bucket` only. Save it as the secret
   `SCOOP_BUCKET_TOKEN`.

**WinGet** (`PUBLISH_WINGET`)

1. Create the environment `winget` and limit it to tags matching `v*`.
2. Create a classic token with the `public_repo` scope and save it as the secret `WINGET_TOKEN` in that environment,
   not in the repository: it can write to all your public repositories. Fine-grained tokens do not work here.
3. On the first pull request, sign Microsoft's contributor agreement when its bot asks.

**AUR** (`PUBLISH_AUR`)

1. Create an account on [aur.archlinux.org](https://aur.archlinux.org) and add an SSH key made for this only.
2. Create the environment `aur`, limit it to tags matching `v*`, and save the private key there as the secret
   `AUR_SSH_PRIVATE_KEY`.
3. Set the variables `AUR_USERNAME` and `AUR_EMAIL`. Both are public in the package's history.

Renew the tokens before they expire.

## License

Unless you say otherwise, any contribution you submit for inclusion is licensed as `MIT OR Apache-2.0`,
with no extra terms.
