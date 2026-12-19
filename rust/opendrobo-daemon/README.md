# Run OpenDrobo as a Linux service

The [systemd unit](systemd/opendrobo-daemon.service) runs the daemon as `opendrobo`, not root. It starts at boot, restarts after a failure and needs neither a login nor a checkout. By default it serves four **file-backed sandbox pools** on `127.0.0.1:9085` with bearer authentication. The physical 5D and remote access are separate opt-ins.

## Install

Run from `rust/` on Linux with stable Rust, OpenSSL and systemd 250+ (`LoadCredential` and `%d`). These commands assume a new installation and an unused `opendrobo` account name. Check for existing files and accounts first. Stop any one-off daemon using the same port before starting the service.

```bash
cargo build --release --locked -p opendrobo-daemon
cd opendrobo-daemon/systemd
sudo install -Dm755 ../../target/release/opendrobo-daemon /usr/local/bin/opendrobo-daemon
sudo install -Dm644 opendrobo.conf /etc/sysusers.d/opendrobo.conf
sudo systemd-sysusers /etc/sysusers.d/opendrobo.conf
sudo install -Dm644 opendrobo-daemon.service /etc/systemd/system/opendrobo-daemon.service
sudo install -d -m700 /etc/opendrobo
sudo sh -ec 'umask 077; set -C; openssl rand -hex 32 > /etc/opendrobo/token'
sudo systemctl daemon-reload
sudo systemctl enable --now opendrobo-daemon.service
```

`set -C` prevents replacing an existing token. If generation fails, check for an empty file and remove it before retrying. To keep existing clients paired, **instead of generating a token**, install the existing private token file as root, mode `0600`, at `/etc/opendrobo/token`. The unit loads a private copy at startup, not an environment variable or command-line secret. `--token-file` requires one nonempty UTF-8 token (up to 4096 bytes, optional final LF or CRLF, no control characters or surrounding whitespace). Do not combine it with `--token` or `OPENDROBO_TOKEN`. Invalid files stop startup even on loopback. After fixing a missing or invalid credential, run `sudo systemctl restart opendrobo-daemon.service`.

The sandbox lives in `/var/lib/opendrobo` (mode `0700`). To migrate existing sandbox pools, stop both processes and copy only the trusted sandbox directories **before first service start**, retaining a backup. The service account must own the directories and images; keep directories `0700` and images `0600`. Never point this directory at a mounted Drobo or a real disk pack.

## Connect over Tailscale

The API uses HTTP. Bind only to the host's own Tailscale IP, never a public interface. Restrict tailnet access to trusted clients. The same token permits changes to the sandbox. With Tailscale installed, connected and enabled at boot:

```bash
ip=$(tailscale ip -4) && test -n "$ip" && \
  printf '[Service]\nEnvironment=OPENDROBO_BIND=%s:9085\n' "$ip" | \
  sudo install -Dm644 /dev/stdin /etc/systemd/system/opendrobo-daemon.service.d/bind.conf
sudo systemctl daemon-reload
sudo systemctl restart opendrobo-daemon.service
```

If the address isn't ready at boot, systemd retries failed binds every 10 seconds. Update the drop-in if the host's IP changes. In [OpenDrobo for macOS](../opendrobo-app/README.md), use **Connection…** to save the address and token in Keychain. To rotate the credential, replace the root-only file, restart the service and update each client.

## Optional: one directly attached Drobo 5D

Only use this example for **one enclosure with one matching SCSI generic node** reporting SCSI vendor `Drobo` and model `5D`. The [udev rule](systemd/90-opendrobo-5d.rules) changes the matching SCSI generic node's group to `opendrobo` and mode to `0640`. Check other software's access requirements first. It never matches block devices. The [drop-in](systemd/5d.conf) allows read access to that alias only, without membership in `disk`. The daemon uses only INQUIRY and MODE SENSE for physical telemetry. **The OS does not enforce this two-command limit.** Read-only access to a generic SCSI node can permit other commands, including raw data reads. Keep the account dedicated to this daemon and the listener on a trusted network.

From `rust/opendrobo-daemon/systemd`, identify the correct generic node by reading its sysfs vendor and model. Replace `sgN` with that node; **do not trigger all devices**.

```bash
for node in /sys/class/scsi_generic/sg*; do
  printf '%s: ' "$node"; paste "$node/device/vendor" "$node/device/model"
done
sudo install -Dm644 5d.conf /etc/systemd/system/opendrobo-daemon.service.d/5d.conf
sudo install -Dm644 90-opendrobo-5d.rules /etc/udev/rules.d/90-opendrobo-5d.rules
sudo systemctl daemon-reload
sudo udevadm control --reload-rules
sudo udevadm trigger --action=change --settle /sys/class/scsi_generic/sgN
ls -lL /dev/opendrobo5d
sudo systemctl restart opendrobo-daemon.service
```

The **entire service** now depends on the 5D. The alias avoids hard-coding a device number. The unit is configured to stop on removal and udev requests startup on reconnection. A missing 5D at boot can delay startup until the device timeout (often 90 seconds). Boot and physical unplug/replug have not been tested. If the node passes the permissions check but cannot be opened, the daemon can still serve just the sandbox. Check the client for a physical pool, not only the unit's status.

To return to sandbox-only operation, remove both optional files, run `sudo systemctl daemon-reload` and `sudo udevadm control --reload-rules`, trigger the matching generic node again to restore its normal permissions, then restart the service.

## Verify or update

```bash
systemctl is-enabled opendrobo-daemon.service
systemctl is-active opendrobo-daemon.service
sudo journalctl -u opendrobo-daemon.service -n 20 --no-pager
```

An unauthenticated `GET /api/v1/health` should return **401**. Verify the expected pools in the authenticated client. For upgrades, rebuild as above, replace only `/usr/local/bin/opendrobo-daemon` with `sudo install -m755` and restart the unit. To uninstall, disable and stop the unit, remove its files and optional rule, then reload systemd and udev. Keep the token and sandbox data until you're sure they're no longer needed.
