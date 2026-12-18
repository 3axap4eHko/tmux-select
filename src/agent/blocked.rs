use super::menu::{has_menu_options, numbered_menu_option};

pub(super) fn claude(line: &str) -> bool {
    line.contains("Esc to cancel") && line.contains('\u{b7}')
}

pub(super) fn codex(lines: &[&str]) -> bool {
    lines.iter().any(|line| {
        line.contains("to submit answer")
            || line.contains("to submit all")
            || (line.contains("to confirm or") && line.contains("to cancel"))
    }) || lines.windows(2).any(|rows| {
        let [summary, hint] = rows else { return false };
        let Some((count, label)) = summary
            .strip_prefix("  ? ")
            .and_then(|row| row.split_once(' '))
        else {
            return false;
        };
        let label = label
            .split_once(" \u{b7} ")
            .map_or(label, |(label, _)| label);
        let Ok(count) = count.parse::<usize>() else {
            return false;
        };
        let expected = if count == 1 { "question" } else { "questions" };
        count > 0
            && label.trim_end() == expected
            && hint
                .trim_end()
                .strip_prefix("    ")
                .and_then(|hint| hint.strip_suffix(" to answer"))
                .is_some_and(|key| !key.trim().is_empty())
    }) || has_menu_options(
        lines,
        "Keep current model",
        "Keep current model (never show again)",
    )
}

pub(super) fn agy(lines: &[&str]) -> bool {
    for (index, line) in lines.iter().enumerate() {
        let hint = line.trim().trim_start_matches('\u{2503}').trim();
        if hint.starts_with("ctrl+k ")
            && hint.ends_with("alt+j manage")
            && (hint.contains(" approve ") || hint.contains(" answer "))
        {
            return true;
        }
        if !hint.starts_with("\u{2191}/\u{2193} Navigate") {
            continue;
        }
        let hints = lines
            .iter()
            .skip(index)
            .take(3)
            .map(|row| row.trim())
            .collect::<Vec<_>>()
            .join(" ");
        if hints.contains("tab Amend")
            || (hints.contains("esc Skip")
                && (hints.contains("enter Submit") || hints.contains("enter Select")))
        {
            return true;
        }
    }
    false
}

pub(super) fn muse(lines: &[&str]) -> bool {
    if lines
        .iter()
        .any(|line| line.trim() == "Use Up/Down or 1/2, then Enter. Esc quits.")
    {
        return true;
    }
    let question = lines
        .iter()
        .position(|line| {
            let head = line.trim_start();
            head.starts_with("Enter to select \u{b7} ")
                || head.starts_with("Enter to toggle \u{b7} ")
        })
        .is_some_and(|start| {
            let hints = lines
                .iter()
                .skip(start)
                .map(|line| line.trim())
                .collect::<Vec<_>>()
                .join(" ");
            hints.contains("Tab for an optional note") && hints.contains("Esc to interrupt")
        });
    if question
        || has_menu_options(
            lines,
            "Allow this stage once (y)",
            "Abort the entire command (esc)",
        )
    {
        return true;
    }
    let mut options = lines.iter().copied().filter_map(numbered_menu_option);
    // Muse truncates this rejection label at 48 columns instead of wrapping it.
    options.any(|option| option == "Yes, proceed (y)")
        && options.any(|option| option.starts_with("No, and tell Muse Code "))
}

pub(super) fn pi(line: &str) -> bool {
    let head = line.trim();
    (head.starts_with("\u{2191}\u{2193} navigate")
        && head.contains(" select")
        && head.ends_with(" cancel"))
        || (head.contains(" submit  ") && head.ends_with(" cancel"))
        || head
            .split_once(" submit  ")
            .and_then(|(_, hints)| hints.split_once(" newline  "))
            .and_then(|(_, hints)| hints.split_once(" cancel  "))
            .is_some_and(|(_, hint)| hint.ends_with(" external editor"))
}

pub(super) fn opencode(line: &str) -> bool {
    let head = line.trim();
    head.contains("Permission required")
        || head.contains("Reject permission")
        || head == "Always allow"
        || (head.contains("enter ") && head.contains("esc dismiss"))
}

pub(super) fn qwen(line: &str) -> bool {
    line.contains("No, suggest changes (esc)")
        || line.contains("No, keep planning (esc)")
        || line.contains("Save and close external editor to continue")
        || line.contains("A potential loop was detected")
        || (line.contains("Enter to confirm") && line.contains("Esc to cancel"))
        || (line.contains("Enter: Select") && line.contains("Esc: Cancel"))
        || (line.contains("Enter: Confirm") && line.contains("Esc: Cancel"))
}

pub(super) fn grok(line: &str) -> bool {
    let head = line.trim_start();
    let waiting_diamond = head.starts_with('\u{25c6}') || head.starts_with('\u{2666}');
    (waiting_diamond && head.contains("[stop]"))
        || head.contains("Waiting on plan approval")
        || head.contains("No plan written: approve or request changes")
        || (head.contains("always-approve") && head.contains("cancel"))
        || (head.contains("next answer") && head.contains("dismiss"))
}

pub(super) fn kimi(line: &str) -> bool {
    let head = line.trim();
    (head.starts_with("↑/↓ select · ") && head.contains(" choose · ↵ confirm"))
        || head == "Type feedback · ↵ submit."
        || (head.starts_with("↑↓ select")
            && (head.contains("↵ choose")
                || head.contains("↵ toggle")
                || head.contains("↵ confirm")))
        || (head.starts_with("type answer") && head.contains("↵ save"))
}

#[cfg(test)]
mod tests {
    use super::super::state::MUSE_CAPTURES;
    use super::super::working::claude_frame;
    use crate::agent::{AgentKind, AgentState, match_state};

    #[test]
    fn claude_selection_prompt_is_blocked() {
        let screen = "Do you want to make this edit to file.rs?\n  1. Yes\n  2. No\nEnter to select · ↑/↓ to navigate · Esc to cancel\n";
        assert_eq!(match_state(AgentKind::Claude, screen), AgentState::Blocked);
    }

    #[test]
    fn claude_bash_approval_dialog_is_blocked() {
        let screen = "\
● Thinking for 13s, listing 2 directories… (ctrl+o to expand)
  ⎿  $ ls /home/zenpie/projects/prmt/.github/workflows/ 2>/dev/null &&
     echo \"===\" && wc -l /home/zenpie/projects/prmt/.github/workflows/*
────────────────────────────────────────
 Bash command

   ls /home/zenpie/projects/prmt/.github/workflows/ 2>/dev/null
   List workflows in prmt and gwt

 Do you want to proceed?
 ❯ 1. Yes
   2. Yes, allow reading from workflows/ from this project
   3. No

 Esc to cancel · Tab to amend · ctrl+e to explain
";
        assert_eq!(match_state(AgentKind::Claude, screen), AgentState::Blocked);
    }

    #[test]
    fn claude_single_action_esc_hint_is_idle() {
        assert_eq!(
            match_state(
                AgentKind::Claude,
                &claude_frame("Edit and press Enter to retry, or Esc to cancel")
            ),
            AgentState::Idle
        );
    }

    #[test]
    fn codex_question_prompt_is_blocked() {
        for footer in [
            "tab to add notes | enter to submit answer | esc to interrupt",
            "enter to submit all · esc to interrupt",
            "ctrl + j to submit answer · esc to interrupt",
        ] {
            let screen = format!("Which option do you prefer?\n  1. A\n  2. B\n{footer}\n");
            assert_eq!(
                match_state(AgentKind::Codex, &screen),
                AgentState::Blocked,
                "{footer}"
            );
        }
    }

    #[test]
    fn codex_queued_question_is_blocked_below_the_activity_line() {
        let status = "\u{2022} Tuning long-path routing (10m 39s \u{2022} esc to interrupt) \u{b7} 5 background terminals running \u{b7} /ps to view \u{b7} /stop to close";
        let question = concat!(
            "\u{2022} Queued follow-up inputs\n",
            "  ? 1 question\n",
            "    shift+\u{2190} to answer\n",
        );
        let composer = "\u{203a} Draft line 1\n  Draft line 2\n  Draft line 3\n  Model \u{b7} ./project\n  ? for shortcuts\n";
        let screen = format!("{status}\n\n{question}\n{composer}");
        assert_eq!(match_state(AgentKind::Codex, &screen), AgentState::Blocked);
        assert_eq!(
            match_state(AgentKind::Codex, &format!("{status}\n\n{question}")),
            AgentState::Blocked
        );
    }

    #[test]
    fn codex_queued_question_requires_a_count_and_an_answer_hint() {
        let screen = "  ? 2 questions \u{b7} 15s\n    alt+\u{2191} to answer\n\n\u{203a} \n";
        assert_eq!(match_state(AgentKind::Codex, screen), AgentState::Blocked);
        for screen in [
            "  ? 1 question\n",
            "  ? 0 questions\n    shift+\u{2190} to answer\n",
            "  ? Which path?\n    shift+\u{2190} to answer\n",
            "  ? 1 question\n    shift+\u{2190} edit last queued message\n",
            "\u{2022} Queued follow-up inputs\n  \u{21b3} Review this\n    shift+\u{2190} edit last queued message\n",
        ] {
            assert_eq!(match_state(AgentKind::Codex, screen), AgentState::Idle);
        }
    }

    #[test]
    fn codex_approval_overlay_is_blocked() {
        let screen = "Would you like to run the following command?\n$ rm -rf build\n  Yes\n  No\nPress enter to confirm or esc to cancel\n";
        assert_eq!(match_state(AgentKind::Codex, screen), AgentState::Blocked);
    }

    #[test]
    fn kimi_approval_prompt_is_blocked() {
        let screen = "\
────────────────────────────────────────
  ▶ Run this command?

  $ cargo test

  ▶ 1. Approve
    2. Approve for this session
    3. Reject

  ↑/↓ select · 1/2/3 choose · ↵ confirm
────────────────────────────────────────
";
        assert_eq!(match_state(AgentKind::Kimi, screen), AgentState::Blocked);
    }

    #[test]
    fn kimi_approval_feedback_is_blocked() {
        let screen = "\
  ▶ 3. Reject

  Type feedback · ↵ submit.
────────────────────────────────────────
";
        assert_eq!(match_state(AgentKind::Kimi, screen), AgentState::Blocked);
    }

    #[test]
    fn kimi_question_prompt_is_blocked() {
        for footer in [
            "  ↑↓ select  1-3 / ↵ choose  ←/→/tab switch  esc cancel",
            "  ↑↓ select  1-3 / ↵ toggle  ←/→/tab switch  esc cancel",
            "  ↑↓ select  1/2 choose  ↵ confirm  ←/→/tab switch  esc cancel",
            "  type answer  ↵ save  tab switch  esc cancel",
        ] {
            let screen = format!(" question\n\n ? Which option?\n\n{footer}\n────────────\n");
            assert_eq!(
                match_state(AgentKind::Kimi, &screen),
                AgentState::Blocked,
                "{footer}"
            );
        }
    }

    #[test]
    fn pi_extension_prompts_are_blocked() {
        for footer in [
            "\u{2191}\u{2193} navigate  enter select  esc cancel",
            "enter submit  esc cancel",
            "enter submit  shift+enter newline  esc cancel  ctrl+g external editor",
            "ctrl+s submit  ctrl+j newline  ctrl+c cancel  ctrl+e external editor",
        ] {
            let screen = format!("Extension prompt\n  option\n{footer}\n");
            assert_eq!(
                match_state(AgentKind::Pi, &screen),
                AgentState::Blocked,
                "{footer}"
            );
        }
    }

    #[test]
    fn opencode_permission_and_question_prompts_are_blocked() {
        for marker in [
            "Permission required",
            "Reject permission",
            "Always allow",
            "enter submit  esc dismiss",
            "enter toggle  esc dismiss",
            "enter confirm  esc dismiss",
        ] {
            let screen = format!("prompt\n{marker}\n");
            assert_eq!(
                match_state(AgentKind::OpenCode, &screen),
                AgentState::Blocked,
                "{marker}"
            );
        }
    }

    #[test]
    fn qwen_confirmation_prompts_are_blocked() {
        for marker in [
            "No, suggest changes (esc)",
            "No, keep planning (esc)",
            "Save and close external editor to continue",
            "A potential loop was detected",
            "Enter to confirm, Esc to cancel",
            "Enter to confirm \u{b7} Esc to cancel",
            "Up/Down: Navigate | Enter: Select | Esc: Cancel",
            "Up/Down: Navigate | Enter: Confirm | Esc: Cancel",
        ] {
            assert_eq!(
                match_state(AgentKind::Qwen, &format!("prompt\n{marker}\n")),
                AgentState::Blocked,
                "{marker}"
            );
        }
    }

    #[test]
    fn grok_user_waits_are_blocked() {
        for line in [
            "\u{25c6} Run command 2s [stop]",
            "Waiting on plan approval",
            "No plan written: approve or request changes",
            "1-4 select  Ctrl+O always-approve  Ctrl+C cancel",
            "Tab next answer  Esc back  X dismiss",
        ] {
            assert_eq!(
                match_state(AgentKind::Grok, &format!("{line}\n")),
                AgentState::Blocked,
                "{line}"
            );
        }
    }

    #[test]
    fn muse_approval_selection_does_not_change_state() {
        for &(name, expected, screen) in MUSE_CAPTURES {
            if expected != AgentState::Blocked
                || !(name.starts_with("approval") || name.starts_with("escalation"))
            {
                continue;
            }
            let unselected = screen.replace('\u{203a}', " ");
            for selected in 1..=3 {
                let selected_screen = unselected.replacen(
                    &format!("  {selected}. "),
                    &format!("\u{203a} {selected}. "),
                    1,
                );
                assert_eq!(
                    match_state(AgentKind::Muse, &selected_screen),
                    expected,
                    "{name}, selection {selected}"
                );
            }
        }
    }

    #[test]
    fn muse_approval_requires_paired_numbered_options_in_order() {
        for screen in [
            "1. Yes, proceed (y)",
            "2. No, and tell Muse Code what to do differently (esc)",
            "1. Allow this stage once (y)",
            "3. Abort the entire command (esc)",
            "Yes, proceed (y)\nNo, and tell Muse Code what to do differently (esc)",
            "1. No, and tell Muse Code what to do differently (esc)\n2. Yes, proceed (y)",
            "1. Abort the entire command (esc)\n2. Allow this stage once (y)",
            "x. Yes, proceed (y)\n2. No, and tell Muse Code what to do differently (esc)",
            "1. Yes, proceed (y) later\n2. No, and tell Muse Code what to do differently (esc)",
        ] {
            assert_eq!(
                match_state(AgentKind::Muse, screen),
                AgentState::Idle,
                "{screen}"
            );
        }
    }

    #[test]
    fn muse_incomplete_hints_and_completed_diamonds_are_idle() {
        for screen in [
            "\u{25c6} Local probe complete.",
            "\u{25c7} Thinking",
            "Thinking (0s \u{b7} esc to interrupt)",
            "\u{25c6} esc to interrupt)",
            "Enter to select \u{b7} Esc to interrupt",
            "Tab for an optional note \u{b7} Esc to interrupt",
            "Enter to select \u{b7} Tab for an optional note",
            "Select model\nPress enter to confirm or esc to go back",
            "",
        ] {
            assert_eq!(
                match_state(AgentKind::Muse, screen),
                AgentState::Idle,
                "{screen}"
            );
        }
    }
}
