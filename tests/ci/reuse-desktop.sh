#!/usr/bin/env bash
# Exercise the real Git comparisons without contacting GitHub.
set -euo pipefail
script=$(git rev-parse --show-toplevel)/.github/workflows/reuse-desktop.sh
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cd "$tmp"
git init -q -b main
git config user.name CI
git config user.email ci@example.invalid
git config commit.gpgsign false
git commit -qm base --allow-empty
export BEFORE tested
BEFORE=$(git rev-parse HEAD)
export GITHUB_REPOSITORY=example/Inkstone GITHUB_OUTPUT="$tmp/output"

# Stand in for the two read-only gh api calls.
gh() {
  case "$2" in
    *'/actions/workflows/desktop.yml/runs?event=pull_request&status=success&head_sha='*)
      [[ "$2" == *"head_sha=$(git rev-parse HEAD^2)&"* ]] || return 1
      [[ "$mode" != unavailable ]] || return 1
      [[ "$mode" != missing ]] || return 0
      echo "Desktop checks · pull_request · $tested" ;;
    *"/git/commits/$tested")
      [[ "$mode" != expired ]] || return 1
      git rev-parse "$tested^{tree}" ;;
    *) return 1 ;;
  esac
}
export -f gh
check() {
  export mode=$1
  : > "$GITHUB_OUTPUT"
  bash "$script"
  if [[ $(cat "$GITHUB_OUTPUT") != "$2" ]]; then
    echo "Unexpected result for $mode" >&2
    exit 1
  fi
}
git switch -qc feature
echo text > editor.rs
git add editor.rs
git commit -qm feature
tested=$(git rev-parse HEAD)
check direct ""
git switch -q main
git merge -q --no-ff -m merge feature
check identical reuse=true
check missing ""
check unavailable ""
check expired ""
BEFORE=$tested check multiple_commits ""
echo changed >> editor.rs
git commit -qam "resolve differently" --amend
check different_tree ""
echo new > Cargo.lock
git add Cargo.lock
git commit -qm "change dependencies" --amend
tested=$(git rev-parse HEAD)
check dependencies ""
