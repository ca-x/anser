#!/usr/bin/env bash
# Run in a fresh, trusted checkout with a full fetch. Do not check out or
# execute anything from the delivery branch. Only the generated data is added.
set -euo pipefail
feeds="$PWD/signed-feeds"
parent=$(jq -er .parent "$feeds/plan.json")
head=$(jq -er .head "$feeds/plan.json")
test "$head" = "$(git rev-parse HEAD)"
branch=refs/heads/nsh-updates
current=$(git rev-parse --verify --quiet refs/remotes/origin/nsh-updates || :)
if [[ "$current" != "$parent" ]]; then
  # A release job may be retried after a successful push but before GitHub
  # publishes its release. Only accept an identical set of staged files.
  if [[ -n "$current" ]]; then
    same=true
    for file in "$feeds"/state.json "$feeds"/host-*/*/*; do
      if ! git show "$current:${file#"$feeds"/}" | cmp -s - "$file"; then same=false; break; fi
    done
    if [[ "$same" == true ]]; then exit 0; fi
  fi
  echo 'Feed changed after validation. Re-run the delivery plan.' >&2
  exit 1
fi
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
export GIT_INDEX_FILE="$scratch/index"
parents=()
if [[ -n "$parent" ]]; then
  git read-tree "$parent"
  parents=(-p "$parent")
fi
# Retain older packages for in-flight downloads and hosts still on old builds.
export GIT_DIR="$PWD/.git" GIT_WORK_TREE="$feeds"
cd "$feeds"
git add -f -- state.json host-*/*/*
tree=$(git write-tree)
commit=$(git -c user.name=github-actions -c user.email=github-actions@users.noreply.github.com \
  commit-tree "$tree" "${parents[@]}" -m "NSH delivery $head")
# Non-fast-forward pushes fail, including concurrent first publications.
git push origin "$commit:$branch"
