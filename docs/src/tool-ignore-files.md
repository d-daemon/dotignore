# Docker, npm and other tools

Many tools read an ignore file of their own, such as `.dockerignore`. The templates of github/gitignore are written for
Git and can fail there without a warning: `.env` in a `.dockerignore` misses `api/.env`, and the Node template in a
`.npmignore` leaves `dist` out of your package. `ign` comes with patterns written for each of these tools.

| Name | File | Read by |
|---|---|---|
| `docker` | `.dockerignore` | Docker, Podman |
| `npm` | `.npmignore` | npm |
| `gcloud` | `.gcloudignore` | Google Cloud CLI |
| `vercel` | `.vercelignore` | Vercel CLI |
| `beanstalk` | `.ebignore` | AWS Elastic Beanstalk CLI |
| `heroku` | `.slugignore` | Heroku |
| `helm` | `.helmignore` | Helm |
| `terraform` | `.terraformignore` | HCP Terraform, Terraform Enterprise |
| `prettier` | `.prettierignore` | Prettier |
| `eslint` | `.eslintignore` | ESLint with an `.eslintrc` config |
| `stylelint` | `.stylelintignore` | Stylelint |
| `markdownlint` | `.markdownlintignore` | markdownlint-cli |
| `vsce` | `.vscodeignore` | VS Code extension packager |

Netlify is not listed because it has no ignore file: it publishes everything in the publish directory.

## Creating the files

```sh
ign init tool docker npm          # create .dockerignore and .npmignore
ign init tool docker --dry-run    # show the change as a diff
ign init tool docker --append     # update an existing file without asking
```

A tool can also be given as `tool:docker` or `.dockerignore`. If a file exists and would change, `ign` asks what to do;
`--force` replaces the whole file. Nothing is written until every file is settled.

## Check what is left out

The patterns suit most projects, not all. Look at the result before you publish or deploy.

- **Secrets:** all sets for building, publishing and deploying leave out `.env` files and, except for Heroku and Helm,
  common key files. They can't know about others, so add yours. If a build needs a file such as `.env.production`,
  add `!.env.production` below the section, or `!**/.env.production` for Docker.
- **Your `.gitignore`:** npm, gcloud and the Elastic Beanstalk CLI stop following it once their own file exists. Repeat
  the rules you still need.

These commands list what would be included:

```sh
npm pack --dry-run
gcloud meta list-files-for-upload
vsce ls
```

## Using the IDs

The IDs `tool:<name>` work wherever a template name does, and ignore case.

```sh
ign list --tools
ign add tool:docker --file web.Dockerfile.dockerignore
ign diff --file .dockerignore
ign remove tool:docker --file .dockerignore
```

`ign add` writes to `.gitignore` unless you pass `--file`, and says so when a set is meant for another file.

## The patterns

### `tool:docker`

```gitignore
# Secrets
**/.env
**/.env.*
!**/.env.example
**/*.pem
**/*.key
**/*.p12
**/id_rsa*
# Version control and CI
**/.git
.github
.gitlab-ci.yml
# Dependencies and caches, to be installed in the image
**/node_modules
**/__pycache__
**/.venv
**/venv
# Docker's own files
.dockerignore
**/Dockerfile*
**/compose*.yaml
**/compose*.yml
**/docker-compose*
# Logs, editor and OS files
**/*.log
**/.DS_Store
**/.idea
**/.vscode
```

Patterns match from the root of the build context only, so each starts with `**/` to match at any depth.

### `tool:npm`

```gitignore
# Secrets
.env
.env.*
!.env.example
*.pem
*.key
*.p12
id_rsa*
# Tests
/test/
/tests/
__tests__/
*.test.*
*.spec.*
coverage/
.nyc_output/
# CI and development settings
.github/
.circleci/
.gitlab-ci.yml
.travis.yml
.editorconfig
.eslintrc*
.eslintignore
eslint.config.*
.prettierrc*
.prettierignore
# Earlier packages
*.tgz
# Logs, editor and OS files
*.log
.DS_Store
.idea/
.vscode/
```

Leaves out nothing from `dist/`, which is often what you publish. A `files` list in `package.json` is safer still,
because it names what to publish rather than what not to.

### `tool:gcloud`

```gitignore
# Secrets
.env
.env.*
!.env.example
*.pem
*.key
*.p12
id_rsa*
# Version control
.git
.gitignore
.gcloudignore
# Dependencies, installed by the build
node_modules/
__pycache__/
.venv/
venv/
# Logs, editor and OS files
*.log
.DS_Store
.idea/
.vscode/
```

To follow your `.gitignore` as well, add the line `#!include:.gitignore` outside the markers.

### `tool:vercel`

```gitignore
# Secrets
.env
.env.*
!.env.example
*.pem
*.key
*.p12
id_rsa*
# Not needed by the build
.github/
coverage/
# Logs, editor and OS files
*.log
.DS_Store
.idea/
.vscode/
```

Vercel leaves out `.git`, `node_modules` and similar by itself.

### `tool:beanstalk`

```gitignore
# Secrets
.env
.env.*
!.env.example
*.pem
*.key
*.p12
id_rsa*
# Version control
.git/
.gitignore
# EB CLI state, but not saved configurations
.elasticbeanstalk/*
!.elasticbeanstalk/*.cfg.yml
!.elasticbeanstalk/*.global.yml
# Dependencies, installed on deployment
node_modules/
__pycache__/
.venv/
venv/
# Logs, editor and OS files
*.log
.DS_Store
.idea/
.vscode/
```

### `tool:heroku`

```gitignore
# Secrets
.env
.env.*
# CI and editor settings
/.github
/.circleci
/.gitlab-ci.yml
/.idea
/.vscode
# Design sources
*.psd
*.sketch
*.xcf
# Logs
*.log
```

Heroku deletes matching files before the build, and has no `!` exceptions. Tests are kept, because Heroku CI needs
them.

### `tool:helm`

```gitignore
# Version control
.git/
.gitignore
.bzr/
.bzrignore
.hg/
.hgignore
.svn/
# Backup files
*.swp
*.bak
*.tmp
*.orig
*~
# Editor and OS files
.DS_Store
.project
.idea/
*.tmproj
.vscode/
# Secrets and CI
.env
.env.*
.github/
.gitlab-ci.yml
```

The patterns of `helm create`, plus `.env` and CI files. Helm rejects `**`.

### `tool:terraform`

```gitignore
# Secrets
.env
.env.*
!.env.example
*.pem
*.key
*.p12
id_rsa*
# Local state, plans and crash logs
*.tfstate
*.tfstate.*
*.tfplan
crash.log
crash.*.log
# CI
.github/
.gitlab-ci.yml
# Logs, editor and OS files
*.log
.DS_Store
.idea/
.vscode/
```

Terraform leaves out `.git/` and `.terraform/`, except its modules, by itself. `*.tfvars` files are uploaded, because
runs may need them.

### `tool:prettier`

```gitignore
# Build output and third-party code
dist/
build/
coverage/
.next/
.nuxt/
vendor/
# Generated files
*.min.js
*.min.css
package-lock.json
pnpm-lock.yaml
```

Prettier skips `node_modules` and what `.gitignore` names by itself.

### `tool:eslint`

```gitignore
# ESLint does not read this file with a flat config (eslint.config.js).
# Use `ignores` in that config instead.
# Build output and third-party code
dist/
build/
coverage/
.next/
.nuxt/
vendor/
# Generated files
*.min.js
```

ESLint no longer reads this file with a flat config, the default since version 9. Use `ignores` in
`eslint.config.js` instead.

### `tool:stylelint`

```gitignore
# Build output and third-party code
dist/
build/
coverage/
.next/
.nuxt/
vendor/
# Generated files
*.min.css
```

### `tool:markdownlint`

```gitignore
# Dependencies
node_modules/
# Build output and third-party code
dist/
build/
coverage/
.next/
.nuxt/
vendor/
```

### `tool:vsce`

```gitignore
# Secrets
**/.env
**/.env.*
!**/.env.example
**/*.pem
**/*.key
**/*.p12
**/id_rsa*
# Sources, compiled before packaging
**/*.ts
**/*.map
**/tsconfig*.json
# Tests and development settings
.vscode/**
.vscode-test/**
.idea/**
.circleci/**
.gitlab-ci.yml
.gitignore
eslint.config.*
coverage/**
**/*.log
```

For extensions that are compiled from TypeScript before packaging.
