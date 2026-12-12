use std::path::PathBuf;
use std::process::{Command, Output};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const REGISTRATION: &str = "@tmux-select-session";

#[test]
#[ignore = "requires tmux; run with cargo test --test rename -- --include-ignored"]
fn ctrl_r_keeps_wide_and_combining_text_at_the_visible_cursor() {
    let server = start_server("tmux.socket");
    let target = server.read("caller:", "#{pane_id}");
    let context = server.context();
    for (prefix, last) in [
        ("\u{754c}", '\u{754c}'),
        ("e\u{301}", 'x'),
        ("\u{2648}\u{fe0e}", 'x'),
        ("\u{644}\u{627}", 'x'),
        ("\u{1f469}\u{200d}\u{1f52c}", 'x'),
    ] {
        let name = format!("{prefix}{last}");
        let expected = format!("{prefix}!{last}");
        let end_cursor = terminal_cursor_after_text(&server, &format!("Rename> {name}"));
        let inserted_cursor = terminal_cursor_after_text(&server, &format!("Rename> {prefix}!"));
        let renamed = cli(&["rename", &name], Some(&context), Some(&target));
        assert!(renamed.status.success(), "{renamed:?}");
        let driver = server.run(&[
            "new-window",
            "-d",
            "-P",
            "-F",
            "#{pane_id}",
            "-t",
            "caller:",
            env!("CARGO_BIN_EXE_tmux-select"),
        ]);
        server.wait_for(&driver, "Ctrl-R: rename");
        server.run(&["resize-window", "-t", &driver, "-x", "40", "-y", "15"]);
        server.run(&["send-keys", "-t", &driver, "C-r"]);
        server.wait_for(&driver, &format!("Rename> {name}"));
        assert_eq!(server.read(&driver, "#{cursor_x}:#{cursor_y}"), end_cursor);
        server.run(&["send-keys", "-t", &driver, "Left"]);
        server.type_text(&driver, "!");
        server.wait_for(&driver, &format!("Rename> {expected}"));
        assert_eq!(
            server.read(&driver, "#{cursor_x}:#{cursor_y}"),
            inserted_cursor
        );
        server.run(&["send-keys", "-t", &driver, "Enter"]);
        server.wait_for(&driver, "Ctrl-R: rename");
        assert_eq!(server.read(&target, "#{window_name}"), expected);
        server.run(&["send-keys", "-t", &driver, "C-g"]);
    }
}

fn terminal_cursor_after_text(server: &Server, text: &str) -> String {
    let pane = server.run(&[
        "new-window",
        "-d",
        "-P",
        "-F",
        "#{pane_id}",
        "-t",
        "caller:",
        "/bin/sh",
        "-c",
        "printf '%s' \"$1\"; sleep 10",
        "sh",
        text,
    ]);
    server.wait_for(&pane, text);
    let cursor = server.read(&pane, "#{cursor_x}:#{cursor_y}");
    server.run(&["kill-pane", "-t", &pane]);
    cursor
}

#[test]
#[ignore = "requires tmux; run with cargo test --test rename -- --include-ignored"]
fn ctrl_r_scrolls_long_wide_names_within_terminal_columns() {
    for (unit, first_visible, end_cursor) in [
        ("\u{754c}", "", "38:0"),
        ("\u{644}\u{627}", "\u{627}", "39:0"),
    ] {
        check_long_rename_name(unit, first_visible, end_cursor);
    }
}

fn check_long_rename_name(unit: &str, first_visible: &str, end_cursor: &str) {
    let server = start_server("tmux.socket");
    let target = server.read("caller:", "#{pane_id}");
    let name = format!("start {} end", unit.repeat(80));
    let renamed = cli(&["rename", &name], Some(&server.context()), Some(&target));
    assert!(renamed.status.success(), "{renamed:?}");
    let driver = server.run(&[
        "new-window",
        "-d",
        "-P",
        "-F",
        "#{pane_id}",
        "-t",
        "caller:",
        env!("CARGO_BIN_EXE_tmux-select"),
    ]);
    server.wait_for(&driver, "Ctrl-R: rename");
    server.run(&["resize-window", "-t", &driver, "-x", "40", "-y", "15"]);
    server.run(&["send-keys", "-t", &driver, "C-r"]);
    server.wait_for(
        &driver,
        &format!("Rename> {first_visible}{} end", unit.repeat(13)),
    );
    assert_eq!(server.read(&driver, "#{cursor_x}:#{cursor_y}"), end_cursor);
    let screen = server.run(&["capture-pane", "-p", "-t", &driver]);
    assert!(
        screen.lines().nth(2).unwrap_or("").is_empty(),
        "rename text and help must stay on their own rows"
    );
    server.run(&["send-keys", "-t", &driver, "C-Left", "C-Left"]);
    server.type_text(&driver, "!");
    server.wait_for(&driver, "Rename> start !");
    assert_eq!(server.read(&driver, "#{cursor_x}:#{cursor_y}"), "15:0");
    server.run(&["send-keys", "-t", &driver, "Enter"]);
    server.wait_for(&driver, "Ctrl-R: rename");
    assert_eq!(
        server.read(&target, "#{window_name}"),
        format!("start !{} end", unit.repeat(80))
    );
    server.run(&["send-keys", "-t", &driver, "C-g"]);
}

#[test]
#[ignore = "requires tmux"]
fn agy_counts_foreground_panes_and_focuses_the_blocked_link() {
    let server = start_server("agy.socket");
    let executable = server.directory.join("agy");
    std::fs::copy("/bin/sleep", &executable).unwrap();
    let executable = executable.to_str().unwrap();
    let pane = server.run(&[
        "new-window",
        "-d",
        "-P",
        "-F",
        "#{pane_id}",
        "-t",
        "caller:1",
        "-n",
        "review",
        executable,
        "120",
    ]);
    let context = server.context();
    server.type_text(&pane, "Thinking... 12s");
    server.wait_for(&pane, "Thinking... 12s");
    let status = || {
        let result = cli(&["status"], Some(&context), None);
        assert!(result.status.success(), "{result:?}");
        String::from_utf8(result.stdout).unwrap()
    };
    assert_eq!(
        status(),
        "#[push-default]#[fg=yellow]idle: 1#[default]#[pop-default]\n"
    );
    server.type_text(&pane, "\n\u{28fb}  Reading file...");
    server.wait_for(&pane, "Reading file...");
    assert_eq!(
        status(),
        "#[push-default]#[fg=green]working: 1#[default]#[pop-default]\n"
    );
    let divider = "\u{2500}".repeat(40);
    server.type_text(
        &pane,
        &format!("\nDone\n{divider}\n>\n{divider}\n? for shortcuts"),
    );
    server.wait_for(&pane, "? for shortcuts");
    assert_eq!(
        status(),
        "#[push-default]#[fg=yellow]idle: 1#[default]#[pop-default]\n"
    );
    server.type_text(
        &pane,
        &format!(
            "\n\u{2746}  1/3 steps \u{b7} Reading file...\n  \u{23bf}  \u{2713} Implement\n     \u{25cf} Run tests\n     \u{25cb} Verify\n{divider}\n>\n{divider}\nesc to cancel    auto \u{b7} Gemini"
        ),
    );
    server.wait_for(&pane, "esc to cancel    auto");
    assert_eq!(
        status(),
        "#[push-default]#[fg=green]working: 1#[default]#[pop-default]\n"
    );

    let blocked = server.run(&[
        "split-window",
        "-d",
        "-P",
        "-F",
        "#{pane_id}",
        "-t",
        &pane,
        executable,
        "120",
    ]);
    server.type_text(&blocked, "  1. Yes, run command\n> 4. No, cancel\n\u{2191}/\u{2193} Navigate \u{b7} tab Amend\nesc to cancel");
    server.wait_for(&blocked, "esc to cancel");
    server.run(&["link-window", "-d", "-s", "caller:1", "-t", "caller:7"]);
    assert_eq!(
        status(),
        "#[push-default]#[fg=green]working: 1#[default] | #[fg=red]blocked: 1#[default]#[pop-default]\n"
    );
    let peers = cli(&["peer", "list"], Some(&context), Some(&pane));
    assert!(peers.status.success(), "{peers:?}");
    assert_eq!(
        String::from_utf8(peers.stdout)
            .unwrap()
            .matches("\"agent\":null")
            .count(),
        2
    );

    let claude = server.directory.join("claude");
    std::fs::copy("/bin/sleep", &claude).unwrap();
    let other = server.run(&[
        "split-window",
        "-h",
        "-d",
        "-P",
        "-F",
        "#{pane_id}",
        "-t",
        &blocked,
        claude.to_str().unwrap(),
        "120",
    ]);
    server.type_text(&other, "ready");
    server.wait_for(&other, "ready");
    assert_eq!(
        status(),
        "#[push-default]#[fg=green]working: 1#[default] | #[fg=red]blocked: 1#[default] | #[fg=yellow]idle: 1#[default]#[pop-default]\n"
    );

    let driver = server.run(&[
        "new-window",
        "-P",
        "-F",
        "#{pane_id}",
        "-t",
        "caller:2",
        env!("CARGO_BIN_EXE_tmux-select"),
    ]);
    for index in [1, 7] {
        server.wait_for(
            &driver,
            &format!("{index}: review [agy: working] [agy: blocked] [claude: idle]"),
        );
    }
    server.type_text(&driver, "7: agy");
    server.wait_for(&driver, "1/4");
    server.run(&["send-keys", "-t", &driver, "Enter"]);
    let deadline = Instant::now() + Duration::from_secs(5);
    while server.read("caller:", "#{window_index}:#{pane_id}") != format!("7:{blocked}") {
        assert!(Instant::now() < deadline, "wrong agy pane or window link");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn linked_agent_panes(server: &Server) -> (String, String) {
    let executable = server.directory.join("claude");
    std::fs::copy("/bin/sleep", &executable).unwrap();
    let executable = executable.to_str().unwrap();
    let working = server.run(&[
        "new-window",
        "-d",
        "-P",
        "-F",
        "#{pane_id}",
        "-t",
        "caller:1",
        "-n",
        "zzlinkedzz",
        executable,
        "120",
    ]);
    let blocked = server.run(&[
        "split-window",
        "-d",
        "-P",
        "-F",
        "#{pane_id}",
        "-t",
        &working,
        executable,
        "120",
    ]);
    for (pane, screen) in [
        (&working, "* Thinking\u{2026} (1s)"),
        (&blocked, "Esc to cancel \u{b7} Tab to amend"),
    ] {
        server.type_text(pane, screen);
        server.wait_for(pane, screen);
    }
    server.run(&["link-window", "-d", "-s", "caller:1", "-t", "caller:7"]);
    server.run(&["new-session", "-d", "-s", "other", "sh"]);
    server.run(&["link-window", "-d", "-s", "caller:1", "-t", "other:3"]);
    (working, blocked)
}

#[test]
#[ignore = "requires tmux; run with cargo test --test rename -- --include-ignored"]
fn linked_windows_count_each_agent_pane_once() {
    let server = start_server("tmux.socket");
    linked_agent_panes(&server);
    let context = server.context();
    for args in [vec!["status"], vec!["status", "-t", "$1"]] {
        let output = cli(&args, Some(&context), None);
        assert!(output.status.success(), "{output:?}");
        assert!(output.stderr.is_empty(), "{output:?}");
        assert_eq!(
            String::from_utf8(output.stdout).unwrap(),
            "#[push-default]#[fg=green]working: 1#[default] | #[fg=red]blocked: 1#[default]#[pop-default]\n"
        );
    }
    assert_eq!(server.read("caller:", "#{window_index}"), "0");
    assert_eq!(server.run(&["list-clients"]), "");
}

#[test]
#[ignore = "requires tmux; run with cargo test --test rename -- --include-ignored"]
fn linked_windows_keep_each_navigation_target_and_active_link() {
    let server = start_server("tmux.socket");
    let (working, blocked) = linked_agent_panes(&server);
    for (current, query, expected) in [(7, "", 7), (0, "7:", 7), (0, "1:", 1)] {
        server.run(&["select-window", "-t", &format!("caller:{current}")]);
        server.run(&["select-pane", "-t", &format!("caller:1.{working}")]);
        let driver = server.run(&[
            "new-window",
            "-d",
            "-P",
            "-F",
            "#{pane_id}",
            "-t",
            "caller:2",
            env!("CARGO_BIN_EXE_tmux-select"),
        ]);
        for index in [1, 7] {
            server.wait_for(
                &driver,
                &format!("{index}: zzlinkedzz [claude: working] [claude: blocked]"),
            );
        }
        if !query.is_empty() {
            server.type_text(&driver, query);
            server.wait_for(&driver, "1/4");
        }
        server.run(&["send-keys", "-t", &driver, "Enter"]);
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if server.read("caller:", "#{window_index}:#{pane_id}")
                == format!("{expected}:{blocked}")
            {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "picker did not select the requested window link and blocked pane"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        while server
            .run(&["list-panes", "-s", "-t", "caller", "-F", "#{pane_id}"])
            .lines()
            .any(|pane| pane == driver)
        {
            assert!(Instant::now() < deadline, "picker did not exit");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

#[test]
#[ignore = "requires tmux; run with cargo test --test rename -- --include-ignored"]
fn linked_windows_refresh_each_row_after_rename() {
    let server = start_server("tmux.socket");
    linked_agent_panes(&server);
    let driver = server.run(&[
        "new-window",
        "-d",
        "-P",
        "-F",
        "#{pane_id}",
        "-t",
        "caller:2",
        env!("CARGO_BIN_EXE_tmux-select"),
    ]);
    server.wait_for(&driver, "Ctrl-R: rename");
    server.type_text(&driver, "zzlinkedzz");
    server.wait_for(&driver, "2/4");
    server.run(&["send-keys", "-t", &driver, "C-r", "C-u"]);
    server.type_text(&driver, "renamed");
    server.run(&["send-keys", "-t", &driver, "Enter"]);
    server.wait_for(&driver, "0/4");
    server.run(&["send-keys", "-t", &driver, "C-u"]);
    server.type_text(&driver, "renamed");
    server.wait_for(&driver, "2/4");
    for index in [1, 7] {
        server.wait_for(
            &driver,
            &format!("{index}: renamed [claude: working] [claude: blocked]"),
        );
        assert_eq!(
            server.read(&format!("caller:{index}"), "#{window_name}"),
            "renamed"
        );
    }
    server.run(&["send-keys", "-t", &driver, "C-g"]);
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires tmux; run with cargo test --test rename -- --include-ignored"]
fn non_utf8_directory_does_not_break_status_or_picker() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let server = start_server("tmux.socket");
    let directory = server.directory.join(OsStr::from_bytes(b"invalid-\xff"));
    std::fs::create_dir(&directory).unwrap();
    let output = Command::new("tmux")
        .arg("-S")
        .arg(&server.socket)
        .args([
            "new-window",
            "-d",
            "-P",
            "-F",
            "#{pane_id}",
            "-t",
            "caller:",
            "-c",
        ])
        .arg(&directory)
        .arg("sh")
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let target = String::from_utf8(output.stdout).unwrap();
    let target = target.trim();
    server.run(&["set-option", "-w", "-t", target, "automatic-rename", "on"]);

    let status = cli(&["status"], Some(&server.context()), None);
    assert!(status.status.success(), "{status:?}");
    assert_eq!(status.stdout, b"\n");
    assert!(status.stderr.is_empty(), "{status:?}");
    assert_eq!(server.read(target, "#{window_active}"), "0");

    let driver = server.run(&[
        "new-window",
        "-d",
        "-P",
        "-F",
        "#{pane_id}",
        "-t",
        "caller:",
        env!("CARGO_BIN_EXE_tmux-select"),
    ]);
    server.wait_for(&driver, &directory.to_string_lossy());
    server.type_text(&driver, "invalid-");
    server.wait_for(&driver, "1/3");
    server.run(&["send-keys", "-t", &driver, "Enter"]);
    let deadline = Instant::now() + Duration::from_secs(5);
    while server.read(target, "#{window_active}") != "1" {
        assert!(
            Instant::now() < deadline,
            "picker did not select the directory pane"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(server.run(&["list-clients"]), "");
}

fn cli(args: &[&str], tmux: Option<&str>, pane: Option<&str>) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_tmux-select"));
    command
        .args(args)
        .env_remove("TMUX")
        .env_remove("TMUX_PANE");
    if let Some(value) = tmux {
        command.env("TMUX", value);
    }
    if let Some(value) = pane {
        command.env("TMUX_PANE", value);
    }
    command.output().expect("run tmux-select")
}

fn assert_error(output: Output, expected: &str) {
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains(expected), "{stderr:?} lacks {expected:?}");
}

#[test]
fn cli_prints_help_and_version_without_tmux_context() {
    for flag in ["-h", "--help"] {
        let output = cli(&[flag], None, None);
        assert!(output.status.success());
        assert!(output.stderr.is_empty());
        let help = String::from_utf8(output.stdout).unwrap();
        assert!(help.starts_with("tmux-select - "), "{help}");
        for section in [
            "USAGE:",
            "COMMANDS:",
            "OPTIONS:",
            "PICKER KEYS:",
            "ENVIRONMENT:",
        ] {
            assert!(help.contains(section), "{help} lacks {section}");
        }
        for command in [
            "status [-t",
            "rename <NAME>",
            "register <claude|codex>",
            "resume",
            "--version",
        ] {
            assert!(help.contains(command), "{help} lacks {command}");
        }
    }
    for flag in ["-V", "--version"] {
        let output = cli(&[flag], None, None);
        assert!(output.status.success());
        assert!(output.stderr.is_empty());
        assert_eq!(
            String::from_utf8(output.stdout).unwrap(),
            format!("tmux-select {}\n", env!("CARGO_PKG_VERSION"))
        );
    }
    let unknown = cli(&["unknown"], None, None);
    let help = String::from_utf8(cli(&["--help"], None, None).stdout).unwrap();
    assert_error(unknown, &format!("unknown command \"unknown\"\n\n{help}"));
    assert_error(
        cli(&["--help", "extra"], None, None),
        "--help takes no arguments",
    );
}

#[test]
fn cli_rejects_invalid_arguments_and_missing_context_without_a_terminal() {
    for args in [
        vec!["status", "extra"],
        vec!["rename"],
        vec!["rename", "one", "two"],
    ] {
        assert_error(cli(&args, None, None), "usage:");
    }
    assert_error(cli(&["rename", ""], None, None), "nonempty");
    assert_error(cli(&["status"], None, None), "TMUX is not set");
    assert_error(
        cli(&["status"], Some("/tmp/agents/unused,123,-1"), None),
        "status-line jobs require status -t",
    );
    assert_error(
        cli(&["rename", "ISSUE-123"], None, Some("%0")),
        "TMUX is not set",
    );
    assert_error(
        cli(
            &["rename", "ISSUE-123"],
            Some("/tmp/agents/unused,123,0"),
            None,
        ),
        "TMUX_PANE is not set",
    );
    assert_error(
        cli(
            &["rename", "ISSUE-123"],
            Some("/tmp/agents/unused,123,0"),
            Some("@0"),
        ),
        "TMUX_PANE must be a pane ID",
    );
    assert_error(
        cli(&["rename", "ISSUE-123"], Some("invalid"), Some("%0")),
        "cannot resolve the calling server",
    );
}

struct Server {
    directory: PathBuf,
    socket: PathBuf,
}

fn start_server(socket_name: &str) -> Server {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory = PathBuf::from(format!("/tmp/agents/rename-{}-{nonce}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let server = Server {
        socket: directory.join(socket_name),
        directory,
    };
    server.run(&[
        "-f",
        "/dev/null",
        "new-session",
        "-d",
        "-s",
        "caller",
        "-n",
        "original",
        "sh",
    ]);
    server
}

impl Server {
    fn run(&self, args: &[&str]) -> String {
        let output = Command::new("tmux")
            .arg("-S")
            .arg(&self.socket)
            .args(args)
            .env_remove("TMUX")
            .env_remove("TMUX_PANE")
            .output()
            .expect("run isolated tmux (tmux must be installed)");
        assert!(
            output.status.success(),
            "tmux {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout)
            .unwrap()
            .trim_end_matches('\n')
            .to_owned()
    }

    fn context(&self) -> String {
        format!(
            "{},{},0",
            self.socket.display(),
            self.run(&["display-message", "-p", "#{pid}"])
        )
    }

    fn read(&self, pane: &str, format: &str) -> String {
        self.run(&["display-message", "-p", "-t", pane, format])
    }

    fn type_text(&self, pane: &str, text: &str) {
        let escaped = if let Some(prefix) = text.strip_suffix(';') {
            format!("{prefix}\\;")
        } else {
            text.to_owned()
        };
        self.run(&["send-keys", "-t", pane, "-l", "--", &escaped]);
    }

    fn wait_for(&self, pane: &str, expected: &str) {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let screen = self.run(&["capture-pane", "-p", "-t", pane]);
            if screen.contains(expected) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "screen lacks {expected:?}: {screen}"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

#[test]
#[ignore = "requires tmux"]
fn peer_lists_only_the_calling_window_or_one_exact_directory_across_the_server() {
    let server = start_server("peer-list");
    let target = server.directory.join("directory with spaces");
    let alias = server.directory.join("alias");
    let child = target.join("child");
    std::fs::create_dir_all(&child).unwrap();
    std::os::unix::fs::symlink(&target, &alias).unwrap();
    let caller = server.run(&["display-message", "-p", "#{pane_id}"]);
    let neighbor = server.run(&[
        "split-window",
        "-d",
        "-P",
        "-F",
        "#{pane_id}",
        "-t",
        &caller,
        "-c",
        target.to_str().unwrap(),
        "sh",
    ]);
    let other = server.run(&[
        "new-window",
        "-P",
        "-F",
        "#{pane_id}",
        "-c",
        child.to_str().unwrap(),
        "sh",
    ]);
    let remote = server.run(&[
        "new-session",
        "-d",
        "-s",
        "unattached",
        "-P",
        "-F",
        "#{pane_id}",
        "-c",
        alias.to_str().unwrap(),
        "sh",
    ]);
    server.run(&["link-window", "-s", "unattached:0", "-t", "caller:7"]);
    let context = server.context();
    let list = |args: &[&str]| {
        let output = cli(args, Some(&context), Some(&caller));
        assert!(
            output.status.success(),
            "{:?}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap()
    };
    let pane = |id: &str| format!("\"pane_id\":\"{id}\"");
    let local = list(&["peer", "list"]);
    assert!(local.contains(&pane(&caller)));
    assert!(local.contains(&pane(&neighbor)));
    assert!(!local.contains(&pane(&other)));
    assert!(!local.contains(&pane(&remote)));
    let directory = list(&["peer", "list", "--directory", alias.to_str().unwrap()]);
    assert!(!directory.contains(&pane(&caller)));
    assert!(directory.contains(&pane(&neighbor)));
    assert!(!directory.contains(&pane(&other)));
    assert_eq!(directory.matches(&pane(&remote)).count(), 1);
}

#[test]
#[ignore = "requires tmux, rustc and stty"]
fn peer_inspects_and_submits_to_the_exact_registered_process() {
    use std::io::Write;
    use std::process::Stdio;

    const SESSION: &str = "019aabbc-1234-7000-8000-123456789abc";
    let server = start_server("peer-send");
    let caller = server.run(&["display-message", "-p", "#{pane_id}"]);
    let context = server.context();
    let source = server.directory.join("peer_agent.rs");
    let binary = server.directory.join("pi");
    let transcript = server.directory.join("conversation.jsonl");
    let received = server.directory.join("received");
    std::fs::write(&source, r#"
use std::{io::{Read, Write}, process::Command};
fn main() {
    let path = std::env::args_os().nth(1).unwrap();
    assert!(Command::new("stty").args(["raw", "-echo"]).status().unwrap().success());
    print!("\x1b[?2004h\x1b[2J\x1b[H\u{2500}\u{2500}\u{2500}\r\n\r\n\u{2500}\u{2500}\u{2500}\x1b[2;1H");
    std::io::stdout().flush().unwrap();
    let mut input = std::io::stdin().lock();
    let mut contents = Vec::new();
    loop {
        let mut byte = [0];
        input.read_exact(&mut byte).unwrap();
        contents.push(byte[0]);
        std::fs::write(&path, &contents).unwrap();
        if byte[0] == b'X' && contents.len() == 1 {
            print!("draft\x1b[2;1H");
            std::io::stdout().flush().unwrap();
        }
        if byte[0] == b'Y' && contents.len() == 2 {
            print!("\x1b[2K");
            std::io::stdout().flush().unwrap();
        }
        if byte[0] == b'\r' {
            println!("received");
        }
    }
}
"#).unwrap();
    assert!(
        Command::new("rustc")
            .arg(&source)
            .arg("-o")
            .arg(&binary)
            .status()
            .unwrap()
            .success()
    );
    let peer = server.run(&[
        "split-window",
        "-d",
        "-P",
        "-F",
        "#{pane_id}",
        "-t",
        &caller,
        binary.to_str().unwrap(),
        received.to_str().unwrap(),
    ]);
    server.wait_for(&peer, "\u{2500}\u{2500}\u{2500}");
    let mut register = Command::new(env!("CARGO_BIN_EXE_tmux-select"))
        .args(["register", "pi"])
        .env("TMUX", &context)
        .env("TMUX_PANE", &peer)
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    write!(
        register.stdin.take().unwrap(),
        "{{\"session_id\":\"{SESSION}\",\"transcript_path\":\"{}\",\"leaf_id\":\"leaf-2\"}}",
        transcript.display(),
    )
    .unwrap();
    let saved = register.wait_with_output().unwrap();
    assert!(
        saved.status.success(),
        "{:?}",
        String::from_utf8_lossy(&saved.stderr)
    );
    let empty = cli(&["peer", "inspect", &peer], Some(&context), Some(&caller));
    assert!(empty.status.success());
    assert!(
        String::from_utf8(empty.stdout)
            .unwrap()
            .contains("\"transcript_path\":null")
    );
    std::fs::write(&transcript, "{\"type\":\"session\"}\n").unwrap();
    let inspect = cli(&["peer", "inspect", &peer], Some(&context), Some(&caller));
    assert!(
        inspect.status.success(),
        "{:?}",
        String::from_utf8_lossy(&inspect.stderr)
    );
    let info = String::from_utf8(inspect.stdout).unwrap();
    assert!(info.contains(&format!("\"session_id\":\"{SESSION}\"")));
    assert!(info.contains("\"leaf_id\":\"leaf-2\""));
    assert!(info.contains(transcript.to_str().unwrap()));
    let send = |expected: &str, text: &str| {
        let mut process = Command::new(env!("CARGO_BIN_EXE_tmux-select"))
            .args(["peer", "send", &peer, "--expect", expected])
            .env("TMUX", &context)
            .env("TMUX_PANE", &caller)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        process
            .stdin
            .take()
            .unwrap()
            .write_all(text.as_bytes())
            .unwrap();
        process.wait_with_output().unwrap()
    };
    let expected = format!("pi:{SESSION}");
    assert_error(
        send(&format!("claude:{SESSION}"), "wrong recipient"),
        "no longer matches the expected agent session",
    );
    assert!(!received.exists());
    server.type_text(&peer, "X");
    server.wait_for(&peer, "draft");
    assert_error(
        send(&expected, "keep the draft"),
        "no recognized empty prompt",
    );
    assert_eq!(std::fs::read(&received).unwrap(), b"X");
    server.type_text(&peer, "Y");
    let deadline = Instant::now() + Duration::from_secs(3);
    while server
        .run(&["capture-pane", "-p", "-t", &peer])
        .contains("draft")
    {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(10));
    }
    let text = "Keep 'quotes', #{formats}, and \u{754c};\nsecond\tline";
    let output = send(&expected, text);
    assert!(
        output.status.success(),
        "{:?}",
        String::from_utf8_lossy(&output.stderr)
    );
    server.wait_for(&peer, "received");
    assert_eq!(
        std::fs::read(&received).unwrap(),
        format!("XY\x1b[200~{text}\x1b[201~\r").as_bytes(),
    );
    assert_eq!(server.run(&["display-message", "-p", "#{pane_id}"]), caller);
    server.run(&[
        "respawn-pane",
        "-k",
        "-t",
        &peer,
        binary.to_str().unwrap(),
        received.to_str().unwrap(),
    ]);
    server.wait_for(&peer, "\u{2500}\u{2500}\u{2500}");
    assert_error(
        cli(&["peer", "inspect", &peer], Some(&context), Some(&caller)),
        "earlier agent process",
    );
}

impl Drop for Server {
    fn drop(&mut self) {
        match Command::new("tmux")
            .arg("-S")
            .arg(&self.socket)
            .arg("kill-server")
            .output()
        {
            Ok(output) if output.status.success() => {}
            Ok(output) => eprintln!(
                "test server cleanup: {}",
                String::from_utf8_lossy(&output.stderr)
            ),
            Err(error) => eprintln!("test server cleanup: {error}"),
        }
        if let Err(error) = std::fs::remove_dir_all(&self.directory) {
            eprintln!("test directory cleanup: {error}");
        }
    }
}

#[test]
#[ignore = "requires tmux; run with cargo test --test rename -- --include-ignored"]
fn status_counts_agent_panes_only_in_the_current_session_without_switching() {
    let server = start_server("tmux,socket");
    let context = server.context();
    let empty = cli(&["status"], Some(&context), None);
    assert!(empty.status.success(), "{:?}", empty);
    assert_eq!(empty.stdout, b"\n");

    let executable = server.directory.join("claude");
    std::os::unix::fs::symlink("/bin/sleep", &executable).unwrap();
    let executable = executable.to_str().unwrap();
    for (name, screen) in [
        ("working", "* Thinking\u{2026} (1s)"),
        ("blocked", "Esc to cancel \u{b7} Tab to amend"),
        ("idle", "Ready"),
    ] {
        let pane = server.run(&[
            "new-window",
            "-d",
            "-P",
            "-F",
            "#{pane_id}",
            "-t",
            "caller:",
            "-n",
            name,
            executable,
            "120",
        ]);
        server.type_text(&pane, screen);
        server.wait_for(&pane, screen);
    }
    server.run(&["new-session", "-d", "-s", "other", executable, "120"]);
    let before = server.read("caller:", "#{window_id}:#{pane_id}");
    let output = cli(&["status"], Some(&context), None);
    assert!(output.status.success(), "{:?}", output);
    assert!(output.stderr.is_empty(), "{:?}", output);
    assert_eq!(
        output.stdout,
        b"#[push-default]#[fg=green]working: 1#[default] | #[fg=red]blocked: 1#[default] | #[fg=yellow]idle: 1#[default]#[pop-default]\n"
    );
    assert_eq!(server.read("caller:", "#{window_id}:#{pane_id}"), before);
    assert_eq!(server.run(&["list-clients"]), "");

    let job_context = format!("{},-1", context.rsplit_once(',').unwrap().0);
    let job_output = cli(&["status", "-t", "$0"], Some(&job_context), None);
    assert!(job_output.status.success(), "{:?}", job_output);
    assert_eq!(job_output.stdout, output.stdout);
    let other_output = cli(&["status", "-t", "$1"], Some(&context), None);
    assert!(other_output.status.success(), "{:?}", other_output);
    assert_eq!(
        other_output.stdout,
        b"#[push-default]#[fg=yellow]idle: 1#[default]#[pop-default]\n"
    );
    assert_error(
        cli(&["status", "-t", "$999999"], Some(&job_context), None),
        "control client",
    );

    let driver = server.run(&[
        "new-window",
        "-d",
        "-P",
        "-F",
        "#{pane_id}",
        "-t",
        "caller:",
        "-n",
        "picker",
        env!("CARGO_BIN_EXE_tmux-select"),
    ]);
    server.wait_for(&driver, "[claude: working]");
    server.wait_for(&driver, "[claude: blocked]");
    server.wait_for(&driver, "[claude: idle]");
    server.type_text(&driver, "blocked");
    server.run(&["send-keys", "-t", &driver, "Enter"]);
    let deadline = Instant::now() + Duration::from_secs(5);
    while server.read("caller:blocked", "#{window_active}") != "1" {
        assert!(
            Instant::now() < deadline,
            "picker did not select the blocked pane"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    server.run(&["select-window", "-t", before.split_once(':').unwrap().0]);

    let binary = env!("CARGO_BIN_EXE_tmux-select").replace('\'', "'\\''");
    let status =
        format!("#[fg=colour201,bg=colour18]STATUS[#('{binary}' status -t '#{{session_id}}')]END");
    server.run(&["set-option", "-g", "status-right", &status]);
    server.run(&["set-option", "-g", "status-right-length", "100"]);
    server.run(&["set-option", "-g", "status-interval", "1"]);
    let viewer = server.run(&[
        "new-session",
        "-d",
        "-P",
        "-F",
        "#{pane_id}",
        "-s",
        "viewer",
        "-x",
        "160",
        "-y",
        "40",
        "env",
        "-u",
        "TMUX",
        "tmux",
        "-S",
        server.socket.to_str().unwrap(),
        "attach-session",
        "-t",
        "caller",
    ]);
    server.wait_for(&viewer, "STATUS[working: 1 | blocked: 1 | idle: 1]END");
    let rendered = server.run(&["capture-pane", "-e", "-p", "-t", &viewer]);
    let counts = rendered
        .split_once("STATUS[")
        .unwrap()
        .1
        .split_once("]END")
        .unwrap()
        .0;
    assert_eq!(
        counts,
        "\x1b[32mworking: 1\x1b[38;5;201m | \x1b[31mblocked: 1\x1b[38;5;201m | \x1b[33midle: 1\x1b[38;5;201m"
    );
    assert_eq!(server.read("caller:", "#{window_id}:#{pane_id}"), before);
    server.run(&["kill-window", "-t", "caller:working"]);
    server.wait_for(&viewer, "STATUS[blocked: 1 | idle: 1]END");
    let client = server.run(&["list-clients", "-F", "#{client_name}"]);
    server.run(&["switch-client", "-c", &client, "-t", "other"]);
    server.wait_for(&viewer, "STATUS[idle: 1]END");
    server.run(&["switch-client", "-c", &client, "-t", "caller"]);
    server.run(&["kill-window", "-t", "caller:blocked"]);
    server.run(&["kill-window", "-t", "caller:idle"]);
    server.wait_for(&viewer, "STATUS[]END");
}

#[test]
#[ignore = "requires tmux; run with cargo test --test rename -- --include-ignored"]
fn rename_targets_the_calling_window_and_preserves_literal_names() {
    let server = start_server("tmux,socket");
    let other_server = start_server("tmux,socket");
    let context = server.context();
    let original = server.read("caller:", "#{pane_id}");
    let caller = server.run(&[
        "split-window",
        "-d",
        "-P",
        "-F",
        "#{pane_id}",
        "-t",
        &original,
        "sh",
    ]);
    let other = server.run(&[
        "new-window",
        "-P",
        "-F",
        "#{pane_id}",
        "-t",
        "caller:",
        "-n",
        "other",
        "sh",
    ]);
    let separate = server.run(&[
        "new-session",
        "-d",
        "-P",
        "-F",
        "#{pane_id}",
        "-s",
        "project",
        "-n",
        "separate",
        "sh",
    ]);
    server.run(&["set-option", "-w", "-t", &caller, "automatic-rename", "on"]);

    for name in [
        "ISSUE-123 fix login",
        "-leading",
        "#{window_name}",
        "#(echo injected)",
        "$(echo shell)",
        "a; b",
        ";",
        "trailing;",
        "quote'\"",
        "  padded  ",
    ] {
        let output = cli(&["rename", name], Some(&context), Some(&caller));
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(output.stdout.is_empty());
        assert!(output.stderr.is_empty());
        assert_eq!(server.read(&caller, "#{window_name}"), name);
        assert_eq!(server.read(&caller, "#{automatic-rename}"), "0");
        assert_eq!(server.read(&caller, "#{window_active}"), "0");
        assert_eq!(server.read(&original, "#{pane_active}"), "1");
        assert_eq!(
            server.read(&other, "#{window_name}|#{window_active}"),
            "other|1"
        );
        assert_eq!(server.read(&separate, "#{window_name}"), "separate");
        assert_eq!(other_server.read("caller:", "#{window_name}"), "original");
    }
    assert_error(
        cli(&["rename", "wrong"], Some(&context), Some("%999999")),
        "failed to rename the window",
    );
    let missing_server = format!("{},123,0", server.directory.join("missing").display());
    assert_error(
        cli(&["rename", "wrong"], Some(&missing_server), Some(&caller)),
        "failed to rename the window",
    );
    assert_eq!(server.read(&caller, "#{window_name}"), "  padded  ");
    assert_eq!(server.read(&other, "#{window_name}"), "other");
}

#[test]
#[ignore = "requires tmux; run with cargo test --test rename -- --include-ignored"]
fn ctrl_r_renames_the_selected_window_and_updates_the_open_picker() {
    let server = start_server("tmux.socket");
    let target = server.read("caller:", "#{pane_id}");
    server.run(&[
        "set-option",
        "-w",
        "-t",
        &target,
        "automatic-rename-format",
        "original",
    ]);
    server.run(&["set-option", "-w", "-t", &target, "automatic-rename", "on"]);
    let path = server.read(&target, "#{pane_current_path}");
    let driver = server.run(&["new-window", "-P", "-F", "#{pane_id}", "-n", "picker", "sh"]);
    let binary = env!("CARGO_BIN_EXE_tmux-select").replace('\'', "'\\''");
    server.type_text(
        &driver,
        &format!("'{binary}'; printf 'picker-done:%s\\n' \"$?\""),
    );
    server.run(&["send-keys", "-t", &driver, "Enter"]);
    server.wait_for(&driver, "Ctrl-R: rename");
    server.type_text(&driver, &path);
    server.run(&["send-keys", "-t", &driver, "C-r"]);
    server.wait_for(&driver, "Rename> original");
    server.run(&["send-keys", "-t", &driver, "C-u"]);
    server.type_text(&driver, "cancelled");
    server.run(&["send-keys", "-t", &driver, "Escape"]);
    server.wait_for(&driver, "Ctrl-R: rename");
    assert_eq!(server.read(&target, "#{window_name}"), "original");

    server.run(&["send-keys", "-t", &driver, "C-r", "C-u", "Enter"]);
    server.wait_for(&driver, "window name must be nonempty");
    let name = "ISSUE-123 #{window_name};";
    server.type_text(&driver, name);
    server.run(&["send-keys", "-t", &driver, "Enter"]);
    server.wait_for(&driver, "0/2");
    assert_eq!(
        server.read(
            &target,
            "#{window_name}|#{automatic-rename}|#{window_active}"
        ),
        format!("{name}|0|0")
    );
    assert_eq!(server.read(&driver, "#{window_active}"), "1");
    server.run(&["send-keys", "-t", &driver, "C-u"]);
    server.type_text(&driver, "ISSUE");
    server.wait_for(&driver, name);
    server.run(&["send-keys", "-t", &driver, "Enter"]);
    server.wait_for(&driver, "picker-done:0");
    assert_eq!(server.read(&target, "#{window_active}"), "1");

    server.type_text(
        &driver,
        &format!("'{binary}'; printf 'picker-failed-save:%s\\n' \"$?\""),
    );
    server.run(&["send-keys", "-t", &driver, "Enter"]);
    server.wait_for(&driver, "Ctrl-R: rename");
    server.type_text(&driver, "ISSUE");
    server.run(&["send-keys", "-t", &driver, "C-r"]);
    server.wait_for(&driver, "Rename>");
    server.run(&["kill-window", "-t", &target]);
    server.run(&["send-keys", "-t", &driver, "Enter"]);
    server.wait_for(&driver, "failed to rename the window");
    server.run(&["send-keys", "-t", &driver, "Escape"]);
    server.wait_for(&driver, "Ctrl-R: rename");
    server.run(&["send-keys", "-t", &driver, "Escape"]);
    server.wait_for(&driver, "picker-failed-save:0");
}

#[test]
#[ignore = "requires tmux; run with cargo test --test rename -- --include-ignored"]
fn ctrl_r_moves_by_character_and_word_with_the_cursor_visible() {
    let server = start_server("tmux.socket");
    let target = server.read("caller:", "#{pane_id}");
    let context = server.context();
    let long_name = format!("start {}end", "x".repeat(160));
    for (initial, navigation, expected) in [
        ("alpha beta", vec!["Left"], "alpha bet!a".to_owned()),
        (
            "alpha beta",
            vec!["Left", "Left", "Right"],
            "alpha bet!a".to_owned(),
        ),
        ("alpha beta", vec!["C-Left"], "alpha !beta".to_owned()),
        ("alpha beta", vec!["M-Left"], "alpha !beta".to_owned()),
        (
            "alpha beta",
            vec!["C-Left", "C-Left", "C-Right"],
            "alpha! beta".to_owned(),
        ),
        (
            "alpha beta",
            vec!["M-Left", "M-Left", "M-Right"],
            "alpha! beta".to_owned(),
        ),
        (
            long_name.as_str(),
            vec!["C-Left", "C-Left"],
            format!("!{long_name}"),
        ),
    ] {
        let output = cli(&["rename", initial], Some(&context), Some(&target));
        assert!(output.status.success(), "{:?}", output);
        let driver = server.run(&[
            "new-window",
            "-d",
            "-P",
            "-F",
            "#{pane_id}",
            "-t",
            "caller:",
            env!("CARGO_BIN_EXE_tmux-select"),
        ]);
        server.wait_for(&driver, "Ctrl-R: rename");
        server.run(&["send-keys", "-t", &driver, "C-r"]);
        server.wait_for(&driver, "Rename>");
        let mut input = vec!["send-keys", "-t", driver.as_str()];
        input.extend_from_slice(&navigation);
        server.run(&input);
        server.type_text(&driver, "!");
        let prompt = if initial == long_name {
            "Rename> !start ".to_owned()
        } else {
            format!("Rename> {expected}")
        };
        server.wait_for(&driver, &prompt);
        assert_eq!(
            server.read(&driver, "#{cursor_x}:#{cursor_y}"),
            format!("{}:0", expected.find('!').unwrap() + 9)
        );
        server.run(&["send-keys", "-t", &driver, "Enter"]);
        server.wait_for(&driver, "Ctrl-R: rename");
        assert_eq!(server.read(&target, "#{window_name}"), expected);
        server.run(&["send-keys", "-t", &driver, "C-g"]);
    }
}

#[test]
#[ignore = "requires tmux; run with cargo test --test rename -- --include-ignored"]
fn ctrl_r_preserves_backslashes_across_saves_and_edits() {
    let server = start_server("tmux.socket");
    let target = server.read("caller:", "#{pane_id}");
    let name = r"roundtrip a\b \n #{window_name};";
    let output = cli(&["rename", name], Some(&server.context()), Some(&target));
    assert!(output.status.success());
    let stored = server.read(&target, "#{window_name}");
    let driver = server.run(&["new-window", "-P", "-F", "#{pane_id}", "-n", "picker", "sh"]);
    let binary = env!("CARGO_BIN_EXE_tmux-select").replace('\'', "'\\''");
    server.type_text(&driver, &format!("'{binary}'"));
    server.run(&["send-keys", "-t", &driver, "Enter"]);
    server.wait_for(&driver, "Ctrl-R: rename");
    server.type_text(&driver, "roundtrip");

    for suffix in ["", " edited", ""] {
        let before = server.read(&target, "#{window_name}");
        server.run(&["send-keys", "-t", &driver, "C-r"]);
        server.wait_for(&driver, "Rename>");
        if !suffix.is_empty() {
            server.type_text(&driver, suffix);
        }
        server.run(&["send-keys", "-t", &driver, "Enter"]);
        server.wait_for(&driver, "Ctrl-R: rename");
        assert_eq!(
            server.read(&target, "#{window_name}"),
            format!("{before}{suffix}")
        );
        assert_eq!(server.read(&driver, "#{window_active}"), "1");
    }
    assert_eq!(
        server.read(&target, "#{window_name}"),
        format!("{stored} edited")
    );
    server.run(&["send-keys", "-t", &driver, "Escape"]);
}

#[test]
fn registration_requires_the_calling_pane_context() {
    let session = "019aabbc-1234-7000-8000-123456789abc";
    assert_error(
        cli(&["register", "codex", session], None, None),
        "TMUX is not set",
    );
    assert_error(
        cli(
            &["register", "codex", session],
            Some("/tmp/agents/unused,123,0"),
            None,
        ),
        "TMUX_PANE is not set",
    );
    assert_error(
        cli(&["resume"], Some("/tmp/agents/unused,123,0"), None),
        "TMUX_PANE is not set",
    );
}

#[test]
#[ignore = "requires tmux and rustc"]
fn codex_hook_keeps_a_registration_bound_to_its_own_pane() {
    use std::io::Write;
    use std::process::Stdio;

    const ORIGINAL: &str = "019aabbc-1234-7000-8000-123456789abc";
    const FOREIGN: &str = "019aabbc-1234-7000-8000-123456789abd";
    const PEER_OPTION: &str = "@tmux-select-peer";
    let server = start_server("codex-hook");
    let fixture = server.directory.join("codex");
    let source = fixture.with_extension("rs");
    std::fs::write(
        &source,
        r#"
use std::{io, io::Write, os::unix::process::CommandExt, process::{Command, Stdio}};

unsafe extern "C" {
    fn setsid() -> i32;
}

fn detach(command: &mut Command) {
    unsafe {
        command.pre_exec(|| {
            if setsid() < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
}

fn run_hook(program: &str, session: &str, stale_pane: Option<&str>) -> i32 {
    let mut hook = Command::new(program);
    hook.args(["register", "codex"]).stdin(Stdio::piped());
    if let Some(stale_pane) = stale_pane {
        hook.env("TMUX_PANE", stale_pane);
    }
    detach(&mut hook);
    let mut hook = hook.spawn().unwrap();
    write!(hook.stdin.take().unwrap(), "{{\"session_id\":\"{session}\"}}").unwrap();
    hook.wait().unwrap().code().unwrap()
}

fn main() {
    let mut args = std::env::args().skip(1);
    let program = args.next().unwrap();
    let session = args.next().unwrap();
    match args.next().as_deref() {
        Some("--daemon") => {
            println!("daemon hook status {}", run_hook(&program, &session, None));
            return;
        }
        Some("--spawn-daemon") => {
            println!("hook status {}", run_hook(&program, &session, None));
            let foreign_session = args.next().unwrap();
            let mut daemon = Command::new(std::env::current_exe().unwrap());
            daemon.args([&program, &foreign_session, "--daemon"]);
            detach(&mut daemon);
            assert!(daemon.status().unwrap().success());
        }
        stale_pane => println!("hook status {}", run_hook(&program, &session, stale_pane)),
    }
    std::thread::sleep(std::time::Duration::from_secs(20));
}
"#,
    )
    .unwrap();
    assert!(
        Command::new("rustc")
            .arg(&source)
            .arg("-o")
            .arg(&fixture)
            .status()
            .unwrap()
            .success()
    );
    let start = |session: &str, stale_pane: Option<&str>| {
        let mut args = vec![
            "split-window",
            "-d",
            "-P",
            "-F",
            "#{pane_id}",
            "-t",
            "caller:0",
            fixture.to_str().unwrap(),
            env!("CARGO_BIN_EXE_tmux-select"),
            session,
        ];
        if let Some(stale_pane) = stale_pane {
            args.push(stale_pane);
        } else {
            args.extend(["--spawn-daemon", FOREIGN]);
        }
        server.run(&args)
    };
    let first = start(ORIGINAL, None);
    server.wait_for(&first, "daemon hook status");
    let screen = server.run(&["capture-pane", "-p", "-t", &first]);
    assert!(
        screen.lines().any(|line| line == "hook status 0"),
        "{screen}"
    );
    assert!(screen.contains("daemon hook status 1"), "{screen}");
    let registered = |option: &str| server.run(&["show-options", "-pv", "-t", &first, option]);
    let original = registered(PEER_OPTION);
    assert_eq!(registered(REGISTRATION), format!("codex:{ORIGINAL}"));
    assert!(original.contains(ORIGINAL));

    // The shared server may retain a valid pane ID even though its hook runs elsewhere.
    let mut hook = Command::new(env!("CARGO_BIN_EXE_tmux-select"))
        .args(["register", "codex"])
        .env("TMUX", server.context())
        .env("TMUX_PANE", &first)
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    write!(
        hook.stdin.take().unwrap(),
        "{{\"session_id\":\"{FOREIGN}\"}}"
    )
    .unwrap();
    assert_error(
        hook.wait_with_output().unwrap(),
        "cannot identify the Codex terminal",
    );
    let second = start(FOREIGN, Some(&first));
    server.wait_for(&second, "hook status 1");
    assert_eq!(registered(REGISTRATION), format!("codex:{ORIGINAL}"));
    assert_eq!(registered(PEER_OPTION), original);
}

#[test]
#[ignore = "requires tmux and rustc; run with cargo test --test rename -- --include-ignored"]
fn registration_and_resume_use_the_exact_conversation_in_the_calling_pane() {
    use std::io::Write;
    use std::process::Stdio;

    let server = start_server("tmux,socket");
    let context = server.context();
    let pane = server.run(&[
        "split-window",
        "-d",
        "-P",
        "-F",
        "#{pane_id}",
        "-t",
        "caller:0",
        "sh",
    ]);
    let focus = server.run(&["display-message", "-p", "#{window_id}:#{pane_id}"]);
    let window_name = server.read(&pane, "#{window_name}");
    let session = "019aabbc-1234-7000-8000-123456789abc";

    let fixture_source = server.directory.join("agent.rs");
    std::fs::write(
        &fixture_source,
        r#"
fn main() {
    if std::env::var_os("TMUX_SELECT_FIXTURE_FAIL").is_some() {
        eprintln!("saved conversation unavailable");
        std::process::exit(17);
    }
    for argument in std::env::args().skip(1) {
        println!("{argument}");
    }
    println!("{}", std::env::current_dir().unwrap().display());
    println!("{}", std::env::var("TMUX_PANE").unwrap());
}
"#,
    )
    .unwrap();
    let fixture_binary = server.directory.join("agent");
    let compiled = Command::new("rustc")
        .args(["--edition=2024", "--crate-name", "agent_fixture"])
        .arg(&fixture_source)
        .arg("-o")
        .arg(&fixture_binary)
        .output()
        .unwrap();
    assert!(
        compiled.status.success(),
        "{}",
        String::from_utf8_lossy(&compiled.stderr)
    );
    for agent in ["codex", "claude"] {
        std::os::unix::fs::symlink(&fixture_binary, server.directory.join(agent)).unwrap();
    }
    let path = std::env::join_paths(std::iter::once(server.directory.clone()).chain(
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()),
    ))
    .unwrap();
    let resume = || {
        let mut command = Command::new(env!("CARGO_BIN_EXE_tmux-select"));
        command
            .arg("resume")
            .env("TMUX", &context)
            .env("TMUX_PANE", &pane)
            .env("PATH", &path)
            .current_dir(&server.directory);
        command
    };

    assert_error(
        cli(&["resume"], Some(&context), Some(&pane)),
        "pane has no tmux-select registration",
    );
    for (agent, option) in [("codex", "resume"), ("claude", "--resume")] {
        let title = server.read(&pane, "#{pane_title}");
        let output = if agent == "codex" {
            cli(&["register", agent, session], Some(&context), Some(&pane))
        } else {
            let mut child = Command::new(env!("CARGO_BIN_EXE_tmux-select"))
                .args(["register", agent])
                .env("TMUX", &context)
                .env("TMUX_PANE", &pane)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            let mut input = child.stdin.take().unwrap();
            write!(input, "{{\"session_id\":\"{session}\",\"hook_event_name\":\"SessionStart\",\"nested\":{{\"session_id\":\"wrong\"}}}}").unwrap();
            drop(input);
            child.wait_with_output().unwrap()
        };
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(output.stdout.is_empty());
        assert_eq!(
            server.run(&["show-options", "-p", "-v", "-t", &pane, REGISTRATION]),
            format!("{agent}:{session}")
        );
        assert_eq!(server.read(&pane, "#{pane_title}"), title);
        assert_eq!(server.read(&pane, "#{window_name}"), window_name);
        server.run(&["select-pane", "-t", &pane, "-T", &format!("{agent} title")]);
        assert_eq!(
            server.run(&["display-message", "-p", "#{window_id}:#{pane_id}"]),
            focus
        );
        let output = resume().output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            String::from_utf8(output.stdout).unwrap(),
            format!(
                "{option}\n{session}\n{}\n{pane}\n",
                server.directory.display()
            )
        );
    }
    let failed = resume()
        .env("TMUX_SELECT_FIXTURE_FAIL", "1")
        .output()
        .unwrap();
    assert_eq!(failed.status.code(), Some(17));
    assert_error(failed, "saved conversation unavailable");
    server.run(&[
        "set-option",
        "-g",
        REGISTRATION,
        &format!("codex:{session}"),
    ]);
    server.run(&["set-option", "-p", "-u", "-t", &pane, REGISTRATION]);
    assert_error(
        resume().output().unwrap(),
        "pane has no tmux-select registration",
    );
    server.run(&["set-option", "-g", "-u", REGISTRATION]);
    server.run(&[
        "set-option",
        "-p",
        "-t",
        &pane,
        REGISTRATION,
        &format!("pi:{session}"),
    ]);
    assert_error(resume().output().unwrap(), "supports only claude and codex");
    server.run(&["kill-pane", "-t", &pane]);
    assert_error(
        cli(&["register", "codex", session], Some(&context), Some(&pane)),
        "tmux pane command failed",
    );
}
