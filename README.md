# tmux-select

An agent-aware tmux window picker. It replaces the usual
`list-windows | fzf | select-window` binding with a picker that annotates each
window with the detected state of any AI coding agents (Claude Code, Codex, Kimi
Code, Pi, OpenCode, Qwen Code, Grok Build, Muse Code, and Antigravity CLI) running in its panes,
so you can see at a glance which window needs your attention and jump straight
to the pane that is blocked.

https://github.com/user-attachments/assets/74f50ead-c774-462d-a619-862d38bb2888

It lists the windows of the **current tmux session**, initially in window-index order.
If a window has links at multiple indexes, each index appears as a separate
selectable entry. Renaming the shared window updates every linked entry.
Pick one and it switches to it; if a pane there is blocked, it focuses the
first blocked pane so you land exactly where input is needed.

## Requirements

- [tmux](https://github.com/tmux/tmux) (developed against 3.5a) - the only
  runtime dependency; the fuzzy finder is built in (no fzf required)
- Rust (edition 2024) to build from source

Linux and macOS are fully supported. On other platforms the build works,
but agent classification falls back to the pane's foreground command name
(the process-tree walk needs `/proc` or libproc).

## Install

From crates.io:

```sh
cargo install --locked tmux-select
```

Or from a local checkout:

```sh
cargo install --locked --path .
# or: cargo build --locked --release  (binary at target/release/tmux-select)
```

Then bind it in `~/.tmux.conf`:

```tmux
bind / display-popup -E "tmux-select"
```

Press your prefix then `/` to open the picker. The `-E` flag closes the popup
automatically when the picker exits.

`tmux-select` must run inside a tmux session (it reads `$TMUX`); launching it
from a plain shell exits with an error. The `display-popup` binding always
satisfies this.

## Usage

Run `tmux-select --help` for every command, option, picker key and required
environment variable, and `tmux-select --version` for the installed version.

The picker opens with every window of the current session listed and the active
window preselected. Type to fuzzy-filter, move with the arrow keys, press Enter
to switch.

### Status line

Add the status command to your tmux configuration:

```tmux
set -g status-right "#(tmux-select status -t '#{session_id}')"
set -g status-right-length 80
set -g status-interval 5
```

This replaces the right-hand status text. To keep existing content, insert
`#(tmux-select status -t '#{session_id}')` into your existing `status-right` value instead.
The executable must be available on the tmux server's PATH.

`tmux-select status` prints one line of agent-pane counts for the current session,
ordered as `working: 2 | blocked: 1 | idle: 3`. The output includes tmux styles
matching the picker: working is green, blocked is red, and idle is yellow.
Separators and following text retain the surrounding foreground and background.
Each agent pane contributes one count, even when its window has multiple links.
Different agents in the same window retain their individual states and counts.
Zero counts are omitted; no detected agents produces an empty line. Each invocation
captures fresh states and exits without opening the picker or changing focus.
tmux refreshes the command output at its status interval. Idle means no recognized working or blocked indicator,
not necessarily a completed task. Failures produce stderr diagnostics and a
nonzero exit code.

Status-line jobs have no session ID in their environment. The `-t` argument
supplies the session whose status line is being drawn and must be a tmux session
ID such as `$0`. Inside a pane, `tmux-select status` can omit `-t` and use the
inherited session. The tmux server socket still comes from `$TMUX`.

Both modes share one collection pass: one tmux control connection, one pane
enumeration, one process scan, and captures only for detected agent panes.
Captures reuse that connection without spawning a tmux process per pane.
Status output aggregates counts without the picker's window grouping or sorting.
Capture failures abort collection in both modes instead of reporting an idle agent.

#### Catppuccin badge

For an existing Catppuccin setup, add this after the theme loads and replace your
final `status-left` assignment. Adjust the `source` path to your plugin location.

```tmux
set-environment -gh MODULE_NAME agents

set -g @catppuccin_agents_icon "AI "
set -gF @catppuccin_agents_color "#{E:@thm_mauve}"
set -g @catppuccin_agents_text " #(tmux-select status -t '#{session_id}')"

source ~/.config/tmux/plugins/tmux/utils/status_module.conf

set -g status-left "#{E:@catppuccin_status_session}#{E:@catppuccin_status_agents}"
set -g status-left-length 100
set -g status-interval 5
```

Use `set-environment -gh` here: `%hidden MODULE_NAME="agents"` assigns the value
during parsing, so theme loading can overwrite it before the module builder runs.
The badge supplies its own colors; raw text appended after the session module
can inherit identical foreground and background colors and become invisible.
The `AI` label remains visible when there are no detected agents.

Reload your tmux configuration after saving. The module format follows
[Catppuccin's custom status module API](https://github.com/catppuccin/tmux/blob/9d21d7ccd50df82bd732be2850ce2798e78b6391/docs/tutorials/02-custom-status.md).

### Window names and renaming

Windows with `automatic-rename` off show their window name instead of the active
pane's directory. Renaming a window in tmux turns this option off for that window,
so its assigned name appears and is searchable the next time the picker opens.
Windows with automatic renaming on continue to show their directory. Disabling
automatic renaming globally makes all windows inheriting that setting show names.
The label is read in the existing batched pane query, with no saved picker state.

Press `Ctrl-R` to rename the highlighted window. Its current window name is
prefilled. Left/Right moves by character; Ctrl+Left/Right or Alt+Left/Right moves
by word, with whitespace separating words. Type to insert at the cursor, use
Backspace to delete before it, or `Ctrl-U` to clear the name. Enter saves and
returns to the picker with the updated name and existing agent annotations.
Esc, `Ctrl-C`, or `Ctrl-G` cancels the edit. Errors stay in the rename prompt.
The filter is preserved, so a renamed window disappears if it no longer matches.
Saving uses one tmux subprocess and does not switch windows.
Both rename methods change the tmux window name, not a pane title. Names are
passed literally to tmux, including `#`, semicolons, and backslashes.

### Rename from an agent

```sh
tmux-select rename "ISSUE-123 fix login"
```

This renames the window containing the calling pane, using inherited `TMUX` and
`TMUX_PANE`. It works even when another window is active and does not switch focus
or open the picker. The name appears the next time the picker opens. tmux stores
the name and disables automatic renaming for that window; tmux-select saves no
state and uses a single tmux command.

An agent instruction can say: `Before starting a task, run tmux-select rename
"<task ID> <short description>".` The agent's command runner must preserve both
environment variables. Pass the name as one quoted argument. A missing or invalid
context, an empty or whitespace-only name, or a failed tmux command produces an
error and a nonzero exit status.

### Register and resume an agent conversation

Register the calling pane's current Claude or Codex conversation:

```sh
tmux-select register codex <session-id>
tmux-select register claude <session-id>
```

With only the agent argument, registration reads the hook event JSON from stdin
and extracts its top-level string field named `session_id`. The agent's
`SessionStart` command hook runs `tmux-select register claude` or
`tmux-select register codex`; install it as a plugin or configure it manually.

Automatic Codex registration requires a hook from the foreground Codex process
in the named pane. The shared daemon can give hooks its original terminal's
environment while it remains a descendant of that terminal's Codex process.
tmux-select rejects a hook whose process chain passes through a background
Codex process before writing either registration option.
The explicit `tmux-select register codex <session-id>` command remains
available for recording a known session ID for `tmux-select resume`.

This repository is a plugin marketplace for both agents. Each plugin contains only
that hook, so install the `tmux-select` binary separately and keep it on the
`PATH` the agent passes to hooks:

```sh
claude plugin marketplace add 3axap4eHko/tmux-select
claude plugin install tmux-select@tmux-select

codex plugin marketplace add 3axap4eHko/tmux-select@v<version>
codex plugin add tmux-select@tmux-select
```

Pinning the Codex marketplace to a release tag keeps the hook unchanged until you
choose a newer tag. If Codex lists the hook as needing review, trust it with
`/hooks`. Remove the plugins with `claude plugin uninstall tmux-select@tmux-select`
and `codex plugin remove tmux-select@tmux-select`.

To configure the hook manually instead, the Codex entry in `~/.codex/hooks.json` is:

```json
{
  "hooks": {
    "SessionStart": [
      { "hooks": [{ "type": "command", "command": "tmux-select register codex" }] }
    ]
  }
}
```

The same hook shape in `~/.claude/settings.json` uses
`tmux-select register claude`. Merge these entries into existing hook settings.
Register again whenever the current conversation changes. The explicit session-ID
form uses its argument; it does not consume hook input. Registration requires a
complete conversation UUID. Registration requires inherited `TMUX` and
`TMUX_PANE`, including in the hook form, which fails outside tmux. It stores
`<agent>:<session-id>` in that pane's `@tmux-select-session` pane option.
The hook also registers the live process and transcript for peer commands.
Registration does not switch focus, rename the window or change the
pane title, and programs changing the title through terminal escape sequences do
not affect the registration. Inspect it with
`tmux show-options -p @tmux-select-session`.

Run `tmux-select resume` in the registered pane to replace tmux-select with
`codex resume <session-id>` or `claude --resume <session-id>`, inheriting the
terminal, working directory and environment. The agent performs the
saved-conversation lookup, and its diagnostics and exit status are returned
unchanged. There is no fallback to the latest conversation or a conversation
picker. Only a value set on the pane itself counts; window, session or global
values of the option are ignored. Missing pane context, missing or invalid
registration, unsupported agents, a failed agent launch and invalid hook JSON
return errors.

The registration lasts as long as the pane, including `respawn-pane`, and ends
when the pane or the tmux server exits. Hook settings and installed agent
configurations are not changed by tmux-select.

### Inspect and message a peer agent

Ask an agent to check the neighboring pane, investigate work in a directory,
or relay a message. The Codex and Claude plugins include guidance for resolving
ambiguous requests and asking for approval of drafted messages. Load the Pi
extension from this checkout with `pi -e ./plugins/pi/register.ts` to register
Pi sessions and make the same workflow available to Pi.

```sh
tmux-select peer list
tmux-select peer list --directory .
tmux-select peer inspect %7
printf '%s' 'Please share the failing case.' |
  tmux-select peer send %7 --expect 'pi:019aabbc-1234-7000-8000-123456789abc'
```

`peer list` returns JSON for the window containing the calling pane.
`peer list --directory <path>` includes every window in every session on the
same tmux server and matches the exact directory after resolving symlinks.
A linked window contributes each of its panes once. The `self` field identifies
the calling pane.

`peer inspect` returns the selected agent, its exact session ID and its
transcript location. For Pi, `leaf_id` identifies the active branch position
recorded at session start, tree navigation, compaction, and the end of each run.
Start or resume agents with their hooks enabled to register them for inspection.
An agent with no saved transcript can appear in the list.
For a new session that has yet to save messages, inspect returns the registered
identity with a null transcript location.

`peer send` reads up to 64 KiB of approved UTF-8 conversation text from stdin.
It accepts tabs and newlines and rejects agent command prefixes and other
terminal control characters. It submits only to a recognized empty prompt
in the expected live session. A busy agent, approval prompt,
existing draft, or changed session produces an error so the caller can let
the user decide when to retry. A successful command confirms that tmux accepted
the paste and Enter. Use `peer inspect` to check the conversation afterward.

### Keys

| Key | Action |
| --- | --- |
| `Enter` | switch to the selected window |
| `Up` / `Ctrl-P` | move selection up |
| `Down` / `Ctrl-N` | move selection down |
| `Ctrl-R` | rename the highlighted window |
| any character | append to the filter query |
| `Backspace` | delete the last query character |
| `Ctrl-U` | clear the query |
| `Esc` / `Ctrl-C` / `Ctrl-G` | cancel without switching |

### Agent states

Each agent pane in a window is annotated as `[<agent>: <state>]`. States are
inferred from terminal output captured when the picker opens; reopen it to
refresh them. Renaming updates the window label but keeps the captured states.

- `blocked` - the agent is paused on a prompt or approval and needs input.
  Selecting the window jumps to that pane.
- `working` - an active-turn or supported waiting indicator is detected.
- `idle` - no recognized working or blocked indicator is detected.

Input requests take precedence over working indicators. A Codex background
terminal footer alone does not count as working: a completed turn remains idle
even if a background terminal is still running.

The picker and status line count foreground Antigravity CLI (`agy`) panes
with or without an interactive prompt. When the screen shows no recognized
activity or request for input, the pane counts as idle.

### Filtering by state

The fuzzy filter matches the whole line: window index, name or directory, and
agent annotations. Type `blocked` to find windows needing input; names and paths
can also match, so this is not an exclusive state filter.

An empty filter keeps window-index order. With a query, matches are ranked by
fuzzy score, then earliest match position, with window-index order breaking ties.

## Tests

Run `cargo test --locked`. To also run the live tmux tests, install tmux and use
`cargo test --locked -- --include-ignored`. These tests create isolated servers
under `/tmp/agents` and remove them afterward.
They cover caller-window targeting, Ctrl-R editing and errors, and literal names,
including repeated edits of names containing backslashes. The status test covers
empty output, counts for all three states, explicit targets, session isolation,
focus preservation, and status-line rendering and refresh through actual `#()` jobs.
Registration checks use compiled stand-in agents to verify the pane option,
unchanged pane titles, title changes after registration, ignored global values,
hook input, exact resume arguments, inherited context, agent exit status and
failure handling.

## License

Licensed under the Apache License, Version 2.0. Copyright 2026 Ivan Zakharchanka.
See [LICENSE](LICENSE).
