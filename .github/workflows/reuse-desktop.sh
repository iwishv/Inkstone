#!/usr/bin/env bash
# Only a successful PR run of this workflow on the exact merged tree counts.
# Missing history, stale PRs, direct pushes and API errors fall back to CI.
set -euo pipefail

if ! git rev-parse --verify --quiet HEAD^2 >/dev/null ||
   [[ "$(git rev-parse HEAD^1)" != "$BEFORE" ]]; then
  exit 0
fi

# PR caches are scoped to the merge ref. Seed main on dependency/CI changes.
if ! git diff --quiet HEAD^1 HEAD -- Cargo.toml Cargo.lock core/Cargo.toml core/Cargo.lock \
    compat/ .cargo/ 'rust-toolchain*' .github/workflows/desktop.yml; then
  exit 0
fi

head=$(git rev-parse HEAD^2)
tree=$(git rev-parse 'HEAD^{tree}')
repo="repos/$GITHUB_REPOSITORY"
runs="$repo/actions/workflows/desktop.yml/runs?event=pull_request&status=success&head_sha=$head&per_page=5"
titles=$(gh api "$runs" --jq '.workflow_runs[].display_title') || exit 0
while IFS= read -r title; do
  if [[ "$title" =~ ^Desktop\ checks\ ·\ pull_request\ ·\ ([0-9a-f]{40})$ ]]; then
    tested=${BASH_REMATCH[1]}
    tested_tree=$(gh api "$repo/git/commits/$tested" --jq '.tree.sha') || continue
    if [[ "$tested_tree" == "$tree" ]]; then
      echo "Already tested PR tree $tree ($tested)"
      echo "reuse=true" >> "$GITHUB_OUTPUT"
      exit 0
    fi
  fi
done <<< "$titles"
