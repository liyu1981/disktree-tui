use std::io::stdout;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{Context, Result};
use clap::Parser;
use crossterm::event::{self, DisableMouseCapture, EnableMouseCapture, Event};
use crossterm::execute;
use disktree_tui::app::App;
use disktree_tui::cli::{Cli, Options};
use disktree_tui::scan::{self, ScanOptions, ScanProgress, scan_summary};
use disktree_tui::ui;

fn main() -> Result<()> {
    let options = Options::from_cli(Cli::parse());
    if options.scan_only {
        return run_scan_only(&options);
    }

    let term = Arc::new(AtomicBool::new(false));
    signal_hook::flag::register(signal_hook::consts::SIGTERM, Arc::clone(&term))?;
    signal_hook::flag::register(signal_hook::consts::SIGINT, Arc::clone(&term))?;

    let mut terminal = ratatui::try_init()?;
    if options.mouse {
        execute!(stdout(), EnableMouseCapture)?;
    }
    let _ = execute!(stdout(), crossterm::terminal::SetTitle("disktree-tui"));

    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = execute!(stdout(), DisableMouseCapture);
        ratatui::restore();
        default_hook(info);
    }));

    let mut app = App::new(options);
    let result = run(&mut terminal, &mut app, &term);

    if let Some(scan) = &app.scan {
        scan.progress.cancel();
    }
    let _ = app.save_state();
    let _ = execute!(stdout(), DisableMouseCapture);
    // Restore the user's shell title before leaving the alternate screen.
    let _ = execute!(stdout(), crossterm::terminal::SetTitle(""));
    ratatui::try_restore()?;
    result
}

fn run(terminal: &mut ratatui::DefaultTerminal, app: &mut App, term: &AtomicBool) -> Result<()> {
    loop {
        app.tick();
        if app.dirty {
            terminal.draw(|frame| ui::draw(frame, app))?;
            app.dirty = false;
        }
        if let Some(title) = app.take_title() {
            execute!(stdout(), crossterm::terminal::SetTitle(title))?;
        }
        if app.should_quit || term.load(Ordering::Relaxed) {
            break;
        }
        if event::poll(Duration::from_millis(50))? {
            match event::read()? {
                Event::Key(key) => app.on_key(key),
                Event::Mouse(mouse) => app.on_mouse(mouse),
                Event::Resize(_, _) => app.dirty = true,
                _ => {}
            }
        }
    }
    Ok(())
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
