# `opendrobo-app` — OpenDrobo Hardware Bench (GPUI + Local & Remote `OBR1`/`OBR2`)

Native GPUI (`0.2.2`) desktop application built from the winning **Variant A ("Hardware Bench")** prototype, wired to both local [`openbeyondraid`](../openbeyondraid) pools and remote [`opendrobo-daemon`](../opendrobo-daemon) hosts over Tailscale.

> The original three throwaway UI variants (`A`, `B`, `C`) and prototype switcher remain preserved on branch `prototype/gpui-3-variants`.

## Install on macOS

<img src="macos/OpenDrobo.png" width="96" alt="OpenDrobo app icon: five drive bays with green status lights and a blue capacity bar">

Choose **OpenDrobo-macOS-arm64.zip** for Apple Silicon or **OpenDrobo-macOS-x86_64.zip** for Intel. The release workflow creates both downloads on version tags and makes them available as build artifacts on manual runs.

Unzip the download and drag **OpenDrobo.app** into Applications. You don't need Rust to run it. The app is ad-hoc signed, not signed with a Developer ID or notarized. If macOS blocks the first launch, verify the source before using **System Settings → Privacy & Security → Open Anyway**.

### Connect to a daemon

1. Launch OpenDrobo. With no saved connection, it opens the local sandbox.
2. Click **Connection…** in the title bar or press **⌘,**. Enter the daemon's Tailscale IP or hostname (default port 9085) and paste the bearer token into the secure field. **Use a trusted encrypted network**: the daemon speaks HTTP, not HTTPS.
3. Choose **Connect & Save**. OpenDrobo requests a snapshot before replacing the saved connection. The address and token live together in one macOS Keychain item, not in the preferences file. Allow Keychain access if prompted, including after an ad-hoc signed app update.

Finder and Spotlight launches reconnect automatically. In settings, leave the token blank to retry the same saved address, or enter a new token to change hosts. **Forget & Use Local** deletes the saved connection and switches to the sandbox. If startup fails, choose **Retry**, **Connection settings…**, or **Use local sandbox once** without deleting the saved connection.

Saved connections require a token. For one-off sessions, an explicit remote, disk image or sandbox workspace bypasses automatic reconnect. Use `--workspace "$HOME/.local/state/opendrobo-app-bench"` for the default sandbox, or `--remote http://127.0.0.1:9085` for a tokenless loopback daemon. For an authenticated session, set `OPENDROBO_TOKEN` in your shell and run the bundled executable:

```bash
/Applications/OpenDrobo.app/Contents/MacOS/OpenDrobo --remote "http://<tailscale-ip>:9085"
```

To provision Keychain without putting the secret in command history or arguments, pipe the token on standard input. This verifies and saves the connection, then exits:

```bash
/Applications/OpenDrobo.app/Contents/MacOS/OpenDrobo --remote "http://<tailscale-ip>:9085" --save-connection < /path/to/private-token-file
```

### Build the ZIP locally

On a Mac with stable Rust and the Xcode Command Line Tools, run from the repository root:

```bash
bash rust/opendrobo-app/macos/package.sh
```

The script builds for the host architecture, creates the icon at standard and Retina sizes, and checks the signature and theme list after extracting the ZIP. Find the archive in `rust/target/`. GPUI compiles its embedded shaders at runtime, so the separate Metal toolchain isn't required.

## Screenshots

![Physical Drobo 5D strictly read-only telemetry over Tailscale (Catppuccin Mocha)](docs/drobo-5d-readonly-mocha.png)

![8-bay OBR2 Triple-Disk Redundancy pool with theme switcher (Catppuccin Latte)](docs/vault-8bay-obr2-latte-themes.png)

## Modes

### 1. Local Live Sandbox (default)
```bash
cd rust && cargo run -p opendrobo-app
```
Initializes four safe file-backed pools in `~/.local/state/opendrobo-app-bench` (mode `0700`, never touches `/dev/*` or `/mnt/*`): **Studio** (`OBR2` 5-bay DDR with empty Bay 4), **Vault** (`OBR2` 8-bay TDR), **Gen3** (`OBR1` 4-bay SDR), and **Archive RO** (`OBR1` 5-bay Strict Read-Only).

### 2. Remote Host Over Tailscale (`opendrobo-daemon`)
For automatic startup with a persistent bearer token, see [Install the Linux daemon with systemd](../opendrobo-daemon/README.md). For a one-off session on the Linux host:
```bash
cd rust && cargo run -p opendrobo-daemon -- \
  --bind <basement2-tailscale-ip>:9085 \
  --token "<your-secret-token>"
```
Attach a physical Linux Drobo DAS strictly read-only (`O_RDONLY` + `SG_IO` `INQUIRY` / `MODE SENSE 0x3A` only — zero write/reset SCSI opcodes exist in the binary):
```bash
# Auto-discover Drobo /dev/sg* via sysfs (strictly read-only):
cd rust && cargo run -p opendrobo-daemon -- \
  --bind <basement2-tailscale-ip>:9085 \
  --token "<your-secret-token>" \
  --discover-das

# Or attach an explicit /dev/sgX node (add --no-sandbox to hide simulated pools):
cd rust && cargo run -p opendrobo-daemon -- \
  --bind <basement2-tailscale-ip>:9085 \
  --token "<your-secret-token>" \
  --drobo-sg /dev/sg2 --no-sandbox

# Offline simulated Drobo 5D Mode Page 0x3A responder (touches no hardware):
cd rust && cargo run -p opendrobo-daemon -- --demo-5d
```
On your MacBook / Mac mini:
```bash
cd rust && cargo run -p opendrobo-app -- \
  --remote http://<basement2-tailscale-ip>:9085 \
  --token "<your-secret-token>"
```
(Or set `OPENDROBO_REMOTE` and `OPENDROBO_TOKEN` in your environment.)

### 3. Open Existing Local Disk Images
```bash
cd rust && cargo run -p opendrobo-app -- --open d0.img --open d1.img --open d2.img --read-only
```

### 4. Color Themes & Seamless Titlebar
The window uses a custom theme-matched titlebar (`appears_transparent` on macOS/Windows) with a built-in theme switcher (persisted in `~/.config/opendrobo/theme`). Included themes:
- **Catppuccin:** `catppuccin-mocha`, `catppuccin-macchiato`, `catppuccin-frappe`, `catppuccin-latte`
- **Zed Classics:** `one-dark`, `one-light`, `gruvbox-dark`, `tokyo-night`, `solarized-dark`, `rose-pine`
- **Studio:** `hardware-bench` (default)

Override via CLI (`--theme catppuccin-mocha`, `--list-themes`) or `OPENDROBO_THEME`.

## Testing

```bash
cd rust && cargo test --workspace
```
Runs all `openbeyondraid` engine tests, `opendrobo-daemon` HTTP/auth/action integration tests, and `opendrobo-app` remote store tests without requiring GUI system libraries.
