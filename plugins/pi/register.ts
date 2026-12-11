import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import type {
  ExtensionAPI,
  ExtensionContext,
} from "@earendil-works/pi-coding-agent";

export default function registerTmuxPeer(pi: ExtensionAPI): void {
  if (!process.env.TMUX || !process.env.TMUX_PANE) return;

  const skill = fileURLToPath(
    new URL(
      "../codex/skills/tmux-select-peer/SKILL.md",
      import.meta.url,
    ),
  );
  pi.on("resources_discover", () => ({ skillPaths: [skill] }));

  function register(ctx: ExtensionContext): void {
    const session = ctx.sessionManager;
    const input = JSON.stringify({
      session_id: session.getSessionId(),
      transcript_path: session.getSessionFile() ?? null,
      leaf_id: session.getLeafId(),
    });
    const result = spawnSync("tmux-select", ["register", "pi"], {
      input,
      encoding: "utf8",
      timeout: 3000,
    });
    if (result.status !== 0 && ctx.hasUI) {
      const detail = result.error?.message || result.stderr?.trim() ||
        "registration failed";
      ctx.ui.notify("tmux-select: " + detail, "warning");
    }
  }

  pi.on("session_start", (_event, ctx) => register(ctx));
  pi.on("session_tree", (_event, ctx) => register(ctx));
  pi.on("session_compact", (_event, ctx) => register(ctx));
  pi.on("agent_end", (_event, ctx) => register(ctx));
}
