//! How messages look. Results go to standard output, everything else to standard
//! error. colors and columns are for terminals only, so piped output is plain;
//! `NO_COLOR` is honoured.

use anstream::{eprint, eprintln};
use anstyle::{AnsiColor, Style};
use std::fmt::Display;
use std::io::{self, IsTerminal, Write};
use std::path::Path;

const GREEN: Style = AnsiColor::Green.on_default().bold();
const YELLOW: Style = AnsiColor::Yellow.on_default().bold();
const RED: Style = AnsiColor::Red.on_default().bold();
const CYAN: Style = AnsiColor::Cyan.on_default().bold();
const BOLD: Style = Style::new().bold();
const DIM: Style = Style::new().dimmed();

/// The same look for the help and usage errors that clap prints.
pub const HELP: clap::builder::Styles = clap::builder::Styles::styled()
    .header(GREEN)
    .usage(GREEN)
    .literal(CYAN)
    .placeholder(AnsiColor::Cyan.on_default())
    .error(RED)
    .valid(GREEN)
    .invalid(YELLOW);

/// Separates an error message from advice on what to do about it.
const TIP: &str = "\ntip: ";

pub fn with_tip(message: impl Display, tip: impl Display) -> String {
    format!("{message}{TIP}{tip}")
}

pub fn success(message: impl Display) {
    eprintln!("{GREEN}✓{GREEN:#} {message}");
}

pub fn note(message: impl Display) {
    eprintln!("{CYAN}note:{CYAN:#} {message}");
}

pub fn warning(message: impl Display) {
    eprintln!("{YELLOW}warning:{YELLOW:#} {message}");
}

/// An error, followed by the advice that `with_tip` added.
pub fn error(message: &str) {
    let (message, advice) = match message.split_once(TIP) {
        Some((message, advice)) => (message, Some(advice)),
        None => (message, None),
    };
    eprintln!("{RED}error:{RED:#} {message}");
    if let Some(advice) = advice {
        tip(advice);
    }
}

pub fn tip(message: impl Display) {
    eprintln!("  {GREEN}tip:{GREEN:#} {message}");
}

/// A question with its possible answers, each a key and what it does.
pub fn question(title: &str, answers: &[(String, String)], prompt: &str) {
    eprintln!("{BOLD}{title}{BOLD:#}\n");
    let width = answers.iter().map(|(key, _)| key.len()).max().unwrap_or(0);
    for (key, meaning) in answers {
        eprintln!("  {CYAN}{key:width$}{CYAN:#}  {meaning}");
    }
    eprint!("\n{prompt}: ");
}

/// Outcome of one check in a report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Good,
    Warn,
    Bad,
}

/// One line of a report: an optional mark, a label and a value.
pub fn row(mark: Option<Mark>, label: &str, value: impl Display) -> io::Result<()> {
    let mut out = anstream::stdout().lock();
    match mark {
        Some(Mark::Good) => write!(out, "{GREEN}✓{GREEN:#} ")?,
        Some(Mark::Warn) => write!(out, "{YELLOW}!{YELLOW:#} ")?,
        Some(Mark::Bad) => write!(out, "{RED}✗{RED:#} ")?,
        None => {}
    }
    writeln!(out, "{BOLD}{label:<11}{BOLD:#}  {value}")
}

/// Rows under a heading, with aligned columns.
pub fn table(heading: [&str; 3], rows: &[[String; 3]]) -> io::Result<()> {
    let (a, b) = (
        column_width(heading, rows, 0),
        column_width(heading, rows, 1),
    );
    let mut out = anstream::stdout().lock();
    let [x, y, z] = heading;
    writeln!(out, "{BOLD}{x:a$}  {y:b$}  {z}{BOLD:#}")?;
    for [x, y, z] in rows {
        writeln!(out, "{x:a$}  {y:b$}  {z}")?;
    }
    Ok(())
}

/// Width of the widest cell in a table column, in characters as `format!` pads.
fn column_width(heading: [&str; 3], rows: &[[String; 3]], column: usize) -> usize {
    let cells = rows.iter().map(|row| row[column].chars().count());
    cells.fold(heading[column].chars().count(), usize::max)
}

/// Names one per line, or in columns like `ls` on a terminal.
pub fn names(names: &[String]) -> io::Result<()> {
    let mut out = io::stdout().lock();
    let width = terminal_size::terminal_size_of(io::stdout()).map(|(w, _)| usize::from(w.0));
    let lines = match width {
        Some(width) => columns(names, width),
        None => names.to_vec(),
    };
    for line in lines {
        writeln!(out, "{line}")?;
    }
    Ok(())
}

fn columns(names: &[String], width: usize) -> Vec<String> {
    let longest = names.iter().map(|n| n.chars().count()).max().unwrap_or(0);
    let cell = longest + 2;
    let across = ((width + 2) / cell).max(1);
    let down = names.len().div_ceil(across);
    (0..down)
        .map(|row| {
            let cells = names.iter().skip(row).step_by(down);
            let line: String = cells.map(|name| format!("{name:cell$}")).collect();
            line.trim_end().to_string()
        })
        .collect()
}

/// IDs and the files they are for. Only the IDs when not on a terminal.
pub fn ids_and_files(rows: &[(String, &str)]) -> io::Result<()> {
    let mut out = anstream::stdout().lock();
    let width = id_width(rows);
    for (id, file) in rows {
        if io::stdout().is_terminal() {
            writeln!(out, "{id:width$}  {DIM}{file}{DIM:#}")?;
        } else {
            writeln!(out, "{id}")?;
        }
    }
    Ok(())
}

/// Width of the longest ID, in characters as `format!` pads.
fn id_width(rows: &[(String, &str)]) -> usize {
    rows.iter()
        .map(|(id, _)| id.chars().count())
        .max()
        .unwrap_or(0)
}

/// Print a unified diff.
pub fn diff(text: &str) -> io::Result<()> {
    let mut out = anstream::stdout().lock();
    for line in text.split_inclusive('\n') {
        let style = match line.as_bytes() {
            [b'+', b'+', b'+', ..] | [b'-', b'-', b'-', ..] => BOLD,
            [b'+', ..] => AnsiColor::Green.on_default(),
            [b'-', ..] => AnsiColor::Red.on_default(),
            [b'@', ..] => AnsiColor::Cyan.on_default(),
            _ => Style::new(),
        };
        let content = line.trim_end_matches(['\r', '\n']);
        let end = &line[content.len()..];
        write!(out, "{style}{content}{style:#}{end}")?;
    }
    Ok(())
}

/// `1 section`, `2 sections`.
pub fn count(n: usize, noun: &str) -> String {
    format!("{n} {noun}{}", if n == 1 { "" } else { "s" })
}

/// `a`, `a and b`, `a, b and c`; only the number when there are more.
pub fn summary(names: &[&str], noun: &str) -> String {
    match names {
        [one] => (*one).to_string(),
        [first @ .., last] if first.len() < 3 => format!("{} and {last}", first.join(", ")),
        _ => count(names.len(), noun),
    }
}

/// A path for people to read, with the home directory as `~`.
pub fn path(path: &Path) -> String {
    let home = std::env::home_dir().filter(|home| home.parent().is_some());
    match home.and_then(|home| path.strip_prefix(home).ok()) {
        Some(rest) if !cfg!(windows) => Path::new("~").join(rest).display().to_string(),
        _ => path.display().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_read_downwards_and_fit() {
        let names = ["a", "bb", "ccc", "d", "e"].map(String::from);
        assert_eq!(columns(&names, 80), ["a    bb   ccc  d    e"]);
        assert_eq!(columns(&names, 13), ["a    ccc  e", "bb   d"]);
        assert_eq!(columns(&names, 1), names);
        assert!(columns(&[], 80).is_empty());
    }

    #[test]
    fn table_columns_are_as_wide_as_their_widest_cell_in_characters() {
        let heading = ["Größe", "名前", ""];
        let rows = [["a", "éé", ""].map(String::from)];
        assert_eq!(column_width(heading, &rows, 0), 5);
        assert_eq!(column_width(heading, &rows, 1), 2);
        let rows = [["longer", "ééé", ""].map(String::from)];
        assert_eq!(column_width(heading, &rows, 0), 6);
        assert_eq!(column_width(heading, &rows, 1), 3);
    }

    #[test]
    fn id_column_is_as_wide_as_the_longest_id_in_characters() {
        let rows = [("größe".to_string(), "a"), ("abc".to_string(), "b")];
        assert_eq!(id_width(&rows), 5);
        assert_eq!(id_width(&[]), 0);
    }

    #[test]
    fn summaries_name_a_few_and_count_many() {
        assert_eq!(summary(&["a"], "template"), "a");
        assert_eq!(summary(&["a", "b"], "template"), "a and b");
        assert_eq!(summary(&["a", "b", "c"], "template"), "a, b and c");
        assert_eq!(summary(&["a"; 4], "template"), "4 templates");
        assert_eq!(count(1, "error"), "1 error");
    }
}
