# Agent Workshop

[![CI](https://github.com/pgorazda/agent-workshop/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/pgorazda/agent-workshop/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/pgorazda/agent-workshop?include_prereleases&sort=semver)](https://github.com/pgorazda/agent-workshop/releases/latest)
[![Web demo](https://github.com/pgorazda/agent-workshop/actions/workflows/pages.yml/badge.svg)](https://pgorazda.github.io/agent-workshop/)
[![Code: MIT](https://img.shields.io/badge/code-MIT-blue)](LICENSE)
[![Godot 4.7](https://img.shields.io/badge/Godot-4.7-478cbf?logo=godotengine&logoColor=white)](godot/README.md)

[Polski](README.pl.md)

Watch AI coding agents work as penguins in a pixel-art workshop.

**▶ [Try it in your browser](https://pgorazda.github.io/agent-workshop/)**: the made-up demo scenes, with no download and no agent.

![The Godot client: an agent thinks, uses the forge with a helper, waits for approval and completes its turn](docs/images/agent-workshop.gif)

Agent activity (tool calls, subagents, permission prompts, errors) becomes a small event stream. A local program, the **bridge**, passes it to the **app**, where a penguin walks between workshop stations and uses a different tool for each kind of work. Claude Code, OpenCode, Pi and Hermes Agent are supported.

This project is mostly for fun. It is a way to watch agents work, and it is not a monitoring tool.

Agent Workshop is an independent project. It is not made, endorsed or sponsored by the makers of Claude Code, OpenCode, Pi or Hermes Agent. Those names belong to their owners and are used only to say which agents it works with.

## Pick your path

| I want to... | Go to |
|---|---|
| See the app with no setup | [Try the app](#try-the-app) |
| Watch my own agent work | [Watch a real agent](#watch-a-real-agent) |
| Build from source or change the code | [Build and develop](#build-and-develop) |

## Try the app

No download needed to look around: [play the demo scenes in your browser](https://pgorazda.github.io/agent-workshop/).

1. Download the app for your system from the [latest release](https://github.com/pgorazda/agent-workshop/releases/latest) (`agent-workshop-<version>-<system>`) and unpack it.
2. Start it. The apps are not signed: on macOS right-click the app and choose Open, on Windows choose "More info" and then "Run anyway" in SmartScreen.
3. Press **D** and pick a scene. Each scene is a made-up session that plays with no bridge and no agent.

## Watch a real agent

You need the app (above), the bridge, and a small forwarder for your agent.

**1. Start the bridge.** Download `agent-workshop-bridge-<version>-<system>` from the same release, unpack it and run:

```bash
./agent-workshop-bridge serve        # listens on http://127.0.0.1:8787
```

On macOS, run `xattr -d com.apple.quarantine agent-workshop-bridge` once after you unpack it. The bridge needs no Node and no other runtime. It listens on `127.0.0.1` only and stores nothing.

**2. Start the app.** It connects to the bridge by itself. To let the app start the bridge for you, run it with `--start-bridge` (the bridge program must be next to the app or on your `PATH`).

**3. Connect your agent.** Pick one in [docs/adapters.md](docs/adapters.md): Claude Code (hooks), OpenCode (plugin), Pi (extension, or a JSON pipe) or Hermes Agent (hook script). Each takes one file copy or one config merge.

To try it in this repository, skip step 3 and start Claude Code, OpenCode, or Pi from the repository root. The Claude Code hooks (`.claude/settings.json`), OpenCode plugin (`.opencode/plugins/arena.js`), and Pi extension (`.pi/extensions/arena.ts`) are already installed for this folder. Trust the project if your agent asks.

The agent can run on another machine, for example over SSH. All the setups (one machine, a shared bridge, a remote agent, a team wall display, a container) are in [docs/deployments.md](docs/deployments.md).

No agent at hand? Replay a recorded session, with the app already running:

```bash
./agent-workshop-bridge replay schema/examples/claude-code-transcript.jsonl --speed 4
```

**What leaves your machine?** Nothing. The bridge listens on `127.0.0.1` only. Clients receive no message text, tool output or file contents. Targets (a command or a file name) can still be in the stream: start the bridge with `--redact-targets` to drop them. Details are in [docs/adapters.md](docs/adapters.md).

## Build and develop

Install [mise](https://mise.jdx.dev), then:

```bash
mise install          # Node and Rust at the pinned versions
mise run bridge       # run the bridge from the source
mise run replay       # send the example session to it
mise run app          # run the app (downloads the pinned Godot editor the first time)
mise run demo         # the app on a made-up scene, no bridge
mise run check        # all checks of the CI on your machine
```

`mise tasks` lists the rest. Without mise, the plain commands, the tests, recording and releases are in [CONTRIBUTING.md](CONTRIBUTING.md).

## How it works

```
agent (hooks, plugin, extension)  -->  bridge  -->  app
                  HTTP in: POST /event, POST /hook/<framework>      WebSocket out: /ws
```

An adapter turns each agent's native events into one framework-neutral event format ([docs/event-schema.md](docs/event-schema.md)). The app picks a workshop station from the event's category, never from a tool name. When one room is full, more rooms (arenas) open and a camera moves between them ([docs/arenas.md](docs/arenas.md)). Why it is built this way is in [docs/design.md](docs/design.md).

One bridge can serve several agents and several apps at once: every app receives every event. The bridge has no login, so share it only on a trusted network. Other setups are in [docs/deployments.md](docs/deployments.md).

![One shared bridge: agents on several machines post to it, and every Workshop app receives all events](docs/diagrams/shared-bridge.svg)

![Several arenas in the Godot client: the camera slides to a new arena, an approval brings it back, and the overview behind Tab](docs/images/arena-2d-arenas.png)

## Status

| Part | State |
|---|---|
| Event schema v1, the bridge (Rust, one binary per system), and the adapters for Claude Code, OpenCode, Pi and Hermes | Done and tested |
| OpenCode plugin | Live tool events verified with OpenCode 2.4.5. The 1.19.6 adapter path is tested with fixtures |
| Pi extension | Tested with fixtures and manually verified in Pi |
| Hermes hook script | Verified live with Hermes Agent 0.23.6 (hook installed in the user's home directory): tool calls, approvals, subagents and turns. The 0.19.0 adapter path is tested with fixtures |
| The app (Godot): live sessions, arenas, sound, seven demo scenes | Done for desktop. Run on real hardware on Windows x86_64, macOS on Apple silicon, and Linux x86_64 and arm64; not yet on Windows on ARM or Intel Macs. Not done: signing, tablets and phones |

Known limits of the adapters are in [docs/adapters.md](docs/adapters.md#known-limits).

## The look and the sound

The room is drawn in a look of folk, at 480×270 pixels, inspired by the Kraków cap (the Kraków rogatywka) and by Polish folk art: the painted flowers of Zalipie, folk painting from Lipnica Murowana, Bolesławiec pottery and kilim rugs. The app plays four original tunes in the manner of Polish folk dances (krakowiak, kujawiak, oberek and góralski) and five event sounds. All sound starts off. Press **M** to turn it on.

## Contributing and security

See [CONTRIBUTING.md](CONTRIBUTING.md) to work on the code, [SECURITY.md](SECURITY.md) to report a security problem privately, and the [code of conduct](CODE_OF_CONDUCT.md).

## Layout

```
schema/      the event schema and example sessions (made up)
bridge/      the bridge in Rust: schema check, adapters, server, CLI, tests
adapters/    the forwarders that run inside or beside each agent, and their tests
godot/       the app: project, scenes, tools and tests (godot/art/ holds the art)
docs/        user and contributor documents
.claude/     the Claude Code hooks for this folder (the same as adapters/claude-code/settings.example.json)
```

## License

- **Code:** MIT. See [LICENSE](LICENSE).
- **Art:** all rights reserved. This covers the drawing and sound code in `godot/art/`, the images and sounds in it, the images in `docs/images/`, and images, video or sound made with them. See [LICENSE-ASSETS](LICENSE-ASSETS).

The fonts Tiny5 and Silkscreen are under the SIL Open Font License 1.1. The releases carry `THIRD-PARTY-NOTICES.txt` with the licenses of the Godot engine and of the Rust crates that the programs contain.
