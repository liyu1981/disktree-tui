use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;

use anyhow::{Context, Result};
use clap::Parser;

use disktree_tui::app::App;
use disktree_tui::cli::{Cli, Options};
use disktree_tui::scan::{self, ScanOptions, ScanProgress, scan_summary};
use disktree_tui::ui_iocraft::DtuiApp;
use iocraft::prelude::*;

fn main() -> Result<()> {
    let options = Options::from_cli(Cli::parse());
    if options.scan_only {
        return run_scan_only(&options);
    }

    let _ = crossterm::execute!(std::io::stdout(), crossterm::terminal::SetTitle("dtui"));

    let default_hook = std::panic::take_hook();
    std::panic::set_hook(std::boxed::Box::new(move |info| {
        let _ = crossterm::execute!(std::io::stdout(), crossterm::event::DisableMouseCapture);
        default_hook(info);
    }));

    let app = App::new(options);
    let app = Arc::new(Mutex::new(app));

    let mut element = element! { DtuiApp(app: app.clone()) };

    let result = futures::executor::block_on(element.fullscreen());

    if let Some(scan) = &app.lock().unwrap().scan {
        scan.progress.cancel();
    }
    let _ = app.lock().unwrap().save_state();
    let _ = crossterm::execute!(std::io::stdout(), crossterm::event::DisableMouseCapture);
    let _ = crossterm::execute!(std::io::stdout(), crossterm::terminal::SetTitle(""));
    result.map_err(|e| anyhow::anyhow!(e).context("iocraft UI failed"))
}

fn run_scan_only(options: &Options) -> Result<()> {
    let path = options
        .path
        .clone()
        .or_else(|| std::env::var_os("DISKTREE_ROOT").map(PathBuf::from))
        .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
        .context("no scan path and $HOME is not set")?;
    let threads = if options.threads == 0 {
        ScanOptions::default().threads
    } else {
        options.threads
    };
    let progress = Arc::new(ScanProgress::new());
    let result = scan::scan(&path, ScanOptions { threads }, Arc::clone(&progress))?;
    print!("{}", scan_summary(&result));
    Ok(())
}
