use super::identity::AgentKind;
use super::viewport::{LIVE_LINES, bottom_lines};
use super::{blocked, working};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AgentState {
    Idle,
    Working,
    Blocked,
}

impl AgentState {
    pub fn label(self) -> &'static str {
        match self {
            AgentState::Idle => "idle",
            AgentState::Working => "working",
            AgentState::Blocked => "blocked",
        }
    }
}

pub fn match_state(kind: AgentKind, screen: &str) -> AgentState {
    let live = bottom_lines(screen, LIVE_LINES);
    match kind {
        AgentKind::Agy => agy_state(&live),
        AgentKind::Claude => line_state(&live, blocked::claude, working::claude),
        AgentKind::Pi => line_state(&live, blocked::pi, working::pi),
        AgentKind::OpenCode => line_state(&live, blocked::opencode, working::opencode),
        AgentKind::Qwen => line_state(&live, blocked::qwen, working::qwen),
        AgentKind::Grok => line_state(&live, blocked::grok, working::grok),
        AgentKind::Codex => screen_state(blocked::codex(&live), || working::codex(&live)),
        AgentKind::Kimi => screen_state(live.iter().copied().any(blocked::kimi), || {
            working::kimi(&live)
        }),
        AgentKind::Muse => screen_state(blocked::muse(&live), || {
            live.iter().copied().any(working::muse)
        }),
    }
}

fn screen_state(blocked: bool, working: impl FnOnce() -> bool) -> AgentState {
    if blocked {
        AgentState::Blocked
    } else if working() {
        AgentState::Working
    } else {
        AgentState::Idle
    }
}

fn line_state(lines: &[&str], blocked: fn(&str) -> bool, working: fn(&str) -> bool) -> AgentState {
    let mut state = AgentState::Idle;
    for line in lines {
        if blocked(line) {
            return AgentState::Blocked;
        }
        if state == AgentState::Idle && working(line) {
            state = AgentState::Working;
        }
    }
    state
}

fn agy_state(live: &[&str]) -> AgentState {
    let prompt = live.windows(2).rposition(|rows| {
        matches!(rows, [border, input] if agy_divider(border)
            && (input.trim() == ">" || input.trim_start().starts_with("> ")))
    });
    // Approval menus replace the editor. Ignore old menus above an intact prompt.
    let editor = prompt.and_then(|start| {
        let (above, editor) = live.split_at(start);
        let (_, rest) = editor.split_first()?;
        let bottom = rest.iter().position(|line| agy_divider(line))?;
        Some((above, rest.get(bottom + 1..)?))
    });
    let (activity, controls) = editor.unwrap_or((live, live));
    screen_state(blocked::agy(controls), || {
        let footer = editor.map_or_else(|| live.last(), |(_, footer)| footer.first());
        working::agy(activity, footer.copied())
    })
}

fn agy_divider(line: &str) -> bool {
    let line = line.trim();
    let middle = line.trim_matches('\u{2500}').trim();
    line.starts_with("\u{2500}\u{2500}\u{2500}")
        && line.ends_with('\u{2500}')
        && (middle.is_empty() || middle.starts_with("ctx "))
}

// Preserve native Muse 1.0.3-R2198.1 wrapping and live-line counts: narrow
// dialogs hide their headers. ASCII borders keep the escaped fixtures readable.
#[cfg(test)]
pub(crate) const MUSE_CAPTURES: &[(&str, AgentState, &str)] = &[
    (
        "approval-48.txt",
        AgentState::Blocked,
        concat!(
            "  $ pwd\n",
            "  Stage 1/1\n",
            "  Current argv: [\"pwd\"]\n",
            "\u{203a} 1. Allow this stage once (y)\n",
            "  2. Always allow in this workspace: pwd ... (p)\n",
            "  3. Abort the entire command (esc)\n",
            "------------------------------------------------\n",
            "  muse-spark-1.2 \u{b7} high \u{b7} \u{2026}/workspace\n",
        ),
    ),
    (
        "approval-80.txt",
        AgentState::Blocked,
        concat!(
            "  $ pwd\n",
            "  Stage 1/1\n",
            "  Current argv: [\"pwd\"]\n",
            "\u{203a} 1. Allow this stage once (y)\n",
            "  2. Always allow in this workspace: pwd ... (p)\n",
            "  3. Abort the entire command (esc)\n",
            "--------------------------------------------------------------------------------\n",
            "  muse-spark-1.2 \u{b7} high \u{b7} /t/a/muse-dialog-captures-459c3eb1b710fed1/workspace\n",
        ),
    ),
    (
        "approval-interaction-48.txt",
        AgentState::Idle,
        concat!(
            "\u{27e9} Display the local approval probe\n",
            "\u{25c6} Ran pwd \u{2014} denied\n",
            "  \u{2514} approval aborted\n",
            "\u{25c6} Local probe complete.\n",
            "------------------------------------------------\n",
            "\u{27e9}\n",
            "------------------------------------------------\n",
            "  muse-spark-1.2 \u{b7} high \u{b7} \u{2026}/workspace\n",
        ),
    ),
    (
        "approval-interaction-80.txt",
        AgentState::Idle,
        concat!(
            "\u{27e9} Display the local approval probe\n",
            "\u{25c6} Ran pwd \u{2014} denied\n",
            "  \u{2514} approval aborted\n",
            "\u{25c6} Local probe complete.\n",
            "--------------------------------------------------------------------------------\n",
            "\u{27e9}\n",
            "--------------------------------------------------------------------------------\n",
            "  muse-spark-1.2 \u{b7} high \u{b7} /t/a/muse-dialog-captures-459c3eb1b710fed1/workspace\n",
        ),
    ),
    (
        "escalation-48.txt",
        AgentState::Blocked,
        concat!(
            "\u{25c6} Calling tools (0s \u{b7} esc to interrupt)\n",
            "------------------------------------------------\n",
            "Would you like to run the following command?\n",
            "  $ pwd\n",
            "\u{203a} 1. Yes, proceed (y)\n",
            "  2. No, and tell Muse Code what to do different\n",
            "------------------------------------------------\n",
            "  muse-spark-1.2 \u{b7} high \u{b7} \u{2026}/workspace\n",
        ),
    ),
    (
        "escalation-80.txt",
        AgentState::Blocked,
        concat!(
            "\u{25c7} Calling tools (0s \u{b7} esc to interrupt)\n",
            "--------------------------------------------------------------------------------\n",
            "Would you like to run the following command?\n",
            "  $ pwd\n",
            "\u{203a} 1. Yes, proceed (y)\n",
            "  2. No, and tell Muse Code what to do differently (esc)\n",
            "--------------------------------------------------------------------------------\n",
            "  muse-spark-1.2 \u{b7} high \u{b7} /t/a/muse-dialog-captures-459c3eb1b710fed1/workspace\n",
        ),
    ),
    (
        "escalation-interaction-48.txt",
        AgentState::Idle,
        concat!(
            "\u{27e9} Display the local escalation probe\n",
            "\u{25c6} Ran pwd \u{2014} denied\n",
            "  \u{2514} approval aborted\n",
            "\u{25c6} Local probe complete.\n",
            "------------------------------------------------\n",
            "\u{27e9}\n",
            "------------------------------------------------\n",
            "  muse-spark-1.2 \u{b7} high \u{b7} \u{2026}/workspace\n",
        ),
    ),
    (
        "escalation-interaction-80.txt",
        AgentState::Idle,
        concat!(
            "\u{27e9} Display the local escalation probe\n",
            "\u{25c6} Ran pwd \u{2014} denied\n",
            "  \u{2514} approval aborted\n",
            "\u{25c6} Local probe complete.\n",
            "--------------------------------------------------------------------------------\n",
            "\u{27e9}\n",
            "--------------------------------------------------------------------------------\n",
            "  muse-spark-1.2 \u{b7} high \u{b7} /t/a/muse-dialog-captures-459c3eb1b710fed1/workspace\n",
        ),
    ),
    (
        "multiple-48.txt",
        AgentState::Blocked,
        concat!(
            "    4. Submit answer (0 checked)\n",
            "  Enter to toggle \u{b7} Submit row to continue \u{b7} \u{2191}/\u{2193}\n",
            "  to move \u{b7} Tab for an optional note \u{b7} Esc to\n",
            "  interrupt\n",
            "------------------------------------------------\n",
            "\u{27e9}\n",
            "------------------------------------------------\n",
            "  muse-spark-1.2 \u{b7} high \u{b7} \u{2026}/workspace\n",
        ),
    ),
    (
        "multiple-80.txt",
        AgentState::Blocked,
        concat!(
            "    3. [ ] None of the above  Optionally, add details in notes (tab).\n",
            "    4. Submit answer (0 checked)\n",
            "  Enter to toggle \u{b7} Submit row to continue \u{b7} \u{2191}/\u{2193} to move \u{b7} Tab for an optional\n",
            "  note \u{b7} Esc to interrupt\n",
            "--------------------------------------------------------------------------------\n",
            "\u{27e9}\n",
            "--------------------------------------------------------------------------------\n",
            "  muse-spark-1.2 \u{b7} high \u{b7} /t/a/muse-dialog-captures-459c3eb1b710fed1/workspace\n",
        ),
    ),
    (
        "questions-48.txt",
        AgentState::Blocked,
        concat!(
            "  1 of 2\n",
            "  Enter to select \u{b7} \u{2191}/\u{2193} to move \u{b7} \u{2190}/\u{2192} to switch\n",
            "  question \u{b7} Tab for an optional note \u{b7} Esc to\n",
            "  interrupt\n",
            "------------------------------------------------\n",
            "\u{27e9}\n",
            "------------------------------------------------\n",
            "  muse-spark-1.2 \u{b7} high \u{b7} \u{2026}/workspace\n",
        ),
    ),
    (
        "questions-80.txt",
        AgentState::Blocked,
        concat!(
            "    3. None of the above  Optionally, add details in notes (tab).\n",
            "  1 of 2\n",
            "  Enter to select \u{b7} \u{2191}/\u{2193} to move \u{b7} \u{2190}/\u{2192} to switch question \u{b7} Tab for an optional\n",
            "  note \u{b7} Esc to interrupt\n",
            "--------------------------------------------------------------------------------\n",
            "\u{27e9}\n",
            "--------------------------------------------------------------------------------\n",
            "  muse-spark-1.2 \u{b7} high \u{b7} /t/a/muse-dialog-captures-459c3eb1b710fed1/workspace\n",
        ),
    ),
    (
        "running-48",
        AgentState::Working,
        concat!(
            "  Muse Code 1.0.3\n",
            "\u{27e9} status detection probe\n",
            "\u{25c7} Thinking (1s \u{b7} esc to interrupt)\n",
            "------------------------------------------------\n",
            "\u{27e9}\n",
            "------------------------------------------------\n",
            "  echo \u{b7} \u{2026}/workspace\n",
        ),
    ),
    (
        "running-80",
        AgentState::Working,
        concat!(
            "  Muse Code 1.0.3\n",
            "\u{27e9} status detection probe\n",
            "\u{25c6} Thinking (0s \u{b7} esc to interrupt)\n",
            "--------------------------------------------------------------------------------\n",
            "\u{27e9}\n",
            "--------------------------------------------------------------------------------\n",
            "  echo \u{b7} /tmp/agents/muse-echo-captures-c7025c1179c99bb4/workspace\n",
        ),
    ),
    (
        "running-third-diamond-80",
        AgentState::Working,
        concat!(
            "  Including your Claude Code personal rules and 19 skills \u{2014} manage with\n",
            "  /settings.\n",
            "\u{27e9} Local spinner probe\n",
            "\u{25c8} Thinking (0s \u{b7} esc to interrupt)\n",
            "--------------------------------------------------------------------------------\n",
            "\u{27e9}\n",
            "--------------------------------------------------------------------------------\n",
            "  muse-spark-1.2 \u{b7} high \u{b7} /t/a/muse-dialog-captures-eda35ac8e55b9f0d/workspace\n",
        ),
    ),
    (
        "settled-48",
        AgentState::Idle,
        concat!(
            "  Muse Code 1.0.3\n",
            "\u{27e9} status detection probe\n",
            "\u{25c6} echo: status detection probe\n",
            "------------------------------------------------\n",
            "\u{27e9}\n",
            "------------------------------------------------\n",
            "  echo \u{b7} \u{2026}/workspace\n",
        ),
    ),
    (
        "settled-80",
        AgentState::Idle,
        concat!(
            "  Muse Code 1.0.3\n",
            "\u{27e9} status detection probe\n",
            "\u{25c6} echo: status detection probe\n",
            "--------------------------------------------------------------------------------\n",
            "\u{27e9}\n",
            "--------------------------------------------------------------------------------\n",
            "  echo \u{b7} /tmp/agents/muse-echo-captures-c7025c1179c99bb4/workspace\n",
        ),
    ),
    (
        "single-48.txt",
        AgentState::Blocked,
        concat!(
            "                          details in notes\n",
            "                          (tab).\n",
            "  Enter to select \u{b7} \u{2191}/\u{2193} to move \u{b7} Tab for an\n",
            "  optional note \u{b7} Esc to interrupt\n",
            "------------------------------------------------\n",
            "\u{27e9}\n",
            "------------------------------------------------\n",
            "  muse-spark-1.2 \u{b7} high \u{b7} \u{2026}/workspace\n",
        ),
    ),
    (
        "single-80.txt",
        AgentState::Blocked,
        concat!(
            "  \u{203a} 1. Alpha              First local test choice\n",
            "    2. Beta               Second local test choice\n",
            "    3. None of the above  Optionally, add details in notes (tab).\n",
            "  Enter to select \u{b7} \u{2191}/\u{2193} to move \u{b7} Tab for an optional note \u{b7} Esc to interrupt\n",
            "--------------------------------------------------------------------------------\n",
            "\u{27e9}\n",
            "--------------------------------------------------------------------------------\n",
            "  muse-spark-1.2 \u{b7} high \u{b7} /t/a/muse-dialog-captures-459c3eb1b710fed1/workspace\n",
        ),
    ),
    (
        "single-interaction-80.txt",
        AgentState::Blocked,
        concat!(
            "      Note (optional): \u{258c}\n",
            "    2. Beta               Second local test choice\n",
            "    3. None of the above  Optionally, add details in notes (tab).\n",
            "  Enter to select \u{b7} \u{2191}/\u{2193} to move \u{b7} Tab for an optional note \u{b7} Esc to interrupt\n",
            "--------------------------------------------------------------------------------\n",
            "\u{27e9}\n",
            "--------------------------------------------------------------------------------\n",
            "  muse-spark-1.2 \u{b7} high \u{b7} /t/a/muse-dialog-captures-459c3eb1b710fed1/workspace\n",
        ),
    ),
    (
        "trust-80",
        AgentState::Blocked,
        concat!(
            "Do you trust this workspace?\n",
            "Workspace: /tmp/agents/tmux-select-muse-research-bcd48735accbd020/workspace\n",
            "Trusting allows project-local skills, rules, hooks, and plugin config to load\n",
            "before the model runs.\n",
            "Only trust this workspace when you trust its contents.\n",
            "> 1  Trust and continue\n",
            "  2  Quit\n",
            "Use Up/Down or 1/2, then Enter. Esc quits.\n",
        ),
    ),
];

#[cfg(test)]
mod tests {
    use super::super::menu::{
        CODEX_RATE_LIMIT_SWITCH, CODEX_WAITING_WITH_RETRY, CODEX_WAITING_WITHOUT_RETRY,
    };
    use super::*;

    fn agy_prompt(status: &str, input: &str, meter: &str) -> String {
        let bar = "\u{2500}".repeat(32);
        format!(
            "{status}\n{bar}\n> {input}\n{bar}{meter}\u{2500}\u{2500}\n? for shortcuts    auto \u{b7} Gemini"
        )
    }

    #[test]
    fn agy_defaults_to_idle_with_or_without_a_prompt() {
        for meter in ["", " ctx 272.4k/1M "] {
            for input in ["", "a draft", "first\nsecond"] {
                let screen = agy_prompt("Thought for 12s", input, meter);
                assert_eq!(match_state(AgentKind::Agy, &screen), AgentState::Idle);
            }
        }
        for screen in [
            "",
            "agy 1.5.29",
            "Thinking... 12s",
            "> a shell prompt\n? for shortcuts",
            "{\"event\":\"init\"}",
            "Run this command?\n1. Yes, run command",
            "\u{2500}\u{2500}\u{2500}\n>\nmissing border",
            "\u{2191}/\u{2193} Navigate \u{b7} enter Select \u{b7} tab Complete",
        ] {
            assert_eq!(
                match_state(AgentKind::Agy, screen),
                AgentState::Idle,
                "{screen}"
            );
        }
    }

    #[test]
    fn agy_checklist_activity_follows_the_editor_footer() {
        let checklist = concat!(
            "\u{2746}  1/3 steps \u{b7} Reading file...\n",
            "  \u{23bf}  \u{2713} Implement the changes\n",
            "     \u{25cf} Regenerate the cache and run tests\n",
            "     \u{25cb} Verify the live result",
        );
        let idle = agy_prompt(checklist, "", " ctx 244.5k/1M ");
        let working = idle.replacen("? for shortcuts", "esc to cancel", 1);
        assert_eq!(match_state(AgentKind::Agy, &working), AgentState::Working);
        assert_eq!(match_state(AgentKind::Agy, &idle), AgentState::Idle);
        assert_eq!(
            match_state(
                AgentKind::Agy,
                &format!("{working}\nctrl+k 1 approve 2 answer alt+j manage")
            ),
            AgentState::Blocked
        );
        assert_eq!(
            match_state(AgentKind::Agy, &format!("{checklist}\nesc to cancel")),
            AgentState::Working
        );
    }

    #[test]
    fn agy_recognizes_live_activity_with_or_without_an_editor() {
        for activity in [
            "\u{28fb}  Reading file...",
            "\u{28bf}  Thinking... 12s",
            "\u{28fe}  Running command... (1m 9s \u{b7} esc to cancel)",
            "\u{28f7}  Searching... 18s\nesc to cancel",
        ] {
            let active = agy_prompt(activity, "", "");
            assert_eq!(match_state(AgentKind::Agy, activity), AgentState::Working);
            assert_eq!(
                match_state(AgentKind::Agy, &active),
                AgentState::Working,
                "{active}"
            );
            let settled = agy_prompt(&format!("{activity}\nDone"), "", "");
            assert_eq!(match_state(AgentKind::Agy, &settled), AgentState::Idle);
            let draft = agy_prompt("", activity, "");
            assert_eq!(match_state(AgentKind::Agy, &draft), AgentState::Idle);
        }
        for status in [
            "esc to cancel",
            "Thinking... 12s",
            "\u{28fb}  Thinking about tests",
            "\u{28fb}  Finished... yesterday",
            "Thought for 12s",
        ] {
            assert_eq!(
                match_state(AgentKind::Agy, &agy_prompt(status, "", "")),
                AgentState::Idle
            );
        }
    }

    #[test]
    fn agy_approval_and_question_controls_take_precedence() {
        let hints = "\u{2191}/\u{2193} Navigate \u{b7} ";
        for controls in [
            "tab Amend \u{b7} ctrl+g edit/expand command\nesc to cancel",
            "space Toggle \u{b7} enter Submit \u{b7} esc Skip",
            "enter Select \u{b7}\nesc Skip",
        ] {
            let dialog = format!("\u{28fb}  Waiting...\n> 1. Response\n{hints}{controls}");
            assert_eq!(match_state(AgentKind::Agy, &dialog), AgentState::Blocked);
            let history = agy_prompt(&dialog, "", "");
            assert_eq!(match_state(AgentKind::Agy, &history), AgentState::Idle);
        }
        let prompt = agy_prompt("\u{28fb}  Thinking... 2s", "", "");
        let alert = "\u{2503} ctrl+k approve \u{b7} alt+j manage";
        assert_eq!(
            match_state(AgentKind::Agy, &format!("{prompt}\n{alert}")),
            AgentState::Blocked
        );
        let dialog = format!("{hints}tab Amend");
        let selected =
            format!("\u{2500}\u{2500}\u{2500}\n> 1. Yes, run command\n2. No, cancel\n{dialog}");
        assert_eq!(match_state(AgentKind::Agy, &selected), AgentState::Blocked);
        for (padding, expected) in [(7, AgentState::Blocked), (8, AgentState::Idle)] {
            let screen = format!("{dialog}\n{}", "line\n\n".repeat(padding));
            assert_eq!(match_state(AgentKind::Agy, &screen), expected);
        }
    }

    #[test]
    fn muse_native_captures_match_state() {
        for &(name, expected, screen) in MUSE_CAPTURES {
            assert_eq!(match_state(AgentKind::Muse, screen), expected, "{name}");
        }
    }

    #[test]
    fn muse_blocked_options_win_over_working() {
        let screen = concat!(
            "\u{25c6} Calling tools (0s \u{b7} esc to interrupt)\n",
            "\u{203a} 1. Yes, proceed (y)\n",
            "  2. No, and tell Muse Code what to do differently (esc)\n",
        );
        assert_eq!(match_state(AgentKind::Muse, screen), AgentState::Blocked);
    }

    #[test]
    fn kimi_blocked_prompt_wins_over_spinner() {
        let screen = "\
🌗
  ▶ Run this command?
  ▶ 1. Approve
    2. Reject
  ↑/↓ select · 1/2 choose · ↵ confirm
────────────────────────────────────────
";
        assert_eq!(match_state(AgentKind::Kimi, screen), AgentState::Blocked);
    }

    #[test]
    fn blocked_line_wins_before_after_or_on_the_working_line() {
        for screen in [
            "Waiting on plan approval\nCommand still running",
            "Command still running\nWaiting on plan approval",
            "\u{25c6} Waiting [stop]",
        ] {
            assert_eq!(match_state(AgentKind::Grok, screen), AgentState::Blocked);
        }
        assert_eq!(
            match_state(AgentKind::Grok, "Command still running"),
            AgentState::Working
        );
    }

    #[test]
    fn pi_multiline_editor_prompt_wins_over_spinner() {
        let screen = "\u{280b} Working...\nEdit response\n> draft\nenter submit  shift+enter newline  esc cancel  ctrl+g external editor\n";
        assert_eq!(match_state(AgentKind::Pi, screen), AgentState::Blocked);
    }

    #[test]
    fn codex_waiting_menus_are_working() {
        for screen in [CODEX_WAITING_WITH_RETRY, CODEX_WAITING_WITHOUT_RETRY] {
            assert_eq!(match_state(AgentKind::Codex, screen), AgentState::Working);
        }
    }

    #[test]
    fn codex_rate_limit_switch_is_blocked() {
        assert_eq!(
            match_state(AgentKind::Codex, CODEX_RATE_LIMIT_SWITCH),
            AgentState::Blocked
        );
    }

    #[test]
    fn codex_menu_selection_does_not_change_state() {
        for (screen, count, expected) in [
            (CODEX_WAITING_WITH_RETRY, 3, AgentState::Working),
            (CODEX_WAITING_WITHOUT_RETRY, 2, AgentState::Working),
            (CODEX_RATE_LIMIT_SWITCH, 3, AgentState::Blocked),
        ] {
            let unselected = screen.replace('\u{203a}', " ");
            assert_eq!(match_state(AgentKind::Codex, &unselected), expected);
            for selected in 1..=count {
                let screen = unselected.replacen(
                    &format!("  {selected}. "),
                    &format!("\u{203a} {selected}. "),
                    1,
                );
                assert_eq!(match_state(AgentKind::Codex, &screen), expected, "{screen}");
            }
        }
    }

    #[test]
    fn codex_rate_limit_switch_accepts_other_models() {
        let screen = CODEX_RATE_LIMIT_SWITCH.replace("gpt-5.6-luna", "another-model");
        assert_eq!(match_state(AgentKind::Codex, &screen), AgentState::Blocked);
    }

    #[test]
    fn codex_blocked_menus_win_over_working() {
        let switching_while_working = CODEX_RATE_LIMIT_SWITCH.replace(
            "  Approaching rate limits",
            "Working (1s - esc to interrupt)",
        );
        let switching_while_waiting =
            format!("{CODEX_RATE_LIMIT_SWITCH}  1. Dismiss and keep waiting\n  2. Learn more\n");
        let approval_while_waiting =
            format!("{CODEX_WAITING_WITH_RETRY}Press enter to confirm or esc to cancel\n");
        for screen in [
            switching_while_working,
            switching_while_waiting,
            approval_while_waiting,
        ] {
            assert_eq!(match_state(AgentKind::Codex, &screen), AgentState::Blocked);
        }
    }

    #[test]
    fn empty_screen_is_idle() {
        assert_eq!(match_state(AgentKind::Claude, ""), AgentState::Idle);
        assert_eq!(match_state(AgentKind::Codex, ""), AgentState::Idle);
        assert_eq!(match_state(AgentKind::Kimi, ""), AgentState::Idle);
        assert_eq!(match_state(AgentKind::Pi, ""), AgentState::Idle);
        assert_eq!(match_state(AgentKind::OpenCode, ""), AgentState::Idle);
        assert_eq!(match_state(AgentKind::Qwen, ""), AgentState::Idle);
        assert_eq!(match_state(AgentKind::Grok, ""), AgentState::Idle);
    }
}
