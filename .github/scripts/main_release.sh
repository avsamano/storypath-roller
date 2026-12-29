#!/usr/bin/env bash
# Prints true when this run is for a full release tag (v1.2.3) on main, and false for everything else:
# pre-releases, releases from other branches, and runs started by hand.
set -euo pipefail

if [[ "$GITHUB_REF" =~ ^refs/tags/v[0-9]+\.[0-9]+\.[0-9]+$ ]] &&
  git merge-base --is-ancestor "$GITHUB_SHA" origin/main; then
  echo true
else
  echo false
fi
