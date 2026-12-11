use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::fmt::{self, Write as _};
use std::io::{Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::agent::{AgentKind, AgentState, match_state};
use crate::process::{AgentProcess, pane_agents, pane_hook_agent};
use crate::registration::{
    self, Registration, SessionHook, read_string_fields, validate_session_id,
};
use crate::tmux::{self, Result};

const PEER_OPTION: &str = "@tmux-select-peer";
const PANE_FIELDS: &str = "#{pane_id} #{window_id} #{pane_pid} #{pane_dead}";
const PROMPT_FIELDS: &str = "#{cursor_x} #{cursor_y} #{bracket_paste_flag} #{pane_in_mode}";
const MAX_MESSAGE_BYTES: u64 = 64 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub enum PeerCommand {
    List(Option<PathBuf>),
    Inspect(String),
    Send { pane: String, expect: String },
}

pub fn agent_kind(name: &str) -> Result<AgentKind> {
    if name == "pi" {
        Ok(AgentKind::Pi)
    } else {
        registration::agent_kind(name)
    }
}

pub fn parse_arguments(mut args: impl Iterator<Item = OsString>) -> Result<PeerCommand> {
    let command = match args.next().as_deref().and_then(OsStr::to_str) {
        Some("list") => match args.next() {
            None => return Ok(PeerCommand::List(None)),
            Some(flag) if flag == "--directory" => PeerCommand::List(Some(
                args.next()
                    .ok_or("peer list --directory needs a path")?
                    .into(),
            )),
            _ => return Err("usage: tmux-select peer list [--directory <path>]".into()),
        },
        Some("inspect") => PeerCommand::Inspect(pane_argument(args.next())?),
        Some("send") => {
            let pane = pane_argument(args.next())?;
            if !args.next().is_some_and(|flag| flag == "--expect") {
                return Err("peer send requires --expect <agent:session-id>".into());
            }
            let expect = args
                .next()
                .and_then(|arg| arg.into_string().ok())
                .ok_or("peer send requires --expect <agent:session-id>")?;
            let (agent, id) = expect
                .split_once(':')
                .ok_or("expected <agent:session-id>")?;
            agent_kind(agent)?;
            validate_session_id(id)?;
            PeerCommand::Send { pane, expect }
        }
        _ => return Err("usage: tmux-select peer <list|inspect|send>".into()),
    };
    if args.next().is_some() {
        return Err("unexpected argument to tmux-select peer".into());
    }
    Ok(command)
}

fn pane_argument(value: Option<OsString>) -> Result<String> {
    let pane = value
        .and_then(|arg| arg.into_string().ok())
        .ok_or("peer command needs a pane ID")?;
    tmux::validate_pane_id(&pane)?;
    Ok(pane)
}

pub fn run(command: PeerCommand, context: &str, caller: &str) -> Result<()> {
    let server = Server::new(context, caller)?;
    let caller = server.pane(caller)?;
    let stdout = std::io::stdout().lock();
    match command {
        PeerCommand::List(directory) => server.list(&caller, directory.as_deref(), stdout),
        PeerCommand::Inspect(pane) => {
            let target = server.peer(&pane)?;
            let path = target.hook.transcript_path.as_deref().filter(|path| {
                Path::new(path).is_absolute()
                    && std::fs::metadata(path).is_ok_and(|meta| meta.is_file())
            });
            let mut stdout = stdout;
            writeln!(
                stdout,
                "{{\"pane_id\":{},\"agent\":{},\"session_id\":{},\"transcript_path\":{},\"leaf_id\":{}}}",
                Json::text(&pane),
                Json::text(target.kind.label()),
                Json::text(&target.hook.session_id),
                Json(path),
                Json(target.hook.leaf_id.as_deref()),
            )?;
            Ok(())
        }
        PeerCommand::Send { pane, expect } => {
            if pane == caller.id {
                return Err("peer send requires another pane".into());
            }
            let message = read_message(std::io::stdin().lock())?;
            server.send(&pane, &expect, &message)?;
            let mut stdout = stdout;
            writeln!(
                stdout,
                "{{\"submitted\":true,\"pane_id\":{}}}",
                Json::text(&pane)
            )?;
            Ok(())
        }
    }
}

pub fn register(context: &str, id: &str, kind: AgentKind, mut hook: SessionHook) -> Result<()> {
    let server = Server::new(context, id)?;
    let pane = server.pane(id)?;
    let process = if kind == AgentKind::Codex && !pane.dead {
        pane_hook_agent(pane.pid)
    } else {
        pane.agent()
    }
    .filter(|process| process.kind == kind && process.started != 0);
    // A shared server's inherited TMUX_PANE may name a different live Codex client.
    if kind == AgentKind::Codex && process.is_none() {
        return Err("cannot identify the Codex terminal for this hook".into());
    }
    if kind != AgentKind::Pi {
        let registration = Registration::new(kind, hook.session_id.clone())?;
        tmux::set_pane_registration(context, id, &registration.value())?;
    }
    let Some(process) = process else {
        if kind == AgentKind::Pi {
            return Err("could not verify that Pi is running in the calling pane".into());
        }
        return Ok(());
    };
    hook.transcript_path = hook
        .transcript_path
        .filter(|path| Path::new(path).is_absolute());
    let token = session_token(process, &hook.session_id);
    let value = format!(
        "{token} {{\"session_id\":{},\"transcript_path\":{},\"leaf_id\":{}}}",
        Json::text(&hook.session_id),
        Json(hook.transcript_path.as_deref()),
        Json(hook.leaf_id.as_deref()),
    );
    tmux::set_pane_option(context, id, PEER_OPTION, &value)
}

fn session_token(process: AgentProcess, id: &str) -> String {
    format!(
        "{}:{id}:{}:{}",
        process.kind.label(),
        process.pid,
        process.started
    )
}

struct Json<'a>(Option<&'a str>);

impl<'a> Json<'a> {
    fn text(text: &'a str) -> Self {
        Self(Some(text))
    }
}

impl fmt::Display for Json<'_> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Some(value) = self.0 else {
            return out.write_str("null");
        };
        out.write_char('"')?;
        for ch in value.chars() {
            match ch {
                '"' => out.write_str("\\\"")?,
                '\\' => out.write_str("\\\\")?,
                ch if ch <= '\u{1f}' => write!(out, "\\u{:04x}", u32::from(ch))?,
                ch => out.write_char(ch)?,
            }
        }
        out.write_char('"')
    }
}

struct Pane {
    id: String,
    window: String,
    pid: u32,
    dead: bool,
}

impl Pane {
    fn parse(line: &str) -> Result<Self> {
        let mut fields = line.split(' ');
        let (Some(id), Some(window), Some(pid), Some(dead), None) = (
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
        ) else {
            return Err("tmux did not return pane metadata".into());
        };
        tmux::validate_pane_id(id)?;
        if dead != "0" && dead != "1" {
            return Err("tmux did not return pane status".into());
        }
        Ok(Self {
            id: id.into(),
            window: window.into(),
            pid: pid.parse()?,
            dead: dead == "1",
        })
    }

    fn agent(&self) -> Option<AgentProcess> {
        if self.dead {
            return None;
        }
        pane_agents(&HashSet::from([self.pid])).remove(&self.pid)
    }
}

struct Server<'a> {
    context: &'a str,
    socket: &'a str,
}

struct Peer {
    pane: Pane,
    kind: AgentKind,
    token: String,
    hook: SessionHook,
}

impl Server<'_> {
    fn new<'a>(context: &'a str, caller: &str) -> Result<Server<'a>> {
        Ok(Server {
            context,
            socket: tmux::pane_socket(context, caller)?,
        })
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new("tmux");
        command.args(["-S", self.socket]).args(args);
        command
    }

    fn output(&self, args: &[&str]) -> Result<Vec<u8>> {
        let output = self.command(args).output()?;
        if !output.status.success() {
            return Err(format!(
                "tmux {} failed: {}",
                args[0],
                String::from_utf8_lossy(&output.stderr).trim()
            )
            .into());
        }
        Ok(output.stdout)
    }

    fn pane(&self, id: &str) -> Result<Pane> {
        let bytes = self.output(&["display-message", "-p", "-t", id, PANE_FIELDS])?;
        let pane = Pane::parse(String::from_utf8_lossy(&bytes).trim_end_matches('\n'))?;
        if pane.id != id {
            return Err(format!("pane {id} no longer exists").into());
        }
        Ok(pane)
    }

    fn path(&self, id: &str) -> Result<Option<PathBuf>> {
        let bytes = self.output(&["display-message", "-p", "-t", id, "#{pane_current_path}"])?;
        let bytes = bytes.strip_suffix(b"\n").unwrap_or(&bytes);
        Ok((!bytes.is_empty()).then(|| PathBuf::from(OsStr::from_bytes(bytes))))
    }

    fn list(&self, caller: &Pane, directory: Option<&Path>, mut stdout: impl Write) -> Result<()> {
        let directory = directory.map(std::fs::canonicalize).transpose()?;
        if directory.as_ref().is_some_and(|path| !path.is_dir()) {
            return Err("peer list --directory requires a directory".into());
        }
        let selection = match directory {
            Some(_) => self.output(&["list-panes", "-a", "-F", PANE_FIELDS])?,
            None => self.output(&["list-panes", "-t", &caller.id, "-F", PANE_FIELDS])?,
        };
        let selection = String::from_utf8_lossy(&selection);
        let mut seen = HashSet::new();
        let panes = selection
            .lines()
            .map(Pane::parse)
            .collect::<Result<Vec<_>>>()?;
        let pids = panes
            .iter()
            .filter(|pane| !pane.dead)
            .map(|pane| pane.pid)
            .collect();
        let agents = pane_agents(&pids);
        let mut entries = Vec::new();
        for pane in panes {
            if !seen.insert(pane.id.clone())
                || (directory.is_none() && pane.window != caller.window)
            {
                continue;
            }
            let path = self.path(&pane.id)?;
            if let Some(directory) = &directory
                && path
                    .as_deref()
                    .and_then(|path| std::fs::canonicalize(path).ok())
                    .as_ref()
                    != Some(directory)
            {
                continue;
            }
            let process = agents.get(&pane.pid).copied();
            let agent = match process {
                Some(process) => Some(process.kind),
                None if !pane.dead => {
                    let command = self.output(&[
                        "display-message",
                        "-p",
                        "-t",
                        &pane.id,
                        "#{pane_current_command}",
                    ])?;
                    AgentKind::from_name(String::from_utf8_lossy(&command).trim_end_matches('\n'))
                }
                None => None,
            };
            let status = match self.registration(&pane, process) {
                Ok(Some((_, hook))) if hook.transcript_path.is_some() => "registered",
                Ok(Some(_)) => "identity_only",
                Ok(None) => "unregistered",
                Err(_) => "stale",
            };
            let path = path.as_deref().map(Path::to_string_lossy);
            entries.push(format!(
                "{{\"pane_id\":{},\"window_id\":{},\"directory\":{},\"agent\":{},\"registration\":{},\"self\":{}}}",
                Json::text(&pane.id), Json::text(&pane.window), Json(path.as_deref()),
                Json(agent.map(AgentKind::label)), Json::text(status), pane.id == caller.id,
            ));
        }
        writeln!(stdout, "[{}]", entries.join(","))?;
        Ok(())
    }

    fn registration(
        &self,
        pane: &Pane,
        process: Option<AgentProcess>,
    ) -> Result<Option<(String, SessionHook)>> {
        let Some(value) = tmux::pane_option(self.context, &pane.id, PEER_OPTION)? else {
            return Ok(None);
        };
        let (token, data) = value.split_once(' ').ok_or("invalid peer registration")?;
        let [id, transcript_path, leaf_id] =
            read_string_fields(data, ["session_id", "transcript_path", "leaf_id"])?;
        let session_id = id.ok_or("peer registration has no session ID")?;
        validate_session_id(&session_id)?;
        let process = process
            .filter(|process| process.started != 0)
            .ok_or("the registered agent process is no longer running")?;
        if token != session_token(process, &session_id) {
            return Err("peer registration belongs to an earlier agent process or session".into());
        }
        if process.kind != AgentKind::Pi {
            let expected = Registration::new(process.kind, session_id.clone())?.value();
            if tmux::pane_registration(self.context, &pane.id)?.as_deref() != Some(&expected) {
                return Err("the registered peer session changed".into());
            }
        }
        Ok(Some((
            token.to_owned(),
            SessionHook {
                session_id,
                transcript_path,
                leaf_id,
            },
        )))
    }

    fn peer(&self, pane: &str) -> Result<Peer> {
        let pane = self.pane(pane)?;
        let process = pane.agent();
        let (token, hook) = self.registration(&pane, process)?.ok_or("pane has no peer registration; start or resume the agent with its registration hook enabled")?;
        let kind = process
            .ok_or("the registered agent process is no longer running")?
            .kind;
        Ok(Peer {
            pane,
            kind,
            token,
            hook,
        })
    }

    fn prompt(&self, peer: &Peer) -> Result<Prompt> {
        let metadata =
            self.output(&["display-message", "-p", "-t", &peer.pane.id, PROMPT_FIELDS])?;
        let metadata = String::from_utf8(metadata)?;
        let prompt = Prompt::parse(&metadata)?;
        let screen = self.output(&["capture-pane", "-ep", "-t", &peer.pane.id])?;
        let screen = String::from_utf8_lossy(&screen);
        if !prompt.ready(peer.kind, &screen) {
            return Err(
                "peer is busy or has no recognized empty prompt; message was not sent".into(),
            );
        }
        Ok(prompt)
    }

    fn send(&self, pane: &str, expected: &str, message: &str) -> Result<()> {
        let peer = self.peer(pane)?;
        if expected != format!("{}:{}", peer.kind.label(), peer.hook.session_id) {
            return Err(
                "the target no longer matches the expected agent session; message was not sent"
                    .into(),
            );
        }
        self.prompt(&peer)?;
        let nonce = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        let buffer = format!("tmux-select-peer-{}-{nonce}", std::process::id());
        let mut load = self
            .command(&["load-buffer", "-b", &buffer, "-"])
            .stdin(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let input_result = load
            .stdin
            .take()
            .ok_or("could not open tmux buffer input")?
            .write_all(message.as_bytes());
        let output = load.wait_with_output()?;
        if !output.status.success() {
            return Err(format!(
                "could not load message: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            )
            .into());
        }
        let sent = input_result
            .map_err(Into::into)
            .and_then(|()| self.submit(&peer, &buffer));
        if sent.is_err()
            && let Err(cleanup) = self.output(&["delete-buffer", "-b", &buffer])
        {
            eprintln!("tmux-select: {cleanup}");
        }
        sent
    }

    fn submit(&self, original: &Peer, buffer: &str) -> Result<()> {
        let id = &original.pane.id;
        let peer = self.peer(id)?;
        if original.token != peer.token {
            return Err("the recipient changed; message was not sent".into());
        }
        let prompt = self.prompt(&peer)?;
        let mut conditions = vec![
            format!("#{{m:{} *,#{{{PEER_OPTION}}}}}", peer.token),
            format!("#{{==:#{{pane_pid}},{}}}", peer.pane.pid),
            format!("#{{==:#{{cursor_x}},{}}}", prompt.x),
            format!("#{{==:#{{cursor_y}},{}}}", prompt.y),
            "#{bracket_paste_flag}".to_owned(),
            "#{!:#{pane_in_mode}}".to_owned(),
            "#{!:#{pane_dead}}".to_owned(),
        ];
        if peer.kind != AgentKind::Pi {
            conditions.push(format!(
                "#{{==:#{{@tmux-select-session}},{}:{}}}",
                peer.kind.label(),
                peer.hook.session_id
            ));
        }
        let guard = conditions
            .into_iter()
            .reduce(|left, right| format!("#{{&&:{left},{right}}}"))
            .ok_or("missing peer delivery guard")?;
        let submit = format!(
            "paste-buffer -dpr -b {buffer} -t {id} ; send-keys -t {id} Enter ; display-message -p submitted"
        );
        let output = self.output(&[
            "if-shell",
            "-F",
            "-t",
            id,
            &guard,
            &submit,
            "display-message -p unavailable",
        ])?;
        match output.as_slice() {
            b"submitted\n" => Ok(()),
            b"unavailable\n" => Err("the target changed; message was not sent".into()),
            _ => Err("tmux did not confirm submission".into()),
        }
    }
}

fn read_message(input: impl Read) -> Result<String> {
    let mut message = String::new();
    input
        .take(MAX_MESSAGE_BYTES + 1)
        .read_to_string(&mut message)?;
    let text = message.trim_start();
    if message.len() as u64 > MAX_MESSAGE_BYTES || text.is_empty() {
        return Err("message must contain text and fit within 64 KiB".into());
    }
    if message
        .chars()
        .any(|ch| ch.is_control() && ch != '\n' && ch != '\t')
    {
        return Err("message contains terminal control characters".into());
    }
    if text.starts_with(['/', '!']) {
        return Err("peer send expects plain conversation text".into());
    }
    Ok(message)
}

struct Prompt {
    x: usize,
    y: usize,
}

impl Prompt {
    fn parse(value: &str) -> Result<Self> {
        let mut fields = value.split_whitespace();
        let x = fields
            .next()
            .ok_or("tmux did not report the prompt column")?
            .parse()?;
        let y = fields
            .next()
            .ok_or("tmux did not report the prompt row")?
            .parse()?;
        if fields.next() != Some("1") || fields.next() != Some("0") {
            return Err(
                "peer is not accepting bracketed paste at an input prompt; message was not sent"
                    .into(),
            );
        }
        Ok(Self { x, y })
    }

    fn ready(&self, kind: AgentKind, styled: &str) -> bool {
        let screen = strip_sgr(styled);
        if match_state(kind, &screen) != AgentState::Idle {
            return false;
        }
        let rows = screen.lines().collect::<Vec<_>>();
        let Some(row) = rows.get(self.y).map(|row| row.trim_end()) else {
            return false;
        };
        let above = self.y.checked_sub(1).and_then(|y| rows.get(y)).copied();
        let below = rows.get(self.y + 1).copied();
        match kind {
            AgentKind::Codex => {
                let styled_row = styled.lines().nth(self.y).unwrap_or_default();
                self.x == 2
                    && row.starts_with("\u{203a} ")
                    && styled_row.split_once('\u{203a}').is_some_and(|(_, tail)| {
                        tail.starts_with("\x1b[0m \x1b[2m") || tail.starts_with("\x1b[22m \x1b[2m")
                    })
                    && below.is_some_and(|row| row.trim().is_empty())
                    && rows
                        .iter()
                        .skip(self.y + 2)
                        .take(3)
                        .any(|row| row.contains("for shortcuts"))
            }
            AgentKind::Claude => {
                self.x == 2
                    && row == "\u{276f}"
                    && above.is_some_and(is_prompt_border)
                    && below.is_some_and(is_prompt_border)
            }
            AgentKind::Pi => {
                self.x == 0
                    && row.is_empty()
                    && above.is_some_and(is_prompt_border)
                    && below.is_some_and(is_prompt_border)
            }
            _ => false,
        }
    }
}

fn is_prompt_border(row: &str) -> bool {
    let row = row.trim();
    row.chars().count() >= 3 && row.chars().all(|ch| ch == '\u{2500}')
}

fn strip_sgr(screen: &str) -> String {
    let mut chunks = screen.split('\x1b');
    let mut text = chunks.next().unwrap_or_default().to_owned();
    for chunk in chunks {
        if let Some(sgr) = chunk
            .strip_prefix('[')
            .and_then(|chunk| chunk.split_once('m'))
            && sgr
                .0
                .bytes()
                .all(|byte| byte.is_ascii_digit() || byte == b';' || byte == b':')
        {
            text.push_str(sgr.1);
        } else {
            text.push('\x1b');
            text.push_str(chunk);
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peer_send_requires_a_recognized_empty_prompt() {
        let cases = [
            (
                AgentKind::Codex,
                "2 1 1 0",
                "\n\x1b[1m\u{203a}\x1b[0m \x1b[2mAsk Codex to do anything\x1b[0m\n\n  model\n  ? for shortcuts\n",
                "\x1b[1m\u{203a}\x1b[0m Some draft",
                "Working (esc to interrupt)",
                "Enter to confirm or Esc to cancel",
            ),
            (
                AgentKind::Claude,
                "2 1 1 0",
                "\u{2500}\u{2500}\u{2500}\n\u{276f}\u{a0}\x1b[7m \x1b[0m\n\u{2500}\u{2500}\u{2500}\n",
                "\u{276f} Some draft",
                "\u{273b} Working\u{2026} (5s)",
                "\u{b7} Esc to cancel",
            ),
            (
                AgentKind::Pi,
                "0 1 1 0",
                "\u{2500}\u{2500}\u{2500}\n\x1b[7m \x1b[0m\n\u{2500}\u{2500}\u{2500}\n",
                "Some draft",
                "\u{280b} Working...",
                "\u{2191}\u{2193} navigate enter select esc cancel",
            ),
        ];
        for (kind, coordinates, screen, draft, working, blocked) in cases {
            let prompt = Prompt::parse(coordinates).unwrap();
            assert!(prompt.ready(kind, screen), "{kind:?}");
            let row = screen.lines().nth(1).unwrap();
            assert!(
                !prompt.ready(kind, &screen.replacen(row, draft, 1)),
                "{kind:?}"
            );
            assert!(
                !prompt.ready(kind, &format!("{screen}{working}\n")),
                "{kind:?}"
            );
            assert!(
                !prompt.ready(kind, &format!("{screen}{blocked}\n")),
                "{kind:?}"
            );
        }
        assert!(Prompt::parse("0 1 0 0").is_err());
        assert!(Prompt::parse("0 1 1 1").is_err());
    }
}
