//! Managed sections in an ignore file, written atomically.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub struct Section {
    pub id: String,
    pub body: String,
}

fn start(id: &str) -> String {
    format!("# >>> ign: {id} >>>")
}

fn end(id: &str) -> String {
    format!("# <<< ign: {id} <<<")
}

pub fn render(section: &Section) -> String {
    let body = section.body.trim_end_matches('\n');
    format!("{}\n{body}\n{}\n", start(&section.id), end(&section.id))
}

/// Replace sections that already exist in place and append the rest, in order.
/// Everything outside the markers is left byte for byte.
pub fn merge(existing: &str, sections: &[Section]) -> Result<String, String> {
    let eol = if existing.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut out = existing.to_string();
    for section in sections {
        let block = render(section).replace('\n', eol);
        match find(&out, &section.id)? {
            Some((from, to)) => out.replace_range(from..to, &block),
            None => {
                if !out.is_empty() {
                    if !out.ends_with('\n') {
                        out.push_str(eol);
                    }
                    if !out.ends_with(&format!("{eol}{eol}")) {
                        out.push_str(eol);
                    }
                }
                out.push_str(&block);
            }
        }
    }
    Ok(out)
}

/// A managed section found in a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledSection {
    pub id: String,
    /// Exactly the text between the marker lines, line endings included.
    pub body: String,
    /// Byte range of the section including both marker lines.
    pub from: usize,
    pub to: usize,
}

/// Every managed section, in file order.
///
/// Any orphan, unclosed, repeated, mismatched or nested marker is an error, even
/// when it belongs to a section the caller does not care about. All reads and
/// writes go through here, so a file with broken markers is never edited.
pub fn installed(text: &str) -> Result<Vec<InstalledSection>, String> {
    let mut sections = Vec::new();
    let mut offset = 0;
    // The open section's ID, where its start line begins, and where its body does.
    let mut open: Option<(&str, usize, usize)> = None;
    for line in text.split_inclusive('\n') {
        let line_start = offset;
        offset += line.len();
        let bare = line.trim_end_matches(['\r', '\n']);
        let marker = |prefix, suffix| bare.strip_prefix(prefix)?.strip_suffix(suffix);
        if let Some(id) = marker("# >>> ign: ", " >>>") {
            match open {
                Some((open_id, ..)) if open_id == id => {
                    return Err(format!("section {id} is opened twice"));
                }
                Some((open_id, ..)) => {
                    return Err(format!("section {id} is opened inside section {open_id}"));
                }
                None => open = Some((id, line_start, offset)),
            }
        } else if let Some(id) = marker("# <<< ign: ", " <<<") {
            match open.take() {
                None => return Err(format!("section {id} has an end marker but no start")),
                Some((open_id, ..)) if open_id != id => {
                    return Err(format!("section {open_id} is closed by {id}"));
                }
                Some((_, from, body_start)) => sections.push(InstalledSection {
                    id: id.to_string(),
                    body: text[body_start..line_start].to_string(),
                    from,
                    to: offset,
                }),
            }
        }
    }
    match open {
        Some((id, ..)) => Err(format!(
            "section {id} has no end marker; fix the file first"
        )),
        None => Ok(sections),
    }
}

/// Byte range of a section, including both marker lines. Broken markers of any
/// section are an error; see `installed`.
fn find(text: &str, id: &str) -> Result<Option<(usize, usize)>, String> {
    Ok(installed(text)?
        .into_iter()
        .find(|s| s.id == id)
        .map(|s| (s.from, s.to)))
}

/// Delete sections, each with the one blank line `merge` puts before it.
/// Everything else is left byte for byte. A missing ID fails the whole call.
pub fn remove(existing: &str, ids: &[&str]) -> Result<String, String> {
    let sections = installed(existing)?;
    if let Some(id) = ids.iter().find(|id| !sections.iter().any(|s| s.id == **id)) {
        return Err(format!("section {id} is not installed"));
    }
    let mut out = existing.to_string();
    // From the end, so earlier offsets stay valid.
    for s in sections
        .iter()
        .rev()
        .filter(|s| ids.contains(&s.id.as_str()))
    {
        let before = &existing[..s.from];
        let line = before
            .strip_suffix('\n')
            .map_or(0, |rest| rest.rfind('\n').map_or(0, |i| i + 1));
        let blank = matches!(&before[line..], "\n" | "\r\n");
        let from = if blank { line } else { s.from };
        out.replace_range(from..s.to, "");
    }
    Ok(out)
}

/// The form in which section bodies are compared: LF line endings and no trailing
/// newline. `render` trims bodies, templates end in a newline, and an installed
/// body has the line endings of its file.
pub fn normalized_body(body: &str) -> String {
    body.replace("\r\n", "\n")
        .trim_end_matches('\n')
        .to_string()
}

pub fn unified_diff(label_old: &str, label_new: &str, before: &str, after: &str) -> String {
    similar::TextDiff::from_lines(before, after)
        .unified_diff()
        .header(label_old, label_new)
        .to_string()
}

/// Follow symlinks, including dangling ones, so the link itself survives.
pub fn real_path(path: &Path) -> io::Result<PathBuf> {
    let mut current = path.to_path_buf();
    for _ in 0..16 {
        match fs::read_link(&current) {
            Ok(target) => {
                current = current.parent().unwrap_or(Path::new("")).join(target);
            }
            Err(_) => return Ok(current),
        }
    }
    Err(io::Error::other("too many levels of symbolic links"))
}

/// Check that files can be created in `dir` by creating one and deleting it.
pub fn probe_writable(dir: &Path, label: &str) -> io::Result<()> {
    let pid = std::process::id();
    let mut result = Ok(());
    for attempt in 0..4 {
        let path = dir.join(match attempt {
            0 => format!(".ign-{label}-{pid}"),
            _ => format!(".ign-{label}-{pid}-{attempt}"),
        });
        result = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .and_then(|_| fs::remove_file(&path));
        match &result {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            _ => break,
        }
    }
    result
}

/// Write to a sibling file, then rename over the target.
pub fn write_atomic(path: &Path, contents: &[u8]) -> io::Result<()> {
    let target = real_path(path)?;
    if let Some(dir) = target.parent().filter(|d| !d.as_os_str().is_empty()) {
        fs::create_dir_all(dir)?;
    }
    let mut name = target.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".ign-tmp-{}", std::process::id()));
    let tmp = target.with_file_name(name);
    let result = (|| {
        let mut file = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        file.write_all(contents)?;
        if let Ok(meta) = fs::metadata(&target) {
            file.set_permissions(meta.permissions())?;
        }
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, &target)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}
