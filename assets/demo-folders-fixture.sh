#!/usr/bin/env bash
# The demo tape's workspace: the playground after round 1, snapshot taken before it, and a
# stand-in herdr whose agent applies the review a moment after the send.
set -euo pipefail

BIN="$1"
D="${2:-/tmp/herdr-diff-reviewer-folders}"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
W="$D/recipe-box"
TOOLS="$D/tools"

rm -rf "$D"
mkdir -p "$TOOLS" "$D/state"
export HERDR_PLUGIN_STATE_DIR="$D/state"
bash "$ROOT/scripts/playground.sh" setup "$W" >/dev/null

# The snapshot: one pane open before the agent's first round, then quit.
(sleep 2; printf q) | env -u HERDR_WORKSPACE_ID -u HERDR_PANE_ID -u HERDR_SOCKET_PATH \
  HERDR_BIN_PATH=false script -q /dev/null bash -c "stty cols 100 rows 30; cd '$W'; exec '$BIN'" \
  >/dev/null
test -n "$(ls "$D/state/shadow")"
bash "$ROOT/scripts/playground.sh" round1 "$W" >/dev/null

# The agent's answer to the review: the spec's limit and its check in the route.
cat >"$TOOLS/agent-fix" <<EOF
#!/usr/bin/env bash
set -euo pipefail
cat >>"$W/docs/specs/favorites.md" <<'MD'

## Limits
- At most 500 favorites per user; the 501st returns 409.
MD
perl -pi -e 's/^    user.favorites.add\(recipe_id\)/    if len(user.favorites) >= 500:\n        raise Conflict("favorites limit")\n    user.favorites.add(recipe_id)/' \
  "$W/services/api/app/routes.py"
EOF
chmod +x "$TOOLS/agent-fix"

cat >"$TOOLS/mock-herdr" <<'EOF'
#!/usr/bin/env bash
case "${1:-} ${2:-}" in
  "agent list")
    printf '%s\n' '{"result":{"agents":[{"agent":"claude","agent_status":"idle","pane_id":"demo:p1","tab_id":"demo:t1","workspace_id":"demo"}]}}'
    ;;
  *) printf '%s\n' '{"result":{}}' ;;
esac
EOF
chmod +x "$TOOLS/mock-herdr"

# herdr's socket: every request answers ok, and a paste wakes the agent.
cat >"$TOOLS/mock-socket.py" <<'EOF'
import json, os, socket, subprocess, sys, threading

path, fix = sys.argv[1], sys.argv[2]
if os.path.exists(path):
    os.unlink(path)
server = socket.socket(socket.AF_UNIX)
server.bind(path)
server.listen()
while True:
    conn, _ = server.accept()
    line = conn.makefile().readline()
    request = json.loads(line or "{}")
    conn.sendall((json.dumps({"id": request.get("id"), "result": {}}) + "\n").encode())
    conn.close()
    if request.get("method") == "pane.send_text":
        threading.Timer(2.0, subprocess.run, args=([fix],)).start()
EOF

cat >"$TOOLS/demo-session" <<EOF
#!/usr/bin/env bash
set -euo pipefail
unset NO_COLOR HERDR_PANE_ID
SOCK=/tmp/hdr-folders-demo.sock
python3 "$TOOLS/mock-socket.py" "\$SOCK" "$TOOLS/agent-fix" &
trap 'kill \$! 2>/dev/null; rm -f "\$SOCK"' EXIT
sleep 0.3
cd "$W"
env HERDR_PLUGIN_STATE_DIR="$D/state" HERDR_BIN_PATH="$TOOLS/mock-herdr" HERDR_SOCKET_PATH="\$SOCK" \
  HERDR_WORKSPACE_ID=demo \
  "$BIN"
EOF
chmod +x "$TOOLS/demo-session"
