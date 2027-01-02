use std::fs;
use std::path::Path;
use std::process::{Command, Output, Stdio};

fn ign(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ign"))
        .args(args)
        .current_dir(dir)
        .env("HOME", dir)
        .env("XDG_CACHE_HOME", dir.join("cache"))
        .env("XDG_CONFIG_HOME", dir.join("config"))
        .env("XDG_DATA_HOME", dir.join("data"))
        .env("SHELL", "/bin/bash")
        .env("IGN_NO_AUTO_UPDATE", "1")
        .env("IGN_NO_SELF_UPDATE", "1")
        .env_remove("BASH_COMPLETION_USER_DIR")
        .env_remove("GIT_CONFIG_GLOBAL")
        .env_remove("GIT_CONFIG_COUNT")
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

#[test]
fn creates_then_refuses_to_change_without_a_flag() {
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join(".gitignore");
    assert!(ign(d.path(), &["add", "python"]).status.success());
    let first = fs::read_to_string(&file).unwrap();
    assert!(
        ign(d.path(), &["add", "python"]).status.success(),
        "no change needs no prompt"
    );
    assert_eq!(ign(d.path(), &["add", "node"]).status.code(), Some(2));
    assert_eq!(fs::read_to_string(&file).unwrap(), first);
    assert!(ign(d.path(), &["add", "node", "--append"]).status.success());
    assert!(fs::read_to_string(&file).unwrap().starts_with(&first));
}

#[test]
fn unknown_names_write_nothing_and_exit_3() {
    let d = tempfile::tempdir().unwrap();
    for args in [&["add", "python", "nope"][..], &["add", "-p", "nope"]] {
        let out = ign(d.path(), args);
        assert_eq!(out.status.code(), Some(3));
        assert!(out.stdout.is_empty());
    }
    assert!(!d.path().join(".gitignore").exists());
}

#[test]
fn flags_work_after_names_and_dry_run_writes_nothing() {
    let d = tempfile::tempdir().unwrap();
    let out = ign(d.path(), &["add", "python", "-p"]);
    assert!(String::from_utf8_lossy(&out.stdout).contains("__pycache__/"));
    assert!(
        ign(d.path(), &["add", "python", "--dry-run"])
            .status
            .success()
    );
    assert!(!d.path().join(".gitignore").exists());
}

#[test]
fn global_honours_git_config_then_xdg() {
    let d = tempfile::tempdir().unwrap();
    assert!(ign(d.path(), &["add", "-g", "macos"]).status.success());
    assert!(d.path().join("config/git/ignore").exists());
    fs::write(
        d.path().join(".gitconfig"),
        "[core]\n\texcludesFile = ~/mine\n",
    )
    .unwrap();
    assert!(ign(d.path(), &["add", "-g", "macos"]).status.success());
    assert!(d.path().join("mine").exists());
}

#[cfg(unix)]
#[test]
fn keeps_symlinks_and_permissions() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let d = tempfile::tempdir().unwrap();
    let real = d.path().join("real");
    fs::write(&real, "x\n").unwrap();
    fs::set_permissions(&real, fs::Permissions::from_mode(0o640)).unwrap();
    symlink("real", d.path().join(".gitignore")).unwrap();
    assert!(
        ign(d.path(), &["add", "python", "--append"])
            .status
            .success()
    );
    assert!(d.path().join(".gitignore").is_symlink());
    assert_eq!(
        fs::metadata(&real).unwrap().permissions().mode() & 0o777,
        0o640
    );
}

#[test]
fn reads_aliases_from_the_config_file() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path().join("config/dotignore");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("config.toml"), "[aliases]\ntf = \"Terraform\"\n").unwrap();
    let out = ign(d.path(), &["add", "-p", "tf"]);
    assert!(String::from_utf8_lossy(&out.stdout).starts_with("# >>> ign: Terraform >>>"));
    fs::write(dir.join("config.toml"), "[aliases").unwrap();
    let out = ign(d.path(), &["add", "-p", "python"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("config.toml"));
    assert_eq!(ign(d.path(), &["list"]).status.code(), Some(1));
    assert!(ign(d.path(), &["completions", "bash"]).status.success());
}

#[test]
fn config_set_and_unset_keep_comments_and_reject_bad_values() {
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("config/dotignore/config.toml");
    let set = |args: &[&str]| ign(d.path(), &[&["config", "set"], args].concat());
    assert!(set(&["aliases.tf", "Terraform"]).status.success());
    let text = fs::read_to_string(&file).unwrap();
    fs::write(
        &file,
        // Anchored to the line start: a template comment shows the same pair.
        text.replace("\ntf = \"Terraform\"", "\ntf = \"Terraform\" # infra"),
    )
    .unwrap();
    assert!(set(&["aliases.TF", "Node"]).status.success());
    assert!(set(&["offline", "true"]).status.success());
    assert!(set(&["update.max_age_days", "14"]).status.success());
    assert!(set(&["update.check_self", "false"]).status.success());
    assert!(set(&["update.self_auto", "false"]).status.success());
    let tools = set(&["ai.tools", "Claude", "CURSOR", "Claude"]);
    assert!(tools.status.success());
    // Only the values differ from the starter file; every comment stays put.
    let expected = dotignore::config::TEMPLATE
        .replace("offline = false", "offline = true")
        .replace("max_age_days = 7\n", "max_age_days = 14\n")
        .replace("\ncheck_self = true\n", "\ncheck_self = false\n")
        .replace("\nself_auto = true\n", "\nself_auto = false\n")
        .replace(
            "tools = [\"ai\", \"claude\", \"gemini\", \"codeium\", \"copilot\", \"cursor\"]",
            "tools = [\"claude\", \"cursor\"]",
        )
        .replace("[aliases]\n", "[aliases]\ntf = \"Node\" # infra\n");
    let text = fs::read_to_string(&file).unwrap();
    assert_eq!(text, expected);

    for (args, code) in [
        (&["aliases.x", "nope"][..], 3),
        (&["bundles.x", "python", "nope"], 3),
        (&["bundles.tf", "python"], 1),
        (&["offline", "maybe"], 1),
        (&["update.auto", "maybe"], 1),
        (&["update.max_age_days", "0"], 1),
        (&["update.check_self", "maybe"], 1),
        (&["update.self_auto", "maybe"], 1),
        (&["ai.tools", "unknown"], 1),
        (&["ai.tools", "ai:claude"], 1),
        // Aliases do not chain and bundles do not nest.
        (&["aliases.x", "tf"], 3),
        (&["bundles.x", "ai"], 3),
        (&["colour", "red"], 2),
    ] {
        assert_eq!(set(args).status.code(), Some(code), "{args:?}");
    }
    assert_eq!(fs::read_to_string(&file).unwrap(), text);

    for key in [
        "aliases.Tf",
        "update.max_age_days",
        "update.check_self",
        "update.self_auto",
        "ai.tools",
    ] {
        assert!(ign(d.path(), &["config", "unset", key]).status.success());
        let again = ign(d.path(), &["config", "unset", key]);
        assert_eq!(again.status.code(), Some(1), "{key}");
    }
    let expected = expected
        .replace("tf = \"Node\" # infra\n", "")
        .replace("max_age_days = 14\n", "")
        .replace("\ncheck_self = false\nself_auto = false\n", "\n")
        .replace("tools = [\"claude\", \"cursor\"]\n", "");
    assert_eq!(fs::read_to_string(&file).unwrap(), expected);
}

#[test]
fn the_ai_bundle_comes_with_the_config_file() {
    let d = tempfile::tempdir().unwrap();
    let config = d.path().join("config/dotignore/config.toml");
    let fails = |args: &[&str], code: i32| {
        let out = ign(d.path(), args);
        assert_eq!(out.status.code(), Some(code), "{args:?}");
        stderr(&out)
    };
    let text = fails(&["add", "ai"], 3);
    assert!(text.contains("run `ign config init`"), "{text}");
    assert!(!text.contains("did you mean"), "{text}");
    assert!(!d.path().join(".gitignore").exists());

    let set = ["config", "set", "aliases.ai", "ai:claude"];
    let text = fails(&set, 1);
    assert!(text.contains("already a bundle in the starter config"));
    assert!(text.contains("`ign config init` and `ign config unset bundles.ai`"));
    assert!(!config.exists());

    // Both ways of creating the file include the bundle.
    ok(d.path(), &["config", "set", "offline", "false"]);
    ok(d.path(), &["add", "ai", "--dry-run"]);
    fs::remove_file(&config).unwrap();
    ok(d.path(), &["config", "init"]);
    ok(d.path(), &["add", "ai", "--dry-run"]);

    // The advice works.
    assert!(fails(&set, 1).contains("already a bundle in your config"));
    ok(d.path(), &["config", "unset", "bundles.ai"]);
    assert!(fails(&["add", "ai"], 3).contains("your config has no bundle"));
    ok(d.path(), &set);
    ok(d.path(), &["add", "ai"]);
    assert_eq!(ok(d.path(), &["list"]), "ai:claude\n");
}

#[test]
fn config_aliases_lists_built_ins_and_overrides() {
    let d = tempfile::tempdir().unwrap();
    for (key, value) in [("aliases.mac", "macOS"), ("aliases.tf", "Terraform")] {
        assert!(
            ign(d.path(), &["config", "set", key, value])
                .status
                .success()
        );
    }
    let out = ign(d.path(), &["config", "aliases"]);
    let text = String::from_utf8_lossy(&out.stdout);
    let rows: Vec<Vec<_>> = text
        .lines()
        .map(|l| l.split_whitespace().collect())
        .collect();
    for row in [
        "mac macOS yours (overrides built-in)",
        "py Python built-in",
        "tf Terraform yours",
    ] {
        let row: Vec<_> = row.split(' ').collect();
        assert!(rows.contains(&row), "{row:?} missing from:\n{text}");
    }
    assert_eq!(rows.iter().filter(|r| r[0] == "mac").count(), 1);
}

#[test]
fn bundles_expand_to_their_templates() {
    let d = tempfile::tempdir().unwrap();
    let out = ign(
        d.path(),
        &[
            "config",
            "set",
            "bundles.Desktop",
            "windows",
            "macos",
            "linux",
            "vscode",
            "intellij",
        ],
    );
    assert!(out.status.success());
    let out = ign(d.path(), &["add", "-p", "desktop", "macos", "python"]);
    let text = String::from_utf8_lossy(&out.stdout);
    let ids: Vec<_> = text
        .lines()
        .filter_map(|l| l.strip_prefix("# >>> ign: ")?.strip_suffix(" >>>"))
        .collect();
    assert_eq!(
        ids,
        [
            "Windows",
            "macOS",
            "Linux",
            "VisualStudioCode",
            "JetBrains",
            "Python",
        ]
    );
}

#[test]
fn custom_config_path_is_used_and_must_exist() {
    let d = tempfile::tempdir().unwrap();
    let custom = d.path().join("dotfiles/ign.toml");
    assert!(
        ign(d.path(), &["config", "set-path", "dotfiles/ign.toml"])
            .status
            .success()
    );
    assert!(
        ign(d.path(), &["config", "set", "aliases.tf", "Terraform"])
            .status
            .success()
    );
    assert!(fs::read_to_string(&custom).unwrap().contains("Terraform"));
    assert!(ign(d.path(), &["add", "-p", "tf"]).status.success());

    // It may have held `offline = true`, so it must not count as empty.
    fs::remove_file(&custom).unwrap();
    assert_eq!(
        ign(d.path(), &["add", "-p", "python"]).status.code(),
        Some(1)
    );
    assert!(ign(d.path(), &["config", "reset-path"]).status.success());
    assert!(ign(d.path(), &["add", "-p", "python"]).status.success());

    fs::write(&custom, "not toml [").unwrap();
    let out = ign(d.path(), &["config", "set-path", "dotfiles/ign.toml"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(ign(d.path(), &["add", "-p", "python"]).status.success());
}

/// Like `ign`, but free to use the network, except for what `vars` forbid. The
/// dead proxy stops it reaching GitHub.
fn ign_online(dir: &Path, args: &[&str], vars: &[(&str, &str)]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ign"))
        .args(args)
        .current_dir(dir)
        .env("HOME", dir)
        .env("XDG_CACHE_HOME", dir.join("cache"))
        .env("XDG_CONFIG_HOME", dir.join("config"))
        .env_remove("IGN_NO_AUTO_UPDATE")
        .env_remove("IGN_NO_SELF_UPDATE")
        .env_remove("ALL_PROXY")
        .env("HTTPS_PROXY", "http://127.0.0.1:9")
        .envs(vars.iter().copied())
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

/// Template refreshes allowed, release checks not.
fn ign_auto_update(dir: &Path, args: &[&str]) -> Output {
    ign_online(dir, args, &[("IGN_NO_SELF_UPDATE", "1")])
}

#[test]
fn settings_that_forbid_refreshing_make_no_attempt() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path().join("config/dotignore");
    fs::create_dir_all(&dir).unwrap();
    let run = |args: &[&str]| ign_auto_update(d.path(), args);
    // The shortest interval, so only the setting under test holds a refresh back.
    for settings in [
        "offline = true\n[update]\nmax_age_days = 1\n",
        "[update]\nauto = false\nmax_age_days = 1\n",
    ] {
        fs::write(dir.join("config.toml"), settings).unwrap();
        for args in [
            &["add", "-p", "python"][..],
            &["list"],
            &["search", "py"],
            &["list", "--all"],
            &["status"],
        ] {
            let out = run(args);
            assert!(out.status.success());
            assert!(!stderr(&out).contains("could not"), "{args:?}");
        }
        // Every attempt is recorded here before connecting.
        let checked = d.path().join("cache/dotignore/checked");
        assert!(!checked.exists(), "{settings}");
    }
    fs::write(dir.join("config.toml"), "offline = true\n").unwrap();
    assert_eq!(run(&["update"]).status.code(), Some(2));
}

#[test]
fn positional_shorthand_is_a_hard_break_with_migration_hint() {
    let d = tempfile::tempdir().unwrap();
    for (args, expected) in [
        (&["python"][..], "ign add python"),
        (&["python", "macos"], "ign add python macos"),
        (&["--offline", "python"], "ign add --offline python"),
    ] {
        let out = ign(d.path(), args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains("'python' is not a command"), "{args:?}: {err}");
        assert!(err.contains(expected), "{args:?}: {err}");
        assert!(out.stdout.is_empty(), "{args:?}");
    }
    assert!(!d.path().join(".gitignore").exists());
}

#[test]
fn help_version_missing_subcommand_and_unknown_flags_are_not_misclassified() {
    let d = tempfile::tempdir().unwrap();
    let help = ign(d.path(), &["--help"]);
    assert!(help.status.success());
    let help_text = String::from_utf8_lossy(&help.stdout);
    assert!(help_text.contains("ign add"));
    assert!(help_text.contains("Commands:"));

    let version = ign(d.path(), &["--version"]);
    assert!(version.status.success());
    assert!(String::from_utf8_lossy(&version.stdout).contains(env!("CARGO_PKG_VERSION")));

    for args in [&["--offline"][..], &["--bogus"], &["--offline", "--bogus"]] {
        let out = ign(d.path(), args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(
            !String::from_utf8_lossy(&out.stderr).contains("is not a command"),
            "{args:?}"
        );
    }
}

#[test]
fn conflicting_flags_and_nested_mistakes_are_plain_usage_errors() {
    let d = tempfile::tempdir().unwrap();
    for args in [
        &["add", "-p", "--file", ".gitignore", "python"][..],
        &["add", "-g", "--file", ".gitignore", "python"],
        &["add", "--append", "--force", "python"],
        &["add"],
        &["list", "--all", "--ai"],
        &["list", "--tools", "--ai"],
        &["list", "root"],
        &["update", "--templates-only", "--self-only"],
        &["config", "nope"],
        &["config", "config"],
    ] {
        let out = ign(d.path(), args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(!err.contains("is not a command"), "{args:?}: {err}");
    }
}

fn stdout(out: &Output) -> String {
    String::from_utf8(out.stdout.clone()).unwrap()
}

fn stderr(out: &Output) -> String {
    String::from_utf8(out.stderr.clone()).unwrap()
}

/// Run `ign`, require success and return its standard output.
fn ok(dir: &Path, args: &[&str]) -> String {
    let out = ign(dir, args);
    assert!(out.status.success(), "{args:?}: {}", stderr(&out));
    stdout(&out)
}

#[test]
fn ai_patterns_work_through_ids_aliases_and_bundles() {
    let d = tempfile::tempdir().unwrap();
    ok(d.path(), &["config", "set", "aliases.mycl", "ai:claude"]);
    let config = fs::read_to_string(d.path().join("config/dotignore/config.toml")).unwrap();
    assert!(config.contains("mycl = \"ai:claude\""));
    // Bundle members may use the user's aliases.
    ok(
        d.path(),
        &["config", "set", "bundles.mine", "mycl", "AI:Cursor", "py"],
    );

    ok(d.path(), &["add", "MyCl"]);
    assert_eq!(ok(d.path(), &["list"]), "ai:claude\n");
    ok(d.path(), &["add", "--file", "mine", "mine", "ai:claude"]);
    assert_eq!(
        ok(d.path(), &["list", "--file", "mine"]),
        "ai:claude\nai:cursor\nPython\n"
    );
    ok(d.path(), &["add", "--file", ".aiignore", "ai"]);
    let mut ids: Vec<_> = ok(d.path(), &["list", "--file", ".aiignore"])
        .lines()
        .map(String::from)
        .collect();
    ids.sort();
    assert_eq!(ids, dotignore::ai::ids());
    assert_eq!(ok(d.path(), &["diff", "--file", ".aiignore"]), "");
    assert_eq!(
        ign(d.path(), &["add", "-p", "ai:nope"]).status.code(),
        Some(3)
    );
}

#[test]
fn add_force_recovers_a_file_that_is_not_utf8() {
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join(".gitignore");
    fs::write(&file, b"\xff\xfe\n").unwrap();
    for args in [
        &["add", "python", "--append"][..],
        &["remove", "python"],
        &["list"],
        &["diff"],
    ] {
        let out = ign(d.path(), args);
        assert_eq!(out.status.code(), Some(1), "{args:?}");
        assert!(stderr(&out).contains("is not UTF-8 text"));
        assert_eq!(fs::read(&file).unwrap(), b"\xff\xfe\n");
    }
    ok(d.path(), &["add", "python", "--force"]);
    assert_eq!(ok(d.path(), &["list"]), "Python\n");

    for (name, args) in [
        (".dockerignore", ["init", "tool", "docker"].as_slice()),
        (".claudeignore", &["init", "ai", "--tool", "claude"]),
    ] {
        let file = d.path().join(name);
        fs::write(&file, b"\xff\xfe\n").unwrap();
        let out = ign(d.path(), &[args, &["--append"]].concat());
        assert!(stderr(&out).contains("is not UTF-8 text"), "{args:?}");
        assert_eq!(fs::read(&file).unwrap(), b"\xff\xfe\n");
        ok(d.path(), &[args, &["--force"]].concat());
        assert!(fs::read_to_string(&file).unwrap().contains(">>> ign: "));
    }
}

#[test]
fn broken_config_or_markers_fail_every_core_verb() {
    let d = tempfile::tempdir().unwrap();
    let verbs = [
        &["add", "python", "--append"][..],
        &["remove", "python"],
        &["list"],
        &["diff"],
    ];
    let file = d.path().join(".gitignore");
    let broken = "# <<< ign: Other <<<\n";
    fs::write(&file, broken).unwrap();
    for args in verbs {
        let out = ign(d.path(), args);
        assert_eq!(out.status.code(), Some(1), "{args:?}");
        assert!(stderr(&out).contains("no start"), "{args:?}");
    }
    assert_eq!(fs::read_to_string(&file).unwrap(), broken);

    fs::remove_file(&file).unwrap();
    let dir = d.path().join("config/dotignore");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("config.toml"), "[aliases").unwrap();
    for args in verbs
        .into_iter()
        .chain([&["list", "--all"][..], &["list", "--ai"]])
    {
        assert_eq!(ign(d.path(), args).status.code(), Some(1), "{args:?}");
    }
}

#[test]
fn remove_is_exact_and_all_or_nothing() {
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join(".gitignore");
    let read = || fs::read_to_string(&file).unwrap();
    let gone = "# >>> ign: NoSuchTemplate >>>\r\nx\r\n# <<< ign: NoSuchTemplate <<<\r\n";
    let mine = format!("mine.txt\r\n\r\n{gone}tail\r\n");
    fs::write(&file, &mine).unwrap();
    ok(d.path(), &["add", "--append", "python", "ai:claude"]);
    let full = read();

    for (args, id) in [
        (&["remove", "python", "node"][..], "Node"),
        (&["remove", "python", "nope"], "nope"),
        (&["remove", "--file", "absent", "python"], "Python"),
    ] {
        let out = ign(d.path(), args);
        assert_eq!(out.status.code(), Some(3), "{args:?}");
        assert!(stderr(&out).contains(&format!("error: no section '{id}' is installed")));
        assert_eq!(read(), full);
    }
    assert!(!d.path().join("absent").exists());

    let dry = ok(d.path(), &["remove", "--dry-run", "py"]);
    assert!(dry.contains("-# >>> ign: Python >>>"), "{dry}");
    assert_eq!(read(), full);

    // An alias, a differently cased AI ID and a repeated name.
    let out = ign(d.path(), &["remove", "py", "AI:CLAUDE", "Python"]);
    assert!(out.status.success());
    assert!(stderr(&out).contains("Removed Python and ai:claude from .gitignore"));
    assert_eq!(read(), mine);
    // No longer a template, but still removable by its installed ID.
    ok(d.path(), &["remove", "NoSuchTemplate"]);
    assert_eq!(read(), "mine.txt\r\ntail\r\n");
}

#[cfg(unix)]
#[test]
fn remove_keeps_symlinks() {
    let d = tempfile::tempdir().unwrap();
    fs::write(d.path().join("real"), "x\n").unwrap();
    std::os::unix::fs::symlink("real", d.path().join(".gitignore")).unwrap();
    ok(d.path(), &["add", "python", "--append"]);
    ok(d.path(), &["remove", "python"]);
    assert!(d.path().join(".gitignore").is_symlink());
    assert_eq!(fs::read_to_string(d.path().join("real")).unwrap(), "x\n");
}

#[test]
fn list_shows_installed_available_and_ai_ids() {
    let d = tempfile::tempdir().unwrap();
    assert_eq!(ok(d.path(), &["list"]), "");
    ok(d.path(), &["add", "python", "ai:ai", "macos"]);
    assert_eq!(ok(d.path(), &["list"]), "Python\nai:ai\nmacOS\n");

    let all = ok(d.path(), &["--offline", "list", "--all"]);
    let count = include_str!("../vendor/templates.count").trim();
    assert_eq!(all.lines().count().to_string(), count);
    let mut sorted: Vec<_> = all.lines().collect();
    sorted.sort_by_key(|name| name.to_lowercase());
    assert_eq!(all.lines().collect::<Vec<_>>(), sorted);
    let bad = ign(d.path(), &["list", "--all", "bogus"]);
    assert_eq!(bad.status.code(), Some(2));
    assert_eq!(
        ok(d.path(), &["list", "--ai"]),
        dotignore::ai::ids().join("\n") + "\n"
    );
}

#[test]
fn diff_is_empty_until_a_section_drifts() {
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join(".gitignore");
    assert_eq!(ok(d.path(), &["diff"]), "", "no file");
    ok(d.path(), &["add", "python", "ai:claude"]);
    // Templates end in a newline and installed bodies are trimmed.
    assert_eq!(ok(d.path(), &["diff"]), "");
    let fresh = fs::read_to_string(&file).unwrap();
    fs::write(&file, fresh.replace('\n', "\r\n")).unwrap();
    assert_eq!(ok(d.path(), &["diff"]), "", "CRLF is not drift");

    let gone = "# >>> ign: Gone >>>\nx\n# <<< ign: Gone <<<\n";
    let edited = fresh.replacen("__pycache__/", "mine/", 1) + gone;
    fs::write(&file, &edited).unwrap();
    let out = ign(d.path(), &["diff"]);
    assert!(out.status.success(), "drift is not a failure");
    assert!(stderr(&out).contains("there is no template 'Gone' any more"));
    let text = stdout(&out);
    for line in [
        "--- .gitignore (Python)",
        "+++ template (Python)",
        "-mine/",
        "+__pycache__/",
    ] {
        assert!(text.lines().any(|l| l == line), "{line} not in:\n{text}");
    }
    assert!(!text.contains("ai:claude"));

    assert_eq!(ok(d.path(), &["diff", "AI:Claude"]), "");
    assert_eq!(ok(d.path(), &["diff", "py"]), text);
    let missing = ign(d.path(), &["diff", "node"]);
    assert_eq!(missing.status.code(), Some(3));
    assert!(stderr(&missing).contains("no section 'Node' is installed"));

    let store = dotignore::source::embedded();
    let drifted = dotignore::cli::drifted_sections(&edited, &store).unwrap();
    assert_eq!(drifted, ["Python"]);
}

#[test]
fn update_flags_and_settings_gate_what_is_updated() {
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("config/dotignore/config.toml");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    let supported = dotignore::self_update::current_target().is_some();
    let run = |config: &str, args: &[&str], vars: &[(&str, &str)]| {
        fs::write(&file, config).unwrap();
        let out = ign_online(d.path(), &[&["update"], args].concat(), vars);
        (out.status.code().unwrap(), stderr(&out))
    };

    let (code, err) = run("", &["--offline", "--self-only"], &[]);
    assert!(code == 2 && err.contains("cannot update with --offline"));
    let (code, err) = run("offline = true", &["--templates-only"], &[]);
    assert!(code == 2 && err.contains("offline = true"));
    let (code, err) = run("[update]\ncheck_self = false", &["--self-only"], &[]);
    assert!(code == 2 && err.contains("update.check_self"), "{err}");
    let (code, err) = run("", &["--self-only"], &[("IGN_NO_SELF_UPDATE", "1")]);
    assert!(code == 2 && err.contains("IGN_NO_SELF_UPDATE"), "{err}");

    // Only templates: the failure is not one of self-update.
    let checked = d.path().join("cache/dotignore/checked");
    assert!(!checked.exists());
    let (code, err) = run("", &["--templates-only"], &[]);
    assert!(code == 1 && !err.contains("could not update ign"), "{err}");
    assert!(checked.exists());

    // Only the binary: templates are not touched.
    fs::remove_file(&checked).unwrap();
    let (code, err) = run("", &["--self-only"], &[]);
    let expected = if supported {
        "error: could not update ign: "
    } else {
        "no releases of ign are built for this system"
    };
    assert!(code == 1 && err.contains(expected), "{err}");
    assert!(!checked.exists());
}

#[test]
fn status_reports_the_local_state() {
    let d = tempfile::tempdir().unwrap();
    ok(d.path(), &["add", "python"]);
    let run = || stdout(&ign_auto_update(d.path(), &["status"]));
    let text = run();
    let lines: Vec<_> = text.lines().collect();
    let version = env!("CARGO_PKG_VERSION");
    let labels: Vec<_> = lines
        .iter()
        .map(|l| l.split("  ").next().unwrap())
        .collect();
    let mut expected = vec!["Version", "Templates", "Updates", "Config", "Cache", "File"];
    if dotignore::self_update::current_target().is_none() {
        expected.push("Release");
    }
    assert_eq!(labels, expected);
    let value = |i: usize| lines[i][11..].trim_start();
    assert_eq!(value(0), version);
    let count = include_str!("../vendor/templates.count").trim();
    assert!(value(1).starts_with(&format!("{count} from ")) && value(1).contains("never checked"));
    assert!(value(2).ends_with("ign never"), "{}", value(2));
    assert!(value(3).contains("config.toml (not created"));
    assert!(value(4).ends_with("(empty, using built-in templates)"));
    assert_eq!(value(5), ".gitignore (1 section)");
    assert!(!d.path().join("cache").exists(), "status writes nothing");

    let file = d.path().join(".gitignore");
    let edited = fs::read_to_string(&file).unwrap().replace("*.py", "*.xy");
    fs::write(&file, edited).unwrap();
    assert!(run().contains(".gitignore (1 section, 1 changed; see `ign diff`)"));
    let other = ok(d.path(), &["status", "--file", "absent"]);
    assert!(other.contains("absent (does not exist)"));
}

#[test]
fn status_checks_releases_only_when_allowed() {
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("config/dotignore/config.toml");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    let supported = dotignore::self_update::current_target().is_some();
    for (config, args, vars, checks) in [
        ("", &["status"][..], &[][..], true),
        // Governs templates only.
        ("", &["status"], &[("IGN_NO_AUTO_UPDATE", "1")], true),
        ("", &["status"], &[("IGN_NO_SELF_UPDATE", "")], true),
        ("", &["status"], &[("IGN_NO_SELF_UPDATE", "1")], false),
        ("", &["status", "--offline"], &[], false),
        ("offline = true", &["status"], &[], false),
        ("[update]\ncheck_self = false", &["status"], &[], false),
    ] {
        fs::write(&file, config).unwrap();
        let out = ign_online(d.path(), args, vars);
        assert!(out.status.success(), "a failed check is not a failure");
        assert_eq!(
            stderr(&out).contains("warning: could not check for a new version ("),
            checks && supported,
            "{config:?} {args:?} {vars:?}"
        );
        assert_eq!(stdout(&out).contains("Release"), !supported);
    }
}

/// Suggesting `ign update` would be wrong where it declines to do anything.
#[cfg(all(unix, not(feature = "pypi")))]
#[test]
fn status_names_the_package_manager_that_has_the_update() {
    if dotignore::self_update::current_target().is_none() {
        return;
    }
    let built = Path::new(env!("CARGO_BIN_EXE_ign"));
    // Next to the binary, so that it can be hard-linked.
    let d = tempfile::tempdir_in(built.parent().unwrap()).unwrap();
    let cache = d.path().join("cache/dotignore");
    fs::create_dir_all(&cache).unwrap();
    let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_secs();
    let stamp = format!(r#"{{"etag":null,"checked_at":{now},"tag":"v99.0.0","version":"99.0.0"}}"#);
    fs::write(cache.join("release.json"), stamp).unwrap();
    for (dir, expected) in [
        ("own", "99.0.0 is available; run `ign update`"),
        (
            "Cellar/dotignore/0.1.0/bin",
            "99.0.0 is available; ign was installed by Homebrew; run `brew upgrade dotignore`",
        ),
        (
            "mise/installs/ign/0.1.0",
            "99.0.0 is available; ign was installed by mise; run `mise upgrade`",
        ),
    ] {
        let dir = d.path().join(dir);
        fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("ign");
        fs::hard_link(built, &exe).unwrap();
        let out = Command::new(&exe)
            .arg("status")
            .current_dir(d.path())
            .env("HOME", d.path())
            .env("XDG_CACHE_HOME", d.path().join("cache"))
            .env("XDG_CONFIG_HOME", d.path().join("config"))
            .env_remove("IGN_NO_SELF_UPDATE")
            .env("HTTPS_PROXY", "http://127.0.0.1:9")
            .output()
            .unwrap();
        assert!(stdout(&out).contains(expected), "{}", stdout(&out));
    }
}

#[test]
fn doctor_reports_every_check() {
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join(".gitignore");
    let config = d.path().join("config/dotignore/config.toml");
    let run = |args: &[&str]| {
        let out = ign(d.path(), &[&["doctor"], args].concat());
        (out.status.code().unwrap(), stdout(&out), stderr(&out))
    };

    let (code, text, _) = run(&[]);
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("! File         .gitignore does not exist"));
    ok(d.path(), &["add", "python"]);
    let (code, text, _) = run(&[]);
    assert_eq!(code, 0, "{text}");
    let names: Vec<_> = text
        .lines()
        .take_while(|l| !l.is_empty())
        .map(|l| l.split_whitespace().nth(1).unwrap())
        .collect();
    assert_eq!(
        names,
        ["Binary", "Config", "File", "Templates", "Completions"]
    );
    assert!(text.contains(&format!("✓ Binary       {} at ", env!("CARGO_PKG_VERSION"))));
    assert!(text.contains("✓ Config "));
    assert!(text.contains("✓ File         .gitignore (1 section)\n"));
    assert!(text.contains("! Completions ") && text.ends_with(" warnings found\n"));
    assert!(text.contains("not installed for bash; run `ign init completions --install`"));
    ok(d.path(), &["init", "completions", "--install"]);
    assert!(run(&[]).1.contains("✓ Completions "));

    fs::write(&file, "# >>> ign: a >>>\n# <<< ign: b <<<\n").unwrap();
    let (code, text, err) = run(&[]);
    assert_eq!((code, err.as_str()), (1, ""));
    assert!(text.contains("✗ File         .gitignore: section a is closed by b"));
    assert!(text.contains("✓ Config ") && text.contains("Completions "));

    fs::write(&file, b"\xff\n").unwrap();
    assert!(
        run(&[])
            .1
            .contains("✗ File         .gitignore is not UTF-8")
    );

    fs::remove_file(&file).unwrap();
    fs::create_dir_all(config.parent().unwrap()).unwrap();
    fs::write(&config, "not toml [").unwrap();
    let (code, text, _) = run(&[]);
    assert_eq!(code, 1);
    assert!(text.contains("✗ Config ") && text.contains("config.toml"));
    assert!(text.contains("✓ Binary ") && text.contains("! File "));
}

#[test]
fn doctor_network_is_explicit_and_fails_cleanly() {
    let d = tempfile::tempdir().unwrap();
    // Asked for, so IGN_NO_SELF_UPDATE does not hold it back.
    let out = ign_auto_update(d.path(), &["doctor", "--network"]);
    assert_eq!(out.status.code(), Some(1));
    let text = stdout(&out);
    assert!(text.contains("✗ Network      could not check for a new version: "));
    assert!(text.contains("✓ Config "), "{text}");

    let args = ["doctor", "--network", "--offline"];
    assert_eq!(ign(d.path(), &args).status.code(), Some(2));
    ok(d.path(), &["config", "set", "offline", "true"]);
    assert_eq!(ign(d.path(), &args[..2]).status.code(), Some(2));

    // A config that cannot be read may well say offline.
    let config = d.path().join("config/dotignore/config.toml");
    fs::write(config, "offline = true\ntypo = 1\n").unwrap();
    let text = stdout(&ign_auto_update(d.path(), &args[..2]));
    assert!(text.contains("✗ Config "), "{text}");
    assert!(text.contains("! Network      not checked: "), "{text}");
}

const SHELLS: [&str; 5] = ["bash", "zsh", "fish", "elvish", "powershell"];

#[test]
fn init_completions_prints_what_completions_prints() {
    let d = tempfile::tempdir().unwrap();
    for shell in SHELLS {
        let script = ok(d.path(), &["completions", shell]);
        assert_eq!(ok(d.path(), &["init", "completions", shell]), script);
        let alias = "Remove-Item Alias:ign -Force -ErrorAction SilentlyContinue\n";
        assert_eq!(script.ends_with(alias), shell == "powershell");
    }
    // $SHELL is bash here.
    assert_eq!(
        ok(d.path(), &["init", "completions"]),
        ok(d.path(), &["completions", "bash"])
    );
    let bad = ign(d.path(), &["init", "completions", "tcsh"]);
    assert_eq!(bad.status.code(), Some(2));
}

#[test]
fn init_completions_installs_idempotently() {
    for (shell, files) in [
        ("bash", &["data/bash-completion/completions/ign.bash"][..]),
        ("zsh", &["data/zsh/site-functions/_ign"]),
        ("fish", &["config/fish/completions/ign.fish"]),
        (
            "elvish",
            &["config/elvish/lib/ign.elv", "config/elvish/rc.elv"],
        ),
    ] {
        let d = tempfile::tempdir().unwrap();
        let install = ["init", "completions", shell, "--install"];
        let file = d.path().join(files[0]);

        let dry = ok(d.path(), &[&install[..], &["--dry-run"]].concat());
        for file in files {
            let name = file.rsplit('/').next().unwrap();
            assert!(dry.contains(&format!("{name} (init completions)")), "{dry}");
            assert!(!d.path().join(file).exists());
        }

        let first = ign(d.path(), &install);
        assert!(first.status.success(), "{}", stderr(&first));
        assert!(first.stdout.is_empty());
        assert!(stderr(&first).contains("Installed "));
        let script = ok(d.path(), &["completions", shell]);
        assert_eq!(fs::read_to_string(&file).unwrap(), script);
        let again = ign(d.path(), &install);
        assert!(again.status.success());
        assert!(!stderr(&again).contains("Installed "));

        fs::write(&file, "# mine\n").unwrap();
        let refused = ign(d.path(), &install);
        assert_eq!(refused.status.code(), Some(1));
        assert!(stderr(&refused).contains("--force"));
        assert_eq!(fs::read_to_string(&file).unwrap(), "# mine\n");
        ok(d.path(), &[&install[..], &["--force"]].concat());
        assert_eq!(fs::read_to_string(&file).unwrap(), script);
    }
}

#[test]
fn init_completions_changes_only_its_section_of_startup_files() {
    let d = tempfile::tempdir().unwrap();
    let rc = d.path().join("config/elvish/rc.elv");
    fs::create_dir_all(rc.parent().unwrap()).unwrap();
    fs::write(&rc, "set x = 1\n").unwrap();
    let install = ["init", "completions", "elvish", "--install"];
    // A refusal for one file leaves the other alone.
    assert_eq!(ign(d.path(), &install).status.code(), Some(1));
    assert!(!d.path().join("config/elvish/lib/ign.elv").exists());
    ok(d.path(), &[&install[..], &["--force"]].concat());
    assert_eq!(
        fs::read_to_string(&rc).unwrap(),
        "set x = 1\n\n# >>> ign: completions >>>\nuse ign\n# <<< ign: completions <<<\n"
    );

    // Windows PowerShell writes UTF-16LE.
    let profile = d.path().join(if cfg!(windows) {
        "Documents/WindowsPowerShell"
    } else {
        "config/powershell"
    });
    fs::create_dir_all(&profile).unwrap();
    let profile = profile.join("Microsoft.PowerShell_profile.ps1");
    let utf16 = |text: &str| -> Vec<u8> {
        let units = std::iter::once(0xfeff).chain(text.encode_utf16());
        units.flat_map(u16::to_le_bytes).collect()
    };
    let mine = "Write-Host 'Zoë'\r\n";
    fs::write(&profile, utf16(mine)).unwrap();
    let install = ["init", "completions", "powershell", "--install", "--force"];
    ok(d.path(), &install);
    let bytes = fs::read(&profile).unwrap();
    assert!(bytes.starts_with(&utf16(mine)));
    let units: Vec<u16> = bytes
        .chunks(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let text = String::from_utf16(&units).unwrap();
    assert!(text.contains("\r\n# >>> ign: completions >>>\r\n"));
    assert!(text.contains("Register-ArgumentCompleter -Native"));
    assert!(text.contains("Remove-Item Alias:ign -Force -ErrorAction SilentlyContinue\r\n"));
    // Not allowed after other statements, so types are named in full instead.
    assert!(!text.contains("using namespace"));
    assert!(text.contains("[System.Management.Automation.CompletionResult]::new("));
    assert!(!text.contains("[CompletionResult") && !text.contains("[StringConstant"));
    ok(d.path(), &install);
    assert_eq!(fs::read(&profile).unwrap(), bytes);
}

const AI_FILES: [&str; 6] = [
    ".aiignore",
    ".claudeignore",
    ".geminiignore",
    ".codeiumignore",
    ".copilotignore",
    ".cursorignore",
];

#[test]
fn init_ai_needs_a_selection_and_consistent_flags() {
    let d = tempfile::tempdir().unwrap();
    for args in [
        &["init", "ai"][..],
        &["init", "ai", "--all", "--tool", "claude"],
        &["init", "ai", "--all", "--append", "--force"],
        &["init", "ai", "--tool", "nope"],
        &["init"],
    ] {
        assert_eq!(ign(d.path(), args).status.code(), Some(2), "{args:?}");
    }
    let dry = ok(d.path(), &["init", "ai", "--all", "--dry-run"]);
    for file in AI_FILES {
        assert!(dry.contains(&format!("--- {file} (current)\n+++ {file} (init ai)\n")));
        assert!(!d.path().join(file).exists());
    }
}

#[test]
fn init_ai_writes_the_baseline_and_the_tools_patterns() {
    let d = tempfile::tempdir().unwrap();
    let read = |file: &str| fs::read_to_string(d.path().join(file)).unwrap();
    let claude = ["init", "ai", "--tool", "claude", "--append"];
    assert_eq!(ok(d.path(), &claude), "", "messages go to stderr");
    let first = read(".claudeignore");
    assert!(first.starts_with("# AI tool ignore defaults managed by ign"));
    assert!(first.contains("\n\n# >>> ign: ai:ai >>>\n"));
    assert_eq!(
        ok(d.path(), &["list", "--file", ".claudeignore"]),
        "ai:ai\nai:claude\n"
    );
    assert!(!d.path().join(".aiignore").exists());
    ok(d.path(), &claude);
    assert_eq!(read(".claudeignore"), first);

    fs::write(d.path().join(".claudeignore"), "mine\n").unwrap();
    // An existing file needs a decision, and nothing is written without one.
    let out = ign(d.path(), &["init", "ai", "--all"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("pass --append to add to it, or --force"));
    assert!(!d.path().join(".aiignore").exists());
    ok(d.path(), &claude);
    assert!(read(".claudeignore").starts_with("mine\n\n# >>> ign: ai:ai >>>\n"));

    ok(
        d.path(),
        &[
            "init",
            "ai",
            "--tool",
            "ai:claude",
            "--tool",
            "CLAUDE",
            "--force",
        ],
    );
    assert!(read(".claudeignore").starts_with("# >>> ign: ai:ai >>>\n"));

    ok(d.path(), &["init", "ai", "--all", "--force"]);
    for file in AI_FILES {
        let text = read(file);
        assert!(text.lines().any(|l| l == ".env"), "{file}");
        assert_eq!(ok(d.path(), &["diff", "--file", file]), "");
    }
    assert_eq!(ok(d.path(), &["list", "--file", ".aiignore"]), "ai:ai\n");
}

#[test]
fn init_tool_creates_each_tools_own_file() {
    let d = tempfile::tempdir().unwrap();
    let read = |file: &str| fs::read_to_string(d.path().join(file)).unwrap();
    let dry = ok(d.path(), &["init", "tool", "docker", "--dry-run"]);
    assert!(dry.contains("+++ .dockerignore (init tool)\n"));
    assert!(!d.path().join(".dockerignore").exists());

    // Names, IDs and file names; repeats count once.
    ok(
        d.path(),
        &["init", "tool", "docker", "TOOL:npm", ".dockerignore"],
    );
    assert!(read(".dockerignore").starts_with("# >>> ign: tool:docker >>>\n"));
    let npm = ["list", "--file", ".npmignore"];
    assert_eq!(ok(d.path(), &npm), "tool:npm\n");
    assert!(!d.path().join(".gitignore").exists());

    // Nothing is written until every existing file is settled.
    fs::write(d.path().join(".npmignore"), "mine\n").unwrap();
    let out = ign(d.path(), &["init", "tool", "helm", "npm"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(!d.path().join(".helmignore").exists());
    ok(d.path(), &["init", "tool", "npm", "--append"]);
    assert!(read(".npmignore").starts_with("mine\n\n# >>> ign: tool:npm >>>\n"));

    for (args, message) in [
        (&["init", "tool"][..], "TOOL"),
        (&["init", "tool", "nope"], "unknown tool; use docker, npm"),
        (&["init", "tool", ".netlifyignore"], "no ignore file"),
    ] {
        let out = ign(d.path(), args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(stderr(&out).contains(message), "{}", stderr(&out));
    }
}

#[test]
fn tool_patterns_work_like_templates() {
    let d = tempfile::tempdir().unwrap();
    assert_eq!(
        ok(d.path(), &["list", "--tools"]),
        dotignore::tools::ids().join("\n") + "\n"
    );
    ok(d.path(), &["config", "set", "aliases.dk", "tool:docker"]);
    let file = ["--file", "web.Dockerfile.dockerignore"];
    let out = ign(d.path(), &[&["add", "dk"][..], &file].concat());
    assert!(out.status.success() && !stderr(&out).contains("is written for"));

    let path = d.path().join(file[1]);
    let text = fs::read_to_string(&path).unwrap();
    fs::write(&path, text.replace("**/.env\n", "")).unwrap();
    assert!(ok(d.path(), &[&["diff"][..], &file].concat()).contains("+**/.env\n"));
    ok(d.path(), &[&["remove", "TOOL:Docker"][..], &file].concat());
    assert_eq!(ok(d.path(), &[&["list"][..], &file].concat()), "");

    // Patterns in the wrong syntax for the file still work, with a remark.
    let out = ign(d.path(), &["add", "tool:docker"]);
    assert!(out.status.success());
    assert!(stderr(&out).contains("written for .dockerignore, not .gitignore"));
    let code = ign(d.path(), &["add", "-p", "tool:nope"]).status.code();
    assert_eq!(code, Some(3));
}

/// colors, columns and `~` are for people; scripts get plain text.
#[test]
fn piped_output_is_plain_and_messages_go_to_stderr() {
    let d = tempfile::tempdir().unwrap();
    let out = ign(d.path(), &["add", "python", "macos"]);
    assert_eq!(stdout(&out), "");
    assert_eq!(stderr(&out), "✓ Created .gitignore with Python and macOS\n");
    for args in [
        &["list", "--all"][..],
        &["list", "--tools"],
        &["add", "--dry-run", "node"],
        &["status"],
        &["doctor"],
        &["add", "nope"],
        &["--help"],
    ] {
        let out = ign(d.path(), args);
        let text = stdout(&out) + &stderr(&out);
        assert!(!text.contains('\x1b'), "{args:?}: {text:?}");
    }
    let out = ign(d.path(), &["add", "root:python"]);
    assert_eq!(out.status.code(), Some(3));
    let text = stderr(&out);
    assert!(
        text.starts_with("error: no template named 'root:python'\n  tip: did you mean Python,")
    );
}
