use dotignore::ai::{self, AiTool};
use dotignore::config::Update;
use dotignore::index::{Store, builtin_aliases};
use dotignore::self_update::{self, ReleaseInfo, UpdateEnv, check_release};
use dotignore::source::{self, Updated};
use dotignore::tools::{self, TOOLS};
use dotignore::writer::{Section, installed, merge, normalized_body, remove, unified_diff};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn section(id: &str, body: &str) -> Section {
    Section {
        id: id.into(),
        body: body.into(),
    }
}

/// Written by scripts/update-templates.sh along with the archive.
fn template_count() -> usize {
    include_str!("../vendor/templates.count")
        .trim()
        .parse()
        .unwrap()
}

#[test]
fn every_template_resolves_by_id() {
    let store = source::embedded();
    assert_eq!(store.templates.len(), template_count());
    assert_eq!(store.commit.len(), 40);
    for t in &store.templates {
        assert_eq!(
            store
                .resolve(&t.name.clone())
                .unwrap()
                .template
                .name
                .clone(),
            t.name.clone()
        );
    }
    // An upstream rename must not leave a built-in alias pointing nowhere.
    for (name, target) in builtin_aliases() {
        assert!(store.resolve(target).is_some(), "{name} -> {target}");
    }
}

#[test]
fn symlinked_templates_hold_patterns_not_filenames() {
    let store = source::embedded();
    for (link, target) in [
        ("Clojure", "Leiningen"),
        ("Fortran", "C++"),
        ("Octave", "MATLAB"),
    ] {
        let body = &store.resolve(link).unwrap().template.content;
        assert_eq!(body, &store.resolve(target).unwrap().template.content);
        assert!(!body.trim().ends_with(".gitignore"));
    }
}

#[test]
fn aliases_and_precedence() {
    let store = source::embedded();
    let id = |q: &str| store.resolve(q).map(|m| m.template.name.clone());
    assert_eq!(id("py").unwrap(), "Python");
    assert_eq!(id("PyCharm").unwrap(), "JetBrains");
    assert_eq!(id("nb").unwrap(), "Python/JupyterNotebooks");
    assert_eq!(id("mac").unwrap(), "macOS");
    // The only name that two templates share.
    assert_eq!(id("racket").unwrap(), "Racket");
    assert_eq!(id("Community/racket").unwrap(), "community/Racket");
    let others = store.resolve("racket").unwrap().others;
    assert_eq!(others[0].name, "community/Racket");
    assert!(store.resolve("community/Racket").unwrap().others.is_empty());
    for unknown in ["nope", "", "root:Python", "global:macOS"] {
        assert!(store.resolve(unknown).is_none(), "{unknown}");
    }
}

#[test]
fn template_names_are_unique_and_sorted() {
    let names: Vec<_> = source::embedded()
        .templates
        .iter()
        .map(|t| t.name.to_lowercase())
        .collect();
    assert!(names.windows(2).all(|pair| pair[0] < pair[1]));
    assert!(names.iter().all(|name| !name.contains(':')));
}

#[test]
fn merge_is_idempotent_and_keeps_hand_written_lines() {
    let sections = [section("A", "*.a\n!keep.a\n")];
    let once = merge("mine.txt\n", &sections).unwrap();
    assert_eq!(
        once,
        "mine.txt\n\n# >>> ign: A >>>\n*.a\n!keep.a\n# <<< ign: A <<<\n"
    );
    assert_eq!(merge(&once, &sections).unwrap(), once);
    let after = format!("{once}tail\n");
    let replaced = merge(&after, &[section("A", "*.b")]).unwrap();
    assert_eq!(
        replaced,
        "mine.txt\n\n# >>> ign: A >>>\n*.b\n# <<< ign: A <<<\ntail\n"
    );
}

#[test]
fn merge_keeps_crlf_and_rejects_broken_markers() {
    let out = merge("x\r\n", &[section("A", "a\nb")]).unwrap();
    assert!(!out.replace("\r\n", "").contains('\n'));
    assert!(merge("# >>> ign: A >>>\nmine\n", &[section("A", "a")]).is_err());
    assert!(merge("# <<< ign: A <<<\n", &[section("A", "a")]).is_err());
}

#[test]
fn refresh_is_due_only_when_enabled_and_old_enough() {
    let day = |n: u64| UNIX_EPOCH + Duration::from_secs(n * 24 * 60 * 60);
    let every = |max_age_days| Update {
        auto: true,
        max_age_days,
        ..Update::default()
    };
    let due = |built, checked, now| source::refresh_due(&every(14), built, checked, now);
    let second = Duration::from_secs(1);

    assert!(!due(day(100), None, day(114)));
    assert!(due(day(100), None, day(114) + second));
    // Whichever of the build and the last check is newer counts.
    assert!(!due(day(100), Some(day(120)), day(130)));
    assert!(!due(day(120), Some(day(100)), day(130)));
    assert!(due(day(100), Some(day(110)), day(130)));
    // A clock set before the build date is not a reason to refresh.
    assert!(!due(day(100), None, day(90)));

    let off = Update {
        auto: false,
        max_age_days: 1,
        ..Update::default()
    };
    assert!(!source::refresh_due(&off, day(100), None, day(999)));
}

#[test]
fn bad_archives_are_rejected() {
    assert!(Store::from_tar_gz(b"not a tarball").is_err());
}

/// Serve one canned HTTP response and return its URL.
fn serve(status: &str, headers: &str, body: Vec<u8>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/t", listener.local_addr().unwrap());
    let head = format!(
        "HTTP/1.1 {status}\r\n{headers}content-length: {}\r\nconnection: close\r\n\r\n",
        body.len()
    );
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let _ = stream.read(&mut [0; 4096]);
        stream.write_all(head.as_bytes()).unwrap();
        stream.write_all(&body).unwrap();
    });
    url
}

#[test]
fn update_stores_good_archives_and_keeps_them_on_failure() {
    let dir = tempfile::tempdir().unwrap();
    let archive = dir.path().join("templates.tar.gz");
    let bytes = include_bytes!("../vendor/templates.tar.gz").to_vec();
    let go = |url: String| source::update(&url, dir.path(), Duration::from_secs(5));

    let ok = serve("200 OK", "etag: \"v1\"\r\n", bytes.clone());
    assert_eq!(go(ok), Ok(Updated::Fresh(template_count())));
    assert_eq!(
        go(serve("304 Not Modified", "", vec![])),
        Ok(Updated::Unchanged)
    );
    let limited = go(serve(
        "429 Too Many Requests",
        "retry-after: 60\r\n",
        vec![],
    ));
    assert!(limited.unwrap_err().contains("retry after 60"));
    assert!(go(serve("200 OK", "", bytes[..bytes.len() / 2].to_vec())).is_err());
    assert_eq!(std::fs::read(archive).unwrap(), bytes);
}

#[test]
fn user_aliases_add_override_and_shadow() {
    let store = source::embedded();
    let config = dotignore::config::parse(
        "[aliases]\nTF = \"Terraform\"\nmac = \"Windows\"\npython = \"node\"\na = \"tf\"\n",
    )
    .unwrap();
    let id = |q: &str| {
        store
            .resolve_with(q, &config.aliases)
            .map(|m| m.template.name.clone())
    };
    assert_eq!(id("tf").unwrap(), "Terraform");
    assert_eq!(id("Mac").unwrap(), "Windows");
    assert_eq!(id("python").unwrap(), "Node");
    assert_eq!(id("py").unwrap(), "Python");
    assert_eq!(id("a"), None, "aliases do not chain");
}

#[test]
fn config_mistakes_are_errors() {
    use dotignore::config::parse;
    assert!(!parse("").unwrap().offline);
    assert!(parse("offline = true\n[aliases]").unwrap().offline);
    assert!(parse("[aliases]\noffline = \"true\"").is_err());
    assert!(parse("[aliases]\noffline = true").is_err());
    for bad in [
        "[alias]\nx = \"Node\"",
        "[aliases]\nx = 1",
        "[aliases]\n\"a:b\" = \"Node\"",
        "[aliases]\nx = \"\"",
        "[aliases]\nx = \"Node\"\nX = \"Python\"",
        "[aliases",
    ] {
        assert!(parse(bad).is_err(), "{bad}");
    }
}

fn ids(text: &str) -> Vec<String> {
    installed(text).unwrap().into_iter().map(|s| s.id).collect()
}

#[test]
fn installed_lists_sections_in_file_order() {
    assert_eq!(installed(""), Ok(vec![]));
    let sections = [
        section("B", "b\n"),
        section("A", "*.a\n!keep.a"),
        section("ai:ai", "x"),
    ];
    let text = merge("mine.txt\n", &sections).unwrap() + "tail\n";
    let found = installed(&text).unwrap();
    assert_eq!(ids(&text), ["B", "A", "ai:ai"]);
    for (s, body) in found.iter().zip(["b\n", "*.a\n!keep.a\n", "x\n"]) {
        assert_eq!(s.body, body);
        assert_eq!(
            text[s.from..s.to],
            format!("# >>> ign: {0} >>>\n{body}# <<< ign: {0} <<<\n", s.id)
        );
    }
    let unterminated = text.strip_suffix("\ntail\n").unwrap();
    assert_eq!(
        installed(unterminated).unwrap()[2].to,
        unterminated.len(),
        "a last line needs no newline"
    );
}

#[test]
fn installed_keeps_crlf_in_bodies() {
    let block = "# >>> ign: A >>>\r\n*.a\r\n!keep.a\r\n# <<< ign: A <<<\r\n";
    let text = format!("x\r\n\r\n{block}");
    let found = installed(&text).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].body, "*.a\r\n!keep.a\r\n");
    assert_eq!(&text[found[0].from..found[0].to], block);
}

#[test]
fn remove_deletes_only_the_named_sections() {
    let sections = [section("A", "a"), section("B", "b"), section("C", "c")];
    let text = merge("mine.txt\n", &sections).unwrap() + "tail\n";
    let one = remove(&text, &["B"]).unwrap();
    let expected = merge("mine.txt\n", &[section("A", "a"), section("C", "c")]);
    assert_eq!(one, expected.unwrap() + "tail\n");
    let two = remove(&text, &["C", "A"]).unwrap();
    let expected = merge("mine.txt\n", &[section("B", "b")]);
    assert_eq!(two, expected.unwrap() + "tail\n");
    let all = ["A", "B", "C"];
    assert_eq!(remove(&text, &all).unwrap(), "mine.txt\ntail\n");
    assert_eq!(remove(&merge("", &sections).unwrap(), &all).unwrap(), "");

    let crlf = merge("x\r\n", &sections).unwrap() + "tail\r\n";
    let out = remove(&crlf, &["A", "C"]).unwrap();
    assert!(!out.replace("\r\n", "").contains('\n'));
    assert!(out.starts_with("x\r\n") && out.ends_with("tail\r\n"));
    assert_eq!(remove(&crlf, &all).unwrap(), "x\r\ntail\r\n");

    assert_eq!(
        remove(&text, &["A", "Missing"]).unwrap_err(),
        "section Missing is not installed"
    );
}

#[test]
fn remove_takes_at_most_one_blank_line() {
    let block = merge("", &[section("A", "a")]).unwrap();
    for (before, after) in [
        ("", ""),
        ("mine.txt\n", "mine.txt\n"),
        ("mine.txt\n\n", "mine.txt\n"),
        ("mine.txt\n\n\n", "mine.txt\n\n"),
        ("mine.txt\n  \n", "mine.txt\n  \n"),
        ("mine.txt\r\n\r\n", "mine.txt\r\n"),
        ("\n", ""),
    ] {
        let out = remove(&format!("{before}{block}"), &["A"]).unwrap();
        assert_eq!(out, after, "{before:?}");
    }
}

#[test]
fn broken_markers_of_any_section_are_errors() {
    let open = |id: &str| format!("# >>> ign: {id} >>>\n");
    let close = |id: &str| format!("# <<< ign: {id} <<<\n");
    let (a, b) = ("A", "B");
    for (text, error) in [
        (open(a) + &open(a), "section A is opened twice"),
        (close(a), "section A has an end marker but no start"),
        (
            open(a) + "x\n",
            "section A has no end marker; fix the file first",
        ),
        (open(a) + &close(b), "section A is closed by B"),
        (open(a) + &open(b), "section B is opened inside section A"),
    ] {
        assert_eq!(installed(&text).unwrap_err(), error);
        assert_eq!(remove(&text, &[a]).unwrap_err(), error);
        // Also when the broken markers belong to a section not being written.
        for id in [a, "Other"] {
            assert_eq!(merge(&text, &[section(id, "a")]).unwrap_err(), error);
        }
    }
}

#[test]
fn merge_remove_merge_round_trips() {
    let first = [section("A", "a"), section("B", "b")];
    let text = merge("hand written\n", &first).unwrap();
    let text = remove(&text, &["A"]).unwrap();
    let next = [section("A", "a2"), section("C", "c")];
    let text = merge(&text, &next).unwrap();
    let found: Vec<_> = installed(&text)
        .unwrap()
        .into_iter()
        .map(|s| (s.id, s.body))
        .collect();
    let expected = [("B", "b\n"), ("A", "a2\n"), ("C", "c\n")];
    assert_eq!(found, expected.map(|(i, b)| (i.into(), b.into())));
    assert!(text.starts_with("hand written\n\n# >>>"));
    assert!(!text.contains("\n\n\n"));
    assert_eq!(merge(&text, &next).unwrap(), text);
}

#[test]
fn normalized_bodies_compare_equal_across_line_endings() {
    assert_eq!(
        normalized_body("*.pyc\n\n__pycache__/\n"),
        normalized_body("*.pyc\n\n__pycache__/")
    );
    assert_eq!(
        normalized_body("*.pyc\r\n__pycache__/\r\n"),
        "*.pyc\n__pycache__/"
    );
    let store = source::embedded();
    let content = &store.resolve("Python").unwrap().template.content;
    let body = |base: &str| {
        let text = merge(base, &[section("Python", content)]).unwrap();
        installed(&text).unwrap().remove(0).body
    };
    assert_ne!(&body("x\r\n"), content);
    assert_eq!(normalized_body(&body("x\r\n")), normalized_body(content));
    assert_eq!(normalized_body(&body("")), normalized_body(content));

    let diff = unified_diff("old", "new", "a\nb\n", "a\nc\n");
    for part in ["--- old\n", "+++ new\n", "-b\n", "+c\n"] {
        assert!(diff.contains(part), "{part:?} missing from:\n{diff}");
    }
}

#[test]
fn ai_ids_resolve_in_any_case() {
    assert_eq!(ai::BUNDLED_TOOLS.len(), 6);
    for (tool, name) in ai::BUNDLED_TOOLS.iter().zip(ai::DEFAULT_TOOLS) {
        let id = format!("ai:{name}");
        assert_eq!((tool.name(), tool.id()), (*name, id.as_str()));
        for query in [id.clone(), id.to_uppercase()] {
            let found = ai::resolve(&query).unwrap();
            assert_eq!(found.id, id);
            assert!(!found.body.trim().is_empty() && !found.body.contains('\r'));
            assert_eq!(ai::body_for_id(&query), Some(normalized_body(&found.body)));
            assert_eq!(ai::parse_tool(&query), Some(*tool));
            for eol in ["\n", "\r\n"] {
                let text = merge(&format!("x{eol}"), &[ai::render_section(*tool)]).unwrap();
                let body = normalized_body(&installed(&text).unwrap()[0].body);
                assert_eq!(ai::body_for_id(&id), Some(body));
            }
        }
        assert_eq!(ai::parse_tool(&name.to_uppercase()), Some(*tool));
        // A bare name is a template query, not an AI one.
        assert!(ai::resolve(name).is_none() && ai::body_for_id(name).is_none());
    }
    for unknown in ["ai:unknown", "ai:", "", "Python"] {
        assert!(ai::resolve(unknown).is_none(), "{unknown}");
        assert_eq!(ai::body_for_id(unknown), None, "{unknown}");
        assert_eq!(ai::parse_tool(unknown), None, "{unknown}");
    }
    let sorted = ["ai", "claude", "codeium", "copilot", "cursor", "gemini"];
    assert_eq!(ai::ids(), sorted.map(|n| format!("ai:{n}")));
}

#[test]
fn ai_files_and_patterns_stay_separate_per_tool() {
    let files: Vec<_> = ai::files().into_iter().map(|(t, f)| (*t, f)).collect();
    assert_eq!(
        files,
        [
            (AiTool::Ai, ".aiignore"),
            (AiTool::Claude, ".claudeignore"),
            (AiTool::Gemini, ".geminiignore"),
            (AiTool::Codeium, ".codeiumignore"),
            (AiTool::Copilot, ".copilotignore"),
            (AiTool::Cursor, ".cursorignore"),
        ]
    );
    let baseline = ai::render_section(AiTool::Ai).body;
    let baseline: Vec<_> = baseline.lines().filter(|l| !l.starts_with('#')).collect();
    assert_eq!(baseline.len(), 15);
    for tool in &ai::BUNDLED_TOOLS[1..] {
        let body = ai::render_section(*tool).body;
        for line in body.lines() {
            assert!(!baseline.contains(&line), "{line} repeats the baseline");
            // Files that teams commit.
            for shared in [
                ".claude/",
                ".claude/settings.json",
                ".gemini/",
                ".gemini/settings.json",
                ".cursor/",
                ".github/",
            ] {
                assert_ne!(line, shared);
            }
        }
    }
}

#[test]
fn ai_patterns_are_documented_verbatim() {
    let Some(page) = repository_file("docs/src/ai-ignore-files.md") else {
        return;
    };
    let page = page.replace("\r\n", "\n");
    for tool in ai::BUNDLED_TOOLS {
        let block = format!("```gitignore\n{}```\n", ai::render_section(*tool).body);
        assert!(page.contains(&block), "{} is out of date", tool.id());
        assert!(page.contains(&format!("| `{}` | `{}` |", tool.id(), tool.filename())));
    }
}

#[test]
fn tool_names_resolve_in_any_case() {
    for tool in TOOLS {
        for name in [tool.name, &tool.id(), tool.filename, &tool.filename[1..]] {
            assert_eq!(tools::parse_tool(name), Some(tool), "{name}");
            assert_eq!(tools::parse_tool(&name.to_uppercase()), Some(tool));
        }
        assert_eq!(tools::by_id(&tool.id().to_uppercase()), Some(tool));
        assert_eq!(tools::by_id(tool.name), None, "a bare name is a template");
    }
    for unknown in ["", ".", "tool:", "tool:nope", "netlify", "ai:claude"] {
        assert_eq!(tools::parse_tool(unknown), None, "{unknown}");
    }
    assert_eq!(tools::ids().len(), TOOLS.len());
}

/// Each format lacks something that `.gitignore` has.
#[test]
fn tool_patterns_use_the_syntax_of_their_tool() {
    for tool in TOOLS {
        let body = tool.section().body;
        assert!(
            body.ends_with('\n') && !body.contains("\n\n"),
            "{}",
            tool.name
        );
        let rules: Vec<_> = body.lines().filter(|l| !l.starts_with('#')).collect();
        for (i, rule) in rules.iter().enumerate() {
            assert_eq!(*rule, rule.trim());
            assert!(!rules[..i].contains(rule), "{}: {rule} twice", tool.name);
        }
        let env = match tool.name {
            "docker" | "vsce" => "**/.env",
            "prettier" | "eslint" | "stylelint" | "markdownlint" => continue,
            _ => ".env",
        };
        assert!(rules.contains(&env), "{} lets secrets through", tool.name);
    }
    let body = |name: &str| tools::parse_tool(name).unwrap().section().body;
    assert!(!body("heroku").contains('!'), "no exceptions");
    assert!(!body("helm").contains("**"), "an error in Helm");
    assert!(!body("terraform").lines().any(|l| l == ".terraform/"));
    assert!(!body("npm").lines().any(|l| l.contains("dist")));
}

#[test]
fn tool_patterns_are_documented_verbatim() {
    let Some(page) = repository_file("docs/src/tool-ignore-files.md") else {
        return;
    };
    let page = page.replace("\r\n", "\n");
    for tool in TOOLS {
        let block = format!("```gitignore\n{}```\n", tool.section().body);
        assert!(page.contains(&block), "{} is out of date", tool.name);
        assert!(page.contains(&format!("| `{}` | `{}` |", tool.name, tool.filename)));
    }
}

#[test]
fn starter_config_matches_the_defaults() {
    use dotignore::config::{TEMPLATE, parse};
    for text in [TEMPLATE, ""] {
        let config = parse(text).unwrap();
        assert_eq!(config.ai.tools, ai::DEFAULT_TOOLS);
        assert!(!config.offline && config.update.auto);
        assert!(config.update.check_self && config.update.self_auto);
        assert_eq!(config.update.max_age_days, 7);
    }
    let bundle = &parse(TEMPLATE).unwrap().bundles["ai"];
    assert_eq!(bundle.len(), ai::BUNDLED_TOOLS.len());
    assert!(bundle.iter().all(|id| ai::resolve(id).is_some()));
}

#[test]
fn ai_tools_are_validated_and_canonical() {
    use dotignore::config::parse;
    let config = parse("[ai]\ntools = [\"Claude\", \"AI\"]").unwrap();
    assert_eq!(config.ai.tools, ["claude", "ai"]);
    for bad in [
        "[ai]\ntools = []",
        "[ai]\ntools = [\"Claude\", \"CLAUDE\"]",
        "[ai]\ntools = [\"nope\"]",
        "[ai]\ntools = [\"ai:claude\"]",
        "[ai]\ntool = [\"claude\"]",
        "[update]\ncheck_selfy = true",
        "[update]\nmax_age_days = 0",
    ] {
        assert!(parse(bad).is_err(), "{bad}");
    }
}

#[test]
fn new_config_keys_round_trip_with_comments_and_crlf() {
    use dotignore::config::{Key, parse, set, unset};
    for (name, value, line) in [
        ("update.check_self", "false", "check_self = false # why\r\n"),
        ("update.self_auto", "false", "self_auto = false # why\r\n"),
        ("ai.tools", "Cursor", "tools = [\"cursor\"] # why\r\n"),
    ] {
        let key = Key::parse(name).unwrap();
        assert_eq!(key.to_string(), name);
        let (table, field) = name.split_once('.').unwrap();
        let old = if table == "ai" { "[\"ai\"]" } else { "true" };
        let text = format!("# top\r\n[{table}]\r\n{field} = {old} # why\r\n");
        let changed = set(&text, &key, &[value.into()]).unwrap();
        assert_eq!(changed, format!("# top\r\n[{table}]\r\n{line}"));
        let removed = unset(&changed, &key).unwrap().unwrap();
        assert_eq!(removed, format!("# top\r\n[{table}]\r\n"));
        assert!(parse(&removed).unwrap().update.check_self);
        assert_eq!(unset(&removed, &key), Ok(None));
        assert!(set(&text, &key, &["nope".into()]).is_err());
        assert!(set(&text, &key, &[]).is_err());
        assert!(set("[alias]\n", &key, &[value.into()]).is_err());
    }
}

/// Path, status, extra headers and body of a response.
type Route = (String, &'static str, String, Vec<u8>);

/// Answer any number of requests from a table, with 404 for the rest. Returns the
/// base URL and a log of the request heads, in lower case.
fn serve_routes(routes: Vec<Route>) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let log = Arc::new(Mutex::new(Vec::new()));
    let requests = Arc::clone(&log);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut head = String::new();
            let mut reader = BufReader::new(&stream);
            while !head.ends_with("\r\n\r\n") {
                if reader.read_line(&mut head).unwrap_or(0) == 0 {
                    break;
                }
            }
            let path = head.split(' ').nth(1).unwrap_or_default().to_string();
            requests.lock().unwrap().push(head.to_lowercase());
            let missing = (path.clone(), "404 Not Found", String::new(), vec![]);
            let (_, status, headers, body) =
                routes.iter().find(|r| r.0 == path).unwrap_or(&missing);
            let head = format!(
                "HTTP/1.1 {status}\r\n{headers}content-length: {}\r\nconnection: close\r\n\r\n",
                body.len()
            );
            // The client may hang up early, for example on an oversized body.
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(body);
        }
    });
    (base, log)
}

/// Fixed, so these tests run the same on hosts that have no release.
const TARGET: &str = "x86_64-unknown-linux-musl";
const LATEST: &str = "/releases/latest";

fn update_env(dir: &Path, base: &str) -> UpdateEnv {
    UpdateEnv {
        current_version: "0.1.0",
        target: Some(TARGET),
        exe: dir.join("ign"),
        cache_dir: dir.join("cache"),
        api_url: format!("{base}{LATEST}"),
        download_base: format!("{base}/releases/download"),
        timeout: Duration::from_secs(5),
        allow_insecure_http: true,
    }
}

/// The API's answer for release `tag`, with a download URL that must not be used.
fn release_json(tag: &str, digest: &str) -> Route {
    let body = format!(
        r#"{{"tag_name": "{tag}", "name": "x", "assets": [
            {{"name": "SHA256SUMS", "digest": null}},
            {{"name": "dotignore-{tag}-{TARGET}.tar.gz", "digest": {digest},
              "browser_download_url": "http://127.0.0.1:9/evil"}}]}}"#
    );
    let headers = "etag: \"r1\"\r\n".into();
    (LATEST.into(), "200 OK", headers, body.into_bytes())
}

fn stamp(env: &UpdateEnv, tag: &str, age: u64) {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let text = format!(
        r#"{{"etag":"\"r0\"","checked_at":{},"tag":"{tag}","version":"{}"}}"#,
        now.as_secs() - age,
        &tag[1..]
    );
    std::fs::create_dir_all(&env.cache_dir).unwrap();
    std::fs::write(env.cache_dir.join("release.json"), text).unwrap();
}

/// A file that the published crate leaves out.
fn repository_file(path: &str) -> Option<String> {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(path)).ok()
}

#[test]
fn current_target_is_one_that_is_released() {
    let target = self_update::current_target();
    assert!(target.is_none_or(|t| self_update::TARGETS.contains(&t)));
    if cfg!(target_os = "macos") {
        assert!(target.unwrap().ends_with("-apple-darwin"));
    }
    if cfg!(all(target_os = "linux", target_env = "gnu")) {
        assert_eq!(target, None);
    }
    if let Some(workflow) = repository_file(".github/workflows/release.yml") {
        for target in self_update::TARGETS {
            assert!(
                workflow.contains(&format!("target: {target} }}")),
                "{target}"
            );
        }
    }
}

#[test]
fn release_check_builds_urls_itself_and_caches_only_the_version() {
    let dir = tempfile::tempdir().unwrap();
    let (base, log) = serve_routes(vec![release_json("v0.2.0", "\"sha256:abc\"")]);
    let env = update_env(dir.path(), &base);
    let info = check_release(&env, None).unwrap().unwrap();
    assert_eq!(
        info,
        ReleaseInfo {
            tag: "v0.2.0".into(),
            version: "0.2.0".into(),
            archive_name: format!("dotignore-v0.2.0-{TARGET}.tar.gz"),
            sums_url: format!("{base}/releases/download/v0.2.0/SHA256SUMS"),
            asset_digest: Some("sha256:abc".into()),
        }
    );
    let head = log.lock().unwrap()[0].clone();
    for header in [
        "user-agent: dotignore",
        "accept: application/vnd.github+json",
        "x-github-api-version: 2022-11-28",
    ] {
        assert!(head.contains(header), "{header} not in:\n{head}");
    }
    assert!(!head.contains("if-none-match"));
    let text = std::fs::read(env.cache_dir.join("release.json")).unwrap();
    let cached: serde_json::Value = serde_json::from_slice(&text).unwrap();
    let keys: Vec<_> = cached.as_object().unwrap().keys().collect();
    assert_eq!(keys, ["checked_at", "etag", "tag", "version"]);

    // A recent check answers without a request; no TTL asks with the ETag.
    let day = Some(Duration::from_secs(24 * 60 * 60));
    let again = check_release(&env, day).unwrap().unwrap();
    assert_eq!(again.archive_name, info.archive_name);
    assert_eq!(again.sums_url, info.sums_url);
    assert_eq!(log.lock().unwrap().len(), 1);
    check_release(&env, None).unwrap();
    assert!(log.lock().unwrap()[1].contains("if-none-match: \"r1\""));
    stamp(&env, "v0.2.0", 2 * 24 * 60 * 60);
    check_release(&env, day).unwrap();
    assert_eq!(log.lock().unwrap().len(), 3, "too old to reuse");
}

#[test]
fn release_check_never_offers_a_downgrade() {
    for (tag, current, newer) in [
        ("v0.1.0", "0.1.0", false),
        ("v0.1.0+build", "0.1.0", false),
        ("v0.0.9", "0.1.0", false),
        ("v0.2.0-rc.1", "0.2.0", false),
        ("v0.2.0", "0.2.0-rc.1", true),
        ("v0.10.0", "0.9.0", true),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let (base, _) = serve_routes(vec![release_json(tag, "null")]);
        let mut env = update_env(dir.path(), &base);
        env.current_version = current;
        for ttl in [None, Some(Duration::from_secs(60))] {
            let found = check_release(&env, ttl).unwrap();
            assert_eq!(found.is_some(), newer, "{tag} over {current}");
        }
    }
}

#[test]
fn release_check_handles_other_answers() {
    let dir = tempfile::tempdir().unwrap();
    let check = |status, headers: &str, body: &str, tag: Option<&str>| {
        let route = (LATEST.into(), status, headers.into(), body.into());
        let (base, log) = serve_routes(vec![route]);
        let env = update_env(dir.path(), &base);
        let _ = std::fs::remove_file(env.cache_dir.join("release.json"));
        if let Some(tag) = tag {
            stamp(&env, tag, 99_999);
        }
        let result = check_release(&env, None);
        assert_eq!(log.lock().unwrap().len(), 1, "no retries");
        result
    };

    let same = "304 Not Modified";
    let info = check(same, "", "", Some("v0.3.0")).unwrap().unwrap();
    assert_eq!(
        info.archive_name,
        format!("dotignore-v0.3.0-{TARGET}.tar.gz")
    );
    assert_eq!(check(same, "", "", Some("v0.1.0")), Ok(None));
    assert!(check(same, "", "", None).is_err());

    let slow = "429 Too Many Requests";
    let error = check(slow, "retry-after: 60\r\n", "", None).unwrap_err();
    assert!(error.contains("retry after 60 seconds"), "{error}");
    assert!(error.contains("IGN_NO_SELF_UPDATE=1"));
    let reset = UNIX_EPOCH.elapsed().unwrap().as_secs() + 600;
    let headers = format!("x-ratelimit-reset: {reset}\r\n");
    let error = check("403 Forbidden", &headers, "", None).unwrap_err();
    assert!(error.contains("; retry after "), "{error}");
    let headers = "retry-after: Fri, 31 Dec 9999 23:59:59 GMT\r\n";
    let error = check(slow, headers, "", None).unwrap_err();
    assert!(error.contains("; retry after 2"), "{error}");
    let error = check("500 Oops", "", "", None).unwrap_err();
    assert!(error.contains("HTTP 500"));

    for body in [
        "not json",
        "{}",
        r#"{"tag_name": "nightly"}"#,
        r#"{"tag_name": "v../../x"}"#,
    ] {
        assert!(check("200 OK", "", body, None).is_err(), "{body}");
    }
    // Newer, but without an archive for this target yet: not remembered.
    let empty = r#"{"tag_name": "v0.2.0", "assets": []}"#;
    assert_eq!(check("200 OK", "", empty, None), Ok(None));
    assert!(!dir.path().join("cache/release.json").exists());
}

#[test]
fn release_check_requires_https_and_a_supported_target() {
    let dir = tempfile::tempdir().unwrap();
    let (base, log) = serve_routes(vec![release_json("v0.2.0", "null")]);
    let mut env = update_env(dir.path(), &base);
    env.allow_insecure_http = false;
    assert!(check_release(&env, None).unwrap_err().contains("HTTPS"));
    env.allow_insecure_http = true;
    env.target = None;
    assert!(check_release(&env, None).is_err());
    assert!(log.lock().unwrap().is_empty());
}

#[test]
fn release_check_ignores_a_tampered_cache() {
    let dir = tempfile::tempdir().unwrap();
    let (base, log) = serve_routes(vec![release_json("v0.2.0", "null")]);
    let env = update_env(dir.path(), &base);
    stamp(&env, "v9.9.9", 0);
    let file = env.cache_dir.join("release.json");
    let text = std::fs::read_to_string(&file).unwrap();
    let text = text.replace('{', r#"{"sums_url":"http://127.0.0.1:9/evil","#);
    std::fs::write(&file, text).unwrap();
    let day = Some(Duration::from_secs(24 * 60 * 60));
    assert_eq!(check_release(&env, day).unwrap().unwrap().tag, "v0.2.0");
    assert_eq!(log.lock().unwrap().len(), 1);
}

/// The cache only saves requests, so the answer counts even if it is not saved.
#[test]
fn release_check_works_without_a_writable_cache() {
    let dir = tempfile::tempdir().unwrap();
    let (base, _) = serve_routes(vec![release_json("v0.2.0", "null")]);
    let mut env = update_env(dir.path(), &base);
    // A file where a parent directory belongs, which stops even root.
    std::fs::write(dir.path().join("file"), "").unwrap();
    env.cache_dir = dir.path().join("file/cache");
    let info = check_release(&env, None).unwrap().unwrap();
    assert_eq!(info.tag, "v0.2.0");
}

#[cfg(unix)]
#[test]
fn release_check_refuses_a_symlinked_cache() {
    let dir = tempfile::tempdir().unwrap();
    let (base, log) = serve_routes(vec![release_json("v0.2.0", "null")]);
    let env = update_env(dir.path(), &base);
    std::fs::create_dir_all(&env.cache_dir).unwrap();
    let other = dir.path().join("other");
    std::fs::write(&other, "mine").unwrap();
    std::os::unix::fs::symlink(&other, env.cache_dir.join("release.json")).unwrap();
    assert!(check_release(&env, None).unwrap_err().contains("symlink"));
    assert_eq!(std::fs::read(&other).unwrap(), b"mine");
    assert!(log.lock().unwrap().is_empty());
}

#[test]
fn package_managers_keep_their_installations() {
    let hint = |exe: &str, vars: &[(&str, &str)]| {
        let var = |name: &str| {
            let found = vars.iter().find(|(n, _)| *n == name);
            found.map(|(_, value)| PathBuf::from(value))
        };
        self_update::package_manager_hint(&[exe.into()], &var).unwrap_or_default()
    };
    let brew = "brew upgrade dotignore";
    for prefix in [
        "/opt/homebrew",
        "/usr/local",
        "/home/linuxbrew/.linuxbrew",
        "/x",
    ] {
        let exe = format!("{prefix}/Cellar/dotignore/0.1.0/bin/ign");
        assert!(hint(&exe, &[]).contains(brew), "{exe}");
    }
    let cargo = "cargo install dotignore";
    assert!(hint("/x/bin/ign", &[("CARGO_INSTALL_ROOT", "/x")]).contains(cargo));
    assert!(hint("/me/.cargo/bin/ign", &[("HOME", "/me")]).contains(cargo));
    let tool = "installs/github-d-daemon-dotignore/0.1.0/ign";
    for (dir, vars) in [
        ("/me/.local/share/mise", &[][..]),
        ("/me/.data/mise", &[]),
        ("/me/AppData/Local/mise", &[]),
        ("/x/tools", &[("MISE_DATA_DIR", "/x/tools")]),
        ("/x/tools", &[("MISE_INSTALLS_DIR", "/x/tools/installs")]),
    ] {
        let exe = format!("{dir}/{tool}");
        assert!(hint(&exe, vars).contains("mise upgrade"), "{exe}");
    }
    let scoop = "scoop update dotignore";
    for exe in [
        "/me/scoop/apps/dotignore/current/ign.exe",
        "/x/scoop/apps/dotignore/0.3.0/ign.exe",
    ] {
        assert!(hint(exe, &[]).contains(scoop), "{exe}");
    }
    let winget = "winget upgrade d-daemon.dotignore";
    for exe in [
        "/me/AppData/Local/Microsoft/WinGet/Packages/d-daemon.dotignore_x/ign.exe",
        "/me/AppData/Local/Microsoft/WinGet/Links/ign.exe",
    ] {
        assert!(hint(exe, &[]).contains(winget), "{exe}");
    }
    if cfg!(target_os = "linux") {
        for exe in ["/usr/bin/ign", "/bin/ign"] {
            assert!(hint(exe, &[]).contains("system package"), "{exe}");
        }
        let local = hint("/usr/local/bin/ign", &[]);
        assert!(local.contains("--bin-dir"), "{local}");
    }
    if cfg!(unix) {
        // On Intel Macs this is Homebrew's prefix, but not only Homebrew's.
        let text = hint("/usr/local/bin/ign", &[("HOMEBREW_PREFIX", "/usr/local")]);
        assert!(
            text.contains("--bin-dir") && !text.contains("brew"),
            "{text}"
        );
    }
    for own in ["/me/.local/bin/ign", "/me/bin/ign", "/optional/ign"] {
        let vars = [("HOME", "/me"), ("MISE_INSTALLS_DIR", "")];
        assert_eq!(hint(own, &vars), "");
    }
}

/// Wherever it is: Python installers have no layout in common.
#[cfg(feature = "pypi")]
#[test]
fn a_pypi_build_leaves_upgrades_to_python() {
    for exe in ["/me/.local/bin/ign", "/x/venv/bin/ign"] {
        let hint = self_update::managed(Path::new(exe)).unwrap();
        assert!(hint.contains("uv tool upgrade dotignore-cli"), "{hint}");
    }
}

/// Replacing a binary, with shell scripts standing in for `ign`.
#[cfg(all(unix, not(feature = "pypi")))]
mod replacing {
    use super::*;
    use self_update::download_and_replace;
    use sha2::{Digest, Sha256};
    use std::os::unix::fs::PermissionsExt;
    use tar::EntryType;

    const STEM: &str = "dotignore-v0.2.0-x86_64-unknown-linux-musl";
    const OLD: &str = "#!/bin/sh\necho ign 0.1.0\n";
    const NEW: &str = "#!/bin/sh\necho 'ign 0.2.0 (embedded templates abcdef0)'\n";

    fn archive(entries: &[(&str, EntryType, &str)]) -> Vec<u8> {
        let gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        let mut tar = tar::Builder::new(gz);
        for (path, kind, body) in entries {
            let mut header = tar::Header::new_gnu();
            // Written directly, since the safe methods refuse the paths under test.
            header.as_old_mut().name[..path.len()].copy_from_slice(path.as_bytes());
            header.set_entry_type(*kind);
            header.set_mode(0o755);
            if matches!(kind, EntryType::Symlink | EntryType::Link) {
                header.set_link_name("/bin/sh").unwrap();
            }
            header.set_size(body.len() as u64);
            header.set_cksum();
            tar.append(&header, body.as_bytes()).unwrap();
        }
        tar.into_inner().unwrap().finish().unwrap()
    }

    /// Laid out as release.yml packs it: a directory with ign and documents.
    fn release(binary: &str) -> Vec<u8> {
        let file = |name: &str| format!("{STEM}/{name}");
        archive(&[
            (&file(""), EntryType::Directory, ""),
            (&file("LICENSE-MIT"), EntryType::Regular, "licence"),
            (&file("ign"), EntryType::Regular, binary),
            (&file("README.md"), EntryType::Regular, "readme"),
        ])
    }

    fn sha256(bytes: &[u8]) -> String {
        let digest = Sha256::digest(bytes);
        digest.iter().map(|b| format!("{b:02x}")).collect()
    }

    fn install(dir: &Path) -> PathBuf {
        let exe = dir.join("ign");
        std::fs::write(&exe, OLD).unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o750)).unwrap();
        exe
    }

    /// Update an installation in `dir` from these files.
    fn run(
        dir: &Path,
        sums: String,
        archive: Vec<u8>,
        digest: Option<String>,
    ) -> Result<(), String> {
        let digest = digest.map_or("null".into(), |d| format!("\"{d}\""));
        let file = |name: &str| format!("/releases/download/v0.2.0/{name}");
        let (base, _) = serve_routes(vec![
            release_json("v0.2.0", &digest),
            (file("SHA256SUMS"), "200 OK", String::new(), sums.into()),
            (
                file(&format!("{STEM}.tar.gz")),
                "200 OK",
                String::new(),
                archive,
            ),
        ]);
        let env = update_env(dir, &base);
        let info = check_release(&env, None)?.ok_or("nothing newer")?;
        download_and_replace(&env, &info)
    }

    /// Nothing left behind, whatever happened.
    fn assert_clean(dir: &Path) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let name = entry.unwrap().file_name().into_string().unwrap();
            assert!(!name.contains(".ign-"), "{name}");
        }
    }

    fn assert_refused(sums: String, archive: Vec<u8>, digest: Option<String>, why: &str) {
        let dir = tempfile::tempdir().unwrap();
        let exe = install(dir.path());
        let error = run(dir.path(), sums, archive, digest).unwrap_err();
        assert!(error.contains(why), "expected {why:?}, got: {error}");
        assert_eq!(std::fs::read_to_string(&exe).unwrap(), OLD, "{why}");
        assert_clean(dir.path());
    }

    #[test]
    fn a_verified_release_replaces_the_binary() {
        let archive = release(NEW);
        let hex = sha256(&archive);
        let zeros = "0".repeat(64);
        for line in [
            format!("{hex}  {STEM}.tar.gz\n"),
            format!("\\{} *{STEM}.tar.gz\r\n", hex.to_uppercase()),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let exe = install(dir.path());
            let sums = format!("{zeros}  other.zip\n\n{line}");
            let digest = Some(format!("sha256:{hex}"));
            run(dir.path(), sums, archive.clone(), digest).unwrap();
            assert_eq!(std::fs::read_to_string(&exe).unwrap(), NEW);
            let mode = std::fs::metadata(&exe).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o750);
            assert_clean(dir.path());
        }
    }

    #[test]
    fn a_symlinked_installation_stays_a_symlink() {
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("real");
        std::fs::create_dir(&real).unwrap();
        install(&real);
        let link = dir.path().join("ign");
        std::os::unix::fs::symlink("real/ign", &link).unwrap();
        let archive = release(NEW);
        let sums = format!("{}  {STEM}.tar.gz\n", sha256(&archive));
        run(dir.path(), sums, archive, None).unwrap();
        assert_eq!(std::fs::read_link(&link).unwrap(), Path::new("real/ign"));
        assert_eq!(std::fs::read_to_string(real.join("ign")).unwrap(), NEW);
        assert_clean(&real);
    }

    #[test]
    fn a_cached_release_can_be_installed() {
        let dir = tempfile::tempdir().unwrap();
        let exe = install(dir.path());
        let archive = release(NEW);
        let sums = format!("{}  {STEM}.tar.gz\n", sha256(&archive));
        let file = |name: &str| format!("/releases/download/v0.2.0/{name}");
        let (base, log) = serve_routes(vec![
            (LATEST.into(), "304 Not Modified", String::new(), vec![]),
            (file("SHA256SUMS"), "200 OK", String::new(), sums.into()),
            (
                file(&format!("{STEM}.tar.gz")),
                "200 OK",
                String::new(),
                archive,
            ),
        ]);
        let env = update_env(dir.path(), &base);
        stamp(&env, "v0.2.0", 0);
        let mut info = check_release(&env, None).unwrap().unwrap();
        assert!(log.lock().unwrap()[0].contains("if-none-match: \"r0\""));
        // Download URLs are derived again, so this one is not used.
        info.sums_url = "http://127.0.0.1:9/evil".into();
        download_and_replace(&env, &info).unwrap();
        assert_eq!(std::fs::read_to_string(&exe).unwrap(), NEW);
        info.archive_name = "../../evil.tar.gz".into();
        assert!(download_and_replace(&env, &info).is_err());
    }

    #[test]
    fn bad_checksum_lists_are_refused() {
        let archive = release(NEW);
        let hex = sha256(&archive);
        let name = format!("{STEM}.tar.gz");
        let good = format!("{hex}  {name}\n");
        for (sums, why) in [
            (String::new(), "does not list"),
            (format!("{hex}  other.tar.gz\n"), "does not list"),
            (format!("{good}{good}"), "twice"),
            (format!("{}  {name}\n", "0".repeat(64)), "checksum mismatch"),
            (format!("{}  {name}\n", &hex[1..]), "malformed"),
            (format!("{hex}0  {name}\n"), "malformed"),
            (format!("{}g  {name}\n", &hex[1..]), "malformed"),
            (format!("{good}{hex}  ../x\n"), "malformed"),
            (format!("{good}{hex}  a/b\n"), "malformed"),
            (format!("{good}{hex}  a\\b\n"), "malformed"),
            (format!("{good}{hex}\n"), "malformed"),
            (format!("{good}{hex}  a b\n"), "malformed"),
        ] {
            assert_refused(sums, archive.clone(), None, why);
        }
        for digest in [format!("sha256:{}", "0".repeat(64)), format!("md5:{hex}")] {
            assert_refused(good.clone(), archive.clone(), Some(digest), "disagree");
        }
    }

    #[test]
    fn bad_archives_and_binaries_are_refused() {
        let ign = format!("{STEM}/ign");
        let good = (ign.as_str(), EntryType::Regular, NEW);
        let file = |path| archive(&[good, (path, EntryType::Regular, "x")]);
        let escape = format!("{STEM}/../../evil");
        let beside = format!("{STEM}-evil/ign");
        for (archive, why) in [
            (file("../../evil"), "unexpected archive entry"),
            (file("/ign"), "unexpected archive entry"),
            (file("other-dir/ign"), "unexpected archive entry"),
            (file(&escape), "unexpected archive entry"),
            (file(&beside), "unexpected archive entry"),
            (archive(&[(&ign, EntryType::Symlink, "")]), "link"),
            (archive(&[(&ign, EntryType::Link, "")]), "link"),
            (archive(&[(&ign, EntryType::Directory, "")]), "not a file"),
            (archive(&[good, good]), "more than one"),
            (archive(&[(&ign, EntryType::Regular, "")]), "size"),
            (archive(&[]), "does not contain ign"),
            (b"not an archive".to_vec(), "bad archive"),
            (release(OLD), "does not report version 0.2.0"),
            (
                release("#!/bin/sh\necho 0.2.0\nexit 1\n"),
                "does not report",
            ),
            (release("not a program"), "new binary does not"),
        ] {
            let sums = format!("{}  {STEM}.tar.gz\n", sha256(&archive));
            assert_refused(sums, archive, None, why);
        }
        let whole = release(NEW);
        let sums = format!("{}  {STEM}.tar.gz\n", sha256(&whole));
        let half = whole[..whole.len() / 2].to_vec();
        assert_refused(sums.clone(), half, None, "checksum mismatch");
        let huge = vec![0; 50 * 1024 * 1024 + 1];
        assert_refused(sums, huge, None, "cannot download");
    }

    #[test]
    fn an_unwritable_installation_is_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        std::fs::create_dir(&bin).unwrap();
        let exe = install(&bin);
        let mode = |mode| {
            std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(mode)).unwrap();
        };
        mode(0o555);
        // Root may write anywhere.
        if std::fs::write(bin.join("probe"), "").is_err() {
            let (base, log) = serve_routes(vec![]);
            let mut env = update_env(dir.path(), &base);
            env.exe = exe.clone();
            assert!(self_update::blocked(&env).unwrap().contains("--bin-dir"));
            let info = ReleaseInfo {
                tag: "v0.2.0".into(),
                version: "0.2.0".into(),
                archive_name: format!("{STEM}.tar.gz"),
                sums_url: String::new(),
                asset_digest: None,
            };
            assert_eq!(download_and_replace(&env, &info), Ok(()));
            assert!(log.lock().unwrap().is_empty());
            assert_eq!(std::fs::read_to_string(&exe).unwrap(), OLD);
        }
        mode(0o755);
    }
}
