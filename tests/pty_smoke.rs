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
