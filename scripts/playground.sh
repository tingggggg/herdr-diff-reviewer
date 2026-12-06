#!/usr/bin/env bash
# A demo workspace for diff-reviewer's folder review: docs without git beside several repos.
# Run it with no command for the usage.
set -euo pipefail

cmd=${1:-}
here=$(cd "$(dirname "$0")/.." && pwd)
dir=${2:-"$here/../diff-reviewer-playground"}

commit_all() {
  git -C "$1" add -A
  git -C "$1" -c user.name=demo -c user.email=demo@localhost \
    -c commit.gpgSign=false commit -q -m "$2"
}

new_repo() {
  git -C "$1" init -q -b main
  commit_all "$1" "initial commit"
}

# Write stdin to the file $1, making its folder.
put() {
  mkdir -p "$(dirname "$1")"
  cat >"$1"
}

setup() {
  if [ -e "$dir" ]; then
    echo "already there: $dir (run reset first)" >&2
    exit 1
  fi
  mkdir -p "$dir"
  dir=$(cd "$dir" && pwd -P)

  # docs/ (no git): the product docs the agent reads and writes.
  put "$dir/docs/roadmap.md" <<'EOF'
# Roadmap

## Q1
- [x] Sign in with email
- [ ] Search recipes
EOF
  put "$dir/docs/product-brief.md" <<'EOF'
# Recipe Box

Save recipes from anywhere and cook from one list.
EOF

  # services/api (git): the backend.
  put "$dir/services/api/app/routes.py" <<'EOF'
from app.models import Recipe


def list_recipes(db):
    return db.query(Recipe).all()


def get_recipe(db, recipe_id):
    return db.get(Recipe, recipe_id)
EOF
  put "$dir/services/api/app/models.py" <<'EOF'
class Recipe:
    id: int
    title: str
    minutes: int
EOF
  new_repo "$dir/services/api"

  # services/web (git): the frontend.
  put "$dir/services/web/src/api.js" <<'EOF'
export async function listRecipes() {
  const res = await fetch("/api/recipes");
  return res.json();
}
EOF
  put "$dir/services/web/src/App.jsx" <<'EOF'
import { RecipeList } from "./RecipeList";

export default function App() {
  return <RecipeList />;
}
EOF
  put "$dir/services/web/package.json" <<'EOF'
{
  "name": "recipe-web",
  "version": "1.4.0"
}
EOF
  new_repo "$dir/services/web"

  # infra/deploy (git): left alone, to show a clean repo stays out of the list.
  put "$dir/infra/deploy/deploy.sh" <<'EOF'
#!/bin/sh
docker compose up -d
EOF
  new_repo "$dir/infra/deploy"

  # infra/notes (no git): the on-call notes.
  put "$dir/infra/notes/runbook.md" <<'EOF'
# Runbook

- API down: restart the api container.
EOF
  put "$dir/infra/notes/scratch.txt" <<'EOF'
todo: ask about rate limits
EOF

  echo "ready: $dir"
  echo
  echo "  docs/              no git   roadmap.md, product-brief.md"
  echo "  services/api       git      app/routes.py, app/models.py"
  echo "  services/web       git      src/api.js, src/App.jsx, package.json"
  echo "  infra/deploy       git      deploy.sh"
  echo "  infra/notes        no git   runbook.md, scratch.txt"
  echo
  echo "next: take the snapshot (open the pane in $dir, or run the snapshot action), then: $0 round1"
}

round1() {
  dir=$(cd "$dir" && pwd -P)

  # docs (no git): a new spec, a ticked roadmap item.
  put "$dir/docs/specs/favorites.md" <<'EOF'
# Favorites

A signed-in user can star a recipe and see starred recipes first.

## API
- POST /api/recipes/{id}/favorite
- DELETE /api/recipes/{id}/favorite
EOF
  perl -pi -e 's/- \[ \] Search recipes/- [ ] Search recipes\n- [ ] Favorites (spec: specs\/favorites.md)/' \
    "$dir/docs/roadmap.md"

  # services/api (git): two new routes, a new field, a new test.
  cat >>"$dir/services/api/app/routes.py" <<'EOF'


def add_favorite(db, user, recipe_id):
    user.favorites.add(recipe_id)
    db.commit()


def remove_favorite(db, user, recipe_id):
    user.favorites.discard(recipe_id)
    db.commit()
EOF
  perl -pi -e 's/    minutes: int/    minutes: int\n    favorite_count: int = 0/' "$dir/services/api/app/models.py"
  put "$dir/services/api/tests/test_favorites.py" <<'EOF'
from app.routes import add_favorite


def test_add_favorite(db, user):
    add_favorite(db, user, 1)
    assert 1 in user.favorites
EOF

  # services/web (git): a dependency bump already committed, then the new component.
  perl -pi -e 's/"1.4.0"/"1.5.0"/' "$dir/services/web/package.json"
  commit_all "$dir/services/web" "chore: bump version"
  cat >>"$dir/services/web/src/api.js" <<'EOF'

export async function toggleFavorite(id, on) {
  await fetch(`/api/recipes/${id}/favorite`, { method: on ? "POST" : "DELETE" });
}
EOF
  put "$dir/services/web/src/Favorites.jsx" <<'EOF'
import { toggleFavorite } from "./api";

export function FavoriteButton({ recipe }) {
  return <button onClick={() => toggleFavorite(recipe.id, !recipe.starred)}>★</button>;
}
EOF

  # infra/notes (no git): a runbook line, the scratch file cleaned up.
  printf -- '- Favorites slow: check the favorites index.\n' >>"$dir/infra/notes/runbook.md"
  rm -f "$dir/infra/notes/scratch.txt"

  echo "round 1 done. The pane shows:"
  echo "  docs/              + specs/favorites.md   ~ roadmap.md"
  echo "  services/api       ~ app/routes.py   ~ app/models.py   + tests/test_favorites.py"
  echo "  services/web       ~ src/api.js   + src/Favorites.jsx   (package.json was committed: hidden)"
  echo "  infra/deploy       nothing"
  echo "  infra/notes        ~ runbook.md   - scratch.txt"
}

round2() {
  dir=$(cd "$dir" && pwd -P)

  # docs (no git): the spec answers a review comment.
  cat >>"$dir/docs/specs/favorites.md" <<'EOF'

## Limits
- At most 500 favorites per user; the 501st returns 409.
EOF

  # services/api (git): the limit, and the round-1 work committed.
  commit_all "$dir/services/api" "feat: favorites routes"
  perl -pi -e 's/    user.favorites.add\(recipe_id\)/    if len(user.favorites) >= 500:\n        raise Conflict("favorites limit")\n    user.favorites.add(recipe_id)/' \
    "$dir/services/api/app/routes.py"

  echo "round 2 done. After M M (mark reviewed) the pane shows only:"
  echo "  docs/              ~ specs/favorites.md   (the Limits section)"
  echo "  services/api       ~ app/routes.py        (round 1 is committed, so only the limit)"
  echo "  services/web       ~ src/api.js   + src/Favorites.jsx   (not committed yet)"
}

reset() {
  # The real path even when the folder is already gone, so its leftover snapshots still match.
  local real
  real="$(cd "$(dirname "$dir")" && pwd -P)/$(basename "$dir")"
  # Shadows name their folder in diff-reviewer-folder; drop the ones under the workspace.
  local state shadow removed=0
  for state in "${HERDR_PLUGIN_STATE_DIR:-}" \
    "$HOME/.local/state/herdr/plugins/tingggggg.diff-reviewer" \
    "$HOME/.local/state/herdr-diff-reviewer"; do
    [ -n "$state" ] && [ -d "$state/shadow" ] || continue
    for shadow in "$state"/shadow/*/; do
      [ -f "$shadow/diff-reviewer-folder" ] || continue
      case "$(cat "$shadow/diff-reviewer-folder")" in
        "$real" | "$real"/*)
          rm -rf "$shadow" "${shadow%/}.lock"
          removed=$((removed + 1))
          ;;
      esac
    done
    # A lock with no snapshot beside it is left from a pane that outlived its folder.
    for lock in "$state"/shadow/*.lock; do
      [ -e "$lock" ] && [ ! -d "${lock%.lock}" ] && rm -f "$lock"
    done
  done
  rm -rf "$dir"
  echo "removed: $dir ($removed snapshots)"
}

usage() {
  cat <<'EOF'
scripts/playground.sh setup   [dir]   build the workspace (default ../diff-reviewer-playground)
scripts/playground.sh round1  [dir]   the agent's first round: a "favorites" feature everywhere
scripts/playground.sh round2  [dir]   the agent's second round, after your review
scripts/playground.sh reset   [dir]   delete the workspace and its snapshots

Demo: setup, take the snapshot (open the pane, or run the snapshot action), round1, review,
mark reviewed with M M, round2: only the new round shows in the folders without git.
EOF
}

case "$cmd" in
  setup) setup ;;
  round1 | change) round1 ;;
  round2) round2 ;;
  reset) reset ;;
  *)
    usage
    exit 2
    ;;
esac
