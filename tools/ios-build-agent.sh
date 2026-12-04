#!/bin/zsh
# Runs ON THE MAC as a LaunchAgent in the logged-in user's desktop session
# (installed by `tools/deploy.sh ios-setup`). There the login keychain is
# unlocked, so code signing and Xcode's provisioning updates work without a
# password, unlike in an SSH session.
#
# launchd starts it whenever ~/.monterrey-deploy/queue is non-empty. Each request
# file holds TEAM=, DEVICE= and BUNDLE= lines; the build's output goes to
# ~/.monterrey-deploy/logs/<request>.log and its exit code to <request>.status.
set -uo pipefail
export PATH=/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin LANG=en_US.UTF-8
BASE=~/.monterrey-deploy
SCRIPT="${0:A:h}/ios-remote-install.sh"
mkdir -p "$BASE/logs"

value() { sed -n "s/^$1=//p" "$2" | head -1 }

for request in "$BASE"/queue/*(N.on); do
  id=${request:t}
  log="$BASE/logs/$id.log"
  team=$(value TEAM "$request")
  device=$(value DEVICE "$request")
  bundle=$(value BUNDLE "$request")
  rm -f "$request"
  if [[ -z $team || -z $device ]]; then
    print "request $id is missing TEAM or DEVICE" > "$log"
    print 2 > "$BASE/logs/$id.status"
    continue
  fi
  print "==> Build agent on $(hostname -s), desktop session (no password needed)" > "$log"
  zsh "$SCRIPT" "$team" "$device" "${bundle:-dev.monterrey.monterrey}" >> "$log" 2>&1
  print $? > "$BASE/logs/$id.status"
done

# Keep the last 20 builds' logs.
ls -1t "$BASE"/logs/*.log 2>/dev/null | tail -n +21 | while read -r old; do
  rm -f "$old" "${old%.log}.status"
done
