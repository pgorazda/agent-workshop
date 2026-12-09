# Connect an agent

Start the bridge first (`agent-workshop-bridge serve`, see the [README](../README.md#watch-a-real-agent)). Then connect the agent you use. The forwarders post to `http://127.0.0.1:8787`. Set `ARENA_BRIDGE_HTTP` to change that. They time out quickly and never block the agent.

## What leaves each agent

- **OpenCode plugin and Pi extension** send only a few fields (tool names, targets, outcomes), never message text, tool output or file contents.
- **Claude Code hooks and the Hermes script** post the agent's whole hook payload, including tool output, to the bridge on `127.0.0.1`. The bridge keeps only a few fields and broadcasts just those. Nothing is stored.

Whichever you pick, the stream that clients receive contains no message text, tool output or file contents. It can still contain targets (a command line, a file name) and error text. Start the bridge with `--redact-targets` (or `ARENA_REDACT_TARGETS=1`) to drop them before they leave the bridge.

## Claude Code

Live, in this repository: there is nothing to install. [`.claude/settings.json`](../.claude/settings.json) has the hooks. Start the bridge and the app, then start Claude Code in the repository folder and trust the folder when it asks.

Live, in your own projects: merge the hooks from [`adapters/claude-code/settings.example.json`](../adapters/claude-code/settings.example.json) into your `~/.claude/settings.json` (all projects), or into a project's `.claude/settings.json`. The example and this repository's `.claude/settings.json` hold the same hooks.

Each hook posts its payload to the bridge with `curl`, with a 1 second timeout and `|| true`, so a bridge that is down never blocks the agent.

What the hooks show:

- **Subagents.** A hook that fires inside a subagent carries the subagent's `agent_id`. The bridge sends those calls as the subagent's own, so its helper penguin does the real work and the main penguin keeps doing the main agent's work. `SubagentStart` and `SubagentStop` bring the helper in and take it out. The helper first shows the calls that came before `SubagentStop`, so a short last call is not lost. Several subagents can run at once, and a background subagent can go on after the turn ends.
- **Permission prompts.** `PermissionRequest` sends the penguin to the sign post when the prompt opens. Claude Code also sends a `Notification` about the prompt a few seconds later. The bridge ignores that notification in a session that sends `PermissionRequest`, and uses it in a session that does not.
- **Hooks added later.** If you merged the hooks before `SubagentStart` and `PermissionRequest` were in the example, merge them again. Without `SubagentStart`, a helper comes in at the subagent's first call. Without `PermissionRequest`, the penguin goes to the sign post only when the notification comes.

Replay a recorded session (timing kept, `--speed 0` for no delays). Your own sessions are in `~/.claude/projects/<project>/<session>.jsonl`:

```bash
agent-workshop-bridge replay session.jsonl --speed 4
```

## OpenCode

**Tested versions:** OpenCode **2.4.5** loaded the plugin in a live session, and the bridge received the start and end of a `read` call. OpenCode **1.19.6** is covered by fixture tests only.

In this repository, OpenCode loads [`.opencode/plugins/arena.js`](../.opencode/plugins/arena.js) automatically.

Copy [`adapters/opencode/arena.js`](../adapters/opencode/arena.js) to `.opencode/plugins/arena.js` in your project, or to `~/.config/opencode/plugins/` for all projects. No SDK package or config entry is required.

In OpenCode 2, the plugin subscribes to public events for its location. It reports sessions, tool calls, permission prompts, shell commands and turn outcomes. In OpenCode 1.19.6, the same file uses the `event` hook for both the message runtime and the `session.next.*` runtime. Older versions that send `permission.updated` are not supported.

## Pi

In this repository, Pi loads [`.pi/extensions/arena.ts`](../.pi/extensions/arena.ts) automatically once you trust the project. No separate install is needed.

- Live, any mode: Pi loads [`adapters/pi/arena.ts`](../adapters/pi/arena.ts) automatically when you copy or symlink it to one of these locations:
  - **All projects:** `~/.pi/agent/extensions/arena.ts`.
  - **One project:** `.pi/extensions/arena.ts` under that project's root. Pi loads it only after you trust the project.
- Choose one location to avoid loading the extension twice. Restart Pi or run `/reload` after installing it. To try it once without installing it, run `pi -e ./adapters/pi/arena.ts` from the Agent Workshop repository root.
- No install, JSON mode: pipe Pi's event stream through the bridge. `--tee` keeps Pi's own output visible.

  ```bash
  pi --mode json "your prompt" | agent-workshop-bridge ingest pi --tee
  ```

## Hermes Agent

**Tested versions:** Hermes Agent **0.23.6** was verified in a live session with the hook installed in the user's home directory: tool calls and failures, approval prompts, subagents, turn start and end, and stopped turns all reached the app. Version **0.19.0** is covered by fixture tests only.

1. For all projects using the default Hermes profile, run these commands from the Agent Workshop repository root (requires `sh` and `curl`):

   ```sh
   mkdir -p "$HOME/.hermes/hooks"
   install -m 755 adapters/hermes/arena-hook.sh "$HOME/.hermes/hooks/arena-hook.sh"
   ```

2. Run `hermes config path` to confirm the default profile uses `~/.hermes/config.yaml`. Merge the entries from [`adapters/hermes/config.example.yaml`](../adapters/hermes/config.example.yaml) into that file. If it already has a `hooks:` block, append the commands under the matching event names; keep existing hooks.
3. Start a new interactive Hermes session from any project and approve the `~/.hermes/hooks/arena-hook.sh` commands when prompted. Run `hermes hooks list` to check that all nine entries are `allowed`.
4. To check delivery, start the bridge and the app, then ask Hermes to read a file. The penguin should visit the read station. The script exits successfully even if the bridge is offline, so its exit status alone does not confirm delivery.

Hermes runs hooks synchronously and without a shell, so the forwarder is a script that exits 0 within a second whatever happens. It covers tool calls and failures, approval prompts (the sign post), subagents (helper penguins), and turn start and end.

## Agent on another machine

Pictures of the usual setups (one machine, a shared bridge, a team wall display, a container) are in [deployments.md](deployments.md).

The bridge listens on `127.0.0.1` by default, so the agent, the bridge and the app must run on one machine unless you connect them. Two safe ways:

- **The agent is remote** (an SSH session, a dev container, a remote box) and you watch locally. Keep the bridge on your machine and forward its port with a reverse tunnel:

  ```bash
  ssh -R 8787:127.0.0.1:8787 user@remote
  ```

  The agent's hooks post to `127.0.0.1:8787` on the remote side, and the events reach your local bridge. If you use another port, set `ARENA_BRIDGE_HTTP` in the agent's environment.
- **The app is on another machine than the bridge.** Forward the bridge's port with `ssh -L 8787:127.0.0.1:8787 user@bridge-host`, then start the app as usual. Or start the app with `--bridge=ws://<host>:8787/ws`. With a non-local address the app never starts a bridge itself.

The bridge refuses any request that has an `Origin` header for a name that is not local, so a web page cannot use it. It checks the `Host` header only while it listens on a loopback address. Both tunnels above keep it that way.

Avoid `--host 0.0.0.0`. The bridge has no authentication: anyone who can reach the port can read the event stream, which can contain commands and file names, and can post fake events. If you must open it, do it on a trusted network only, and use `--redact-targets`.

## Known limits

- Claude Code: the subagent fields (`agent_id` in tool hooks, `SubagentStart`, `SubagentStop`) were verified live with Claude Code 2.1.337. A version that does not send `agent_id` shows a subagent's calls on the main penguin, with no helper.
- Claude Code: `PreToolUse` fires when Claude has written the whole input of a call. A call that writes a large file therefore reaches the app only after Claude has written the content, while Claude's own window shows it from the start.
- Claude Code: `PermissionRequest` is tested with fixtures only. It is not verified in the desktop app or the IDE extensions, where permission prompts work differently. Where it does not fire, the sign post waits for the notification.
- The Pi extension is tested with fixtures and has been manually verified in a live session with Pi 1.8.0 (`@earendil-works/pi-coding-agent`). The Pi JSON pipe (`@mariozechner/pi-coding-agent` 0.73.1) is tested with made-up events only.
- Hermes: the hook payload carries whole tool outputs, so the bridge accepts up to 10 MB per post and forwards only a few fields. Approval prompts carry no session id and are attributed to the session seen last, which can be wrong when several Hermes sessions run at once. Hermes sends a subagent's tool calls with the child session id (verified live with 0.23.6). `pre_llm_call` is not used because it carries the whole conversation; "thinking" comes from the first API call of each turn.
- OpenCode: `permission.asked` and `permission.v2.asked` are the permission signals. Only the kind of permission (for example `bash` or `edit`) is sent, not its patterns. `question.asked` is not used: the `question` tool already sends the penguin to the sign post.
- OpenCode 1.19.6's `session.next.*` runtime has no idle event. A turn ends with a step that called no local tool, or with a step that failed. A shell command typed by the user (`!`) in that runtime ends without a "turn complete".
- Pi has no built-in permission prompts, so Pi never shows the sign post.
- Pi has no built-in subagents. A tool that maps to the `delegate` category (for example one named `subagent`) produces helper penguins.
- Tool failure from hooks is a heuristic (`is_error`, `interrupted` or an `error` field). Transcript replay uses `is_error` and is exact.

## Bridge options

| Option | Meaning |
|---|---|
| `--port` | Default 8787. `0` takes a free port |
| `--host` | Default `127.0.0.1` |
| `--redact-targets` | Drop targets and error text before they leave the bridge |

The variables `ARENA_PORT`, `ARENA_HOST` and `ARENA_REDACT_TARGETS` do the same. To see what the bridge sends, connect any WebSocket client to `ws://127.0.0.1:8787/ws`.
