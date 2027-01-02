//! Checks GitHub Releases for a newer `ign` and replaces the running binary.
//!
//! Downloads come only from URLs built here out of a pinned HTTPS base and a
//! validated version, never from the API response or the cache. `SHA256SUMS`
//! proves that a download is intact, not who made it; releases carry build
//! provenance attestations for that.

use crate::source;
use crate::ui;
use crate::writer::{self, write_atomic};
use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::cmp::Ordering;
use std::env;
use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const API_URL: &str = "https://api.github.com/repos/d-daemon/dotignore/releases/latest";
pub const DOWNLOAD_BASE: &str = "https://github.com/d-daemon/dotignore/releases/download";

/// The targets built by .github/workflows/release.yml.
pub const TARGETS: [&str; 6] = [
    "aarch64-apple-darwin",
    "x86_64-apple-darwin",
    "x86_64-unknown-linux-musl",
    "aarch64-unknown-linux-musl",
    "x86_64-pc-windows-msvc",
    "aarch64-pc-windows-msvc",
];

const MAX_TEXT: u64 = 1024 * 1024;
const MAX_ARCHIVE: u64 = 50 * 1024 * 1024;
const MAX_BINARY: u64 = 50 * 1024 * 1024;
const MAX_UNPACKED: u64 = 2 * MAX_BINARY;
const MAX_STAMP: u64 = 4096;

const UNSUPPORTED: &str = "self-update is not supported on this target";
const REINSTALL: &str =
    "reinstall to a user-writable path, e.g. install.sh --bin-dir \"$HOME/.local/bin\"";

const PYPI_HINT: &str = "ign was installed from PyPI; run `uv tool upgrade dotignore-cli`, \
     `pipx upgrade dotignore-cli` or `pip install --upgrade dotignore-cli`";

/// Everything the updater takes from its surroundings, so tests can replace it.
pub struct UpdateEnv {
    pub current_version: &'static str,
    /// `None` when no release is built for this platform.
    pub target: Option<&'static str>,
    pub exe: PathBuf,
    pub cache_dir: PathBuf,
    pub api_url: String,
    pub download_base: String,
    pub timeout: Duration,
    /// For a local test server only.
    pub allow_insecure_http: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub tag: String,
    pub version: String,
    pub archive_name: String,
    pub sums_url: String,
    /// GitHub's own digest of the archive, such as `sha256:<hex>`, when known.
    pub asset_digest: Option<String>,
}

/// The release target this binary corresponds to.
pub fn current_target() -> Option<&'static str> {
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        Some("aarch64-apple-darwin")
    } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
        Some("x86_64-apple-darwin")
    } else if cfg!(all(
        target_os = "linux",
        target_env = "musl",
        target_arch = "x86_64"
    )) {
        Some("x86_64-unknown-linux-musl")
    } else if cfg!(all(
        target_os = "linux",
        target_env = "musl",
        target_arch = "aarch64"
    )) {
        Some("aarch64-unknown-linux-musl")
    } else if cfg!(all(windows, target_env = "msvc", target_arch = "x86_64")) {
        Some("x86_64-pc-windows-msvc")
    } else if cfg!(all(windows, target_env = "msvc", target_arch = "aarch64")) {
        Some("aarch64-pc-windows-msvc")
    } else {
        None
    }
}

pub fn production_env() -> Result<UpdateEnv, String> {
    Ok(UpdateEnv {
        current_version: env!("CARGO_PKG_VERSION"),
        target: current_target(),
        exe: env::current_exe().map_err(|e| format!("cannot locate the running binary: {e}"))?,
        cache_dir: source::cache_dir().ok_or("no cache directory")?,
        api_url: API_URL.into(),
        download_base: DOWNLOAD_BASE.into(),
        // Long enough for the archive on a slow connection.
        timeout: Duration::from_secs(60),
        allow_insecure_http: false,
    })
}

/// The last seen release. It never holds URLs or checksums, so a tampered cache
/// cannot redirect a download.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ReleaseStamp {
    etag: Option<String>,
    /// Seconds since the Unix epoch.
    checked_at: u64,
    tag: String,
    version: String,
}

fn stamp_path(env: &UpdateEnv) -> PathBuf {
    env.cache_dir.join("release.json")
}

/// Whether the stamp exists. Anything but a regular file is an error: following a
/// link would read or replace a file elsewhere.
fn stamp_size(path: &Path) -> Result<Option<u64>, String> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => Err(format!(
            "release cache stamp {} is a symlink; refusing to use it",
            path.display()
        )),
        Ok(meta) if !meta.is_file() => Err(format!(
            "release cache stamp {} is not a file",
            path.display()
        )),
        Ok(meta) => Ok(Some(meta.len())),
        // Missing, or out of reach, which `save_stamp` reports.
        Err(_) => Ok(None),
    }
}

/// `None` when there is no stamp or its content is not one `ign` writes.
fn read_stamp(env: &UpdateEnv) -> Result<Option<ReleaseStamp>, String> {
    let path = stamp_path(env);
    Ok(stamp_size(&path)?
        .filter(|size| *size <= MAX_STAMP)
        .and_then(|_| fs::read(&path).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .filter(|stamp: &ReleaseStamp| parse_tag(&stamp.tag).is_ok()))
}

fn write_stamp(env: &UpdateEnv, stamp: &ReleaseStamp) -> Result<(), String> {
    let path = stamp_path(env);
    stamp_size(&path)?;
    let text = serde_json::to_string(stamp).map_err(|e| e.to_string())?;
    write_atomic(&path, text.as_bytes())
        .map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// The stamp only saves requests, so failing to write it is not an error.
fn save_stamp(env: &UpdateEnv, stamp: &ReleaseStamp) {
    if let Err(e) = write_stamp(env, stamp) {
        ui::warning(format!("could not remember the release check: {e}"));
    }
}

fn epoch_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

/// A tag is `v` and a semantic version. That leaves no room for path separators
/// or `..`, so a parsed tag is safe in a URL or file name.
fn parse_tag(tag: &str) -> Result<Version, String> {
    tag.strip_prefix('v')
        .and_then(|v| Version::parse(v).ok())
        .ok_or_else(|| format!("unexpected release tag {tag:?}"))
}

/// The archive that release.yml builds for `target`.
fn archive_name(version: &Version, target: &str) -> Result<String, String> {
    if !TARGETS.contains(&target) {
        return Err(UNSUPPORTED.into());
    }
    let ext = if target.contains("windows") {
        "zip"
    } else {
        "tar.gz"
    };
    Ok(format!("dotignore-v{version}-{target}.{ext}"))
}

fn release_url(env: &UpdateEnv, version: &Version, file: &str) -> String {
    let base = env.download_base.trim_end_matches('/');
    format!("{base}/v{version}/{file}")
}

/// The release named by `tag`, or `None` unless it is newer than this binary.
fn info_from_tag(env: &UpdateEnv, tag: &str) -> Result<Option<ReleaseInfo>, String> {
    let version = parse_tag(tag)?;
    let current = Version::parse(env.current_version).map_err(|e| e.to_string())?;
    // Precedence ignores build metadata.
    if version.cmp_precedence(&current) != Ordering::Greater {
        return Ok(None);
    }
    Ok(Some(ReleaseInfo {
        tag: tag.into(),
        version: version.to_string(),
        archive_name: archive_name(&version, env.target.ok_or(UNSUPPORTED)?)?,
        sums_url: release_url(env, &version, "SHA256SUMS"),
        asset_digest: None,
    }))
}

fn check_url(url: &str, env: &UpdateEnv) -> Result<(), String> {
    let insecure = env.allow_insecure_http && url.starts_with("http://");
    if !url.starts_with("https://") && !insecure {
        return Err(format!("refusing insecure URL (HTTPS required): {url}"));
    }
    if url.contains('@') || url.bytes().any(|b| b.is_ascii_control()) {
        return Err("invalid download URL".into());
    }
    Ok(())
}

fn agent(env: &UpdateEnv) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(env.timeout))
        .timeout_connect(Some(env.timeout.min(Duration::from_secs(10))))
        .http_status_as_error(false)
        // Also holds for redirects, which GitHub uses for downloads.
        .https_only(!env.allow_insecure_http)
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                .build(),
        )
        .build()
        .into()
}

/// Look up the latest release. `None` when it is not newer than this binary or
/// has no archive for this target. A check younger than `ttl` is reused without
/// a request; without a `ttl` GitHub is always asked, with the cached ETag.
pub fn check_release(
    env: &UpdateEnv,
    ttl: Option<Duration>,
) -> Result<Option<ReleaseInfo>, String> {
    check_url(&env.api_url, env)?;
    check_url(&env.download_base, env)?;
    if env.target.is_none() {
        return Err(UNSUPPORTED.into());
    }
    let stamp = read_stamp(env)?;
    let now = epoch_now();
    if let (Some(ttl), Some(stamp)) = (ttl, &stamp)
        && now
            .checked_sub(stamp.checked_at)
            .is_some_and(|age| age < ttl.as_secs())
    {
        return info_from_tag(env, &stamp.tag);
    }

    let mut request = agent(env)
        .get(&env.api_url)
        .header("user-agent", "dotignore")
        .header("accept", "application/vnd.github+json")
        .header("x-github-api-version", "2022-11-28");
    if let Some(etag) = stamp.as_ref().and_then(|s| s.etag.as_ref()) {
        request = request.header("if-none-match", etag);
    }
    let mut response = request.call().map_err(|e| e.to_string())?;
    let header = |name: &str| {
        let value = response.headers().get(name)?;
        value.to_str().ok().map(str::to_string)
    };
    match response.status().as_u16() {
        200 => {}
        304 => {
            let mut stamp = stamp.ok_or("release cache missing after 304 response")?;
            stamp.checked_at = now;
            save_stamp(env, &stamp);
            return info_from_tag(env, &stamp.tag);
        }
        status @ (403 | 429) => {
            let wait = header("retry-after")
                .and_then(|v| {
                    let seconds = v.trim().parse().ok();
                    seconds.or_else(|| http_date(&v)?.checked_sub(now))
                })
                .or_else(|| {
                    let reset: u64 = header("x-ratelimit-reset")?.trim().parse().ok()?;
                    reset.checked_sub(now)
                })
                .map(|seconds| format!("; retry after {seconds} seconds"))
                .unwrap_or_default();
            return Err(format!(
                "GitHub refused the request (HTTP {status}){wait}; set IGN_NO_SELF_UPDATE=1 \
                 or update.check_self = false to disable release checks"
            ));
        }
        status => return Err(format!("GitHub release check failed (HTTP {status})")),
    }
    let etag = header("etag");
    let body = response
        .body_mut()
        .with_config()
        .limit(MAX_TEXT)
        .read_to_vec()
        .map_err(|e| e.to_string())?;

    #[derive(Deserialize)]
    struct Release {
        tag_name: String,
        #[serde(default)]
        assets: Vec<Asset>,
    }
    #[derive(Deserialize)]
    struct Asset {
        name: String,
        digest: Option<String>,
    }
    let release: Release =
        serde_json::from_slice(&body).map_err(|e| format!("unexpected release data: {e}"))?;
    let mut info = info_from_tag(env, &release.tag_name)?;
    if let Some(info) = &mut info {
        let mut assets = release.assets.into_iter();
        let Some(asset) = assets.find(|a| a.name == info.archive_name) else {
            // Perhaps still being uploaded, so do not remember this check.
            return Ok(None);
        };
        info.asset_digest = asset.digest;
    }
    let version = parse_tag(&release.tag_name)?.to_string();
    let stamp = ReleaseStamp {
        etag,
        checked_at: now,
        tag: release.tag_name,
        version,
    };
    save_stamp(env, &stamp);
    Ok(info)
}

/// Seconds since the epoch of a date like `Wed, 21 Oct 2015 07:28:00 GMT`.
fn http_date(text: &str) -> Option<u64> {
    let (_, rest) = text.trim().split_once(", ")?;
    let parts: Vec<&str> = rest.split(' ').collect();
    let [day, month, year, time, "GMT"] = parts[..] else {
        return None;
    };
    let months = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let month = months.iter().position(|m| *m == month)? as u64 + 1;
    let (day, year): (u64, u64) = (day.parse().ok()?, year.parse().ok()?);
    if !(1..=31).contains(&day) || !(1970..=9999).contains(&year) {
        return None;
    }
    let time: Vec<u64> = time
        .split(':')
        .map(|p| p.parse().ok().filter(|n| *n < 61))
        .collect::<Option<_>>()?;
    let [hours, minutes, seconds] = time[..] else {
        return None;
    };
    // Days since 1 March of year 0, with leap days at the end of each year.
    let (y, m) = if month > 2 {
        (year, month - 3)
    } else {
        (year - 1, month + 9)
    };
    let days = 365 * y + y / 4 - y / 100 + y / 400 + (153 * m + 2) / 5 + day - 1;
    Some(((days - 719_468) * 24 + hours) * 3600 + minutes * 60 + seconds)
}

fn fetch(env: &UpdateEnv, url: &str, limit: u64) -> Result<Vec<u8>, String> {
    check_url(url, env)?;
    let mut response = agent(env)
        .get(url)
        .header("user-agent", "dotignore")
        .call()
        .map_err(|e| format!("cannot download {url}: {e}"))?;
    let status = response.status().as_u16();
    if status != 200 {
        return Err(format!("cannot download {url} (HTTP {status})"));
    }
    response
        .body_mut()
        .with_config()
        .limit(limit)
        .read_to_vec()
        .map_err(|e| format!("cannot download {url}: {e}"))
}

fn is_sha256(hex: &str) -> bool {
    hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The digest of `archive` in the output of `sha256sum`. Strict: one odd line
/// rejects the file, and the archive must be listed exactly once.
fn listed_digest(sums: &[u8], archive: &str) -> Result<String, String> {
    let sums = std::str::from_utf8(sums).map_err(|_| "SHA256SUMS is not UTF-8")?;
    let mut found = None;
    for line in sums.lines().map(str::trim_ascii).filter(|l| !l.is_empty()) {
        let malformed = || format!("malformed line in SHA256SUMS: {line:?}");
        let fields: Vec<&str> = line.split_ascii_whitespace().collect();
        let [hex, name] = fields[..] else {
            return Err(malformed());
        };
        // `sha256sum` escapes with a leading `\` and marks binary mode with `*`.
        let hex = hex.strip_prefix('\\').unwrap_or(hex);
        let name = name.strip_prefix('*').unwrap_or(name);
        let unsafe_name = name.is_empty()
            || name.contains(['/', '\\'])
            || name.contains("..")
            || name.contains(char::is_control);
        if !is_sha256(hex) || unsafe_name {
            return Err(malformed());
        }
        if name == archive && found.replace(hex.to_ascii_lowercase()).is_some() {
            return Err(format!("SHA256SUMS lists {archive} twice"));
        }
    }
    found.ok_or_else(|| format!("SHA256SUMS does not list {archive}"))
}

/// Refuse archive entries outside the single top-level directory `stem`.
fn check_entry(path: &str, stem: &str) -> Result<(), String> {
    let inside = path
        .strip_prefix(stem)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'));
    let clean = !path.contains('\\')
        && path
            .strip_suffix('/')
            .unwrap_or(path)
            .split('/')
            .all(|part| !matches!(part, "" | "." | ".."));
    if inside && clean {
        Ok(())
    } else {
        Err(format!("unexpected archive entry: {path}"))
    }
}

/// Keep the binary's content, refusing a second one and implausible sizes.
fn take_binary(found: &mut Option<Vec<u8>>, entry: impl Read) -> Result<(), String> {
    let mut bytes = Vec::new();
    entry
        .take(MAX_BINARY + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("bad archive: {e}"))?;
    if bytes.is_empty() || bytes.len() as u64 > MAX_BINARY {
        return Err("the binary in the archive has an unexpected size".into());
    }
    if found.replace(bytes).is_some() {
        return Err("the archive holds more than one binary".into());
    }
    Ok(())
}

/// Read `<stem>/ign` from a release archive. The licences and README next to it
/// are checked for safe paths and skipped; nothing is unpacked to disk.
fn extract(archive: &[u8], name: &str) -> Result<Vec<u8>, String> {
    let found = if let Some(stem) = name.strip_suffix(".tar.gz") {
        extract_tar(archive, stem)?
    } else if let Some(stem) = name.strip_suffix(".zip") {
        extract_zip(archive, stem)?
    } else {
        None
    };
    found.ok_or_else(|| format!("{name} does not contain ign"))
}

fn extract_tar(archive: &[u8], stem: &str) -> Result<Option<Vec<u8>>, String> {
    let bad = |e: io::Error| format!("bad archive: {e}");
    let gz = flate2::read::GzDecoder::new(archive).take(MAX_UNPACKED);
    let mut tar = tar::Archive::new(gz);
    let mut found = None;
    for entry in tar.entries().map_err(bad)? {
        let entry = entry.map_err(bad)?;
        let path = String::from_utf8_lossy(&entry.path_bytes()).into_owned();
        check_entry(&path, stem)?;
        let kind = entry.header().entry_type();
        if !kind.is_file() && !kind.is_dir() {
            return Err(format!(
                "unexpected archive entry: {path} is a link or device"
            ));
        }
        if path == format!("{stem}/ign") {
            if !kind.is_file() {
                return Err(format!("unexpected archive entry: {path} is not a file"));
            }
            take_binary(&mut found, entry)?;
        }
    }
    Ok(found)
}

#[cfg(windows)]
fn extract_zip(archive: &[u8], stem: &str) -> Result<Option<Vec<u8>>, String> {
    let bad = |e: zip::result::ZipError| format!("bad archive: {e}");
    let mut zip = zip::ZipArchive::new(io::Cursor::new(archive)).map_err(bad)?;
    let mut found = None;
    for i in 0..zip.len() {
        let entry = zip.by_index(i).map_err(bad)?;
        let path = entry.name().map_err(bad)?.into_owned();
        check_entry(&path, stem)?;
        if entry.unix_mode().is_some_and(|m| m & 0o170000 == 0o120000) {
            return Err(format!("unexpected archive entry: {path} is a link"));
        }
        if path == format!("{stem}/ign.exe") {
            take_binary(&mut found, entry)?;
        }
    }
    Ok(found)
}

#[cfg(not(windows))]
fn extract_zip(_: &[u8], _: &str) -> Result<Option<Vec<u8>>, String> {
    Err("zip archives are for Windows only".into())
}

/// The new binary next to the installed one, deleted again when dropped.
struct Staged(PathBuf);

impl Drop for Staged {
    fn drop(&mut self) {
        // Fails harmlessly after the file was moved into place.
        let _ = fs::remove_file(&self.0);
    }
}

fn stage(target: &Path, binary: &[u8]) -> io::Result<Staged> {
    let mut name = target.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".ign-update-{}", std::process::id()));
    let path = target.with_file_name(name);
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)?;
    let staged = Staged(path);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(target).map_or(0o755, |m| m.permissions().mode() & 0o777);
        file.set_permissions(fs::Permissions::from_mode(mode))?;
    }
    file.write_all(binary)?;
    file.sync_all()?;
    Ok(staged)
}

/// Run the new binary once, so a broken one never replaces a working one.
fn smoke_test(staged: &Path, version: &str) -> Result<(), String> {
    let mut attempts = 0;
    let output = loop {
        let result = Command::new(staged)
            .arg("--version")
            .stdin(Stdio::null())
            .output();
        match result {
            // Another thread that is just starting a process can briefly hold the
            // file open for writing.
            Err(e) if e.kind() == io::ErrorKind::ExecutableFileBusy && attempts < 20 => {
                attempts += 1;
                std::thread::sleep(Duration::from_millis(50));
            }
            result => break result.map_err(|e| format!("the new binary does not run: {e}"))?,
        }
    };
    let text = String::from_utf8_lossy(&output.stdout);
    if !output.status.success() || !text.split_whitespace().any(|word| word == version) {
        return Err(format!("the new binary does not report version {version}"));
    }
    Ok(())
}

/// How to upgrade an `ign` that a package manager or administrator installed at
/// one of `paths`. `var` looks up an environment variable.
pub fn package_manager_hint(
    paths: &[PathBuf],
    var: &dyn Fn(&str) -> Option<PathBuf>,
) -> Option<String> {
    let under = |prefixes: &[Option<PathBuf>]| {
        prefixes
            .iter()
            .flatten()
            .filter(|prefix| !prefix.as_os_str().is_empty())
            .any(|prefix| paths.iter().any(|path| path.starts_with(prefix)))
    };
    // Finds a package manager's directory wherever its root was moved to.
    let inside = |parent: &str, child: &str| {
        paths.iter().any(|path| {
            let names: Vec<_> = path.iter().collect();
            names.windows(2).any(|w| w[0] == parent && w[1] == child)
        })
    };
    let fixed = |path: &str| Some(PathBuf::from(path));
    let bin = |root: Option<PathBuf>| root.map(|root| root.join("bin"));
    // Not all of Homebrew's prefix, which can be `/usr/local`.
    if inside("Cellar", "dotignore") {
        return Some("ign was installed by Homebrew; run `brew upgrade dotignore`".into());
    }
    if under(&[
        bin(var("CARGO_INSTALL_ROOT")),
        bin(var("CARGO_HOME")),
        bin(var("HOME").map(|home| home.join(".cargo"))),
        bin(var("USERPROFILE").map(|home| home.join(".cargo"))),
    ]) {
        return Some("ign was installed by Cargo; run `cargo install dotignore --locked`".into());
    }
    if inside("mise", "installs")
        || under(&[
            var("MISE_INSTALLS_DIR"),
            var("MISE_DATA_DIR").map(|dir| dir.join("installs")),
        ])
    {
        return Some("ign was installed by mise; run `mise upgrade`".into());
    }
    if inside("apps", "dotignore") {
        return Some("ign was installed by Scoop; run `scoop update dotignore`".into());
    }
    // WinGet runs a portable program through a link, from a directory of its own.
    if inside("WinGet", "Packages") || inside("WinGet", "Links") {
        return Some("ign was installed by WinGet; run `winget upgrade d-daemon.dotignore`".into());
    }
    // The .deb, .rpm and AUR packages. `/bin` is a link to `/usr/bin` on most systems.
    if cfg!(target_os = "linux")
        && paths
            .iter()
            .any(|path| path == Path::new("/usr/bin/ign") || path == Path::new("/bin/ign"))
    {
        return Some(
            "ign was installed by a system package; upgrade it with your package manager, \
             or install the newer .deb or .rpm from \
             https://github.com/d-daemon/dotignore/releases/latest"
                .into(),
        );
    }
    let system: &[Option<PathBuf>] = if cfg!(windows) {
        &[
            var("ProgramFiles"),
            var("ProgramFiles(x86)"),
            fixed("C:\\Program Files"),
        ]
    } else {
        &[fixed("/usr"), fixed("/bin"), fixed("/opt"), fixed("/nix")]
    };
    under(system).then(|| format!("ign is in a system directory; {REINSTALL}"))
}

/// The `package_manager_hint` for the installation at `exe`.
pub fn managed(exe: &Path) -> Option<String> {
    // Set in pyproject.toml. Python installers use too many layouts to go by the path.
    if cfg!(feature = "pypi") {
        return Some(PYPI_HINT.into());
    }
    let mut paths = vec![exe.to_path_buf()];
    paths.extend(writer::real_path(exe).ok());
    paths.extend(fs::canonicalize(exe).ok());
    package_manager_hint(&paths, &|name| env::var_os(name).map(PathBuf::from))
}

/// Why this installation must not replace itself, with what to do instead.
pub fn blocked(env: &UpdateEnv) -> Option<String> {
    let real = match writer::real_path(&env.exe) {
        Ok(path) => path,
        Err(e) => return Some(format!("cannot resolve {}: {e}", env.exe.display())),
    };
    if let Some(hint) = managed(&env.exe) {
        return Some(hint);
    }
    if cfg!(windows) && env.exe.is_symlink() {
        // Replacing the running executable would replace the link instead.
        return Some(format!("it is a symbolic link; {REINSTALL}"));
    }
    let dir = real.parent().unwrap_or(Path::new("."));
    writer::probe_writable(dir, "write-probe")
        .err()
        .map(|e| format!("cannot write to {} ({e}); {REINSTALL}", dir.display()))
}

/// Download, verify and install `info`. When the installation is not `ign`'s to
/// replace, only warns; see `blocked`.
pub fn download_and_replace(env: &UpdateEnv, info: &ReleaseInfo) -> Result<(), String> {
    if let Some(reason) = blocked(env) {
        ui::warning(format!("{} was not updated: {reason}", ui::path(&env.exe)));
        return Ok(());
    }
    // Derived again: only the tag is taken from `info`, and it is validated.
    let version = parse_tag(&info.tag)?;
    let archive_name = archive_name(&version, env.target.ok_or(UNSUPPORTED)?)?;
    if info.version != version.to_string() || info.archive_name != archive_name {
        return Err("inconsistent release information".into());
    }

    let sums = fetch(env, &release_url(env, &version, "SHA256SUMS"), MAX_TEXT)?;
    let expected = listed_digest(&sums, &archive_name)?;
    if let Some(digest) = &info.asset_digest {
        let hex = digest.strip_prefix("sha256:").filter(|hex| is_sha256(hex));
        if !hex.is_some_and(|hex| hex.eq_ignore_ascii_case(&expected)) {
            return Err(format!(
                "SHA256SUMS and GitHub disagree about the digest of {archive_name}"
            ));
        }
    }
    let archive = fetch(env, &release_url(env, &version, &archive_name), MAX_ARCHIVE)?;
    let actual: String = Sha256::digest(&archive)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    if actual != expected {
        return Err(format!("checksum mismatch for {archive_name}"));
    }
    let binary = extract(&archive, &archive_name)?;

    let explain = |e: io::Error| match e.kind() {
        io::ErrorKind::PermissionDenied => {
            format!("cannot replace the installed binary; {REINSTALL}")
        }
        _ => format!("cannot replace the installed binary: {e}"),
    };
    // The file itself rather than a link to it, so links keep working.
    let target = writer::real_path(&env.exe).map_err(explain)?;
    let staged = stage(&target, &binary).map_err(explain)?;
    smoke_test(&staged.0, &info.version)?;
    replace(&staged.0, &target).map_err(explain)
}

#[cfg(not(windows))]
fn replace(staged: &Path, target: &Path) -> io::Result<()> {
    fs::rename(staged, target)
}

/// Windows cannot replace a running executable directly.
#[cfg(windows)]
fn replace(staged: &Path, target: &Path) -> io::Result<()> {
    if env::current_exe().is_ok_and(|exe| exe == target) {
        self_replace::self_replace(staged)
    } else {
        fs::rename(staged, target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn http_dates() {
        assert_eq!(http_date("Thu, 01 Jan 1970 00:00:00 GMT"), Some(0));
        let date = http_date("Wed, 21 Oct 2015 07:28:00 GMT");
        assert_eq!(date, Some(1_445_412_480));
        let leap = http_date("Thu, 29 Feb 2024 23:59:59 GMT");
        assert_eq!(leap, Some(1_709_251_199));
        for bad in [
            "",
            "60",
            "Wed, 21 Foo 2015 07:28:00 GMT",
            "Wed, 21 Oct 2015",
        ] {
            assert_eq!(http_date(bad), None, "{bad}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn zip_archives() {
        use zip::write::{SimpleFileOptions, ZipWriter};
        let build = |names: &[&str]| {
            let mut zip = ZipWriter::new(io::Cursor::new(Vec::new()));
            zip.add_directory("s/", SimpleFileOptions::default())
                .unwrap();
            for name in names {
                zip.start_file(*name, SimpleFileOptions::default()).unwrap();
                zip.write_all(b"binary").unwrap();
            }
            zip.finish().unwrap().into_inner()
        };
        let good = build(&["s/README.md", "s/ign.exe"]);
        assert_eq!(extract(&good, "s.zip"), Ok(b"binary".to_vec()));
        for names in [&["s/README.md"][..], &["s/ign.exe", "other/ign.exe"]] {
            assert!(extract(&build(names), "s.zip").is_err(), "{names:?}");
        }
        assert!(extract(b"not a zip", "s.zip").is_err());
    }

    #[test]
    fn only_https_urls_without_credentials() {
        let mut env = UpdateEnv {
            current_version: "0.1.0",
            target: None,
            exe: PathBuf::new(),
            cache_dir: PathBuf::new(),
            api_url: String::new(),
            download_base: String::new(),
            timeout: Duration::from_secs(1),
            allow_insecure_http: false,
        };
        assert!(check_url(API_URL, &env).is_ok() && check_url(DOWNLOAD_BASE, &env).is_ok());
        for bad in ["http://x/", "file:///x", "https://me@x/", "https://x/\n"] {
            assert!(check_url(bad, &env).is_err(), "{bad}");
        }
        env.allow_insecure_http = true;
        assert!(check_url("http://x/", &env).is_ok());
        assert!(check_url("file:///x", &env).is_err());
    }
}
