# Update server (spine.luckas.online)

A private download and update server for Spine, for its owner only.

```
push a tag vX.Y.Z ──► release workflow ──► builds for macOS, Windows, Linux
                                           └──► "Publish to the update server":
                                                writes latest.json (sizes, SHA-256),
                                                signs it, rsyncs it to the VPS
VPS ~/spine-updates/public ◄── serve.py (127.0.0.1:8787) ◄── Cloudflare tunnel ◄── https://spine.luckas.online
```

- **Browser:** the landing page asks for the password (any user name) and
  shows downloads and one-line install commands.
- **App and install scripts:** send the update token
  (`Authorization: Bearer …`). Release builds have it built in.
- **Anyone else:** a login prompt, nothing more.
- **Trust:** the app installs an update only if `latest.json` is signed with
  the key in `assets/update-key.pub`, and the download matches the SHA-256
  listed in it. A compromised server can't push code to your computers.

## On the VPS

| Path | What |
| --- | --- |
| `~/spine-updates/serve.py`, `install.sh`, `install.ps1`, `icon.png` | the server and the install scripts it fills in |
| `~/spine-updates/token` | update token (also the `SPINE_UPDATE_TOKEN` GitHub secret) |
| `~/spine-updates/password` | browser password: `ssh levps cat spine-updates/password` |
| `~/spine-updates/public/` | releases: `<version>/…` and `latest.json` + `.minisig` |
| crontab (`@reboot`, every 5 min) | `run.sh` starts the server if it isn't running |
| `~/.ssh/authorized_keys` | the release workflow's key, limited to `rrsync -wo -no-del` into `public/` |

Cloudflare: the `hostinger_tunnel` route `spine.luckas.online` → `http://localhost:8787`.

To update the server files: `scp scripts/update-server/{serve.py,install.sh,install.ps1} levps:spine-updates/`
then `ssh levps 'pkill -u luckas -f "[p]ython3 serve.py"; ~/spine-updates/run.sh &'`.

## CI runner on the VPS

The VPS is also a self-hosted GitHub Actions runner (label `levps`). It runs
the Linux tests in CI and the release's light jobs (version, GitHub Release,
update-server upload). macOS and Windows, and the Linux release build (Ubuntu
22.04, for its older glibc), stay on GitHub's machines.

| Path | What |
| --- | --- |
| `~/actions-runner/` | the runner, registered to this repository as `levps` |
| `~/actions-runner/keep-alive.sh` | started by crontab (`@reboot`, every 5 min) unless it's running; log in `runner.log` |
| `~/actions-runner/.path`, `.env` | adds `~/.cargo/bin` and `~/.local/bin` (gh) to jobs' PATH; `CARGO_TARGET_DIR` keeps builds between runs in `cache/target` |
| `~/.cargo`, `~/.local/bin/gh` | Rust (rustup) and the GitHub CLI, installed without sudo |

Build packages, installed once by hand (the runner has no sudo):
`sudo apt-get install -y build-essential pkg-config libxkbcommon-dev libwayland-dev libgl1-mesa-dev mesa-vulkan-drivers`

If the build folder grows too big: `ssh levps rm -rf actions-runner/cache/target`
(between runs). To remove the runner: Settings → Actions → Runners on GitHub,
then delete `~/actions-runner` and its crontab lines.

## GitHub secrets

| Secret | Holds |
| --- | --- |
| `SPINE_UPDATE_TOKEN` | the token, built into release builds |
| `SPINE_SIGNING_KEY` | the minisign secret key (`~/.config/spine-release/spine-update.key`) |
| `SPINE_DEPLOY_KEY` | private SSH key for uploads |
| `SPINE_DEPLOY_KNOWN_HOSTS` | the VPS host key |
| `SPINE_DEPLOY_TARGET` | `luckas@46.202.178.155` |

Keep a copy of the signing key somewhere safe (a password manager). If it is
lost, make a new pair with `scripts/sign-update` (`keygen`), commit the new
`assets/update-key.pub`, and reinstall Spine once with the install command:
copies with the old key can't verify updates signed with the new one.

## Testing an update locally

Run a copy of `serve.py` on another port with a test token, put a signed
`latest.json` and a build in its `public/`, then:

```
SPINE_UPDATE_TOKEN=<test token> SPINE_UPDATE_URL=http://127.0.0.1:<port> \
SPINE_E2E_APP=<copy of Spine.app or spine.exe> \
cargo test --locked end_to_end -- --ignored
```
