//! CLI entrypoint for `git-ld-whale`.
//!
//! Commands:
//! - `git-ld-whale collect <login> [--window annual|rolling] [--output snapshot.json]`
//! - `git-ld-whale render <snapshot.json> [--output-dir tulkun] [--name NAME] [--canon] [--full-hp]`

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use git_ld_whale::battle::render_battle_overlays;
use git_ld_whale::coat::TopCoat;
use git_ld_whale::collect::collect_account_snapshot_with_window;
use git_ld_whale::history::{AccountSnapshot, ContributionWindow};
use git_ld_whale::hud::{render_hud, HUD_WIDTH};
use git_ld_whale::output::{encode_gif, encode_hud_webp, EXPORT_SCALE};
use git_ld_whale::render::{render_frame, TulkunFrame, TOP_LOOP_FRAME_COUNT, TOP_POND_PIXELS};

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match run_cli(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("git-ld-whale: {err}");
            ExitCode::FAILURE
        }
    }
}

/// The value after the flag at `args[i]`.
fn flag_value(args: &[String], i: usize) -> Result<&str, String> {
    args.get(i + 1)
        .map(String::as_str)
        .ok_or_else(|| format!("missing value after {}", args[i]))
}

fn run_cli(args: &[String]) -> Result<(), String> {
    match args.first().map(String::as_str) {
        Some("collect") => {
            let login = args.get(1).ok_or("missing <login> for `collect`")?;
            let mut output_path: Option<PathBuf> = None;
            let mut window = ContributionWindow::Annual;
            let mut i = 2;
            while i < args.len() {
                match args[i].as_str() {
                    "--output" | "-o" => output_path = Some(PathBuf::from(flag_value(args, i)?)),
                    "--window" | "-w" => window = parse_window(flag_value(args, i)?)?,
                    other => return Err(format!("unknown option `{other}`")),
                }
                i += 2;
            }
            let snapshot = collect_account_snapshot_with_window(login, window)?;
            let json = serde_json::to_string_pretty(&snapshot).map_err(|e| e.to_string())?;
            if let Some(path) = output_path {
                fs::write(&path, format!("{json}\n"))
                    .map_err(|e| format!("{}: {e}", path.display()))?;
                println!("Saved account snapshot for @{login} to {}", path.display());
            } else {
                println!("{json}");
            }
            Ok(())
        }
        Some("render") => {
            let snapshot_file = args.get(1).ok_or("missing <snapshot.json> for `render`")?;
            let mut output_dir = PathBuf::from("tulkun");
            let mut name: Option<String> = None;
            let mut canon = false;
            let mut full_hp = false;
            let mut i = 2;
            while i < args.len() {
                match args[i].as_str() {
                    "--output-dir" | "-o" => output_dir = PathBuf::from(flag_value(args, i)?),
                    "--name" => name = Some(flag_value(args, i)?.to_owned()),
                    "--canon" | "--full-hp" => {
                        canon |= args[i] == "--canon";
                        full_hp |= args[i] == "--full-hp";
                        i += 1;
                        continue;
                    }
                    other => return Err(format!("unknown option `{other}`")),
                }
                i += 2;
            }
            let raw =
                fs::read_to_string(snapshot_file).map_err(|e| format!("{snapshot_file}: {e}"))?;
            let mut snapshot: AccountSnapshot =
                serde_json::from_str(&raw).map_err(|e| format!("{snapshot_file}: {e}"))?;
            if full_hp {
                snapshot.window_days = 365;
                snapshot.active_days = 365;
            }
            render_to_directory(&snapshot, &output_dir, name.as_deref(), canon)
        }
        _ => Err(usage_text()),
    }
}

fn parse_window(s: &str) -> Result<ContributionWindow, String> {
    match s.to_lowercase().as_str() {
        "annual" | "year" => Ok(ContributionWindow::Annual),
        "rolling" | "rolling365" | "365" => Ok(ContributionWindow::Rolling365),
        _ => Err(format!(
            "unknown window `{s}` (expected `annual` or `rolling`)"
        )),
    }
}

/// Write `tulkun.gif` (the whale under its battle menu) and `languages.webp` (the stats card).
fn render_to_directory(
    snapshot: &AccountSnapshot,
    output_dir: &Path,
    name: Option<&str>,
    canon: bool,
) -> Result<(), String> {
    let top = if canon {
        TopCoat::canon()
    } else {
        TopCoat::new(snapshot)
    };
    let frames: Vec<TulkunFrame> = (0..TOP_LOOP_FRAME_COUNT)
        .map(|f| render_frame(snapshot, &top, f))
        .collect();
    let size = TOP_POND_PIXELS * EXPORT_SCALE;
    let name = name.map_or_else(|| snapshot.login.clone(), str::to_owned);
    let overlays = render_battle_overlays(snapshot, &name, size, size);
    let gif_bytes = encode_gif(&frames, &overlays)?;
    let languages_bytes = encode_hud_webp(&render_hud(snapshot, HUD_WIDTH))?;

    fs::create_dir_all(output_dir).map_err(|e| format!("{}: {e}", output_dir.display()))?;
    let gif_path = output_dir.join("tulkun.gif");
    let languages_path = output_dir.join("languages.webp");
    fs::write(&gif_path, gif_bytes).map_err(|e| format!("{}: {e}", gif_path.display()))?;
    fs::write(&languages_path, languages_bytes)
        .map_err(|e| format!("{}: {e}", languages_path.display()))?;

    println!(
        "@{}: wrote {} and {}",
        snapshot.login,
        gif_path.display(),
        languages_path.display()
    );
    Ok(())
}

fn usage_text() -> String {
    "Usage:\n  \
     git-ld-whale collect <login> [--window annual|rolling] [--output snapshot.json]\n  \
     git-ld-whale render <snapshot.json> [--output-dir tulkun] [--name NAME] [--canon] [--full-hp]"
        .to_owned()
}
