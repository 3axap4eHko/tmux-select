use std::collections::{HashMap, HashSet};

use crate::agent::{AgentKind, is_qwen_entry_path};

type Parent = HashMap<u32, ProcessParent>;
type Agents = Vec<AgentProcess>;

struct ProcessParent {
    pid: u32,
    background_codex: bool,
}

#[derive(Clone, Copy)]
pub struct AgentProcess {
    pub pid: u32,
    pub kind: AgentKind,
    pub started: u64,
}

pub fn classify_panes(pane_pids: &HashSet<u32>) -> HashMap<u32, AgentProcess> {
    pane_agents_and_parents(pane_pids, true).0
}

pub fn pane_agents(pane_pids: &HashSet<u32>) -> HashMap<u32, AgentProcess> {
    pane_agents_and_parents(pane_pids, false).0
}

pub fn pane_hook_agent(pane_pid: u32) -> Option<AgentProcess> {
    let (owners, parent) = pane_agents_and_parents(&HashSet::from([pane_pid]), false);
    let agent = *owners.get(&pane_pid)?;
    climb_to_pane(std::process::id(), &HashSet::from([agent.pid]), |pid| {
        let process = parent.get(&pid)?;
        // The shared daemon can remain a child of its first terminal client.
        (!process.background_codex).then_some(process.pid)
    })?;
    Some(agent)
}

fn pane_agents_and_parents(
    pane_pids: &HashSet<u32>,
    include_agy: bool,
) -> (HashMap<u32, AgentProcess>, Parent) {
    let mut parent: Parent = HashMap::with_capacity(256);
    let mut agents: Agents = Vec::new();
    collect_processes(&mut parent, &mut agents);

    agents.sort_unstable_by_key(|agent| agent.pid);
    let mut owners = HashMap::new();
    for agent in agents {
        if agent.kind == AgentKind::Agy && !include_agy {
            continue;
        }
        if let Some(pane_pid) = climb_to_pane(agent.pid, pane_pids, |pid| {
            parent.get(&pid).map(|process| process.pid)
        }) {
            owners.entry(pane_pid).or_insert(agent);
        }
    }
    (owners, parent)
}

#[cfg(target_os = "linux")]
fn collect_processes(parent: &mut Parent, agents: &mut Agents) {
    use std::fmt::Write as _;
    use std::fs::File;
    use std::io::Read as _;

    let Ok(entries) = std::fs::read_dir("/proc") else {
        return;
    };
    let mut path = String::new();
    let mut buf = Vec::with_capacity(512);
    for entry in entries.flatten() {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|name| name.parse::<u32>().ok())
        else {
            continue;
        };
        path.clear();
        let _ = write!(path, "/proc/{pid}/stat");
        buf.clear();
        let Ok(mut file) = File::open(&path) else {
            continue;
        };
        if file.read_to_end(&mut buf).is_err() {
            continue;
        }
        if let Some(stat) = parse_stat(&String::from_utf8_lossy(&buf)) {
            let foreground = i64::from(stat.pgrp) == stat.tpgid;
            parent.insert(
                pid,
                ProcessParent {
                    pid: stat.ppid,
                    background_codex: !foreground && stat.comm == AgentKind::Codex.label(),
                },
            );
            if !foreground {
                continue;
            }
            let kind = AgentKind::from_name(stat.comm).or_else(|| {
                if stat.comm == "node" {
                    classify_qwen_node(pid)
                } else if stat.comm.starts_with("muse-bin-") {
                    classify_muse_binary(pid)
                } else {
                    None
                }
            });
            if let Some(kind) = kind {
                agents.push(AgentProcess {
                    pid,
                    kind,
                    started: stat.started,
                });
            }
        }
    }
}

#[cfg(target_os = "linux")]
fn classify_muse_binary(pid: u32) -> Option<AgentKind> {
    // Linux truncates Muse's versioned executable name to 15 bytes in comm.
    let executable = std::fs::read_link(format!("/proc/{pid}/exe")).ok()?;
    AgentKind::from_name(executable.file_name()?.to_str()?).filter(|kind| *kind == AgentKind::Muse)
}

#[cfg(target_os = "linux")]
fn classify_qwen_node(pid: u32) -> Option<AgentKind> {
    let cmdline = std::fs::read(format!("/proc/{pid}/cmdline")).ok()?;
    qwen_from_cmdline(&cmdline)
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn qwen_from_cmdline(cmdline: &[u8]) -> Option<AgentKind> {
    let mut args = cmdline.split(|&byte| byte == 0).skip(1);
    let first = args.next()?;
    // The packaged launcher respawns cli.js with --expose-gc.
    let entry = if first == b"--expose-gc" {
        args.next()?
    } else {
        first
    };
    is_qwen_entry_path(std::str::from_utf8(entry).ok()?).then_some(AgentKind::Qwen)
}

// In-process libproc reads instead of spawning ps: every exec on a managed Mac is
// taxed by endpoint-security agents (~100ms measured), and libc does not expose the
// kinfo_proc sysctl table that ps wraps.
#[cfg(target_os = "macos")]
fn collect_processes(parent: &mut Parent, agents: &mut Agents) {
    for pid in list_all_pids() {
        let mut info = std::mem::MaybeUninit::<libc::proc_bsdinfo>::uninit();
        let size = size_of::<libc::proc_bsdinfo>() as libc::c_int;
        let written = unsafe {
            libc::proc_pidinfo(
                pid,
                libc::PROC_PIDTBSDINFO,
                0,
                info.as_mut_ptr().cast(),
                size,
            )
        };
        if written != size {
            continue;
        }
        let info = unsafe { info.assume_init() };
        let pid = pid as u32;
        let foreground = info.pbi_pgid == info.e_tpgid;
        parent.insert(
            pid,
            ProcessParent {
                pid: info.pbi_ppid,
                background_codex: !foreground
                    && info
                        .pbi_comm
                        .iter()
                        .map(|&byte| byte as u8)
                        .take_while(|&byte| byte != 0)
                        .eq(AgentKind::Codex.label().bytes()),
            },
        );
        if !foreground {
            continue;
        }
        if let Some(kind) = classify_foreground(pid, &info.pbi_comm) {
            agents.push(AgentProcess {
                pid,
                kind,
                started: info.pbi_start_tvsec * 1_000_000 + info.pbi_start_tvusec,
            });
        }
    }
}

#[cfg(target_os = "macos")]
fn list_all_pids() -> Vec<libc::pid_t> {
    let count = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
    if count <= 0 {
        return Vec::new();
    }
    // Processes can spawn between the count probe and the fetch; leave headroom.
    let capacity = count as usize + 16;
    let mut pids: Vec<libc::pid_t> = Vec::with_capacity(capacity);
    let bytes = capacity * size_of::<libc::pid_t>();
    let filled = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), bytes as libc::c_int) };
    if filled <= 0 {
        return Vec::new();
    }
    unsafe { pids.set_len((filled as usize).min(capacity)) };
    pids.retain(|&pid| pid > 0);
    pids
}

#[cfg(target_os = "macos")]
fn classify_foreground(pid: u32, comm: &[libc::c_char]) -> Option<AgentKind> {
    let mut name = [0u8; 32];
    for (dst, &src) in name.iter_mut().zip(comm) {
        *dst = src as u8;
    }
    let end = name.iter().position(|&b| b == 0).unwrap_or(name.len());
    if let Some(kind) = std::str::from_utf8(&name[..end])
        .ok()
        .and_then(AgentKind::from_name)
    {
        return Some(kind);
    }
    // p_comm records the resolved executable's name, which for Claude is a bare
    // version number; only the executable path can identify it.
    let mut buf = [0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    let len = unsafe {
        libc::proc_pidpath(
            pid as libc::c_int,
            buf.as_mut_ptr().cast(),
            buf.len() as u32,
        )
    };
    if len <= 0 {
        return None;
    }
    AgentKind::from_path(std::str::from_utf8(&buf[..len as usize]).ok()?)
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn collect_processes(_parent: &mut Parent, _agents: &mut Agents) {}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
struct Stat<'a> {
    comm: &'a str,
    ppid: u32,
    pgrp: u32,
    tpgid: i64,
    started: u64,
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn parse_stat(stat: &str) -> Option<Stat<'_>> {
    let open = stat.find('(')?;
    let close = stat.rfind(')')?;
    let comm = stat.get(open + 1..close)?;
    let after = stat.get(close + 1..)?;
    let mut fields = after.split_whitespace();
    let _state = fields.next()?;
    let ppid = fields.next()?.parse().ok()?;
    let pgrp = fields.next()?.parse().ok()?;
    let _session = fields.next()?;
    let _tty_nr = fields.next()?;
    let tpgid = fields.next()?.parse().ok()?;
    // Short stat fixtures and incomplete process records have no process generation.
    let started = fields
        .nth(13)
        .and_then(|value| value.parse().ok())
        .unwrap_or(0);
    Some(Stat {
        comm,
        ppid,
        pgrp,
        tpgid,
        started,
    })
}

fn climb_to_pane(
    start: u32,
    pane_pids: &HashSet<u32>,
    parent_pid: impl Fn(u32) -> Option<u32>,
) -> Option<u32> {
    let mut pid = start;
    for _ in 0..64 {
        if pane_pids.contains(&pid) {
            return Some(pid);
        }
        let next = parent_pid(pid)?;
        if next == pid || next == 0 {
            return None;
        }
        pid = next;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_stat_extracts_comm_ppid_pgrp_tpgid() {
        let stat = parse_stat("2776949 (codex) S 2776942 2776929 2776929 34850 2776929 0").unwrap();
        assert_eq!(
            (stat.comm, stat.ppid, stat.pgrp, stat.tpgid),
            ("codex", 2776942, 2776929, 2776929)
        );
    }

    #[test]
    fn parse_stat_handles_spaces_and_parens_in_comm() {
        let stat = parse_stat("42 (npm exec @opena) S 7 9 9 0 9 0").unwrap();
        assert_eq!((stat.comm, stat.ppid), ("npm exec @opena", 7));
        let stat = parse_stat("42 (weird (x)) R 7 9 9 0 9 0").unwrap();
        assert_eq!(stat.comm, "weird (x)");
    }

    #[test]
    fn parse_stat_keeps_processes_with_no_controlling_terminal() {
        let stat = parse_stat("3 (kthreadd) S 2 0 0 0 -1 0").unwrap();
        assert_eq!((stat.ppid, stat.pgrp, stat.tpgid), (2, 0, -1));
    }

    #[test]
    fn qwen_node_cmdline_matches_only_the_packaged_cli() {
        for cmdline in [
            b"/home/me/.local/lib/qwen-code/node/bin/node\0/home/me/.local/lib/qwen-code/lib/cli-entry.js\0".as_slice(),
            b"/home/me/.local/lib/qwen-code/node/bin/node\0--expose-gc\0/home/me/.local/lib/qwen-code/lib/cli.js\0",
            b"/usr/bin/node\0/usr/lib/node_modules/@qwen-code/qwen-code/cli-entry.js\0",
            b"/usr/bin/node\0--expose-gc\0/usr/lib/node_modules/@qwen-code/qwen-code/cli.js\0",
            b"/usr/bin/node\0/usr/lib/node_modules/@qwen-code/qwen-code/lib/cli.js\0--help\0",
        ] {
            assert_eq!(qwen_from_cmdline(cmdline), Some(AgentKind::Qwen));
        }
    }

    #[test]
    fn qwen_node_cmdline_rejects_unrelated_scripts_and_arguments() {
        for cmdline in [
            b"/usr/bin/node\0/Users/me/projects/qwen-code/test.js\0".as_slice(),
            b"/usr/bin/node\0/tmp/agents/qwen\0",
            b"/usr/bin/node\0/tmp/agents/app.js\0qwen\0",
            b"/usr/bin/node\0/tmp/agents/app.js\0/usr/lib/node_modules/@qwen-code/qwen-code/cli.js\0",
            b"/usr/bin/node\0--expose-gc\0/tmp/agents/app.js\0/usr/lib/node_modules/@qwen-code/qwen-code/cli.js\0",
            b"/usr/bin/node\0-e\0/usr/lib/node_modules/@qwen-code/qwen-code/cli.js\0",
            b"/usr/bin/node\0-r\0/usr/lib/node_modules/@qwen-code/qwen-code/cli.js\0/tmp/agents/app.js\0",
            b"/usr/bin/node\0/usr/lib/node_modules/@qwen-code/qwen-code/scripts/test.js\0",
            b"/home/me/.local/lib/qwen-code/node/bin/node\0/tmp/agents/app.js\0",
        ] {
            assert_eq!(qwen_from_cmdline(cmdline), None, "{cmdline:?}");
        }
    }

    #[test]
    fn qwen_node_cmdline_rejects_missing_or_invalid_entries() {
        for cmdline in [
            b"".as_slice(),
            b"/usr/bin/node\0",
            b"/usr/bin/node\0--expose-gc\0",
            b"/usr/bin/node\0/tmp/agents/\xff.js\0/usr/lib/node_modules/@qwen-code/qwen-code/cli.js\0",
        ] {
            assert_eq!(qwen_from_cmdline(cmdline), None, "{cmdline:?}");
        }
    }

    #[test]
    fn climbs_from_agent_leaf_to_owning_pane() {
        let parent = HashMap::from([
            (2776949, 2776942),
            (2776942, 2776941),
            (2776941, 2776929),
            (2776929, 2776867),
            (2776867, 1),
        ]);
        let panes: HashSet<u32> = [2776867].into();
        assert_eq!(
            climb_to_pane(2776949, &panes, |pid| parent.get(&pid).copied()),
            Some(2776867)
        );
    }

    #[test]
    fn climb_returns_none_without_a_pane_ancestor() {
        let parent = HashMap::from([(50, 40), (40, 1)]);
        let panes: HashSet<u32> = [999].into();
        assert_eq!(
            climb_to_pane(50, &panes, |pid| parent.get(&pid).copied()),
            None
        );
    }

    #[test]
    fn climb_terminates_on_a_cycle() {
        let parent = HashMap::from([(10, 20), (20, 10)]);
        let panes: HashSet<u32> = [999].into();
        assert_eq!(
            climb_to_pane(10, &panes, |pid| parent.get(&pid).copied()),
            None
        );
    }
}
