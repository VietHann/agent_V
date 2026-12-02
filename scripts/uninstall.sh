#!/bin/sh
set -eu
systemctl --user disable --now agent-v.service || true
rm -f "$HOME/.config/systemd/user/agent-v.service" "$HOME/.local/bin/agent-v"
systemctl --user daemon-reload
printf '%s\n' 'Đã gỡ service và binary; cấu hình riêng được giữ lại.'
