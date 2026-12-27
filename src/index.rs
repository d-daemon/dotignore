//! Parses a github/gitignore tarball in memory and resolves template names.
//! Nothing is ever extracted to disk, so archive paths cannot escape anywhere.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Read};

const MAX_UNPACKED: u64 = 32 * 1024 * 1024;
const SUFFIX: &str = ".gitignore";

/// Where a template is kept upstream. Templates listed first win when several
/// share a name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Origin {
    Main,
    Global,
    Community,
}

#[derive(Debug)]
pub struct Template {
    /// Unique name, e.g. `Python` or `Python/JupyterNotebooks`.
    pub name: String,
    pub content: String,
    origin: Origin,
}

impl Template {
    fn base(&self) -> &str {
        self.name.rsplit('/').next().unwrap_or(&self.name)
    }
}

pub struct Store {
    /// Sorted by name, ignoring case.
    pub templates: Vec<Template>,
    pub commit: String,
    pub committed_at: u64,
}

pub struct Match<'a> {
    pub template: &'a Template,
    /// Other templates that the query could mean.
    pub others: Vec<&'a Template>,
}

fn invalid(msg: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg.into())
}

/// Resolve a symlink target against the directory of `from`, within the archive.
fn join(from: &str, target: &str) -> Option<String> {
    if target.starts_with('/') {
        return None;
    }
    let mut parts: Vec<&str> = from.split('/').collect();
    parts.pop();
    for part in target.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            p => parts.push(p),
        }
    }
    Some(parts.join("/"))
}

/// The origin and name of the template at `path`.
fn classify(path: &str) -> Option<(Origin, &str)> {
    let stem = path.strip_suffix(SUFFIX)?;
    // A plain `.gitignore`, in any directory, has no name to go by.
    if stem.is_empty() || stem.ends_with('/') {
        return None;
    }
    if let Some(rest) = stem.strip_prefix("community/") {
        Some((Origin::Community, rest))
    } else if let Some(rest) = stem.strip_prefix("Global/") {
        (!rest.contains('/')).then_some((Origin::Global, rest))
    } else {
        (!stem.contains('/')).then_some((Origin::Main, stem))
    }
}

impl Store {
    pub fn from_tar_gz(bytes: &[u8]) -> io::Result<Self> {
        let gz = flate2::read::GzDecoder::new(bytes).take(MAX_UNPACKED);
        let mut archive = tar::Archive::new(gz);
        let mut files = BTreeMap::new();
        let mut links = BTreeMap::new();
        let (mut commit, mut committed_at) = (String::new(), 0);

        for entry in archive.entries()? {
            let mut entry = entry?;
            let kind = entry.header().entry_type();
            if kind.is_pax_global_extensions() {
                let mut text = String::new();
                entry.read_to_string(&mut text)?;
                if let Some((_, sha)) = text.split_once("comment=") {
                    commit = sha.trim().to_string();
                }
                continue;
            }
            let full = entry.path()?.to_string_lossy().into_owned();
            // Strip the `gitignore-<ref>/` top-level directory.
            let Some((_, path)) = full.split_once('/') else {
                continue;
            };
            if !path.ends_with(SUFFIX) {
                continue;
            }
            committed_at = committed_at.max(entry.header().mtime()?);
            if kind.is_symlink() {
                if let Some(target) = entry.link_name()? {
                    links.insert(path.to_string(), target.to_string_lossy().into_owned());
                }
            } else if kind.is_file() {
                let mut raw = Vec::new();
                entry.read_to_end(&mut raw)?;
                let text = String::from_utf8_lossy(&raw);
                let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
                files.insert(path.to_string(), text);
            }
        }

        for path in links.keys() {
            let mut current = path.clone();
            // Bounded, so a symlink cycle ends.
            for _ in 0..8 {
                let Some(next) = links.get(&current).and_then(|t| join(&current, t)) else {
                    break;
                };
                current = next;
            }
            if let Some(content) = files.get(&current).cloned() {
                files.insert(path.clone(), content);
            }
        }

        let mut found: Vec<_> = files
            .iter()
            .filter_map(|(path, content)| {
                let (origin, name) = classify(path)?;
                Some((origin, name, path, content))
            })
            .collect();
        if found.is_empty() {
            return Err(invalid("archive contains no templates"));
        }
        found.sort_by_key(|(origin, name, ..)| (*origin, *name));

        // A name that is taken gets its directory in front: `community/Racket`.
        let mut taken = BTreeSet::new();
        let mut templates: Vec<Template> = found
            .into_iter()
            .map(|(origin, name, path, content)| {
                let name = if taken.insert(name.to_lowercase()) {
                    name
                } else {
                    path.strip_suffix(SUFFIX).unwrap_or(path)
                };
                Template {
                    name: name.to_string(),
                    content: content.clone(),
                    origin,
                }
            })
            .collect();
        templates.sort_by_cached_key(|t| (t.name.to_lowercase(), t.name.clone()));
        Ok(Self {
            templates,
            commit,
            committed_at,
        })
    }

    /// The template or built-in alias called `query`. The directory in a name may
    /// be left out. Exact case beats case-insensitive.
    pub fn resolve(&self, query: &str) -> Option<Match<'_>> {
        self.lookup(query).or_else(|| self.lookup(alias(query)?))
    }

    /// Like `resolve`, but the user's aliases come first and may shadow template
    /// names. Aliases do not chain.
    pub fn resolve_with(
        &self,
        query: &str,
        aliases: &BTreeMap<String, String>,
    ) -> Option<Match<'_>> {
        self.resolve(aliases.get(&query.to_lowercase()).map_or(query, |t| t))
    }

    fn lookup(&self, query: &str) -> Option<Match<'_>> {
        let lower = query.to_lowercase();
        let mut hits: Vec<&Template> = self
            .templates
            .iter()
            .filter(|t| t.name.to_lowercase() == lower || t.base().to_lowercase() == lower)
            .collect();
        // Stable, so templates of the same rank stay sorted by name.
        hits.sort_by_key(|t| (!(t.name == query || t.base() == query), t.origin));
        if hits.is_empty() {
            return None;
        }
        let template = hits.remove(0);
        Some(Match {
            template,
            others: hits,
        })
    }

    /// Templates whose name contains `query`, ignoring case.
    pub fn search(&self, query: &str) -> Vec<&Template> {
        let needle = query.to_lowercase();
        self.templates
            .iter()
            .filter(|t| t.name.to_lowercase().contains(&needle))
            .collect()
    }
}

/// Built-in `(alias, template name)` pairs. Alias names are lower case.
pub fn builtin_aliases() -> impl Iterator<Item = (&'static str, &'static str)> {
    include_str!("aliases.tsv")
        .lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| l.split_once('\t'))
}

fn alias(name: &str) -> Option<&'static str> {
    let lower = name.to_lowercase();
    builtin_aliases()
        .find(|(a, _)| *a == lower)
        .map(|(_, target)| target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_named_only_gitignore_are_not_templates() {
        for path in [
            ".gitignore",
            "community/.gitignore",
            "community/Python/.gitignore",
            "Global/.gitignore",
        ] {
            assert_eq!(classify(path), None, "{path}");
        }
        for (path, expected) in [
            ("Rust.gitignore", (Origin::Main, "Rust")),
            ("Global/macOS.gitignore", (Origin::Global, "macOS")),
            (
                "community/Python/JupyterNotebooks.gitignore",
                (Origin::Community, "Python/JupyterNotebooks"),
            ),
        ] {
            assert_eq!(classify(path), Some(expected), "{path}");
        }
    }
}
