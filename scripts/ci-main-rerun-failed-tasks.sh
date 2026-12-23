#!/usr/bin/env bash
set -euo pipefail

readonly WORKFLOW_NAME='Build'
readonly DEFAULT_BRANCH='main'
readonly RUN_LIMIT=100
readonly DRY_RUN_FLAG='--dry-run'

# Print accepted options and the script's purpose.
usage() {
  printf 'Usage: %s [%s]\n' "${0##*/}" "$DRY_RUN_FLAG"
  printf 'Rerun failed task jobs from the latest Build run on %s.\n' "$DEFAULT_BRANCH"
}

if (($# > 1)); then
  usage >&2
  exit 2
fi

DRY_RUN=false
if (($# == 1)); then
  case "$1" in
    "$DRY_RUN_FLAG") DRY_RUN=true ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      usage >&2
      exit 2
      ;;
  esac
fi

if ! command -v gh >/dev/null 2>&1; then
  printf '%s\n' 'GitHub CLI (gh) is required.' >&2
  exit 1
fi

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd -- "$SCRIPT_DIR/.." && pwd)"
cd "$REPO_ROOT"

REPO="$(gh repo view --json nameWithOwner --jq .nameWithOwner)"

# Return the newest push or manual Build run whose head branch is main.
latest_main_build() {
  gh run list \
    --repo "$REPO" \
    --workflow "$WORKFLOW_NAME" \
    --branch "$DEFAULT_BRANCH" \
    --limit "$RUN_LIMIT" \
    --json databaseId,event,headBranch,status,url \
    --jq '[.[] | select((.event == "push" or .event == "workflow_dispatch") and .headBranch == "main")][0] | if . == null then empty else [.databaseId,.status,.url] | @tsv end'
}

LATEST_RUN="$(latest_main_build)"
if [[ -z "$LATEST_RUN" ]]; then
  printf 'No %s workflow run found for branch %s.\n' "$WORKFLOW_NAME" "$DEFAULT_BRANCH" >&2
  exit 1
fi

IFS=$'\t' read -r RUN_ID RUN_STATUS RUN_URL <<< "$LATEST_RUN"
printf 'Latest %s run on %s: %s (%s, run %s)\n' \
  "$WORKFLOW_NAME" "$DEFAULT_BRANCH" "$RUN_URL" "$RUN_STATUS" "$RUN_ID"

FAILED_JOBS="$(gh run view "$RUN_ID" --repo "$REPO" --json jobs \
  --jq '[.jobs[] | select(.name != "Main Build") | select(.conclusion == "failure" or .conclusion == "cancelled" or .conclusion == "timed_out" or .conclusion == "startup_failure") | [.databaseId,.name,.conclusion] | @tsv] | .[]')"
if [[ -z "$FAILED_JOBS" ]]; then
  printf '%s\n' 'No failed task jobs found; nothing to rerun.'
  exit 0
fi

while IFS=$'\t' read -r JOB_ID JOB_NAME JOB_CONCLUSION; do
  [[ -n "$JOB_ID" ]] || continue

  CURRENT_LATEST_RUN="$(latest_main_build)"
  IFS=$'\t' read -r CURRENT_RUN_ID _ <<< "$CURRENT_LATEST_RUN"
  if [[ "$CURRENT_RUN_ID" != "$RUN_ID" ]]; then
    printf 'A newer main Build run appeared. Stopping before rerunning stale job %s.\n' "$JOB_ID" >&2
    exit 1
  fi

  if [[ "$DRY_RUN" == true ]]; then
    printf 'Would rerun job %s: %s (%s)\n' "$JOB_ID" "$JOB_NAME" "$JOB_CONCLUSION"
    continue
  fi

  printf 'Rerunning job %s: %s (%s)\n' "$JOB_ID" "$JOB_NAME" "$JOB_CONCLUSION"
  gh run rerun "$RUN_ID" --job "$JOB_ID" --repo "$REPO"
done <<< "$FAILED_JOBS"
