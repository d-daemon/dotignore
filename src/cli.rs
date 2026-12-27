use crate::ai::{self, AiTool};
use crate::completions;
use crate::config;
use crate::index::{self, Store};
use crate::self_update;
use crate::source::{self, Updated};
use crate::tools::{self, Tool};
use crate::ui::{self, Mark};
use crate::writer::{self, InstalledSection, Section, normalized_body, unified_diff};
use clap::error::{ContextKind, ErrorKind};
use clap::{Args, CommandFactory, FromArgMatches, Parser, Subcommand};
use clap_complete::Shell;
use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::io::{self, BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::{Duration, SystemTime};

const AFTER_HELP: &str = "\
Examples:
  ign add python macos          create or update .gitignore
  ign add node --dry-run        preview the change
  ign list --all                show every template
  ign init tool docker npm      create .dockerignore and .npmignore

Settings, aliases and bundles: ign config --help
Documentation: https://d-daemon.github.io/dotignore/

Environment:
  IGN_NO_AUTO_UPDATE=1          don't refresh templates automatically
  IGN_NO_SELF_UPDATE=1          don't look for new versions of ign
  NO_COLOR=1                    don't use colors

Exit status:
  0 success, 1 failure, 2 usage error, 3 not found";

#[derive(Parser)]
#[command(
    name = "ign",
    version,
    about = "Create and manage .gitignore and other ignore files from ready-made templates",
    styles = ui::HELP,
    after_help = AFTER_HELP,
    subcommand_required = true,
    arg_required_else_help = true
)]
struct Cli {
    /// Never use the network
    #[arg(long, global = true)]
    offline: bool,
    #[command(subcommand)]
    command: Cmd,
}

/// Shared target flags, flattened into every command that reads or writes an ignore file.
#[derive(Args, Clone)]
struct TargetArgs {
    /// Target Git's global excludes file
    #[arg(short, long, conflicts_with = "file")]
    global: bool,
    /// Write to a specific ignore file
    #[arg(long, value_name = "PATH")]
    file: Option<PathBuf>,
}

#[derive(Args)]
struct AddArgs {
    /// Templates to add
    #[arg(required = true)]
    templates: Vec<String>,
    /// Write to standard output only
    #[arg(short, long, conflicts_with_all = ["global", "file", "append", "force", "dry_run"])]
    print: bool,
    #[command(flatten)]
    target: TargetArgs,
    /// Update an existing file without asking
    #[arg(long, conflicts_with = "force")]
    append: bool,
    /// Overwrite the file, discarding its current contents
    #[arg(long)]
    force: bool,
    /// Show the change without writing it
    #[arg(long)]
    dry_run: bool,
}

#[derive(Args)]
struct RemoveArgs {
    /// Installed section IDs to remove
    #[arg(required = true)]
    templates: Vec<String>,
    #[command(flatten)]
    target: TargetArgs,
    /// Show the change without writing it
    #[arg(long)]
    dry_run: bool,
}

#[derive(Args)]
struct ListArgs {
    #[command(flatten)]
    target: TargetArgs,
    /// List the available templates instead
    #[arg(long)]
    all: bool,
    /// List bundled ai:<tool> IDs
    #[arg(long, conflicts_with = "all")]
    ai: bool,
    /// List bundled tool:<name> IDs
    #[arg(long, conflicts_with_all = ["all", "ai"])]
    tools: bool,
}

#[derive(Args)]
struct DiffArgs {
    /// Optional installed section ID filter
    templates: Vec<String>,
    #[command(flatten)]
    target: TargetArgs,
}

#[derive(Args)]
struct StatusArgs {
    #[command(flatten)]
    target: TargetArgs,
}

#[derive(Args)]
struct UpdateArgs {
    /// Refresh templates only
    #[arg(long, conflicts_with = "self_only")]
    templates_only: bool,
    /// Update the ign binary only
    #[arg(long)]
    self_only: bool,
}

#[derive(Args)]
struct DoctorArgs {
    /// Also check GitHub Releases for a newer ign
    #[arg(long)]
    network: bool,
    #[command(flatten)]
    target: TargetArgs,
}

#[derive(Subcommand)]
enum Cmd {
    /// Add templates to an ignore file
    Add(AddArgs),
    /// Remove templates from an ignore file
    Remove(RemoveArgs),
    /// List what is installed or available
    List(ListArgs),
    /// Compare installed sections with the current templates
    Diff(DiffArgs),
    /// Show versions, settings and the state of an ignore file
    Status(StatusArgs),
    /// Update the templates and ign itself
    Update(UpdateArgs),
    /// Find templates by name
    Search { query: String },
    /// Change settings, aliases and bundles
    Config {
        #[command(subcommand)]
        action: ConfigCmd,
    },
    /// Print a shell completion script
    Completions { shell: Shell },
    /// Look for problems with the installation
    Doctor(DoctorArgs),
    /// Set up completions, or ignore files for AI and other tools
    Init {
        #[command(subcommand)]
        action: InitCmd,
    },
    /// Write man pages into a directory
    #[command(hide = true)]
    Man { dir: PathBuf },
}

#[derive(Subcommand)]
enum InitCmd {
    /// Print or install a shell completion script
    Completions(InitCompletionsArgs),
    /// Create ignore files for AI tools
    Ai(InitAiArgs),
    /// Create ignore files for tools such as Docker, npm or Prettier
    Tool(InitToolArgs),
}

#[derive(Args)]
struct InitCompletionsArgs {
    /// Shell to generate for (defaults to $SHELL)
    shell: Option<Shell>,
    /// Write the script to the shell's completion directory
    #[arg(long)]
    install: bool,
    /// Show what --install would change without writing
    #[arg(long)]
    dry_run: bool,
    /// Change files that already exist
    #[arg(long)]
    force: bool,
}

#[derive(Args)]
struct InitAiArgs {
    /// Tool to include, repeatable (`claude` or `ai:claude`)
    #[arg(long, value_name = "TOOL", value_parser = parse_ai_tool)]
    tool: Vec<AiTool>,
    /// Select every bundled tool
    #[arg(long, conflicts_with = "tool")]
    all: bool,
    #[command(flatten)]
    write: WriteArgs,
}

#[derive(Args)]
struct InitToolArgs {
    /// Tools to create files for, such as `docker`, `tool:docker` or `.dockerignore`
    #[arg(required = true, value_name = "TOOL", value_parser = parse_tool)]
    tools: Vec<&'static Tool>,
    #[command(flatten)]
    write: WriteArgs,
}

/// How `init ai` and `init tool` treat the files they create.
#[derive(Args)]
struct WriteArgs {
    /// Update existing files without asking
    #[arg(long, conflicts_with = "force")]
    append: bool,
    /// Overwrite existing files, discarding their current contents
    #[arg(long)]
    force: bool,
    /// Show the changes without writing
    #[arg(long)]
    dry_run: bool,
}

fn parse_tool(name: &str) -> Result<&'static Tool, String> {
    tools::parse_tool(name).ok_or_else(|| {
        if name.to_lowercase().contains("netlify") {
            return "Netlify has no ignore file; it publishes everything in the publish directory"
                .into();
        }
        let known: Vec<_> = tools::TOOLS.iter().map(|t| t.name).collect();
        format!("unknown tool; use {}", known.join(", "))
    })
}

fn parse_ai_tool(name: &str) -> Result<AiTool, String> {
    ai::parse_tool(name).ok_or_else(|| {
        let known = ai::DEFAULT_TOOLS.join(", ");
        format!("unknown AI tool; use {known}")
    })
}

#[derive(Subcommand)]
enum ConfigCmd {
    /// Write a starter config file
    Init {
        /// Replace an existing file
        #[arg(long)]
        force: bool,
    },
    /// Print the location of the config file
    Path,
    /// Keep the config in another file, creating it if needed
    SetPath { file: PathBuf },
    /// Go back to the default location
    ResetPath,
    /// Print the config file
    Show,
    /// List built-in aliases and yours
    Aliases,
    /// Change a setting
    #[command(after_help = "\
Keys:
  offline               true or false
  update.auto           true or false
  update.max_age_days   days between automatic refreshes, at least 1
  update.check_self     true or false (check GitHub Releases for a newer ign)
  update.self_auto      true or false (whether `ign update` also self-updates)
  ai.tools              one or more of: ai, claude, gemini, codeium, copilot, cursor
  aliases.<NAME>        one template, ai:<tool> or tool:<name>
  bundles.<NAME>        one or more template names, aliases, ai: or tool: IDs

Examples:
  ign config set offline true
  ign config set update.max_age_days 14
  ign config set update.check_self false
  ign config set update.self_auto false
  ign config set ai.tools claude cursor
  ign config set aliases.mycl ai:claude
  ign config set bundles.desktop windows macos linux vscode intellij")]
    Set {
        key: String,
        #[arg(required = true)]
        values: Vec<String>,
    },
    /// Remove a setting
    Unset {
        /// A key listed in `ign config set --help`
        key: String,
    },
}

/// Why a command failed; each kind has its own exit status.
#[derive(Debug)]
pub enum Failure {
    Run(String),
    Usage(String),
    NotFound,
    /// Already reported; only sets the exit status.
    Silent(u8),
}

impl Failure {
    fn message(self) -> String {
        match self {
            Self::Run(m) | Self::Usage(m) => m,
            Self::NotFound => "not found".into(),
            Self::Silent(code) => format!("exit status {code}"),
        }
    }
}

impl From<io::Error> for Failure {
    fn from(e: io::Error) -> Self {
        Self::Run(e.to_string())
    }
}

pub fn run() -> ExitCode {
    let parsed = command()
        .try_get_matches()
        .and_then(|m| Cli::from_arg_matches(&m));
    let cli = match parsed {
        Ok(cli) => cli,
        Err(e) => {
            // Positional shorthand (`ign python`) was removed in Issue #9.
            // Only a bad *top-level* verb gets the migration hint; nested ones
            // (`ign config foo`) and all other errors keep clap's behaviour.
            if e.kind() == ErrorKind::InvalidSubcommand {
                let args: Vec<String> = env::args_os()
                    .skip(1)
                    .map(|a| a.to_string_lossy().into_owned())
                    .collect();
                let invalid = e
                    .context()
                    .find(|(kind, _)| *kind == ContextKind::InvalidSubcommand)
                    .map(|(_, value)| value.to_string());
                let first = args.iter().find(|a| !a.starts_with('-'));
                if let Some(first) = first.filter(|f| {
                    Some(*f) == invalid.as_ref() && command().find_subcommand(f).is_none()
                }) {
                    ui::error(&format!("'{first}' is not a command"));
                    ui::tip(format!("use `ign add {}`", args.join(" ")));
                    return ExitCode::from(2);
                }
            }
            e.exit();
        }
    };
    match dispatch(cli) {
        Ok(()) => ExitCode::SUCCESS,
        // A closed pipe, as in `ign list | head`, is not an error.
        Err(Failure::Run(m)) if m.contains("Broken pipe") => ExitCode::SUCCESS,
        Err(Failure::Run(m)) => {
            ui::error(&m);
            ExitCode::from(1)
        }
        Err(Failure::Usage(m)) => {
            ui::error(&m);
            ExitCode::from(2)
        }
        Err(Failure::NotFound) => ExitCode::from(3),
        Err(Failure::Silent(code)) => ExitCode::from(code),
    }
}

fn command() -> clap::Command {
    let store = source::embedded();
    let short = store.commit.get(..7).unwrap_or("unknown");
    Cli::command().long_version(format!(
        "{} (embedded templates {short})",
        env!("CARGO_PKG_VERSION")
    ))
}

/// Read before any network use: a broken config must not be treated as online.
fn settings() -> Result<config::Config, Failure> {
    config::load().map_err(Failure::Run)
}

/// Whether an environment variable is set to something.
fn env_flag_set(name: &str) -> bool {
    env::var_os(name).is_some_and(|v| !v.is_empty())
}

/// The current store, refreshed first when it is due and the settings allow.
fn store(offline: bool, config: &config::Config) -> Store {
    let store = source::load();
    let disabled = env_flag_set("IGN_NO_AUTO_UPDATE");
    if offline || config.offline || disabled || !source::needs_refresh(&store, &config.update) {
        return store;
    }
    let Some(dir) = source::cache_dir() else {
        return store;
    };
    match source::update(source::URL, &dir, Duration::from_secs(3)) {
        Ok(Updated::Fresh(_)) => source::load(),
        Ok(Updated::Unchanged) => store,
        Err(e) => {
            ui::warning(format!(
                "could not refresh templates, using the local copy ({e})"
            ));
            store
        }
    }
}

fn dispatch(cli: Cli) -> Result<(), Failure> {
    let offline = cli.offline;
    let mut out = io::stdout().lock();
    match cli.command {
        Cmd::Add(args) => add(args, offline),
        Cmd::Remove(args) => remove(args),
        Cmd::List(args) => list(args, offline),
        Cmd::Diff(args) => diff(args, offline),
        Cmd::Search { query } => {
            let store = store(offline, &settings()?);
            let hits = store.search(&query);
            if hits.is_empty() {
                ui::error(&format!("no template name contains '{query}'"));
                return Err(Failure::NotFound);
            }
            let names: Vec<_> = hits.iter().map(|t| t.name.clone()).collect();
            Ok(ui::names(&names)?)
        }
        Cmd::Status(args) => status(args, offline),
        Cmd::Update(args) => update(args, offline),
        Cmd::Doctor(args) => doctor(args, offline),
        Cmd::Config { action } => configure(action),
        Cmd::Completions { shell } => Ok(out.write_all(&completion_script(shell))?),
        Cmd::Init { action } => match action {
            InitCmd::Completions(args) => init_completions(args),
            InitCmd::Ai(args) => init_ai(args),
            InitCmd::Tool(args) => init_tool(args),
        },
        Cmd::Man { dir } => {
            fs::create_dir_all(&dir)?;
            clap_mangen::generate_to(command(), &dir)?;
            Ok(())
        }
    }
}

/// Built in memory so a closed pipe cannot panic.
fn completion_script(shell: Shell) -> Vec<u8> {
    let mut script = Vec::new();
    clap_complete::generate(shell, &mut command(), "ign", &mut script);
    if shell == Shell::PowerShell {
        // `ign` is not a built-in alias, but remove one in case a profile defines it.
        script.extend(b"Remove-Item Alias:ign -Force -ErrorAction SilentlyContinue\n");
    }
    script
}

fn location() -> Result<config::Location, Failure> {
    config::location()
        .map_err(Failure::Run)?
        .ok_or_else(|| Failure::Run("cannot locate the home directory".into()))
}

fn read_config(path: &Path) -> Result<Option<String>, Failure> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(Failure::Run(format!("cannot read {}: {e}", path.display()))),
    }
}

fn write_config(path: &Path, text: &str) -> Result<(), Failure> {
    writer::write_atomic(path, text.as_bytes())
        .map_err(|e| Failure::Run(format!("cannot write {}: {e}", path.display())))
}

fn configure(action: ConfigCmd) -> Result<(), Failure> {
    match action {
        ConfigCmd::Init { force } => {
            let path = location()?.path;
            if !force && path.exists() {
                return Err(Failure::Usage(ui::with_tip(
                    format!("{} already exists", ui::path(&path)),
                    "pass --force to replace it",
                )));
            }
            write_config(&path, config::TEMPLATE)?;
            ui::success(format!("Created {}", ui::path(&path)));
        }
        ConfigCmd::Path => writeln!(io::stdout(), "{}", location()?.path.display())?,
        ConfigCmd::SetPath { file } => {
            let path = config::set_path(&file).map_err(Failure::Run)?;
            ui::success(format!("Config file is now {}", ui::path(&path)));
        }
        ConfigCmd::ResetPath => {
            config::reset_path().map_err(Failure::Run)?;
            let path = location()?.path;
            ui::success(format!("Config file is now {}", ui::path(&path)));
        }
        ConfigCmd::Show => {
            let path = location()?.path;
            match read_config(&path)? {
                Some(text) => io::stdout().write_all(text.as_bytes())?,
                None => {
                    ui::note(format!("no config file at {}", ui::path(&path)));
                    ui::tip("run `ign config init` to create one");
                }
            }
        }
        ConfigCmd::Aliases => list_aliases()?,
        ConfigCmd::Set { key, values } => {
            let key = config::Key::parse(&key).map_err(Failure::Usage)?;
            let path = location()?.path;
            let existing = read_config(&path)?;
            let created = existing.is_none();
            let text = existing.unwrap_or_else(|| config::TEMPLATE.into());
            check_name_is_free(&key, &text, created)?;
            let next = config::set(&text, &key, &values)
                .map_err(|e| Failure::Run(format!("{}: {e}", path.display())))?;
            check_targets(&key, &values, &next)?;
            write_config(&path, &next)?;
            ui::success(format!("Set {key} in {}", ui::path(&path)));
            if let config::Key::Alias(name) | config::Key::Bundle(name) = &key {
                let name = name.to_lowercase();
                if name == "help" || command().find_subcommand(&name).is_some() {
                    ui::note(format!(
                        "'{name}' is also a command; use it as `ign add {name}`"
                    ));
                }
            }
        }
        ConfigCmd::Unset { key } => {
            let key = config::Key::parse(&key).map_err(Failure::Usage)?;
            let path = location()?.path;
            let text = read_config(&path)?.unwrap_or_default();
            let next = config::unset(&text, &key)
                .map_err(|e| Failure::Run(format!("{}: {e}", path.display())))?
                .ok_or_else(|| Failure::Run(format!("{key} is not set")))?;
            write_config(&path, &next)?;
            ui::success(format!("Removed {key} from {}", ui::path(&path)));
        }
    }
    Ok(())
}

/// An alias and a bundle cannot share a name. `created` when `text` is the starter
/// file, whose bundle the user may not know about.
fn check_name_is_free(key: &config::Key, text: &str, created: bool) -> Result<(), Failure> {
    // A broken config is reported when the setting is made.
    let Ok(config) = config::parse(text) else {
        return Ok(());
    };
    let (name, kind, table) = match key {
        config::Key::Alias(name) if config.bundles.contains_key(&name.to_lowercase()) => {
            (name, "a bundle", "bundles")
        }
        config::Key::Bundle(name) if config.aliases.contains_key(&name.to_lowercase()) => {
            (name, "an alias", "aliases")
        }
        _ => return Ok(()),
    };
    let (place, first) = if created {
        ("the starter config", "`ign config init` and ")
    } else {
        ("your config", "")
    };
    Err(Failure::Run(ui::with_tip(
        format!("'{name}' is already {kind} in {place}"),
        format!("use another name, or run {first}`ign config unset {table}.{name}` first"),
    )))
}

/// The aliases in effect: the user's replace built-ins of the same name.
fn list_aliases() -> Result<(), Failure> {
    let mut all: BTreeMap<String, (String, &str)> = index::builtin_aliases()
        .map(|(name, target)| (name.into(), (target.into(), "built-in")))
        .collect();
    for (name, target) in settings()?.aliases {
        let source = if all.contains_key(&name) {
            "yours (overrides built-in)"
        } else {
            "yours"
        };
        all.insert(name, (target, source));
    }
    let rows: Vec<_> = all
        .iter()
        .map(|(name, (target, source))| [name.as_str(), target.as_str(), *source].map(String::from))
        .collect();
    Ok(ui::table(["ALIAS", "TEMPLATE", "SOURCE"], &rows)?)
}

/// Refuse an alias or bundle naming a template or AI pattern that does not exist.
fn check_targets(key: &config::Key, values: &[String], next: &str) -> Result<(), Failure> {
    // Bundles do not nest and aliases do not chain, so a value is checked without
    // the user's bundles, and an alias target without the user's aliases too.
    let aliases = match key {
        config::Key::Alias(_) => BTreeMap::new(),
        config::Key::Bundle(_) => config::parse(next).map_err(Failure::Run)?.aliases,
        _ => return Ok(()),
    };
    let config = config::Config {
        aliases,
        ..Default::default()
    };
    match resolve_sections(values, &config, &source::load()) {
        (_, true) => Err(Failure::NotFound),
        _ => Ok(()),
    }
}

/// The bundled patterns with this `ai:<tool>` or `tool:<name>` ID.
fn bundled(id: &str) -> Option<Section> {
    ai::resolve(id).or_else(|| tools::by_id(id).map(Tool::section))
}

/// An `ai:<tool>` or `tool:<name>` query, or a user alias for one.
/// `Store::resolve_with` does the same for templates.
fn resolve_bundled(query: &str, aliases: &BTreeMap<String, String>) -> Option<Section> {
    bundled(query).or_else(|| bundled(aliases.get(&query.to_lowercase())?))
}

/// Resolve template names, bundles, aliases and `ai:<tool>` IDs to sections,
/// each once. Unknown names are reported on stderr, and make the flag true.
fn resolve_sections(
    queries: &[String],
    config: &config::Config,
    store: &Store,
) -> (Vec<Section>, bool) {
    let mut sections: Vec<Section> = Vec::new();
    let mut missing = false;
    for (query, bundle) in config.expand(queries) {
        let section = if let Some(section) = resolve_bundled(query, &config.aliases) {
            section
        } else if let Some(found) = store.resolve_with(query, &config.aliases) {
            let id = found.template.name.clone();
            if !found.others.is_empty() {
                let others: Vec<_> = found.others.iter().map(|t| t.name.as_str()).collect();
                ui::note(format!(
                    "using {id}; '{query}' could also mean {}",
                    others.join(", ")
                ));
            }
            Section {
                id,
                body: found.template.content.clone(),
            }
        } else {
            missing = true;
            if bundle.is_none() && query.eq_ignore_ascii_case("ai") {
                explain_missing_ai_bundle();
                continue;
            }
            let origin = bundle.map(|b| format!(" (in your bundle '{b}')"));
            ui::error(&format!(
                "no template named '{query}'{}",
                origin.unwrap_or_default()
            ));
            if let Some(target) = config.aliases.get(&query.to_lowercase()) {
                ui::tip(format!("your alias '{query}' points to '{target}'"));
            }
            // Also helps with a prefix that is not part of the name.
            let name = query.rsplit(':').next().unwrap_or(query);
            let hits = store.search(name);
            if name.is_empty() || hits.is_empty() {
                ui::tip("run `ign list --all` to see every template");
            } else {
                let names: Vec<_> = hits.iter().take(5).map(|t| t.name.as_str()).collect();
                ui::tip(format!("did you mean {}?", names.join(", ")));
            }
            continue;
        };
        if !sections.iter().any(|s| s.id == section.id) {
            sections.push(section);
        }
    }
    (sections, missing)
}

/// `ai` is a bundle of the starter config, not a template, so similar template
/// names would be no help.
fn explain_missing_ai_bundle() {
    let no_file = matches!(config::location(), Ok(Some(l)) if !l.path.exists());
    if no_file {
        ui::error("'ai' is a bundle in the config file, which does not exist yet");
        ui::tip("run `ign config init` to create it, then `ign add ai`");
    } else {
        ui::error("'ai' is not a template, and your config has no bundle with that name");
    }
    ui::tip("or name the sections you want, as in `ign add ai:ai ai:claude`");
}

/// Whether two section IDs are the same. Case matters except in bundled IDs.
fn same_id(a: &str, b: &str) -> bool {
    a == b || (is_bundled(a) && a.eq_ignore_ascii_case(b))
}

fn is_bundled(id: &str) -> bool {
    let lower = id.to_ascii_lowercase();
    lower.starts_with("ai:") || lower.starts_with("tool:")
}

/// The installed sections that `queries` name, each once. Installed IDs are tried
/// first, so a section whose template is gone upstream can still be named. Any
/// query without an installed section fails the whole call. Never refreshes.
fn resolve_installed_ids(
    queries: &[String],
    installed: &[InstalledSection],
    config: &config::Config,
) -> Result<Vec<String>, Failure> {
    let find = |id: &str| {
        let exact = installed.iter().find(|s| s.id == id);
        exact.or_else(|| installed.iter().find(|s| same_id(&s.id, id)))
    };
    let mut store = None;
    let mut ids: Vec<String> = Vec::new();
    let mut missing = false;
    for (query, _) in config.expand(queries) {
        let mut wanted = query.to_string();
        let mut found = find(query);
        if found.is_none() {
            let id = resolve_bundled(query, &config.aliases)
                .map(|s| s.id)
                .or_else(|| {
                    store
                        .get_or_insert_with(source::load)
                        .resolve_with(query, &config.aliases)
                        .map(|m| m.template.name.clone())
                });
            if let Some(id) = id {
                found = find(&id);
                wanted = id;
            }
        }
        match found {
            Some(s) if ids.contains(&s.id) => {}
            Some(s) => ids.push(s.id.clone()),
            None => {
                missing = true;
                ui::error(&format!("no section '{wanted}' is installed"));
            }
        }
    }
    if missing {
        ui::tip("run `ign list` to see the installed sections");
        return Err(Failure::NotFound);
    }
    Ok(ids)
}

/// The text of an ignore file; `None` when it does not exist. Text that is not
/// UTF-8 is an error unless the caller is about to discard it.
fn read_target(path: &Path, allow_non_utf8: bool) -> Result<Option<String>, Failure> {
    let shown = path.display();
    match fs::read(path) {
        Ok(bytes) => match String::from_utf8(bytes) {
            Ok(text) => Ok(Some(text)),
            Err(e) if allow_non_utf8 => {
                Ok(Some(String::from_utf8_lossy(e.as_bytes()).into_owned()))
            }
            Err(_) => Err(Failure::Run(format!(
                "{shown} is not UTF-8 text; it was left unchanged"
            ))),
        },
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(Failure::Run(format!("cannot read {shown}: {e}"))),
    }
}

fn write_target(path: &Path, text: &str) -> Result<(), Failure> {
    writer::write_atomic(path, text.as_bytes())
        .map_err(|e| Failure::Run(format!("cannot write {}: {e}", path.display())))
}

fn add(args: AddArgs, offline: bool) -> Result<(), Failure> {
    let config = settings()?;
    let store = store(offline, &config);
    let (sections, missing) = resolve_sections(&args.templates, &config, &store);
    // All or nothing: one unknown name writes nothing.
    if missing {
        return Err(Failure::NotFound);
    }

    if args.print {
        let text = writer::merge("", &sections).map_err(Failure::Run)?;
        io::stdout().write_all(text.as_bytes())?;
        return Ok(());
    }

    let path = target_path(&args.target)?;
    let shown = path.display().to_string();
    for tool in sections.iter().filter_map(|s| tools::by_id(&s.id)) {
        // `ends_with` also allows `web.Dockerfile.dockerignore`.
        if !shown.ends_with(tool.filename) {
            ui::warning(format!(
                "{} is written for {}, not {shown}",
                tool.id(),
                tool.filename
            ));
            ui::tip(format!("use `ign init tool {}`", tool.name));
        }
    }
    let existing = read_target(&path, args.force)?;
    let before = existing.as_deref().unwrap_or_default();
    let base = if args.force { "" } else { before };
    let mut next = writer::merge(base, &sections).map_err(Failure::Run)?;
    if existing.as_ref() == Some(&next) {
        ui::success(format!("{shown} is already up to date"));
        return Ok(());
    }
    if args.dry_run {
        let diff = unified_diff(&shown, &shown, before, &next);
        ui::diff(&diff)?;
        return Ok(());
    }
    if existing.is_some() && !args.append && !args.force {
        match ask(&shown)? {
            'a' => {}
            'o' => next = writer::merge("", &sections).map_err(Failure::Run)?,
            'p' => {
                io::stdout().write_all(before.as_bytes())?;
                return Ok(());
            }
            _ => return Err(Failure::Run(format!("cancelled; {shown} was not changed"))),
        }
    }
    write_target(&path, &next)?;
    let verb = if existing.is_some() {
        "Updated"
    } else {
        "Created"
    };
    let names: Vec<_> = sections.iter().map(|s| s.id.as_str()).collect();
    let names = ui::summary(&names, "template");
    ui::success(format!("{verb} {shown} with {names}"));
    Ok(())
}

fn remove(args: RemoveArgs) -> Result<(), Failure> {
    let config = settings()?;
    let path = target_path(&args.target)?;
    let shown = path.display().to_string();
    let text = read_target(&path, false)?.unwrap_or_default();
    let installed = writer::installed(&text).map_err(Failure::Run)?;
    let resolved = resolve_installed_ids(&args.templates, &installed, &config)?;
    let ids: Vec<&str> = resolved.iter().map(String::as_str).collect();
    let next = writer::remove(&text, &ids).map_err(Failure::Run)?;
    if args.dry_run {
        let diff = unified_diff(&shown, &shown, &text, &next);
        ui::diff(&diff)?;
        return Ok(());
    }
    write_target(&path, &next)?;
    let names = ui::summary(&ids, "section");
    ui::success(format!("Removed {names} from {shown}"));
    Ok(())
}

fn list(args: ListArgs, offline: bool) -> Result<(), Failure> {
    let config = settings()?;
    if args.ai {
        let files = ai::files();
        let mut rows: Vec<_> = files.iter().map(|(t, f)| (t.id().into(), *f)).collect();
        rows.sort();
        ui::ids_and_files(&rows)?;
    } else if args.tools {
        let mut rows: Vec<_> = tools::TOOLS.iter().map(|t| (t.id(), t.filename)).collect();
        rows.sort();
        ui::ids_and_files(&rows)?;
    } else if args.all {
        // One name per line when piped: scripts/update-templates.sh counts them.
        let store = store(offline, &config);
        let names: Vec<_> = store.templates.iter().map(|t| t.name.clone()).collect();
        ui::names(&names)?;
    } else {
        let path = target_path(&args.target)?;
        let text = read_target(&path, false)?;
        let exists = text.is_some();
        let sections = writer::installed(&text.unwrap_or_default()).map_err(Failure::Run)?;
        if sections.is_empty() {
            let shown = ui::path(&path);
            ui::note(if exists {
                format!("{shown} has no sections from ign")
            } else {
                format!("{shown} does not exist")
            });
            ui::tip("add templates with `ign add`, or list them with `ign list --all`");
        }
        let mut out = io::stdout().lock();
        for s in sections {
            writeln!(out, "{}", s.id)?;
        }
    }
    Ok(())
}

/// What a section would hold if it were added now, normalized for comparison.
/// `None` when no such template exists any more.
fn desired_body(id: &str, store: &Store) -> Option<String> {
    if is_bundled(id) {
        return bundled(id).map(|s| normalized_body(&s.body));
    }
    let template = store.templates.iter().find(|t| t.name == id)?;
    Some(normalized_body(&template.content))
}

/// IDs of the managed sections in `text` that differ from the current templates,
/// in file order. Sections without a current template are skipped.
pub fn drifted_sections(text: &str, store: &Store) -> Result<Vec<String>, Failure> {
    Ok(writer::installed(text)
        .map_err(Failure::Run)?
        .into_iter()
        .filter(|s| {
            desired_body(&s.id, store).is_some_and(|desired| desired != normalized_body(&s.body))
        })
        .map(|s| s.id)
        .collect())
}

fn diff(args: DiffArgs, offline: bool) -> Result<(), Failure> {
    let config = settings()?;
    let path = target_path(&args.target)?;
    let shown = path.display();
    let text = read_target(&path, false)?.unwrap_or_default();
    let mut selected = writer::installed(&text).map_err(Failure::Run)?;
    if !args.templates.is_empty() {
        let ids = resolve_installed_ids(&args.templates, &selected, &config)?;
        selected.retain(|s| ids.contains(&s.id));
    }
    if selected.is_empty() {
        ui::note(format!("{shown} has no sections to compare"));
        return Ok(());
    }
    let store = store(offline, &config);
    let mut current = true;
    for s in selected {
        let Some(desired) = desired_body(&s.id, &store) else {
            ui::warning(format!("there is no template '{}' any more", s.id));
            current = false;
            continue;
        };
        let body = normalized_body(&s.body);
        if body != desired {
            current = false;
            let diff = unified_diff(
                &format!("{shown} ({})", s.id),
                &format!("template ({})", s.id),
                // Newlines restored, so the diff has no "no newline" remarks.
                &format!("{body}\n"),
                &format!("{desired}\n"),
            );
            ui::diff(&diff)?;
        }
    }
    if current {
        ui::success(format!("{shown} matches the current templates"));
    }
    Ok(())
}

fn update(args: UpdateArgs, offline: bool) -> Result<(), Failure> {
    if offline {
        return Err(Failure::Usage(ui::with_tip(
            "cannot update with --offline",
            "leave out --offline",
        )));
    }
    let config = settings()?;
    if config.offline {
        return Err(Failure::Usage(ui::with_tip(
            "updates are off: offline = true in the config file",
            "run `ign config unset offline` to allow them",
        )));
    }
    let suppressed = env_flag_set("IGN_NO_SELF_UPDATE");
    let check_self = config.update.check_self && !suppressed;
    let supported = self_update::current_target().is_some();
    if args.self_only {
        return if suppressed {
            Err(Failure::Usage(
                "updating ign is turned off by IGN_NO_SELF_UPDATE".into(),
            ))
        } else if !check_self {
            Err(Failure::Usage(ui::with_tip(
                "updating ign is turned off by update.check_self = false",
                "run `ign config unset update.check_self` to allow it",
            )))
        } else if !supported {
            Err(Failure::Run(
                "no releases of ign are built for this system".into(),
            ))
        } else {
            update_self()
        };
    }
    refresh_templates()?;
    if args.templates_only || !check_self {
        Ok(())
    } else if !config.update.self_auto {
        ui::note("ign itself was not checked: update.self_auto = false");
        ui::tip("run `ign update --self-only` to update it");
        Ok(())
    } else if !supported {
        ui::note("ign itself was not checked: no releases are built for this system");
        Ok(())
    } else {
        update_self()
    }
}

fn refresh_templates() -> Result<(), Failure> {
    let dir = source::cache_dir().ok_or_else(|| Failure::Run("no cache directory".into()))?;
    match source::update(source::URL, &dir, Duration::from_secs(30)).map_err(Failure::Run)? {
        Updated::Fresh(n) => ui::success(format!("Updated the templates ({n} available)")),
        Updated::Unchanged => ui::success("Templates are up to date"),
    }
    Ok(())
}

fn update_self() -> Result<(), Failure> {
    let failed = |e| Failure::Run(format!("could not update ign: {e}"));
    let env = self_update::production_env().map_err(failed)?;
    let Some(info) = self_update::check_release(&env, None).map_err(failed)? else {
        ui::success(format!("ign is up to date ({})", env!("CARGO_PKG_VERSION")));
        return Ok(());
    };
    if let Some(reason) = self_update::blocked(&env) {
        ui::warning(format!(
            "ign {} is available, but {} was not updated: {reason}",
            info.version,
            ui::path(&env.exe)
        ));
        return Ok(());
    }
    self_update::download_and_replace(&env, &info).map_err(failed)?;
    ui::success(format!(
        "Updated ign from {} to {}",
        env!("CARGO_PKG_VERSION"),
        info.version
    ));
    Ok(())
}

/// How long ago `since` was, in the largest whole unit. A time in the future,
/// from a changed clock, counts as now.
fn age_text(since: Option<SystemTime>, now: SystemTime) -> String {
    let Some(since) = since else {
        return "never checked".into();
    };
    let (n, unit) = match now.duration_since(since).unwrap_or_default().as_secs() {
        s @ 86_400.. => (s / 86_400, "day"),
        s @ 3_600.. => (s / 3_600, "hour"),
        s @ 60.. => (s / 60, "minute"),
        _ => return "checked just now".into(),
    };
    format!("checked {} ago", ui::count(n as usize, unit))
}

/// The state of the template cache, as `status` and `doctor` report it.
struct Cache {
    dir: PathBuf,
    present: bool,
    /// When a refresh was last attempted.
    checked: Option<SystemTime>,
}

fn cache() -> Option<Cache> {
    let dir = source::cache_dir()?;
    Some(Cache {
        present: dir.join("templates.tar.gz").exists(),
        checked: fs::metadata(dir.join("checked"))
            .and_then(|m| m.modified())
            .ok(),
        dir,
    })
}

/// The path of the config file for display.
fn config_text() -> String {
    match config::location() {
        Ok(Some(location)) if location.path.exists() => ui::path(&location.path),
        Ok(Some(location)) => format!("{} (not created, using defaults)", ui::path(&location.path)),
        _ => "none".into(),
    }
}

/// What the settings allow `ign` to update, and when.
fn updates_text(config: &config::Config, offline: bool) -> String {
    let update = &config.update;
    if config.offline {
        return "off (offline = true)".into();
    }
    if offline {
        return "off (--offline)".into();
    }
    let templates = if update.auto && !env_flag_set("IGN_NO_AUTO_UPDATE") {
        format!(
            "templates every {}",
            ui::count(update.max_age_days as usize, "day")
        )
    } else {
        "templates with `ign update`".into()
    };
    let ign = if !update.check_self || env_flag_set("IGN_NO_SELF_UPDATE") {
        "ign never"
    } else if update.self_auto {
        "ign with `ign update`"
    } else {
        "ign with `ign update --self-only`"
    };
    format!("{templates}, {ign}")
}

/// The templates in use and how current they are.
fn templates_text(store: &Store, checked: Option<SystemTime>, due: bool) -> String {
    format!(
        "{} from {}, {}{}",
        store.templates.len(),
        store.commit.get(..7).unwrap_or("an unknown commit"),
        age_text(checked, SystemTime::now()),
        if due { ", refresh due" } else { "" }
    )
}

/// How many sections an ignore file has, and how many differ from their template.
fn sections_text(text: &str, store: &Store) -> Result<String, Failure> {
    let sections = writer::installed(text).map_err(Failure::Run)?.len();
    let drifted = drifted_sections(text, store)?.len();
    let sections = ui::count(sections, "section");
    Ok(match drifted {
        0 => sections,
        n => format!("{sections}, {n} changed; see `ign diff`"),
    })
}

/// Never refreshes templates; the release check is cached for a day.
fn status(args: StatusArgs, offline: bool) -> Result<(), Failure> {
    let config = settings()?;
    let store = source::load();
    let settings = &config.update;
    let cache = cache();
    let checked = cache.as_ref().and_then(|c| c.checked);
    let due = source::needs_refresh(&store, settings);
    ui::row(None, "Version", env!("CARGO_PKG_VERSION"))?;
    ui::row(None, "Templates", templates_text(&store, checked, due))?;
    ui::row(None, "Updates", updates_text(&config, offline))?;
    ui::row(None, "Config", config_text())?;
    let text = match &cache {
        Some(c) if c.present => ui::path(&c.dir),
        Some(c) => format!("{} (empty, using built-in templates)", ui::path(&c.dir)),
        None => "none".into(),
    };
    ui::row(None, "Cache", text)?;
    let path = target_path(&args.target)?;
    let text = match read_target(&path, false)? {
        Some(text) => sections_text(&text, &store)?,
        None => "does not exist".into(),
    };
    ui::row(None, "File", format!("{} ({text})", ui::path(&path)))?;

    if self_update::current_target().is_none() {
        ui::row(None, "Release", "none for this system")?;
        return Ok(());
    }
    let allowed = settings.check_self
        && !offline
        && !config.offline
        && !env_flag_set("IGN_NO_SELF_UPDATE")
        && cache.is_some();
    if allowed {
        let day = Duration::from_secs(24 * 60 * 60);
        // A slow network must not hold up a local report for long.
        match latest_release(Duration::from_secs(8), Some(day)) {
            Ok(Some(info)) => {
                let how = env::current_exe()
                    .ok()
                    .and_then(|exe| self_update::managed(&exe))
                    .unwrap_or_else(|| "run `ign update`".into());
                ui::row(
                    None,
                    "Release",
                    format!("{} is available; {how}", info.version),
                )?;
            }
            Ok(None) => ui::row(None, "Release", "up to date")?,
            Err(e) => ui::warning(format!("could not check for a new version ({e})")),
        }
    }
    Ok(())
}

fn latest_release(
    timeout: Duration,
    ttl: Option<Duration>,
) -> Result<Option<self_update::ReleaseInfo>, String> {
    let mut env = self_update::production_env()?;
    env.timeout = timeout;
    // Nothing is downloaded here, so any target will do to ask for the version.
    env.target.get_or_insert(self_update::TARGETS[0]);
    self_update::check_release(&env, ttl)
}

/// Run every check even when one fails, including on a broken config.
fn doctor(args: DoctorArgs, offline: bool) -> Result<(), Failure> {
    use Mark::{Bad, Good, Warn};
    type Report = Result<(Mark, String), String>;

    let config = config::load();
    if args.network && (offline || config.as_ref().is_ok_and(|c| c.offline)) {
        return Err(Failure::Usage(
            "--network cannot be used while offline".into(),
        ));
    }
    let store = source::load();
    let (mut errors, mut warnings) = (0, 0);
    let mut check = |name: &str, report: Report| {
        let (mark, message) = report.unwrap_or_else(|message| (Bad, message));
        match mark {
            Good => {}
            Warn => warnings += 1,
            Bad => errors += 1,
        }
        ui::row(Some(mark), name, message)
    };

    let binary = || -> Report {
        let exe = env::current_exe().map_err(|e| format!("cannot locate the binary: {e}"))?;
        let real = writer::real_path(&exe).map_err(|e| format!("cannot resolve symlink: {e}"))?;
        let mut line = format!("{} at {}", env!("CARGO_PKG_VERSION"), ui::path(&exe));
        if real != exe {
            line += &format!(", a link to {}", ui::path(&real));
        }
        let dir = real.parent().unwrap_or(Path::new("."));
        Ok(match writer::probe_writable(dir, "doctor") {
            Ok(()) => (Good, line),
            Err(e) => (Warn, format!("{line} (cannot update itself: {e})")),
        })
    };
    check("Binary", binary())?;

    let report = match &config {
        Ok(_) => Ok((Good, config_text())),
        Err(e) => Err(e.clone()),
    };
    check("Config", report)?;

    let target = || -> Report {
        let path = target_path(&args.target).map_err(Failure::message)?;
        let shown = ui::path(&path);
        let Some(text) = read_target(&path, false).map_err(Failure::message)? else {
            return Ok((Warn, format!("{shown} does not exist")));
        };
        match sections_text(&text, &store) {
            Ok(sections) => Ok((Good, format!("{shown} ({sections})"))),
            Err(e) => Err(format!("{shown}: {}", e.message())),
        }
    };
    check("File", target())?;

    let report = match cache() {
        None => (Warn, "no cache directory".into()),
        Some(cache) => {
            let due = config
                .as_ref()
                .is_ok_and(|c| source::needs_refresh(&store, &c.update));
            let text = templates_text(&store, cache.checked, due);
            if !cache.present {
                (Warn, format!("{text} (built in; run `ign update`)"))
            } else if due || cache.checked.is_none() {
                (Warn, text)
            } else {
                (Good, text)
            }
        }
    };
    check("Templates", Ok(report))?;

    let completions = || -> Report {
        let hint = "run `ign init completions --install`";
        let Ok(shell) = detect_shell(None) else {
            return Ok((
                Warn,
                "cannot tell which shell you use ($SHELL is not set)".into(),
            ));
        };
        let (path, present) = completions::locate(shell)?;
        Ok(if present {
            (Good, ui::path(&path))
        } else {
            (Warn, format!("not installed for {shell}; {hint}"))
        })
    };
    check("Completions", completions())?;

    if args.network {
        let report = if config.is_err() {
            // It may say offline = true.
            Ok((Warn, "not checked: fix the config first".into()))
        } else if source::cache_dir().is_none() {
            Ok((Warn, "no cache directory for the release check".into()))
        } else {
            match latest_release(Duration::from_secs(10), None) {
                Ok(Some(info)) => Ok((
                    Good,
                    format!("GitHub can be reached; ign {} is available", info.version),
                )),
                Ok(None) => Ok((Good, "GitHub can be reached; ign is up to date".into())),
                Err(e) => Err(format!("could not check for a new version: {e}")),
            }
        };
        check("Network", report)?;
    }
    let mut found = Vec::new();
    if errors > 0 {
        found.push(ui::count(errors, "error"));
    }
    if warnings > 0 {
        found.push(ui::count(warnings, "warning"));
    }
    let mut out = io::stdout().lock();
    if found.is_empty() {
        writeln!(out, "\nNo problems found")?;
    } else {
        writeln!(out, "\n{} found", found.join(" and "))?;
    }
    if errors > 0 {
        return Err(Failure::Silent(1));
    }
    Ok(())
}

fn detect_shell(explicit: Option<Shell>) -> Result<Shell, Failure> {
    explicit
        .or_else(Shell::from_env)
        // `$SHELL` is normally unset on Windows.
        .or(cfg!(windows).then_some(Shell::PowerShell))
        .ok_or_else(|| {
            Failure::Usage(ui::with_tip(
                "cannot tell which shell you use",
                "name it, as in `ign init completions zsh`",
            ))
        })
}

fn init_completions(args: InitCompletionsArgs) -> Result<(), Failure> {
    let shell = detect_shell(args.shell)?;
    let script = completion_script(shell);
    if !args.install {
        return Ok(io::stdout().write_all(&script)?);
    }
    let script = String::from_utf8_lossy(&script);
    let mut changes = completions::plan(shell, &script).map_err(Failure::Run)?;
    changes.retain(|change| {
        if !change.needed() {
            ui::success(format!("{} is already up to date", ui::path(&change.path)));
        }
        change.needed()
    });
    if args.dry_run {
        for change in &changes {
            let shown = change.path.display();
            let diff = unified_diff(
                &format!("{shown} (current)"),
                &format!("{shown} (init completions)"),
                &change.before,
                &change.after,
            );
            ui::diff(&diff)?;
        }
        return Ok(());
    }
    // Checked for every file first, so a refusal leaves nothing half installed.
    if let Some(change) = changes.iter().find(|c| c.exists && !args.force) {
        let shown = change.path.display();
        return Err(Failure::Run(if change.shared {
            ui::with_tip(
                format!("{shown} already exists"),
                "pass --force to change only its ign section",
            )
        } else {
            ui::with_tip(
                format!("{shown} already exists and is different"),
                "pass --force to replace it",
            )
        }));
    }
    for change in &changes {
        let shown = change.path.display();
        writer::write_atomic(&change.path, &change.bytes())
            .map_err(|e| Failure::Run(format!("cannot write {shown}: {e}")))?;
        ui::success(format!("Installed {}", ui::path(&change.path)));
    }
    if let Some(change) = changes.first() {
        let shown = change.path.display();
        match shell {
            Shell::Bash => ui::tip(format!(
                "start a new shell, or run `source {shown}`; this needs bash-completion"
            )),
            Shell::Zsh => {
                let dir = change.path.parent().unwrap_or(Path::new("."));
                ui::tip(
                    "start a new shell; if nothing completes, add this to ~/.zshrc before compinit:",
                );
                eprintln!("       fpath=({} $fpath)", dir.display());
            }
            Shell::Fish => ui::tip("start a new shell, or run `exec fish`"),
            Shell::PowerShell => ui::tip(format!("start a new shell, or run `. '{shown}'`")),
            _ => ui::tip("start a new shell"),
        }
    }
    Ok(())
}

/// First lines of an AI ignore file that `ign` creates, outside any section.
const AI_HEADER: &str = "\
# AI tool ignore defaults managed by ign (https://github.com/d-daemon/dotignore)
# Managed sections below can be refreshed with `ign init ai`.
";

fn init_ai(args: InitAiArgs) -> Result<(), Failure> {
    let tools = if args.all {
        ai::BUNDLED_TOOLS.to_vec()
    } else if !args.tool.is_empty() {
        let mut tools = Vec::new();
        for tool in args.tool {
            if !tools.contains(&tool) {
                tools.push(tool);
            }
        }
        tools
    } else {
        ask_tools()?
    };

    let files = tools
        .iter()
        .map(|tool| {
            // Each tool reads only its own file, so every file gets the baseline.
            let mut sections = vec![ai::render_section(AiTool::Ai)];
            if *tool != AiTool::Ai {
                sections.push(ai::render_section(*tool));
            }
            (tool.filename(), sections)
        })
        .collect();
    init_files(files, AI_HEADER, "init ai", &args.write)
}

fn init_tool(args: InitToolArgs) -> Result<(), Failure> {
    let mut files = Vec::new();
    for tool in args.tools {
        if !files.iter().any(|(file, _)| *file == tool.filename) {
            files.push((tool.filename, vec![tool.section()]));
        }
    }
    init_files(files, "", "init tool", &args.write)
}

/// Create or update ignore files in the current directory. `header` starts a new
/// file; `label` names the command in diffs.
fn init_files(
    files: Vec<(&str, Vec<Section>)>,
    header: &str,
    label: &str,
    args: &WriteArgs,
) -> Result<(), Failure> {
    // Settle every file before writing any, so an error or a cancelled prompt
    // changes nothing.
    let mut writes = Vec::new();
    for (shown, sections) in files {
        let path = PathBuf::from(shown);
        let existing = read_target(&path, args.force)?;
        let base = match &existing {
            _ if args.force => "",
            Some(text) => text,
            None => header,
        };
        let mut next =
            writer::merge(base, &sections).map_err(|e| Failure::Run(format!("{shown}: {e}")))?;
        if existing.as_ref() == Some(&next) {
            ui::success(format!("{shown} is already up to date"));
            continue;
        }
        if args.dry_run {
            let diff = unified_diff(
                &format!("{shown} (current)"),
                &format!("{shown} ({label})"),
                existing.as_deref().unwrap_or_default(),
                &next,
            );
            ui::diff(&diff)?;
            continue;
        }
        if existing.is_some() && !args.append && !args.force {
            match ask(shown)? {
                'a' => {}
                'o' => next = writer::merge("", &sections).map_err(Failure::Run)?,
                'p' => {
                    io::stdout().write_all(next.as_bytes())?;
                    continue;
                }
                _ => return Err(Failure::Run(format!("cancelled; {shown} was not changed"))),
            }
        }
        let verb = if existing.is_some() {
            "Updated"
        } else {
            "Created"
        };
        writes.push((verb, path, next));
    }
    for (verb, path, text) in &writes {
        write_target(path, text)?;
        ui::success(format!("{verb} {}", path.display()));
    }
    Ok(())
}

/// Let the user pick tools from a numbered list.
fn ask_tools() -> Result<Vec<AiTool>, Failure> {
    if !io::stdin().is_terminal() {
        return Err(Failure::Usage(ui::with_tip(
            "cannot ask which files to create without a terminal",
            "pass --all or --tool <name>",
        )));
    }
    let defaults = settings()?.ai.tools;
    let answers: Vec<_> = ai::files()
        .iter()
        .enumerate()
        .map(|(i, (tool, file))| {
            let ticked = defaults.iter().any(|d| d == tool.name());
            let mark = if ticked { "[x]" } else { "[ ]" };
            ((i + 1).to_string(), format!("{mark} {file}"))
        })
        .collect();
    ui::question(
        "Which AI ignore files should be created?",
        &answers,
        "Numbers, \"all\" or \"none\"",
    );
    let mut line = String::new();
    io::stdin().lock().read_line(&mut line)?;
    parse_selection(&line).map_err(Failure::Usage)
}

/// The tools picked in `ask_tools`, in the order of the list.
fn parse_selection(line: &str) -> Result<Vec<AiTool>, String> {
    let files = ai::files();
    let words: Vec<String> = line
        .split([',', ' ', '\t', '\r', '\n'])
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect();
    let mut picked = vec![false; files.len()];
    match words.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] => return Err("nothing entered; type numbers, \"all\" or \"none\"".into()),
        ["all"] => picked.fill(true),
        ["none"] => {}
        _ => {
            for word in &words {
                let slot = word
                    .parse::<usize>()
                    .ok()
                    .and_then(|n| picked.get_mut(n.checked_sub(1)?))
                    .ok_or_else(|| format!("'{word}' is not a number from 1 to {}", files.len()))?;
                *slot = true;
            }
        }
    }
    Ok(files
        .iter()
        .zip(picked)
        .filter(|(_, picked)| *picked)
        .map(|((tool, _), _)| **tool)
        .collect())
}

fn ask(label: &str) -> Result<char, Failure> {
    if !io::stdin().is_terminal() {
        return Err(Failure::Usage(ui::with_tip(
            format!("{label} already exists"),
            "pass --append to add to it, or --force to replace it",
        )));
    }
    let answers = [
        ("a", "append    add or refresh the sections"),
        ("o", "override  replace the whole file"),
        ("p", "print     show it, change nothing"),
        ("c", "cancel    change nothing"),
    ]
    .map(|(key, meaning)| (key.to_string(), meaning.to_string()));
    ui::question(&format!("{label} already exists"), &answers, "Choice");
    let mut line = String::new();
    io::stdin().lock().read_line(&mut line)?;
    Ok(match line.trim().to_lowercase().as_str() {
        "a" | "append" => 'a',
        "o" | "override" => 'o',
        "p" | "print" => 'p',
        _ => 'c',
    })
}

fn target_path(t: &TargetArgs) -> Result<PathBuf, Failure> {
    if let Some(path) = &t.file {
        Ok(path.clone())
    } else if t.global {
        global_excludes()
    } else {
        Ok(PathBuf::from(".gitignore"))
    }
}

/// `core.excludesFile` if set, otherwise Git's documented default.
fn global_excludes() -> Result<PathBuf, Failure> {
    let configured = Command::new("git")
        .args([
            "config",
            "--global",
            "--includes",
            "--path",
            "--get",
            "core.excludesFile",
        ])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim_end_matches(['\r', '\n']).to_string())
        .filter(|s| !s.is_empty());
    if let Some(path) = configured {
        return Ok(PathBuf::from(path));
    }
    config::config_home()
        .map(|d| d.join("git").join("ignore"))
        .ok_or_else(|| Failure::Run("cannot locate the home directory".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verify_cli() {
        Cli::command().debug_assert();
    }

    #[test]
    fn ages_use_the_largest_whole_unit() {
        let now = SystemTime::now();
        assert_eq!(age_text(None, now), "never checked");
        for (secs, text) in [
            (0, "just now"),
            (59, "just now"),
            (60, "1 minute ago"),
            (7_199, "1 hour ago"),
            (9 * 86_400, "9 days ago"),
        ] {
            let age = age_text(Some(now - Duration::from_secs(secs)), now);
            assert_eq!(age, format!("checked {text}"));
        }
        let future = Some(now + Duration::from_secs(99));
        assert_eq!(age_text(future, now), "checked just now");
    }

    #[test]
    fn selections_are_numbers_all_or_none() {
        use AiTool::{Ai, Claude, Cursor};
        let parse = |line| parse_selection(line);
        assert_eq!(parse("6, 1 2,1\n"), Ok(vec![Ai, Claude, Cursor]));
        assert_eq!(parse("ALL\r\n"), Ok(ai::BUNDLED_TOOLS.to_vec()));
        assert_eq!(parse("none"), Ok(vec![]));
        for bad in ["", " ,\n", "0", "7", "x", "1 all", "-1"] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
    }
}
