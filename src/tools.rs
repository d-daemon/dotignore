//! Curated patterns for the ignore files of build, deploy and lint tools,
//! bundled as `tool:<name>` sections.
//!
//! Like the patterns in `ai`, they live outside `index::Store`. Each set is
//! written in the syntax of the tool that reads it, which often differs from
//! Git's, and covers what is safe to leave out in most projects. The patterns are
//! documented in `docs/src/tool-ignore-files.md`; keep the two in step.

use crate::writer::Section;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tool {
    pub name: &'static str,
    pub filename: &'static str,
    patterns: &'static str,
}

/// Secrets, in Git's syntax.
macro_rules! secrets {
    () => {
        "\
# Secrets
.env
.env.*
!.env.example
*.pem
*.key
*.p12
id_rsa*
"
    };
}

/// Files no tool needs, in Git's syntax.
macro_rules! noise {
    () => {
        "\
# Logs, editor and OS files
*.log
.DS_Store
.idea/
.vscode/
"
    };
}

/// Generated files that linters and formatters should skip, in Git's syntax.
macro_rules! generated {
    () => {
        "\
# Build output and third-party code
dist/
build/
coverage/
.next/
.nuxt/
vendor/
"
    };
}

pub const TOOLS: &[Tool] = &[
    Tool {
        name: "docker",
        filename: ".dockerignore",
        // Patterns match from the root of the build context only, hence `**/`.
        patterns: "\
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
",
    },
    Tool {
        name: "npm",
        filename: ".npmignore",
        // Leaves build output such as `dist`, which is often what is published.
        patterns: concat!(
            secrets!(),
            "\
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
",
            noise!()
        ),
    },
    Tool {
        name: "gcloud",
        filename: ".gcloudignore",
        patterns: concat!(
            secrets!(),
            "\
# Version control
.git
.gitignore
.gcloudignore
# Dependencies, installed by the build
node_modules/
__pycache__/
.venv/
venv/
",
            noise!()
        ),
    },
    Tool {
        name: "vercel",
        filename: ".vercelignore",
        // Vercel already leaves out `.git`, `node_modules` and similar.
        patterns: concat!(
            secrets!(),
            "\
# Not needed by the build
.github/
coverage/
",
            noise!()
        ),
    },
    Tool {
        name: "beanstalk",
        filename: ".ebignore",
        patterns: concat!(
            secrets!(),
            "\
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
",
            noise!()
        ),
    },
    Tool {
        name: "heroku",
        filename: ".slugignore",
        // No `!` patterns. Matches are deleted before the buildpack runs.
        patterns: "\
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
",
    },
    Tool {
        name: "helm",
        filename: ".helmignore",
        // `**` is an error. The first groups are those of `helm create`.
        patterns: "\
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
",
    },
    Tool {
        name: "terraform",
        filename: ".terraformignore",
        // `.git/` and `.terraform/`, except its modules, are left out by default.
        // Naming `.terraform/` here would leave out the modules too.
        patterns: concat!(
            secrets!(),
            "\
# Local state, plans and crash logs
*.tfstate
*.tfstate.*
*.tfplan
crash.log
crash.*.log
# CI
.github/
.gitlab-ci.yml
",
            noise!()
        ),
    },
    Tool {
        name: "prettier",
        filename: ".prettierignore",
        // Prettier skips `node_modules` and what `.gitignore` names by itself.
        patterns: concat!(
            generated!(),
            "\
# Generated files
*.min.js
*.min.css
package-lock.json
pnpm-lock.yaml
"
        ),
    },
    Tool {
        name: "eslint",
        filename: ".eslintignore",
        patterns: concat!(
            "\
# ESLint does not read this file with a flat config (eslint.config.js).
# Use `ignores` in that config instead.
",
            generated!(),
            "\
# Generated files
*.min.js
"
        ),
    },
    Tool {
        name: "stylelint",
        filename: ".stylelintignore",
        patterns: concat!(
            generated!(),
            "\
# Generated files
*.min.css
"
        ),
    },
    Tool {
        name: "markdownlint",
        filename: ".markdownlintignore",
        patterns: concat!(
            "\
# Dependencies
node_modules/
",
            generated!()
        ),
    },
    Tool {
        name: "vsce",
        filename: ".vscodeignore",
        // Glob patterns from the root. `!` wins wherever it stands.
        patterns: "\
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
",
    },
];

impl Tool {
    /// Canonical section ID (`tool:<name>`).
    pub fn id(&self) -> String {
        format!("tool:{}", self.name)
    }

    pub fn section(&self) -> Section {
        Section {
            id: self.id(),
            body: self.patterns.to_string(),
        }
    }
}

/// The tool named `docker`, `tool:docker` or `.dockerignore`, in any case.
pub fn parse_tool(s: &str) -> Option<&'static Tool> {
    let lower = s.trim().to_ascii_lowercase();
    let name = lower.strip_prefix("tool:").unwrap_or(&lower);
    let file = name.strip_prefix('.').unwrap_or(name);
    TOOLS
        .iter()
        .find(|t| t.name == name || &t.filename[1..] == file)
}

/// The tool with this `tool:<name>` ID, in any case. The prefix is required, so
/// a bare name always means a template, alias or bundle.
pub fn by_id(id: &str) -> Option<&'static Tool> {
    let lower = id.trim().to_ascii_lowercase();
    let name = lower.strip_prefix("tool:")?;
    TOOLS.iter().find(|t| t.name == name)
}

/// Sorted canonical IDs for `list --tools`.
pub fn ids() -> Vec<String> {
    let mut ids: Vec<_> = TOOLS.iter().map(Tool::id).collect();
    ids.sort();
    ids
}
