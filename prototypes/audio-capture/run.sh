#!/bin/bash
# Runs the app through LaunchServices, so permissions belong to it and not to the terminal.
set -euo pipefail
cd "$(dirname "$0")"
log=$(mktemp -t capture-prototype)
open -n -W --stdout "$log" --stderr "$log" build/CapturePrototype.app --args "$@"
cat "$log"; rm "$log"
