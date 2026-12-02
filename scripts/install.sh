#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
umask 077
cargo build --release
mkdir -p "$HOME/.local/bin" "$HOME/.config/agent-v" "$HOME/.config/systemd/user"
install -m 755 target/release/agent-v "$HOME/.local/bin/agent-v"
install -m 644 systemd/agent-v.service "$HOME/.config/systemd/user/agent-v.service"
if [ ! -e "$HOME/.config/agent-v/telegram.env" ]; then
    install -m 600 config/telegram.env.example "$HOME/.config/agent-v/telegram.env"
fi
systemctl --user daemon-reload
printf '%s\n' 'Đã cài binary và user service. Điền cấu hình cục bộ, sau đó chạy systemctl --user enable --now agent-v.service.'
