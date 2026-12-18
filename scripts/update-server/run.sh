#!/usr/bin/env bash
# Start the update server unless it is already running. Cron calls this at
# boot and every few minutes, so it comes back after a crash or a reboot.
set -euo pipefail
cd "$(dirname "$0")"
exec 9>run.lock
flock -n 9 || exit 0
exec python3 serve.py >>server.log 2>&1
