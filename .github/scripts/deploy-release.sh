#!/usr/bin/env bash
# Kubeify's GitHub App listens for branch pushes and reports commit statuses.
set -euo pipefail

fail() { echo "::error::$*" >&2; exit 1; }

# Interface updates can also be published from main without a tag.
[[ $GITHUB_REF =~ ^refs/(tags/(ui-)?v[0-9]+\.[0-9]+\.[0-9]+|heads/main)$ ]] ||
  fail "Expected a vX.Y.Z or ui-vX.Y.Z tag, or main"
sha=$(git rev-parse HEAD)
[[ $(git rev-parse "$GITHUB_REF^{commit}") == "$sha" ]] || fail "$GITHUB_REF moved"
git merge-base --is-ancestor "$sha" origin/main || fail "Release must be on main"
if git log -1 --format=%B | grep -Eiq '\[(skip (ci|deploy)|(ci|deploy) skip)\]'; then
  fail "The released commit asks Kubeify to skip deployment"
fi

# Check both before migrating. An old release retry must never roll back production.
for branch in migrations production; do
  git merge-base --is-ancestor "origin/deploy/$branch" "$sha" || fail "Cannot fast-forward deploy/$branch"
done

deploy() {
  local branch=$1 context="kubeify/burnout/production/$2" state
  git push origin "$sha:refs/heads/deploy/$branch"
  # On a job retry, the branch can already point at this commit. Reuse its status.
  for ((attempt=0; attempt<150; attempt++)); do
    state=$(curl --fail --silent --show-error --retry 3 --max-time 20 \
      -H "Authorization: Bearer $GITHUB_TOKEN" \
      "$GITHUB_API_URL/repos/$GITHUB_REPOSITORY/commits/$sha/statuses?per_page=100" |
      jq -er --arg context "$context" '
        first(.[] | select(.context == $context and .creator.login == "spwnd-coolify[bot]") | .state) // "pending"')
    case "$state" in
      success) echo "$context succeeded for $sha"; return ;;
      pending) sleep 15 ;;
      *) fail "$context reported $state for $sha" ;;
    esac
  done
  fail "Timed out waiting for $context on $sha. Check the Kubeify deployment and GitHub App delivery."
}

deploy migrations migrate
deploy production server
for path in / /readyz /v1/config; do
  curl -fsS --retry 5 --retry-all-errors --max-time 15 -o /dev/null "https://burnout.spwnd.dev$path"
done
