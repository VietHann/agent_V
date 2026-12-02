mod health;
mod chatgpt;
mod intent;
mod telegram;
mod update;

use std::time::{Duration, SystemTime, UNIX_EPOCH};
use intent::Intent;
use telegram::{Bot, Message};

fn authorized(message: &Message, owner: i64, now: u64) -> bool {
    message.chat.kind == "private"
        && message.chat.id == owner
        && message.sender.as_ref().is_some_and(|s| s.id == owner && !s.is_bot)
        && message.forward_origin.is_none()
        && message.date <= now.saturating_add(30)
        && now.saturating_sub(message.date) <= 180
}

async fn reply(text: &str, last_ai: &mut Option<std::time::Instant>) -> String {
    let mut selected = intent::parse(text);
    if selected == Intent::Unknown && !text.starts_with('/')
        && std::env::var("AGENT_V_GPT").as_deref() == Ok("1") {
        if last_ai.is_some_and(|t| t.elapsed() < Duration::from_secs(15)) {
            return "Vui lòng thử lại sau 15 giây.".into();
        }
        *last_ai = Some(std::time::Instant::now());
        match chatgpt::classify(text).await {
            Ok(i) => selected = i,
            Err(e) => return format!("GPT: {e}"),
        }
    }
    match selected {
        Intent::Help => intent::HELP.into(),
        Intent::Status => health::status().await,
        Intent::Memory => health::memory(),
        Intent::Cpu => health::cpu().await,
        Intent::Battery => health::battery(),
        Intent::Uptime => health::uptime(),
        Intent::Temperature => health::temperature(),
        Intent::Load => health::load(),
        Intent::Swap => health::swap(),
        Intent::Unknown => "Chưa hỗ trợ yêu cầu này. Dùng /help để xem chức năng.".into(),
    }
}

async fn run(bot: Bot, owner: i64) {
    let mut offset = None;
    let mut retry = 1;
    let mut last_ai = None;
    loop {
        match bot.updates(offset).await {
            Ok(mut updates) => {
                retry = 1;
                updates.sort_by_key(|u| u.update_id);
                for update in updates {
                    if offset.is_some_and(|n| update.update_id < n) {
                        continue;
                    }
                    offset = Some(update.update_id.saturating_add(1));
                    let Some(message) = update.message else { continue };
                    let now = SystemTime::now().duration_since(UNIX_EPOCH)
                        .unwrap_or_default().as_secs();
                    if !authorized(&message, owner, now) {
                        continue;
                    }
                    let Some(text) = message.text else { continue };
                    if text.len() > 2048 { continue; }
                    let response = reply(&text, &mut last_ai).await;
                    if bot.send(owner, &response, intent::parse(&text) == Intent::Help).await.is_err() {
                        eprintln!("Không gửi được phản hồi Telegram.");
                    }
                }
            }
            Err(()) => {
                eprintln!("Telegram chưa khả dụng; thử lại sau.");
                tokio::time::sleep(Duration::from_secs(retry)).await;
                retry = (retry * 2).min(60);
            }
        }
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::process::ExitCode {
    let arg = std::env::args().nth(1);
    if let Some(command @ ("--gpt-login" | "--gpt-models" | "--gpt-logout" | "--gpt-check")) = arg.as_deref() {
        return match chatgpt::local_command(command).await {
            Ok(()) => std::process::ExitCode::SUCCESS,
            Err(e) => { eprintln!("{e}"); std::process::ExitCode::FAILURE }
        };
    }
    if let Some(command @ ("--check-update" | "--update")) = arg.as_deref() {
        return match update::run(command == "--update").await {
            Ok(()) => std::process::ExitCode::SUCCESS,
            Err(e) => { eprintln!("Cập nhật: {e}"); std::process::ExitCode::FAILURE }
        };
    }
    if arg.as_deref() == Some("--gui") {
        let status = std::process::Command::new("/usr/bin/python3")
            .arg("/usr/share/agent-v/gui.py").status();
        return if status.is_ok_and(|s| s.success()) {
            std::process::ExitCode::SUCCESS
        } else {
            eprintln!("Không mở được GUI. Hãy cài gói Debian Agent V.");
            std::process::ExitCode::FAILURE
        };
    }
    if arg.as_deref() == Some("--version") {
        println!("agent-v {}", env!("CARGO_PKG_VERSION"));
        return std::process::ExitCode::SUCCESS;
    }
    if arg.as_deref() == Some("--status") {
        println!("{}", health::status().await);
        return std::process::ExitCode::SUCCESS;
    }
    let Ok(token) = std::env::var("TELEGRAM_BOT_TOKEN") else {
        eprintln!("Thiếu TELEGRAM_BOT_TOKEN.");
        return std::process::ExitCode::FAILURE;
    };
    let owner = std::env::var("TELEGRAM_OWNER_ID").ok()
        .and_then(|v| v.parse::<i64>().ok()).filter(|v| *v > 0);
    let Some(owner) = owner else {
        eprintln!("TELEGRAM_OWNER_ID phải là ID số dương.");
        return std::process::ExitCode::FAILURE;
    };
    let Ok(bot) = Bot::new(&token) else {
        eprintln!("Không thể khởi tạo Telegram client.");
        return std::process::ExitCode::FAILURE;
    };
    let mut terminate = match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
        Ok(signal) => signal,
        Err(_) => return std::process::ExitCode::FAILURE,
    };
    eprintln!("Agent V đang chạy; chế độ giám sát chỉ đọc.");
    tokio::select! {
        _ = run(bot, owner) => {},
        _ = tokio::signal::ctrl_c() => {},
        _ = terminate.recv() => {},
    }
    std::process::ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn message(chat: i64, sender: i64, kind: &str, date: u64) -> Message {
        serde_json::from_value(json!({
            "chat":{"id":chat,"type":kind},
            "from":{"id":sender,"is_bot":false},
            "date":date,"text":"/status"
        })).unwrap()
    }
    #[test]
    fn private_owner_only() {
        assert!(authorized(&message(42,42,"private",1000),42,1000));
        assert!(!authorized(&message(42,43,"private",1000),42,1000));
        assert!(!authorized(&message(42,42,"group",1000),42,1000));
        assert!(!authorized(&message(43,42,"private",1000),42,1000));
        assert!(!authorized(&message(42,42,"private",1000),42,1200));
        assert!(!authorized(&message(42,42,"private",2000),42,1000));
    }
    #[test]
    fn forwarded_and_bot_messages_rejected() {
        let mut m=message(42,42,"private",1000);
        m.forward_origin=Some(json!({"type":"user"}));
        assert!(!authorized(&m,42,1000));
        m.forward_origin=None;
        m.sender.as_mut().unwrap().is_bot=true;
        assert!(!authorized(&m,42,1000));
    }
}
