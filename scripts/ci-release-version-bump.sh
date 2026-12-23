#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd -- "$SCRIPT_DIR/.." && pwd)"
cd "$REPO_ROOT"

if [[ -n "$(git status --porcelain)" ]]; then
  printf '%s\n' 'Refusing to bump the version because the worktree is not clean.' >&2
  exit 1
fi

npm version patch --no-git-tag-version
npm run format

VERSION="$(node -p "JSON.parse(require('node:fs').readFileSync('package.json', 'utf8')).version")"
TAURI_VERSION="$(node -p "JSON.parse(require('node:fs').readFileSync('src-tauri/tauri.conf.json', 'utf8')).version")"
if [[ "$TAURI_VERSION" != "$VERSION" ]]; then
  printf 'Version mismatch: package.json=%s, tauri.conf.json=%s\n' "$VERSION" "$TAURI_VERSION" >&2
  exit 1
fi

git add -- package.json package-lock.json src-tauri/tauri.conf.json

if [[ -n "$(git diff --name-only)" || -n "$(git ls-files --others --exclude-standard)" ]]; then
  printf '%s\n' 'Refusing to commit because formatting changed files outside the staged version files.' >&2
  exit 1
fi

mapfile -t STAGED_FILES < <(git diff --cached --name-only)
for file in "${STAGED_FILES[@]}"; do
  case "$file" in
    package.json|package-lock.json|src-tauri/tauri.conf.json) ;;
    *)
      printf 'Refusing to commit unexpected staged file: %s\n' "$file" >&2
      exit 1
      ;;
  esac
done

if git diff --cached --quiet; then
  printf '%s\n' 'Refusing to create an empty version commit.' >&2
  exit 1
fi

COMMIT_TRAILER="$(git config --global --get sy.commitTrailer 2>/dev/null || true)"
if [[ -z "$COMMIT_TRAILER" ]]; then
  if command -v gh >/dev/null 2>&1; then
    set +e
    DERIVED_TRAILER="$(gh search prs --author=@me --limit 5 --json repository,number \
      --jq '.[] | "\(.repository.nameWithOwner) \(.number)"' \
      | while read -r repo number; do
          gh api "repos/$repo/pulls/$number/commits" --jq '.[].commit.message' 2>/dev/null
        done \
      | grep -i '^Co-authored-by:' \
      | sort \
      | uniq -c \
      | sort -rn \
      | head -1 \
      | sed 's/^ *[0-9]* *//')"
    DERIVATION_STATUS=$?
    set -e

    if [[ -n "$DERIVED_TRAILER" ]]; then
      COMMIT_TRAILER="$DERIVED_TRAILER"
      git config --global sy.commitTrailer "$COMMIT_TRAILER"
    elif ((DERIVATION_STATUS != 0)); then
      printf '%s\n' 'Commit attribution lookup failed; using the required fallback.' >&2
    fi
  else
    printf '%s\n' 'GitHub CLI is unavailable for commit attribution; using the required fallback.' >&2
  fi
fi

if [[ -z "$COMMIT_TRAILER" ]]; then
  COMMIT_TRAILER='Co-authored-by: Copilot <223556219+Copilot@users.noreply.github.com>'
fi

git commit -m "Bump version $VERSION" -m "$COMMIT_TRAILER"
