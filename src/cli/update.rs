use std::io::Write;

use clap::Args;

use crate::update::{self, Plan, Release, Stage};

#[derive(Args, Debug)]
pub struct UpdateArgs {
    #[arg(short, long, help = "Switch without asking")]
    pub yes: bool,
    #[arg(long, help = "Only show the Rhylo release: exit with 1 while Lyrminal still has to be replaced by it and 2 when the check fails")]
    pub check: bool,
    #[arg(long, conflicts_with = "check", help = "Build Rhylo on this machine with cargo instead of downloading the prebuilt binary")]
    pub from_source: bool,
    #[arg(long = "version", value_name = "vX.Y.Z", conflicts_with = "check", help = "Install this Rhylo release instead of the latest")]
    pub version: Option<String>,
    #[arg(long, conflicts_with = "check", help = "Download Rhylo even when that version is already installed")]
    pub force: bool,
}

async fn pick(client: &reqwest::Client, version: Option<&str>) -> Result<Release, String> {
    let Some(v) = version else {
        return update::fetch(client, None).await?.ok_or_else(|| "Rhylo has no release yet".into());
    };
    let tag = format!("v{}", v.trim().trim_start_matches(['v', 'V']));
    if update::parse_version(&tag).is_none() {
        return Err(format!("“{v}” is not a version like v1.2.3"));
    }
    update::fetch(client, Some(&tag)).await?.ok_or_else(|| format!("there is no Rhylo release {tag}"))
}

fn describe(release: &Release) {
    println!("Lyrminal is now Rhylo, a native desktop app. The terminal view lives on as `rhylo tui`.");
    if release.summary.is_empty() {
        println!("Rhylo v{} is out", release.version);
    } else {
        println!("Rhylo v{}: {}", release.version, release.summary);
    }
    println!("Release notes: {}", release.url);
}

fn progress(done: u64, total: u64) {
    match (done * 100).checked_div(total) {
        Some(pct) => eprint!("\rDownloading {}%", pct.min(100)),
        None => eprint!("\rDownloading {} KB", done / 1024),
    }
    let _ = std::io::stderr().flush();
}

fn ask(release: &Release, yes: bool) -> bool {
    if yes {
        return true;
    }
    if super::stdin_piped() {
        super::fail("pass -y to switch without being asked");
    }
    super::confirm(&format!("Install Rhylo v{} and remove Lyrminal?", release.version))
}

async fn check_only() -> i32 {
    match pick(&crate::providers::http_client(), None).await {
        Ok(release) => {
            describe(&release);
            println!("Run `lyrminal update` to switch to it");
            1
        }
        Err(e) => {
            eprintln!("lyrminal: could not look up Rhylo: {e}");
            2
        }
    }
}

pub async fn run(args: UpdateArgs) -> i32 {
    if args.check {
        return check_only().await;
    }
    let client = crate::providers::http_client();
    let release = match pick(&client, args.version.as_deref()).await {
        Ok(r) => r,
        Err(e) => super::fail(format!("could not look up Rhylo: {e}")),
    };
    describe(&release);
    let dir = update::install_dir().unwrap_or_else(|e| super::fail(e));
    println!(
        "This installs Rhylo in {}, removes Lyrminal and opens Rhylo. Lyrminal's settings and library stay, so Rhylo can bring them over.",
        dir.display()
    );
    let from_source = args.from_source || release.asset.is_none();
    if !args.from_source && from_source {
        eprintln!("lyrminal: there is no prebuilt Rhylo for this system, so it will be built from source");
    }
    if from_source && !update::has_cargo() {
        super::fail("building needs cargo, install Rust from https://rustup.rs");
    }
    if !ask(&release, args.yes) {
        println!("Nothing was changed");
        return 1;
    }
    let version = release.version.clone();
    let plan = Plan {
        release: Some(release),
        from_source: args.from_source,
        force: args.force,
    };
    let mut shown = None;
    let mut downloading = false;
    let result = update::switch(&client, &plan, |stage| match stage {
        Stage::Progress { done, total } => {
            let pct = (total > 0).then(|| done * 100 / total);
            if pct != shown || total == 0 {
                shown = pct;
                downloading = true;
                progress(done, total);
            }
        }
        Stage::Building => {
            if std::mem::take(&mut downloading) {
                eprintln!();
            }
            eprintln!("Building Rhylo v{version} from source, this can take a few minutes");
        }
        Stage::Finishing => {
            if std::mem::take(&mut downloading) {
                eprintln!();
            }
        }
        Stage::Found(_) => {}
    })
    .await;
    match result {
        Ok(done) => {
            update::print_summary(&done);
            if update::has_display() && update::open_window(&done.rhylo).is_ok() {
                println!("Rhylo is opening in its own window. Run `rhylo tui` for the terminal view.");
            } else {
                println!("Start it with `rhylo`, or `rhylo tui` for the terminal view");
            }
            0
        }
        Err(e) => super::fail(format!("could not switch to Rhylo: {e}")),
    }
}
