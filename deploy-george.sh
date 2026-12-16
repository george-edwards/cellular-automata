#!/usr/bin/env bash
# Pull main, and if it has anything not yet on george, build and copy web/ there.
#
#   ./deploy-george.sh           deploy only if main has moved since the last deploy
#   ./deploy-george.sh --force   build and deploy even if george already has this commit
#
# Builds here, not on george: the server is small and only serves the files.
# The nginx site, its certificate and /var/www/automata/web (owned by you, so no
# sudo) belong to the george server's Ansible repo, /repos/george-server.
set -euo pipefail

HOST=george.it.csiro.au
ROOT=/var/www/automata/web
STAMP=/var/www/automata/deployed-commit   # beside the web root, so it isn't served
BRANCH=main

force=false
case "${1:-}" in
  "") ;;
  --force) force=true ;;
  *) echo "usage: $0 [--force]" >&2; exit 2 ;;
esac

cd "$(dirname "$0")"

[[ "$(git branch --show-current)" == "$BRANCH" ]] || { echo "Not on $BRANCH; check it out first." >&2; exit 1; }
[[ -z "$(git status --porcelain --untracked-files=no)" ]] || { echo "Uncommitted changes; commit or stash them first." >&2; exit 1; }

echo "==> Pulling $BRANCH"
git pull --ff-only --quiet origin "$BRANCH"
head=$(git rev-parse HEAD)

ssh "$HOST" "test -w $ROOT" 2>/dev/null || { echo "$ROOT on $HOST isn't writable by you; run the george server playbook first." >&2; exit 1; }
deployed=$(ssh "$HOST" "cat $STAMP 2>/dev/null" 2>/dev/null || true)
deployed=${deployed:-unknown}

if [[ "$head" == "$deployed" ]] && ! $force; then
  echo "==> george already has ${head:0:7} ($(git log -1 --format=%s)). Nothing to do; --force to redeploy anyway."
  exit 0
fi
echo "==> george has ${deployed:0:7}; deploying ${head:0:7}: $(git log -1 --format=%s)"

echo "==> Building"
./build.sh

echo "==> Copying to $HOST:$ROOT"
rsync -az --delete --chmod=D755,F644 web/ "$HOST:$ROOT/"
ssh "$HOST" "echo $head > $STAMP" 2>/dev/null

echo "==> Deployed ${head:0:7}: https://automata.george.it.csiro.au/"
