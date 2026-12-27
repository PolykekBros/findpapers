#!/usr/bin/env bash
set -euo pipefail

if [[ $# -ne 1 || -z "$1" ]]; then
    echo "Usage: $0 <ssh-host-or-alias>" >&2
    exit 2
fi

for command in podman ssh; do
    if ! command -v "$command" >/dev/null 2>&1; then
        echo "Error: required command '$command' was not found" >&2
        exit 1
    fi
done

image="${FINDPAPERS_IMAGE:-localhost/findpapers:latest}"
host="$1"

podman build --tag "$image" --file Dockerfile .
podman save "$image" | ssh "$host" podman load
