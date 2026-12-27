//! Where each shell looks for completions, and how to install a script there.

use crate::config::config_home;
use crate::writer::{self, Section};
use clap_complete::Shell;
use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// ID of the managed section in files that belong to the user.
const SECTION: &str = "completions";

/// A file that installing completions writes.
struct Target {
    path: PathBuf,
    /// A startup file of the user's, in which `ign` manages one section only.
    shared: bool,
}

/// A file as it is and as it should be.
pub struct Change {
    pub path: PathBuf,
    pub shared: bool,
    pub exists: bool,
    pub before: String,
    pub after: String,
    encoding: Encoding,
}

impl Change {
    pub fn needed(&self) -> bool {
        !self.exists || self.before != self.after
    }

    pub fn bytes(&self) -> Vec<u8> {
        self.encoding.encode(&self.after)
    }
}

fn var(name: &str) -> Option<PathBuf> {
    env::var_os(name)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

fn targets(shell: Shell) -> Result<Vec<Target>, String> {
    let home = || {
        var("HOME")
            .or_else(|| var("USERPROFILE"))
            .ok_or("cannot locate the home directory")
    };
    let config = || config_home().ok_or("cannot locate the home directory");
    let data = || match var("XDG_DATA_HOME") {
        Some(dir) => Ok(dir),
        None => home().map(|h| h.join(".local").join("share")),
    };
    let own = |path| Target {
        path,
        shared: false,
    };
    let shared = |path| Target { path, shared: true };
    Ok(match shell {
        Shell::Bash => {
            let dir = match var("BASH_COMPLETION_USER_DIR") {
                Some(dir) => dir,
                None => data()?.join("bash-completion"),
            };
            vec![own(dir.join("completions").join("ign.bash"))]
        }
        Shell::Zsh => vec![own(data()?.join("zsh").join("site-functions").join("_ign"))],
        Shell::Fish => {
            let dir = config()?.join("fish").join("completions");
            vec![own(dir.join("ign.fish"))]
        }
        Shell::Elvish => {
            let dir = config()?.join("elvish");
            vec![
                own(dir.join("lib").join("ign.elv")),
                shared(dir.join("rc.elv")),
            ]
        }
        Shell::PowerShell if !cfg!(windows) => {
            let dir = config()?.join("powershell");
            vec![shared(dir.join("Microsoft.PowerShell_profile.ps1"))]
        }
        Shell::PowerShell => {
            let documents = home()?.join("Documents");
            let mut dir = documents.join("PowerShell");
            if !dir.is_dir() {
                dir = documents.join("WindowsPowerShell");
            }
            vec![shared(dir.join("Microsoft.PowerShell_profile.ps1"))]
        }
        _ => return Err(format!("cannot install completions for {shell}")),
    })
}

/// Compare what is installed for `shell` with `script`, writing nothing.
pub fn plan(shell: Shell, script: &str) -> Result<Vec<Change>, String> {
    let mut changes = Vec::new();
    for Target { path, shared } in targets(shell)? {
        let existing = read(&path)?;
        let exists = existing.is_some();
        let bytes = existing.unwrap_or_default();
        let (encoding, before, after) = if shared {
            let (encoding, before) =
                Encoding::decode(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
            let body = match shell {
                Shell::Elvish => "use ign".into(),
                _ => without_using(script),
            };
            let section = Section {
                id: SECTION.into(),
                body,
            };
            let after = writer::merge(&before, &[section])
                .map_err(|e| format!("{}: {e}", path.display()))?;
            (encoding, before, after)
        } else {
            let before = String::from_utf8_lossy(&bytes).into_owned();
            (Encoding::Utf8, before, script.to_string())
        };
        changes.push(Change {
            path,
            shared,
            exists,
            before,
            after,
            encoding,
        });
    }
    Ok(changes)
}

/// The first file that `ign init completions --install` would still have to
/// create, or else the installed one. An outdated script counts as installed.
pub fn locate(shell: Shell) -> Result<(PathBuf, bool), String> {
    let targets = targets(shell)?;
    for Target { path, shared } in &targets {
        let present = match read(path)? {
            None => false,
            Some(_) if !shared => true,
            Some(bytes) => {
                let (_, text) = Encoding::decode(&bytes)?;
                let sections =
                    writer::installed(&text).map_err(|e| format!("{}: {e}", path.display()))?;
                sections.iter().any(|s| s.id == SECTION)
            }
        };
        if !present {
            return Ok((path.clone(), false));
        }
    }
    let first = targets.into_iter().next().expect("every shell has a file");
    Ok((first.path, true))
}

fn read(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("cannot read {}: {e}", path.display())),
    }
}

/// PowerShell allows `using` only before any other statement, so in the middle of
/// a profile it would stop the whole profile from loading. Name types in full.
fn without_using(script: &str) -> String {
    let body: Vec<&str> = script
        .lines()
        .filter(|line| !line.starts_with("using namespace "))
        .collect();
    body.join("\n")
        .replace(
            "[CompletionResult",
            "[System.Management.Automation.CompletionResult",
        )
        .replace(
            "[StringConstant",
            "[System.Management.Automation.Language.StringConstant",
        )
        .trim()
        .into()
}

/// Encodings of PowerShell profiles. Windows PowerShell 5.1 writes UTF-16LE.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Encoding {
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
}

impl Encoding {
    fn decode(bytes: &[u8]) -> Result<(Self, String), String> {
        let utf16 = |rest: &[u8], unit: fn([u8; 2]) -> u16| {
            let (pairs, odd) = rest.as_chunks::<2>();
            let units: Vec<u16> = pairs.iter().map(|pair| unit(*pair)).collect();
            String::from_utf16(&units)
                .ok()
                .filter(|_| odd.is_empty())
                .ok_or("is not valid UTF-16; left unchanged")
        };
        let utf8 = |rest: &[u8]| {
            String::from_utf8(rest.to_vec()).map_err(|_| "is not UTF-8 or UTF-16; left unchanged")
        };
        Ok(match bytes {
            [0xff, 0xfe, rest @ ..] => (Self::Utf16Le, utf16(rest, u16::from_le_bytes)?),
            [0xfe, 0xff, rest @ ..] => (Self::Utf16Be, utf16(rest, u16::from_be_bytes)?),
            [0xef, 0xbb, 0xbf, rest @ ..] => (Self::Utf8Bom, utf8(rest)?),
            _ => (Self::Utf8, utf8(bytes)?),
        })
    }

    fn encode(self, text: &str) -> Vec<u8> {
        match self {
            Self::Utf8 => text.into(),
            Self::Utf8Bom => [b"\xef\xbb\xbf", text.as_bytes()].concat(),
            Self::Utf16Le => std::iter::once(0xfeff)
                .chain(text.encode_utf16())
                .flat_map(u16::to_le_bytes)
                .collect(),
            Self::Utf16Be => std::iter::once(0xfeff)
                .chain(text.encode_utf16())
                .flat_map(u16::to_be_bytes)
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodings_round_trip() {
        for (encoding, bom) in [
            (Encoding::Utf8, &b""[..]),
            (Encoding::Utf8Bom, b"\xef\xbb\xbf"),
            (Encoding::Utf16Le, b"\xff\xfe"),
            (Encoding::Utf16Be, b"\xfe\xff"),
        ] {
            let text = "Write-Host 'Zoë 🎉'\r\n";
            let bytes = encoding.encode(text);
            assert!(bytes.starts_with(bom));
            assert_eq!(Encoding::decode(&bytes), Ok((encoding, text.into())));
        }
        for bad in [&b"\xff\xfea"[..], b"\xff\xfe\x00\xd8", b"\x80"] {
            assert!(Encoding::decode(bad).is_err(), "{bad:?}");
        }
    }
}
