use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

pub const REPO: &str = "BajekekButLost/rhylo";
pub const PAGE: &str = "https://github.com/BajekekButLost/rhylo";
pub const BIN: &str = "rhylo";
pub const NAG_AFTER_DAYS: u64 = 7;
pub const LOCK_AFTER_DAYS: u64 = 30;
const DAY: u64 = 24 * 60 * 60;
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(600);
const MAX_BINARY: u64 = 200 * 1024 * 1024;
const MAX_ICON: usize = 1024 * 1024;
const WINDOW_GRACE: Duration = Duration::from_millis(1500);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Notice,
    Nag,
    Locked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Countdown {
    pub since: u64,
    #[serde(default)]
    pub told: bool,
}

impl Countdown {
    pub fn path() -> Option<PathBuf> {
        Some(dirs::state_dir().or_else(dirs::data_local_dir)?.join("lyrminal").join("rhylo.json"))
    }

    pub fn load_or_start() -> Self {
        let saved = Self::path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|t| serde_json::from_str::<Self>(&t).ok());
        match saved {
            Some(c) => c,
            None => {
                let c = Self {
                    since: unix_now(),
                    told: false,
                };
                c.save();
                c
            }
        }
    }

    pub fn save(&self) {
        let Some(path) = Self::path() else { return };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(text) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(path, text);
        }
    }

    pub fn phase_at(&self, now: u64) -> Phase {
        let days = now.saturating_sub(self.since) / DAY;
        if days >= LOCK_AFTER_DAYS {
            Phase::Locked
        } else if days >= NAG_AFTER_DAYS {
            Phase::Nag
        } else {
            Phase::Notice
        }
    }

    pub fn phase(&self) -> Phase {
        self.phase_at(unix_now())
    }

    pub fn nag_at(&self) -> u64 {
        self.since + NAG_AFTER_DAYS * DAY
    }

    pub fn lock_at(&self) -> u64 {
        self.since + LOCK_AFTER_DAYS * DAY
    }

    pub fn days_left_at(&self, now: u64) -> u64 {
        self.lock_at().saturating_sub(now).div_ceil(DAY)
    }

    pub fn days_left(&self) -> u64 {
        self.days_left_at(unix_now())
    }
}

pub fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

#[cfg(unix)]
fn local_offset(secs: u64) -> i64 {
    let t = secs as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    if unsafe { libc::localtime_r(&t, &mut tm) }.is_null() {
        return 0;
    }
    tm.tm_gmtoff as i64
}

#[cfg(not(unix))]
fn local_offset(_secs: u64) -> i64 {
    0
}

pub fn day_name(secs: u64) -> String {
    utc_day_name(secs.saturating_add_signed(local_offset(secs)))
}

fn utc_day_name(secs: u64) -> String {
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let days = (secs / DAY) as i64;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{} {day}, {year}", MONTHS[(month - 1) as usize])
}

pub fn days(n: u64) -> String {
    if n == 1 { "1 day".into() } else { format!("{n} days") }
}

pub fn deadline(countdown: Option<&Countdown>) -> String {
    let Some(c) = countdown else {
        return "Lyrminal won't get any more updates. Soon it will remind you over the lyrics, and later it stops showing lyrics.".into();
    };
    match c.phase() {
        Phase::Notice => format!(
            "Lyrminal won't get any more updates. From {} it reminds you over the lyrics, and from {} it stops showing lyrics.",
            day_name(c.nag_at()),
            day_name(c.lock_at())
        ),
        Phase::Nag => format!(
            "Lyrminal stops showing lyrics in {}, on {}.",
            days(c.days_left()),
            day_name(c.lock_at())
        ),
        Phase::Locked => "Lyrminal no longer shows lyrics. Install Rhylo to keep going.".into(),
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    pub version: String,
    pub tag: String,
    pub url: String,
    pub summary: String,
    pub asset: Option<Asset>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Stage {
    Found(Release),
    Progress { done: u64, total: u64 },
    Building,
    Finishing,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Switched {
    pub rhylo: PathBuf,
    pub version: String,
    pub reused: bool,
    pub removed: Option<PathBuf>,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Plan {
    pub release: Option<Release>,
    pub from_source: bool,
    pub force: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    Idle,
    Checking,
    Downloading { release: Release, done: u64, total: u64 },
    Building(Release),
    Finishing(Release),
    Done(Switched),
    Failed(String),
}

impl Status {
    pub fn busy(&self) -> bool {
        matches!(
            self,
            Status::Checking | Status::Downloading { .. } | Status::Building(_) | Status::Finishing(_)
        )
    }

    pub fn apply(&mut self, stage: Stage) {
        match stage {
            Stage::Found(release) => {
                let total = release.asset.as_ref().map(|a| a.size).unwrap_or(0);
                *self = Status::Downloading { release, done: 0, total };
            }
            Stage::Progress { done, total } => {
                if let Status::Downloading { done: d, total: t, .. } = self {
                    *d = done;
                    *t = total;
                }
            }
            Stage::Building => {
                if let Status::Downloading { release, .. } = self {
                    *self = Status::Building(release.clone());
                }
            }
            Stage::Finishing => {
                if let Status::Downloading { release, .. } | Status::Building(release) = self {
                    *self = Status::Finishing(release.clone());
                }
            }
        }
    }

    pub fn value(&self) -> String {
        match self {
            Status::Idle => "install ↵".into(),
            Status::Checking => "looking…".into(),
            Status::Downloading { done, total, .. } if *total > 0 => format!("downloading {}%", (done * 100 / total).min(100)),
            Status::Downloading { .. } => "downloading…".into(),
            Status::Building(_) => "building…".into(),
            Status::Finishing(_) => "installing…".into(),
            Status::Done(_) => "opening Rhylo…".into(),
            Status::Failed(_) => "failed · retry ↵".into(),
        }
    }

    pub fn button(&self) -> String {
        match self {
            Status::Idle => "Install Rhylo ↵".into(),
            Status::Failed(_) => "Try again ↵".into(),
            other => {
                let mut v = other.value();
                if let Some(first) = v.get(..1) {
                    let up = first.to_uppercase();
                    v.replace_range(..1, &up);
                }
                v
            }
        }
    }

    pub fn line(&self) -> String {
        match self {
            Status::Idle => match install_dir() {
                Ok(dir) => format!(
                    "Install puts Rhylo in {}, removes Lyrminal and opens Rhylo in its place.",
                    tilde(&dir)
                ),
                Err(_) => "Install downloads Rhylo, removes Lyrminal and opens Rhylo in its place.".into(),
            },
            Status::Checking => "Looking for the latest Rhylo release…".into(),
            Status::Downloading { release, done, total } if *total > 0 => {
                format!("Downloading Rhylo v{} · {}%", release.version, (done * 100 / total).min(100))
            }
            Status::Downloading { release, .. } => format!("Downloading Rhylo v{}…", release.version),
            Status::Building(release) => format!("Building Rhylo v{} from source, this can take a few minutes…", release.version),
            Status::Finishing(release) => format!("Installing Rhylo v{}…", release.version),
            Status::Done(done) => format!("Rhylo v{} is installed, opening it…", done.version),
            Status::Failed(e) => format!("The install failed: {e}. Enter tries again."),
        }
    }

    pub fn hint(&self) -> String {
        match self {
            Status::Downloading { done, total, .. } if *total > 0 => format!("getting Rhylo {}%", (done * 100 / total).min(100)),
            s if s.busy() => "getting Rhylo…".into(),
            _ => "get Rhylo".into(),
        }
    }
}

fn tilde(path: &Path) -> String {
    match dirs::home_dir().and_then(|h| path.strip_prefix(h).ok().map(Path::to_path_buf)) {
        Some(rest) if rest.as_os_str().is_empty() => "~".into(),
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

pub fn parse_version(v: &str) -> Option<(u64, u64, u64)> {
    let v = v.trim().trim_start_matches(['v', 'V']);
    let core = v.split(['-', '+']).next()?;
    let mut parts = core.split('.').map(|p| p.parse::<u64>().ok());
    let major = parts.next()??;
    let minor = parts.next().unwrap_or(Some(0))?;
    let patch = parts.next().unwrap_or(Some(0))?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

pub fn target() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => Some("x86_64-linux"),
        _ => None,
    }
}

pub fn asset_name(tag: &str, target: &str) -> String {
    format!("{BIN}-{tag}-{target}")
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

fn summary(body: &str) -> String {
    let first = body
        .split("\n\n")
        .map(str::trim)
        .find(|p| !p.is_empty() && !p.starts_with('#'))
        .unwrap_or("");
    let line = first.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() > 160 {
        let cut: String = line.chars().take(159).collect();
        format!("{}…", cut.trim_end())
    } else {
        line
    }
}

fn release_from(gh: GhRelease, target: Option<&str>) -> Option<Release> {
    if gh.draft || gh.prerelease {
        return None;
    }
    let version = gh.tag_name.trim_start_matches(['v', 'V']).to_string();
    parse_version(&version)?;
    let asset = target.and_then(|t| {
        let want = asset_name(&gh.tag_name, t);
        gh.assets.into_iter().find(|a| a.name == want).map(|a| Asset {
            name: a.name,
            url: a.browser_download_url,
            size: a.size,
        })
    });
    Some(Release {
        version,
        summary: summary(gh.body.as_deref().unwrap_or("")),
        tag: gh.tag_name,
        url: gh.html_url,
        asset,
    })
}

pub async fn fetch(client: &reqwest::Client, tag: Option<&str>) -> Result<Option<Release>, String> {
    let which = match tag {
        Some(t) => format!("tags/{t}"),
        None => "latest".into(),
    };
    let resp = client
        .get(format!("https://api.github.com/repos/{REPO}/releases/{which}"))
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .send()
        .await
        .map_err(|e| format!("could not reach GitHub ({e})"))?;
    let status = resp.status();
    if status == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if status == reqwest::StatusCode::FORBIDDEN || status == reqwest::StatusCode::TOO_MANY_REQUESTS {
        return Err("GitHub is rate limiting requests, try again later".into());
    }
    if !status.is_success() {
        return Err(format!("GitHub answered {status}"));
    }
    let gh: GhRelease = resp.json().await.map_err(|e| format!("unexpected answer from GitHub ({e})"))?;
    Ok(release_from(gh, target()))
}

fn running_exe() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    Some(std::fs::canonicalize(&exe).unwrap_or(exe))
}

pub fn lyrminal_path() -> Option<PathBuf> {
    running_exe().filter(|p| !is_dev_build(p))
}

fn default_dir() -> Option<PathBuf> {
    dirs::home_dir().map(|h| h.join(".local").join("bin"))
}

pub fn install_dir() -> Result<PathBuf, String> {
    lyrminal_path()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .filter(|d| writable(d))
        .or_else(default_dir)
        .ok_or_else(|| "could not find a folder to install Rhylo into".into())
}

#[cfg(unix)]
fn writable(dir: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(c) = std::ffi::CString::new(dir.as_os_str().as_bytes()) else { return false };
    unsafe { libc::access(c.as_ptr(), libc::W_OK) == 0 }
}

#[cfg(not(unix))]
fn writable(dir: &Path) -> bool {
    dir.is_dir()
}

fn is_dev_build(exe: &Path) -> bool {
    exe.ancestors().skip(1).any(|p| {
        matches!(p.file_name().and_then(|n| n.to_str()), Some("debug" | "release"))
            && p.parent().and_then(|q| q.file_name()).is_some_and(|n| n == "target")
    })
}

fn find_program(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join(name)).find(|f| f.is_file())
}

fn run_version(path: &Path) -> std::io::Result<std::process::Output> {
    let mut tries = 0;
    loop {
        let out = std::process::Command::new(path)
            .arg("--version")
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output();
        match out {
            Err(e) if e.raw_os_error() == Some(libc::ETXTBSY) && tries < 20 => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(50));
            }
            other => return other,
        }
    }
}

fn version_of(path: &Path) -> Option<String> {
    let out = run_version(path).ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    text.trim().strip_prefix(&format!("{BIN} ")).map(str::to_string)
}

fn installed(dest: &Path, version: &str) -> Option<PathBuf> {
    [Some(dest.to_path_buf()), find_program(BIN)]
        .into_iter()
        .flatten()
        .find(|p| version_of(p).as_deref() == Some(version))
}

pub async fn download<F>(client: &reqwest::Client, asset: &Asset, mut progress: F) -> Result<Vec<u8>, String>
where
    F: FnMut(u64, u64),
{
    let mut resp = client
        .get(&asset.url)
        .timeout(DOWNLOAD_TIMEOUT)
        .send()
        .await
        .map_err(|e| format!("could not download {} ({e})", asset.name))?;
    if !resp.status().is_success() {
        return Err(format!("downloading {} failed with {}", asset.name, resp.status()));
    }
    let total = resp.content_length().filter(|n| *n > 0).unwrap_or(asset.size);
    if total > MAX_BINARY {
        return Err("the download is unexpectedly large".into());
    }
    let mut data = Vec::with_capacity(total as usize);
    progress(0, total);
    while let Some(chunk) = resp.chunk().await.map_err(|e| format!("the download broke off ({e})"))? {
        data.extend_from_slice(&chunk);
        if data.len() as u64 > MAX_BINARY {
            return Err("the download is unexpectedly large".into());
        }
        progress(data.len() as u64, total);
    }
    if asset.size > 0 && data.len() as u64 != asset.size {
        return Err(format!("the download is incomplete ({} of {} bytes)", data.len(), asset.size));
    }
    Ok(data)
}

pub fn replace(dest: &Path, data: &[u8], version: &str) -> Result<(), String> {
    let dir = dest.parent().ok_or("the install folder is missing")?;
    let name = dest.file_name().and_then(|n| n.to_str()).unwrap_or(BIN);
    let tmp = dir.join(format!(".{name}.install-{}", std::process::id()));
    let result = write_and_swap(&tmp, dest, data, version);
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

fn write_and_swap(tmp: &Path, dest: &Path, data: &[u8], version: &str) -> Result<(), String> {
    let dir = dest.parent().unwrap_or(Path::new("."));
    std::fs::write(tmp, data).map_err(|e| match e.kind() {
        std::io::ErrorKind::PermissionDenied => format!("no permission to write to {}", dir.display()),
        _ => format!("could not write to {} ({e})", dir.display()),
    })?;
    set_executable(tmp)?;
    let out = run_version(tmp).map_err(|e| format!("the downloaded binary does not run ({e})"))?;
    let got = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let want = format!("{BIN} {version}");
    if got != want {
        return Err(format!("the downloaded binary reports “{got}”, expected “{want}”"));
    }
    std::fs::rename(tmp, dest).map_err(|e| format!("could not move Rhylo into {} ({e})", dest.display()))
}

#[cfg(unix)]
fn set_executable(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).map_err(|e| format!("could not make the binary executable ({e})"))
}

#[cfg(not(unix))]
fn set_executable(_path: &Path) -> Result<(), String> {
    Ok(())
}

fn run_tool(cmd: &mut std::process::Command, what: &str) -> Result<(), String> {
    let status = cmd.status().map_err(|e| format!("could not run {what} ({e})"))?;
    if status.success() { Ok(()) } else { Err(format!("{what} failed ({status})")) }
}

fn build_in(dir: &Path, tarball: &[u8]) -> Result<Vec<u8>, String> {
    let archive = dir.join("source.tar.gz");
    let src = dir.join("source");
    std::fs::write(&archive, tarball).map_err(|e| format!("could not save the source ({e})"))?;
    std::fs::create_dir_all(&src).map_err(|e| format!("could not unpack the source ({e})"))?;
    run_tool(
        std::process::Command::new("tar")
            .arg("-xzf")
            .arg(&archive)
            .arg("-C")
            .arg(&src)
            .arg("--strip-components=1"),
        "tar",
    )?;
    let out = std::process::Command::new("cargo")
        .args(["build", "--release", "--locked", "--message-format=json-render-diagnostics", "--manifest-path"])
        .arg(src.join("Cargo.toml"))
        .current_dir(&src)
        .env("CARGO_TARGET_DIR", dir.join("target"))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("could not run cargo build ({e})"))?;
    if !out.status.success() {
        return Err(format!("cargo build failed ({})", out.status));
    }
    let exe = built_executable(&String::from_utf8_lossy(&out.stdout)).ok_or("the build left no binary")?;
    std::fs::read(&exe).map_err(|e| format!("could not read the built binary {} ({e})", exe.display()))
}

fn built_executable(messages: &str) -> Option<PathBuf> {
    messages
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter(|m| m["reason"] == "compiler-artifact" && m["target"]["name"] == BIN)
        .filter(|m| m["target"]["kind"].as_array().is_some_and(|k| k.iter().any(|v| v == "bin")))
        .filter_map(|m| m["executable"].as_str().map(PathBuf::from))
        .next_back()
}

struct BuildDir(PathBuf);

impl Drop for BuildDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl BuildDir {
    fn create() -> Result<Self, String> {
        use std::hash::{BuildHasher, Hasher};
        #[cfg(unix)]
        use std::os::unix::fs::DirBuilderExt;
        let root = std::env::temp_dir();
        for _ in 0..16 {
            let mut h = std::collections::hash_map::RandomState::new().build_hasher();
            h.write_u128(SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
            h.write_u32(std::process::id());
            let dir = root.join(format!("{BIN}-build-{:016x}", h.finish()));
            let mut builder = std::fs::DirBuilder::new();
            #[cfg(unix)]
            builder.mode(0o700);
            match builder.create(&dir) {
                Ok(()) => return Ok(Self(dir)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(format!("could not create {} ({e})", dir.display())),
            }
        }
        Err(format!("could not create a build folder in {}", root.display()))
    }
}

pub fn has_cargo() -> bool {
    std::process::Command::new("cargo")
        .arg("--version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

async fn build<F>(client: &reqwest::Client, release: &Release, report: &mut F) -> Result<Vec<u8>, String>
where
    F: FnMut(Stage),
{
    if !has_cargo() {
        return Err("there is no prebuilt Rhylo for this system and building it needs cargo, install Rust from https://rustup.rs".into());
    }
    let source = Asset {
        name: format!("{}.tar.gz", release.tag),
        url: format!("https://github.com/{REPO}/archive/refs/tags/{}.tar.gz", release.tag),
        size: 0,
    };
    let tarball = download(client, &source, |done, total| report(Stage::Progress { done, total })).await?;
    report(Stage::Building);
    let dir = BuildDir::create()?;
    tokio::task::spawn_blocking(move || {
        let result = build_in(&dir.0, &tarball);
        drop(dir);
        result
    })
    .await
    .map_err(|e| e.to_string())?
}

fn desktop_quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\\\\\"),
            '"' | '`' | '$' => {
                out.push_str("\\\\");
                out.push(c);
            }
            '%' => out.push_str("%%"),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

fn desktop_entry(exe: &Path, terminal_action: bool) -> String {
    let exec = desktop_quote(&exe.to_string_lossy());
    let mut entry = format!(
        "[Desktop Entry]\nType=Application\nName=Rhylo\nGenericName=Lyrics Viewer\nComment=Synced lyrics for whatever is playing\nExec={exec}\nIcon={BIN}\nTerminal=false\nCategories=AudioVideo;Audio;Player;\nKeywords=lyrics;synced;karaoke;music;song;mpris;\nStartupWMClass={BIN}\n"
    );
    if terminal_action {
        entry.push_str(&format!(
            "Actions=tui;\n\n[Desktop Action tui]\nName=Open in Terminal\nExec=xdg-terminal-exec {exec} tui\n"
        ));
    }
    entry
}

fn desktop_entry_path() -> Option<PathBuf> {
    dirs::data_dir().map(|d| d.join("applications").join(format!("{BIN}.desktop")))
}

async fn fetch_icon(client: &reqwest::Client, tag: &str) -> Option<Vec<u8>> {
    for reference in [tag, "main"] {
        let url = format!("https://raw.githubusercontent.com/{REPO}/{reference}/assets/logo/light/icon.svg");
        let Ok(resp) = client.get(url).send().await else { continue };
        if !resp.status().is_success() {
            continue;
        }
        let Ok(body) = resp.bytes().await else { continue };
        if body.len() <= MAX_ICON && String::from_utf8_lossy(&body).contains("<svg") {
            return Some(body.to_vec());
        }
    }
    None
}

fn run_quietly(program: &str, args: &[&std::ffi::OsStr]) {
    if find_program(program).is_none() {
        return;
    }
    let _ = std::process::Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

#[cfg(unix)]
fn touch(path: &Path) {
    use std::os::unix::ffi::OsStrExt;
    if let Ok(c) = std::ffi::CString::new(path.as_os_str().as_bytes()) {
        unsafe {
            libc::utimes(c.as_ptr(), std::ptr::null());
        }
    }
}

#[cfg(not(unix))]
fn touch(_path: &Path) {}

fn write_launcher(exe: &Path, icon: Option<Vec<u8>>) -> Result<Option<String>, String> {
    let data = dirs::data_dir().ok_or("there is no data folder")?;
    let apps = data.join("applications");
    std::fs::create_dir_all(&apps).map_err(|e| format!("could not create {} ({e})", apps.display()))?;
    let entry = apps.join(format!("{BIN}.desktop"));
    let tmp = apps.join(format!(".{BIN}.desktop.new"));
    std::fs::write(&tmp, desktop_entry(exe, find_program("xdg-terminal-exec").is_some()))
        .map_err(|e| format!("could not write {} ({e})", tmp.display()))?;
    std::fs::rename(&tmp, &entry).map_err(|e| format!("could not write {} ({e})", entry.display()))?;
    run_quietly("update-desktop-database", &["-q".as_ref(), apps.as_os_str()]);
    let Some(svg) = icon else {
        return Ok(Some("could not get the Rhylo icon, the launcher shows a generic one".into()));
    };
    let hicolor = data.join("icons").join("hicolor");
    let apps_icons = hicolor.join("scalable").join("apps");
    std::fs::create_dir_all(&apps_icons).map_err(|e| format!("could not create {} ({e})", apps_icons.display()))?;
    std::fs::write(apps_icons.join(format!("{BIN}.svg")), svg).map_err(|e| format!("could not save the icon ({e})"))?;
    touch(&hicolor);
    if hicolor.join("icon-theme.cache").exists() {
        run_quietly("gtk-update-icon-cache", &["-q".as_ref(), "-t".as_ref(), "-f".as_ref(), hicolor.as_os_str()]);
    }
    Ok(None)
}

async fn add_to_launcher(client: &reqwest::Client, exe: &Path, tag: &str) -> Result<Option<String>, String> {
    let icon = fetch_icon(client, tag).await;
    let exe = exe.to_path_buf();
    tokio::task::spawn_blocking(move || write_launcher(&exe, icon))
        .await
        .map_err(|e| e.to_string())?
}

fn uninstall_lyrminal(rhylo: &Path) -> Result<Option<PathBuf>, String> {
    let Some(exe) = lyrminal_path() else { return Ok(None) };
    if exe == rhylo {
        return Ok(None);
    }
    match std::fs::remove_file(&exe) {
        Ok(()) => Ok(Some(exe)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!(
            "Lyrminal could not be removed from {} ({e}), remove it with the tool that installed it",
            exe.display()
        )),
    }
}

pub async fn switch<F>(client: &reqwest::Client, plan: &Plan, mut report: F) -> Result<Switched, String>
where
    F: FnMut(Stage),
{
    let release = match &plan.release {
        Some(r) => r.clone(),
        None => fetch(client, None).await?.ok_or("Rhylo has no release yet")?,
    };
    report(Stage::Found(release.clone()));
    let dir = install_dir()?;
    let dest = dir.join(BIN);
    let existing = if plan.force { None } else { installed(&dest, &release.version) };
    let reused = existing.is_some();
    let rhylo = match existing {
        Some(path) => path,
        None => {
            std::fs::create_dir_all(&dir).map_err(|e| format!("could not create {} ({e})", dir.display()))?;
            let data = match release.asset.as_ref().filter(|_| !plan.from_source) {
                Some(asset) => download(client, asset, |done, total| report(Stage::Progress { done, total })).await?,
                None => build(client, &release, &mut report).await?,
            };
            report(Stage::Finishing);
            let version = release.version.clone();
            let path = dest.clone();
            tokio::task::spawn_blocking(move || replace(&path, &data, &version))
                .await
                .map_err(|e| e.to_string())??;
            dest
        }
    };
    let mut notes = Vec::new();
    if !reused || !desktop_entry_path().is_some_and(|p| p.exists()) {
        match add_to_launcher(client, &rhylo, &release.tag).await {
            Ok(Some(note)) => notes.push(note),
            Ok(None) => {}
            Err(e) => notes.push(format!("Rhylo could not be added to the app launcher: {e}")),
        }
    }
    let removed = match uninstall_lyrminal(&rhylo) {
        Ok(path) => path,
        Err(e) => {
            notes.push(e);
            None
        }
    };
    Ok(Switched {
        rhylo,
        version: release.version,
        reused,
        removed,
        notes,
    })
}

pub fn print_summary(done: &Switched) {
    if done.reused {
        println!("Rhylo v{} was already installed at {}", done.version, done.rhylo.display());
    } else {
        println!("Installed Rhylo v{} at {}", done.version, done.rhylo.display());
    }
    if let Some(path) = &done.removed {
        println!("Removed Lyrminal from {}", path.display());
    }
    for note in &done.notes {
        eprintln!("lyrminal: {note}");
    }
}

pub fn has_display() -> bool {
    ["WAYLAND_DISPLAY", "DISPLAY"]
        .iter()
        .any(|v| std::env::var_os(v).is_some_and(|s| !s.is_empty()))
}

#[cfg(unix)]
pub fn open_window(path: &Path) -> std::io::Result<()> {
    use std::os::unix::process::CommandExt;
    let mut cmd = std::process::Command::new(path);
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    let mut child = cmd.spawn()?;
    let started = std::time::Instant::now();
    while started.elapsed() < WINDOW_GRACE {
        match child.try_wait()? {
            Some(status) if status.success() => return Ok(()),
            Some(status) => return Err(std::io::Error::other(format!("Rhylo closed right away ({status})"))),
            None => std::thread::sleep(Duration::from_millis(50)),
        }
    }
    Ok(())
}

#[cfg(not(unix))]
pub fn open_window(path: &Path) -> std::io::Result<()> {
    std::process::Command::new(path).spawn().map(|_| ())
}

#[cfg(unix)]
pub fn open_terminal(path: &Path) -> std::io::Error {
    use std::os::unix::process::CommandExt;
    std::process::Command::new(path).arg("tui").exec()
}

#[cfg(not(unix))]
pub fn open_terminal(path: &Path) -> std::io::Error {
    match std::process::Command::new(path).arg("tui").status() {
        Ok(_) => std::process::exit(0),
        Err(e) => e,
    }
}

pub fn hand_over(done: &Switched) -> ! {
    print_summary(done);
    if has_display() {
        match open_window(&done.rhylo) {
            Ok(()) => {
                println!("Rhylo is opening in its own window. Run `rhylo tui` for the terminal view.");
                std::process::exit(0);
            }
            Err(e) => eprintln!("lyrminal: could not open the Rhylo window ({e}), starting `rhylo tui` instead"),
        }
    }
    let e = open_terminal(&done.rhylo);
    eprintln!("lyrminal: could not start {}: {e}", done.rhylo.display());
    std::process::exit(1);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_versions() {
        assert_eq!(parse_version("v1.2"), Some((1, 2, 0)));
        assert_eq!(parse_version("1.2.3-beta.1"), Some((1, 2, 3)));
        assert_eq!(parse_version("1.2.3.4"), None);
        assert_eq!(parse_version("nightly"), None);
    }

    #[test]
    fn counts_down_to_the_lock() {
        let c = Countdown { since: 1_000_000, told: true };
        assert_eq!(c.phase_at(1_000_000), Phase::Notice);
        assert_eq!(c.phase_at(c.nag_at() - 1), Phase::Notice);
        assert_eq!(c.phase_at(c.nag_at()), Phase::Nag);
        assert_eq!(c.phase_at(c.lock_at() - 1), Phase::Nag);
        assert_eq!(c.phase_at(c.lock_at()), Phase::Locked);
        assert_eq!(c.phase_at(0), Phase::Notice);
        assert_eq!(c.days_left_at(c.nag_at()), LOCK_AFTER_DAYS - NAG_AFTER_DAYS);
        assert_eq!(c.days_left_at(c.lock_at() - 1), 1);
        assert_eq!(c.days_left_at(c.lock_at() + 5), 0);
    }

    #[test]
    fn names_days() {
        assert_eq!(utc_day_name(0), "January 1, 1970");
        assert_eq!(utc_day_name(1_796_860_800), "December 10, 2026");
        assert_eq!(utc_day_name(1_796_947_199), "December 10, 2026");
        assert_eq!(utc_day_name(1_709_164_800), "February 29, 2024");
        assert_eq!(days(1), "1 day");
        assert_eq!(days(23), "23 days");
    }

    #[test]
    fn reads_a_rhylo_release() {
        let json = r###"{
            "tag_name": "v0.1.0",
            "html_url": "https://github.com/BajekekButLost/rhylo/releases/tag/v0.1.0",
            "body": "## Notes\n\nRhylo 0.1.0: Lyrminal on\nthe desktop.\n\n## Features\n\n- stuff",
            "assets": [
                {"name": "lyrminal-v0.1.0-x86_64-linux", "browser_download_url": "https://example.com/old", "size": 5},
                {"name": "rhylo-v0.1.0-x86_64-linux", "browser_download_url": "https://example.com/x86", "size": 7}
            ]
        }"###;
        let gh: GhRelease = serde_json::from_str(json).unwrap();
        let r = release_from(gh, Some("x86_64-linux")).unwrap();
        assert_eq!(r.version, "0.1.0");
        assert_eq!(r.summary, "Rhylo 0.1.0: Lyrminal on the desktop.");
        assert_eq!(r.asset.as_ref().map(|a| (a.url.as_str(), a.size)), Some(("https://example.com/x86", 7)));
        let gh: GhRelease = serde_json::from_str(json).unwrap();
        assert!(release_from(gh, Some("riscv64-linux")).unwrap().asset.is_none());
        let gh: GhRelease = serde_json::from_str(&json.replace("\"v0.1.0\"", "\"v0.1.0\", \"prerelease\": true")).unwrap();
        assert!(release_from(gh, Some("x86_64-linux")).is_none());
    }

    #[test]
    fn spots_development_builds() {
        assert!(is_dev_build(Path::new("/home/me/lyrminal/target/release/lyrminal")));
        assert!(is_dev_build(Path::new("/home/me/lyrminal/target/debug/lyrminal")));
        assert!(is_dev_build(Path::new("/home/me/lyrminal/target/debug/deps/lyrminal-1234")));
        assert!(!is_dev_build(Path::new("/home/me/.local/bin/lyrminal")));
        assert!(!is_dev_build(Path::new("/opt/release/lyrminal")));
    }

    #[test]
    fn tests_never_uninstall_themselves() {
        assert_eq!(lyrminal_path(), None);
        assert_eq!(uninstall_lyrminal(Path::new("/nowhere/rhylo")), Ok(None));
    }

    #[test]
    fn writes_a_launcher_entry_like_the_install_script() {
        let entry = desktop_entry(Path::new("/home/me/My Apps/50%/rhylo"), true);
        assert!(entry.starts_with("[Desktop Entry]\nType=Application\nName=Rhylo\n"));
        assert!(entry.contains("\nExec=\"/home/me/My Apps/50%%/rhylo\"\n"));
        assert!(entry.contains("\nIcon=rhylo\n"));
        assert!(entry.ends_with("Actions=tui;\n\n[Desktop Action tui]\nName=Open in Terminal\nExec=xdg-terminal-exec \"/home/me/My Apps/50%%/rhylo\" tui\n"));
        assert!(!desktop_entry(Path::new("/x/rhylo"), false).contains("Actions"));
        assert_eq!(desktop_quote("a$b\"c\\d"), "\"a\\\\$b\\\\\"c\\\\\\\\d\"");
    }

    #[test]
    fn steps_through_the_switch() {
        let release = Release {
            version: "0.1.0".into(),
            tag: "v0.1.0".into(),
            url: "u".into(),
            summary: String::new(),
            asset: Some(Asset {
                name: "rhylo-v0.1.0-x86_64-linux".into(),
                url: "a".into(),
                size: 10,
            }),
        };
        let mut s = Status::Checking;
        assert!(s.busy());
        s.apply(Stage::Found(release.clone()));
        assert_eq!(s.value(), "downloading 0%");
        s.apply(Stage::Progress { done: 5, total: 10 });
        assert_eq!(s.hint(), "getting Rhylo 50%");
        assert_eq!(s.button(), "Downloading 50%");
        s.apply(Stage::Finishing);
        assert_eq!(s, Status::Finishing(release));
        assert!(s.busy());
        assert_eq!(Status::Idle.button(), "Install Rhylo ↵");
        assert_eq!(Status::Idle.hint(), "get Rhylo");
    }

    #[test]
    fn finds_the_built_binary_in_cargo_messages() {
        let messages = [
            r#"{"reason":"compiler-artifact","target":{"kind":["lib"],"name":"serde"},"executable":null}"#,
            "not json",
            r#"{"reason":"compiler-artifact","target":{"kind":["bin"],"name":"rhylo"},"executable":"/b/target/x86_64-unknown-linux-musl/release/rhylo"}"#,
            r#"{"reason":"build-finished","success":true}"#,
        ]
        .join("\n");
        assert_eq!(
            built_executable(&messages),
            Some(PathBuf::from("/b/target/x86_64-unknown-linux-musl/release/rhylo"))
        );
        assert_eq!(built_executable(r#"{"reason":"build-finished","success":false}"#), None);
    }

    #[test]
    fn build_folders_are_private_fresh_and_cleaned_up() {
        use std::os::unix::fs::PermissionsExt;
        let a = BuildDir::create().unwrap();
        let b = BuildDir::create().unwrap();
        assert_ne!(a.0, b.0);
        assert_eq!(std::fs::metadata(&a.0).unwrap().permissions().mode() & 0o777, 0o700);
        let path = a.0.clone();
        std::fs::write(path.join("x"), "y").unwrap();
        drop(a);
        assert!(!path.exists());
    }

    #[test]
    fn swaps_in_a_verified_binary() {
        let dir = std::env::temp_dir().join(format!("rhylo-install-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let dest = dir.join("rhylo");
        std::fs::write(&dest, "old").unwrap();
        let good = b"#!/bin/sh\necho 'rhylo 9.9.9'\n";
        let bad = b"#!/bin/sh\necho 'lyrminal 9.9.9'\n";
        let err = replace(&dest, bad, "9.9.9").unwrap_err();
        assert!(err.contains("expected “rhylo 9.9.9”"), "{err}");
        assert_eq!(std::fs::read(&dest).unwrap(), b"old");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        replace(&dest, good, "9.9.9").unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), good);
        assert_eq!(version_of(&dest).as_deref(), Some("9.9.9"));
        assert_eq!(installed(&dest, "9.9.9"), Some(dest.clone()));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    #[ignore]
    async fn live_finds_the_latest_rhylo() {
        let client = crate::providers::http_client();
        let release = fetch(&client, None).await.unwrap().unwrap();
        assert!(release.asset.is_some());
        assert!(fetch_icon(&client, &release.tag).await.is_some());
    }
}
