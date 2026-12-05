# Releasing

A release is made by a tag. The workflow `.github/workflows/release.yml` builds the apps and the bridge and makes a **draft** release. You publish the draft by hand.

## The apps

| File | System |
|---|---|
| `agent-workshop-<version>-windows-x86_64.zip` | Windows, Intel or AMD |
| `agent-workshop-<version>-windows-arm64.zip` | Windows on ARM |
| `agent-workshop-<version>-linux-x86_64.tar.gz` | Linux, Intel or AMD |
| `agent-workshop-<version>-linux-arm64.tar.gz` | Linux on ARM |
| `agent-workshop-<version>-macos-universal.zip` | macOS, Intel and Apple silicon (one app for both) |
| `agent-workshop-bridge-<version>-windows-x86_64.zip` | The bridge, Windows, Intel or AMD |
| `agent-workshop-bridge-<version>-windows-arm64.zip` | The bridge, Windows on ARM |
| `agent-workshop-bridge-<version>-linux-x86_64.tar.gz` | The bridge, Linux, Intel or AMD (a static binary) |
| `agent-workshop-bridge-<version>-linux-arm64.tar.gz` | The bridge, Linux on ARM (a static binary) |
| `agent-workshop-bridge-<version>-macos-universal.zip` | The bridge, macOS, Intel and Apple silicon (one file for both) |
| `SHA256SUMS` | The SHA-256 hash of each file |

The files and the programs in them are named in lowercase with hyphens: the app is `agent-workshop` (`agent-workshop.exe` on Windows) and the bridge is `agent-workshop-bridge`. The Linux app has no `.x86_64` or `.arm64` suffix, because the archive name already says the architecture. The macOS app is `Agent Workshop.app`, as Mac apps are named.

Each app archive holds one folder with the app, `LICENSE` and `LICENSE-ASSETS`. Each bridge archive holds one folder with the program `agent-workshop-bridge` (`.exe` on Windows) and `LICENSE` (the bridge is code, so it has no `LICENSE-ASSETS`). The bridge is a separate program that needs no Node or other runtime; people download it only when they want live events. The apps and the bridge are **not signed or notarized**. The release notes tell the user what to expect (Windows SmartScreen, macOS Gatekeeper). The macOS bridge has a local (ad-hoc) signature, which Apple silicon needs to run a program at all; it is not a developer signature, so Gatekeeper still asks. The files also have a build attestation: `gh attestation verify <file> --repo <owner>/<repo>`.

## Make a release

1. Pick the version, for example `0.2.0`. Change it in every file at once:

   ```bash
   node godot/tools/version.mjs bump 0.2.0
   ```

   The version is in `bridge/Cargo.toml`, `bridge/Cargo.lock` (the entry of the bridge), `godot/project.godot` and `godot/export_presets.cfg`. CI fails when the places disagree (`node godot/tools/version.mjs check`).
2. Open a pull request with the change and merge it into `main`.
3. Tag the merge commit and push the tag:

   ```bash
   git tag v0.2.0
   git push origin v0.2.0
   ```

   Use a suffix for a pre-release: `v0.2.0-alpha.1`. The files still hold `0.2.0`. A tag with a suffix makes a GitHub pre-release.
4. The workflow checks that the tag is on `main` and matches the files, runs the tests, builds the bridge on a runner of each system (and starts each binary once to check `/health` and one event), exports the five apps, starts the Linux app once with no window, makes the archives and makes the draft release.
5. Open the draft under Releases, download and try at least one app and one bridge, edit the notes, and publish.
6. Publishing the release (not a pre-release) starts the workflow "Pages". It exports the web page of the demo scenes at the tag and
   publishes it on GitHub Pages, so the page shows the released version.

A tag cannot be moved after the release is published when immutable releases are on. To fix a bad release, delete the draft and the tag before publishing, or publish a new version.

## Try the build without a release

Open Actions, choose "Release" and "Run workflow". It builds everything and keeps the files as the workflow artifact `release-files` for 14 days. It makes no release.

## The web page of the demo scenes

The workflow `.github/workflows/pages.yml` publishes the demo scenes as a web page on GitHub Pages. It runs when a release is published,
and on "Run workflow". Set it up once in the repository settings:

* Settings > Pages > Build and deployment > Source: "GitHub Actions".
* Settings > Environments > `github-pages` > Deployment branches and tags: add the tag rule `v*`. A release runs at its tag, and the
  environment allows only `main` at first.

The page holds the art (see `LICENSE-ASSETS`): publishing it shows the art on the web.

## Build on your computer

```bash
cd bridge && cargo build --release            # target/release/agent-workshop-bridge (for your own system)
cd godot
node tools/export.mjs --platform all          # out/export/<platform>/
node tools/package.mjs --version 0.2.0        # out/release/ (needs zip, unzip and tar), the apps only
# With the bridge too: put a binary for each platform in out/bridge/<platform>/agent-workshop-bridge[.exe]
# (platforms: windows, windows-arm64, linux, linux-arm64, macos), then:
node tools/package.mjs --version 0.2.0 --bridge-in out/bridge
```

## Good to know

* One Linux job exports all five apps. Godot can export every target from one host. The templates are about 1.3 GB, so the workflow caches them.
* The bridge is built on five runners (Linux x86_64 and ARM, Windows x86_64 and ARM, macOS), each for its own system, because that is the only way to run each binary once before it is released. Linux binaries use musl, so they are static and run on any Linux. The runners `ubuntu-24.04-arm` and `windows-11-arm` must be available to the repository. If one is not, that job fails and the release stops: run the workflow by hand first ("Run workflow") to see.
* The pre-release `v0.2.0-alpha.2` was the first to publish all five apps and bridges. The apps were run on real hardware on Windows x86_64, macOS on Apple silicon, and Linux x86_64 and arm64; Windows on ARM and Intel Macs were not tested. Make the first releases pre-releases.
* The macOS bundle identifier in `godot/export_presets.cfg` is `pl.com.abece.agentworkshop`. It is the identity of the app on macOS: do not change it after a release.
* The release job uses the environment `release`. Add required reviewers to it in the repository settings to approve each release.
* Signing is not done. It needs an Apple Developer ID for macOS and a code-signing certificate for Windows.
