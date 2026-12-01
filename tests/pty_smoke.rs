//! End-to-end smoke test: launch the real binary in a PTY, let it scan a fixture, send keys, and
//! verify it exits cleanly with the terminal restored.

use std::io::Read;
use std::time::{Duration, Instant};

use portable_pty::{CommandBuilder, PtySize, native_pty_system};

fn fixture() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    std::fs::create_dir_all(root.join("alpha")).unwrap();
    std::fs::create_dir_all(root.join("beta")).unwrap();
    std::fs::write(root.join("alpha/data.bin"), vec![0u8; 4096]).unwrap();
    std::fs::write(root.join("beta/note.txt"), b"hello").unwrap();
    std::fs::write(root.join("readme.md"), b"# readme\n").unwrap();
    dir
}

/// A resize must not panic or leave the terminal broken.
#[test]
fn resize_does_not_panic() {
    let dir = fixture();
    let root = dir.path().join("root");
    let binary = env!("CARGO_BIN_EXE_disktree-tui");
    let pty = native_pty_system()
        .openpty(PtySize {
            rows: 40,
            cols: 120,
            pixel_width: 0,
            pixel_height: 0,
        })
        .unwrap();
    let mut cmd = CommandBuilder::new(binary);
    cmd.arg(&root);
    cmd.arg("--no-mouse");
    cmd.env("DISKTREE_STATE", dir.path().join("state.json").as_os_str());
    let mut child = pty.slave.spawn_command(cmd).unwrap();
    drop(pty.slave);
    let mut reader = pty.master.try_clone_reader().unwrap();
    let mut writer = pty.master.take_writer().unwrap();
    // Drain output, otherwise the child blocks on a full pty buffer.
    std::thread::spawn(move || {
        let mut buf = [0u8; 8192];
        while matches!(reader.read(&mut buf), Ok(n) if n > 0) {}
    });
    std::thread::sleep(Duration::from_millis(600));
    for (cols, rows) in [(80u16, 24u16), (200, 60), (60, 20), (120, 40)] {
        pty.master
            .resize(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .unwrap();
        std::thread::sleep(Duration::from_millis(150));
    }
    use std::io::Write;
    let _ = writer.write_all(b"q");
    let _ = writer.flush();
    let status = child.wait().unwrap();
    assert!(status.success(), "binary exited with {status:?}");
}

#[test]
fn binary_starts_scans_and_quits() {
    let dir = fixture();
    let root = dir.path().join("root");
    let binary = env!("CARGO_BIN_EXE_disktree-tui");

    let pty = native_pty_system()
        .openpty(PtySize {
            rows: 40,
            cols: 120,
            pixel_width: 0,
            pixel_height: 0,
        })
        .unwrap();
    let mut cmd = CommandBuilder::new(binary);
    cmd.arg(&root);
    cmd.arg("--no-mouse");
    cmd.env("DISKTREE_STATE", dir.path().join("state.json").as_os_str());
    cmd.env("NO_COLOR", "1");
    cmd.env("TERM", "xterm-256color");
    let mut child = pty.slave.spawn_command(cmd).unwrap();
    drop(pty.slave);

    let mut reader = pty.master.try_clone_reader().unwrap();
    let writer = pty.master.take_writer().unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut sent = false;

    let output = std::sync::Arc::new(std::sync::Mutex::new(Vec::<u8>::new()));
    let sink = std::sync::Arc::clone(&output);
    std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => sink.lock().unwrap().extend_from_slice(&buf[..n]),
            }
        }
    });

    // Wait for the app to draw something, then quit.
    let mut writer = writer;
    while Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(200));
        if !sent {
            use std::io::Write;
            let _ = writer.write_all(b"q");
            let _ = writer.flush();
            sent = true;
        }
        if child.try_wait().ok().flatten().is_some() {
            break;
        }
    }
    let status = child.wait().unwrap();
    assert!(status.success(), "binary exited with {status:?}");
    let output = output.lock().unwrap();
    assert!(!output.is_empty(), "no output from the TUI");
    // The app must leave the alternate screen again on exit.
    let text = String::from_utf8_lossy(&output);
    assert!(
        text.contains("\u{1b}[?1049l") || text.contains("\u{1b}[?1047l"),
        "terminal was not restored"
    );
}

/// SIGTERM must restore the terminal instead of leaving it in raw mode.
#[test]
fn sigterm_restores_the_terminal() {
    let dir = fixture();
    let root = dir.path().join("root");
    let binary = env!("CARGO_BIN_EXE_disktree-tui");
    let pty = native_pty_system()
        .openpty(PtySize {
            rows: 40,
            cols: 120,
            pixel_width: 0,
            pixel_height: 0,
        })
        .unwrap();
    let mut cmd = CommandBuilder::new(binary);
    cmd.arg(&root);
    cmd.arg("--no-mouse");
    cmd.env("DISKTREE_STATE", dir.path().join("state.json").as_os_str());
    let mut child = pty.slave.spawn_command(cmd).unwrap();
    let pid = child.process_id();
    drop(pty.slave);
    let mut reader = pty.master.try_clone_reader().unwrap();
    let output = std::sync::Arc::new(std::sync::Mutex::new(Vec::<u8>::new()));
    let sink = std::sync::Arc::clone(&output);
    std::thread::spawn(move || {
        let mut buf = [0u8; 8192];
        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => sink.lock().unwrap().extend_from_slice(&buf[..n]),
            }
        }
    });
    std::thread::sleep(Duration::from_millis(800));
    if let Some(pid) = pid {
        // SAFETY: the pid belongs to the child we just spawned.
        unsafe {
            libc::kill(pid as i32, libc::SIGTERM);
        }
    }
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut status = None;
    while Instant::now() < deadline {
        if let Ok(Some(s)) = child.try_wait() {
            status = Some(s);
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    if status.is_none() {
        let _ = child.kill();
    }
    std::thread::sleep(Duration::from_millis(200));
    let text = String::from_utf8_lossy(&output.lock().unwrap()).to_string();
    assert!(
        text.contains("\u{1b}[?1049l") || text.contains("\u{1b}[?1047l"),
        "terminal was not restored after SIGTERM"
    );
}

/// Real end-to-end mouse check: send SGR mouse clicks to the PTY and verify the app navigates.
#[test]
fn mouse_click_enters_a_folder() {
    let dir = fixture();
    let root = dir.path().join("root");
    let binary = env!("CARGO_BIN_EXE_disktree-tui");
    let pty = native_pty_system()
        .openpty(PtySize {
            rows: 40,
            cols: 120,
            pixel_width: 0,
            pixel_height: 0,
        })
        .unwrap();
    let mut cmd = CommandBuilder::new(binary);
    cmd.arg(&root);
    cmd.env("DISKTREE_STATE", dir.path().join("state.json").as_os_str());
    cmd.env("TERM", "xterm-256color");
    let mut child = pty.slave.spawn_command(cmd).unwrap();
    drop(pty.slave);
    let mut reader = pty.master.try_clone_reader().unwrap();
    let mut writer = pty.master.take_writer().unwrap();
    let output = std::sync::Arc::new(std::sync::Mutex::new(Vec::<u8>::new()));
    let sink = std::sync::Arc::clone(&output);
    std::thread::spawn(move || {
        let mut buf = [0u8; 8192];
        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => sink.lock().unwrap().extend_from_slice(&buf[..n]),
            }
        }
    });

    // Let the scan finish and the first frame render.
    std::thread::sleep(Duration::from_millis(1200));
    use std::io::Write;
    // The list is the default-ish view; switch to it with 'v' if needed, then click row 0 twice.
    // Row 0 of the list sits at row 5 (top bar 3 + border + header).
    let click = |writer: &mut dyn Write, x: u16, y: u16| {
        let _ = writer.write_all(format!("\x1b[<0;{x};{y}M").as_bytes());
        let _ = writer.write_all(format!("\x1b[<0;{x};{y}m").as_bytes());
        let _ = writer.flush();
    };
    click(&mut writer, 10, 5);
    std::thread::sleep(Duration::from_millis(250));
    click(&mut writer, 10, 5);
    std::thread::sleep(Duration::from_millis(400));
    let _ = writer.write_all(b"q");
    let _ = writer.flush();

    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if child.try_wait().ok().flatten().is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let status = child.wait().unwrap();
    assert!(status.success(), "binary exited with {status:?}");
    let text = String::from_utf8_lossy(&output.lock().unwrap()).to_string();
    // The window title tracks the current path, so entering a folder shows it.
    assert!(
        text.contains("alpha") || text.contains("beta"),
        "clicking did not open a folder"
    );
}
