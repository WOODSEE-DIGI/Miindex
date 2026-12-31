#!/usr/bin/env bash
# Map miindex.local -> 127.0.0.1 in /etc/hosts so the local web UI is reachable
# as http://miindex.local:18765 in any browser (Chrome, Firefox, Safari, Edge).
set -euo pipefail
HOSTS="/etc/hosts"
LINE="127.0.0.1 miindex.local"

if grep -Eq '^[[:space:]]*127\.0\.0\.1[[:space:]]+.*\bmiindex\.local\b' "$HOSTS" 2>/dev/null; then
  echo "miindex.local already mapped in $HOSTS"
  exit 0
fi

if [ ! -w "$HOSTS" ]; then
  echo "Cannot write $HOSTS without admin rights. Add this line manually:"
  echo "  $LINE"
  exit 0
fi

BACKUP="${HOSTS}.miindex-bak-$(date +%Y%m%d%H%M%S)"
cp -p "$HOSTS" "$BACKUP"
printf '\n# Miindex local web UI\n%s\n' "$LINE" >> "$HOSTS"
echo "Added '$LINE' to $HOSTS (backup: $BACKUP)"
