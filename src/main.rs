mod health;
mod chatgpt;
mod intent;
mod telegram;
mod update;
mod engine;
mod tasks;
mod discovery;
mod store;
mod metrics;
mod mcp;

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

async fn resolve(text: &str,last_ai:&mut Option<std::time::Instant>)->Result<Vec<Intent>,String>{
    if intent::recall_request(text){
        return store::persistent_recall(text).ok_or_else(||"Không có yêu cầu giám sát gần đây được phép đọc lại. Hãy nêu chỉ số cần kiểm tra.".into());
    }
    let plan=intent::local_plan(text);
    if !plan.is_empty(){return Ok(plan);}
    if text.trim().starts_with("/p_"){
        if !store::aliases_enabled(){return Ok(Vec::new());}
        return Ok(engine::plugins().ok().and_then(|p|p.resolve(text)).into_iter().collect());
    }
    if !text.starts_with('/') && std::env::var("AGENT_V_GPT").as_deref()==Ok("1"){
        if last_ai.is_some_and(|t|t.elapsed()<Duration::from_secs(15)){return Err("Vui lòng thử lại sau 15 giây.".into());}
        *last_ai=Some(std::time::Instant::now());
        return chatgpt::classify(text).await.map_err(|e|e.to_string());
    }
    Ok(Vec::new())
}

async fn run(bot: Bot, owner: i64) {
    let mut offset = None;
    let mut retry = 1;
    let mut last_ai = None;
    let mut journal=tasks::Journal::open().ok();
    let mut last_rejected: Option<std::time::Instant> = None;
    let mut polling_ready = false;
    loop {
        match bot.updates(offset).await {
            Ok(mut updates) => {
                retry = 1;
                if !polling_ready {
                    eprintln!("Telegram: polling đang hoạt động.");
                    polling_ready = true;
                }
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
                        if last_rejected.is_none_or(|t| t.elapsed() >= Duration::from_secs(30)) {
                            eprintln!("Telegram: bỏ qua tin nhắn không đáp ứng xác thực (ID, chat riêng, hoặc thời gian).");
                            last_rejected = Some(std::time::Instant::now());
                        }
                        continue;
                    }
                    let Some(text) = message.text else { continue };
                    if text.len() > 2048 { continue; }
                    let plan=resolve(&text,&mut last_ai).await;
                    let (response,id,menu,observed)=match plan{
                        Ok(plan) if !plan.is_empty() && store::permitted(&plan)=>{
                            let id=journal.as_mut().map(|j|j.start(&plan));
                            let results=engine::collect(&plan).await;
                            if !store::permitted(&plan){
                                ("Quyền công cụ đã thay đổi; không gửi kết quả.".into(),id,false,Vec::new())
                            }else{
                                let response=engine::format_results(&results,store::detailed_response());
                                (response,id,plan==vec![Intent::Help],plan)
                            }
                        }
                        Ok(_)=>("Yêu cầu không được hỗ trợ hoặc tool bị tắt. Dùng /help.".into(),None,false,Vec::new()),
                        Err(e)=>(e,None,false,Vec::new()),
                    };
                    eprintln!("Telegram: đã nhận yêu cầu hợp lệ.");
                    let delivered=match bot.send(owner,&response,menu).await {
                        Ok(()) => { eprintln!("Telegram: đã gửi phản hồi."); true },
                        Err(error) => { eprintln!("{}", error.message()); false },
                    };
                    if !observed.is_empty(){store::observe(&observed,delivered);if delivered{store::transcript(&text,&response,&observed);}}
                    if !delivered{eprintln!("Không gửi được phản hồi Telegram.");}
                    if let (Some(j),Some(id))=(journal.as_mut(),id){j.finish(&id,delivered);}
                }
            }
            Err(error) => {
                polling_ready = false;
                eprintln!("{}", error.message());
                eprintln!("Telegram chưa khả dụng; thử lại sau.");
                tokio::time::sleep(Duration::from_secs(retry)).await;
                retry = (retry * 2).min(60);
            }
        }
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::process::ExitCode {
    let args:Vec<String>=std::env::args().skip(1).collect();
    let arg = args.first().cloned();
    if matches!(arg.as_deref(), Some("--telegram-check" | "--telegram-test")) {
        let fail = |message: &str| { println!("{message}"); std::process::ExitCode::FAILURE };
        if args.len() != 1 { return fail("Tham số không hợp lệ."); }
        let Ok(token) = std::env::var("TELEGRAM_BOT_TOKEN") else { return fail("Chưa có Bot Token."); };
        let Some(owner) = std::env::var("TELEGRAM_OWNER_ID").ok().and_then(|v| v.parse::<i64>().ok()).filter(|v| *v > 0) else { return fail("Telegram User ID không hợp lệ."); };
        let Ok(bot) = Bot::new(&token) else { return fail("Bot Token không đúng định dạng."); };
        let (username, webhook) = match bot.probe().await {
            Ok(info) => info, Err(error) => return fail(error.message()),
        };
        if webhook { return fail("Bot đang dùng webhook; polling không hoạt động. Dùng bot riêng hoặc gỡ webhook tại ứng dụng quản lý bot."); }
        if arg.as_deref() == Some("--telegram-test") {
            if let Err(error) = bot.send(owner, "Agent V: kiểm tra gửi tin nhắn thành công. Hãy gửi /help để thử nhận và phản hồi.", false).await {
                return fail(error.message());
            }
            println!("Đã gửi tin thử đến tài khoản cấu hình. Hãy gửi /help trong Telegram để kiểm tra polling.");
        } else {
            println!("Token hợp lệ: @{username}. Không có webhook. Gửi /start cho bot, sau đó thử gửi tin kiểm tra.");
        }
        return std::process::ExitCode::SUCCESS;
    }
    if arg.as_deref()==Some("--gpt-validate-context"){
        if args.len()!=1{return std::process::ExitCode::FAILURE;}
        return match chatgpt::validate_context_local(){Ok(())=>std::process::ExitCode::SUCCESS,Err(e)=>{eprintln!("{e}");std::process::ExitCode::FAILURE}};
    }
    if arg.as_deref()==Some("--ai-summary-preview"){
        let result=match args.get(1).map(String::as_str){
            Some("health") if args.len()==2=>store::ai_health_summary().await,
            Some("history") if args.len()==2=>store::ai_history_summary(),
            _=>return std::process::ExitCode::FAILURE
        };
        return match result{Ok(s)=>{println!("{s}");std::process::ExitCode::SUCCESS},Err(_)=>{eprintln!("Không có dữ liệu tổng hợp được phép.");std::process::ExitCode::FAILURE}};
    }
    if arg.as_deref()==Some("--assessment-preview"){
        if args.len()!=2{return std::process::ExitCode::FAILURE;}
        return match engine::assessment_preview(&args[1]){Ok(s)=>{println!("{s}");std::process::ExitCode::SUCCESS},Err(e)=>{eprintln!("{e}");std::process::ExitCode::FAILURE}};
    }
    if arg.as_deref()==Some("--assess-local"){
        if args.len()!=3{return std::process::ExitCode::FAILURE;}
        return match engine::assess_local(&args[2],&args[1]).await{Ok(s)=>{println!("{s}");std::process::ExitCode::SUCCESS},Err(e)=>{eprintln!("{e}");std::process::ExitCode::FAILURE}};
    }
    if arg.as_deref()==Some("--read-local"){
        if args.len()!=2{eprintln!("Cần một yêu cầu giám sát");return std::process::ExitCode::FAILURE;}
        return match engine::local_read(&args[1]).await{Ok(s)=>{println!("{s}");std::process::ExitCode::SUCCESS},Err(e)=>{eprintln!("{e}");std::process::ExitCode::FAILURE}};
    }
    if matches!(arg.as_deref(),Some("--alert-settings"|"--alert-set"|"--alert-events")){
        return match metrics::command(&args){Ok(s)=>{println!("{s}");std::process::ExitCode::SUCCESS},Err(_)=>{eprintln!("Không đọc hoặc lưu được cảnh báo.");std::process::ExitCode::FAILURE}};
    }
    if matches!(arg.as_deref(),Some("--mcp-config-json"|"--mcp-reset-visibility"|"--mcp-config"|"--mcp-disable"|"--mcp-status"|"--mcp-probe"|"--mcp-visible"|"--mcp-tool-visible")){
        return match mcp::command(&args).await{Ok(s)=>{println!("{s}");std::process::ExitCode::SUCCESS},Err(_)=>{eprintln!("MCP: kết nối hoặc cấu hình không hợp lệ; kiểm tra server cục bộ.");std::process::ExitCode::FAILURE}};
    }
    if matches!(arg.as_deref(),Some("--schedule-edit"|"--task-edit"|"--task-detail"|"--conversation-page"|"--conversation-delete"|"--backup-delete"|"--schedule-json"|"--data-inventory"|"--backup-list"|"--backup-check"|"--schedule-pause"|"--schedule-resume"|"--data-check"|"--queue-json"|"--policy-json"|"--aliases"|"--aliases-status"|"--plan-preview"|"--plan-add"|"--conversation-summary"|"--task-progress"|"--task-after"|"--task-pause"|"--task-resume"|"--memory-status"|"--data-import-legacy"|"--legacy-history"|"--data-restore-history"|"--conversation"|"--conversation-search"|"--conversation-clear"|"--transcript"|"--response-style"|"--queue-events"|"--schedule-list"|"--schedule-add"|"--schedule-remove"|"--queue"|"--task-add"|"--task-cancel"|"--task-retry"|"--policy"|"--policy-set"|"--history"|"--memory"|"--memory-clear"|"--data-prune"|"--data-export"|"--data-backup")){
        return match store::command(&args){Ok(s)=>{println!("{s}");std::process::ExitCode::SUCCESS},Err(_)=>{eprintln!("Lệnh dữ liệu/tác vụ thất bại. Kiểm tra tham số, quyền file và docs/REQUIREMENTS.md.");std::process::ExitCode::FAILURE}};
    }
    if matches!(arg.as_deref(),Some("--plugin-json"|"--plugin-preview"|"--plugin-check"|"--plugin-set"|"--plugin-remove")){
        return match engine::plugin_command(&args){Ok(s)=>{println!("{s}");std::process::ExitCode::SUCCESS},Err(e)=>{eprintln!("{e}");std::process::ExitCode::FAILURE}};
    }
    if arg.as_deref()==Some("--gpt-status"){
        return match chatgpt::profile_status(){Ok(s)=>{println!("{s}");std::process::ExitCode::SUCCESS},Err(e)=>{eprintln!("{e}");std::process::ExitCode::FAILURE}};
    }
    if let Some(command @ ("--gpt-chat-context"|"--gpt-chat"|"--gpt-health-summary"|"--gpt-history-summary"|"--gpt-tool-preview"))=arg.as_deref(){
        return match chatgpt::local_ai(command).await{Ok(())=>std::process::ExitCode::SUCCESS,Err(e)=>{eprintln!("{e}");std::process::ExitCode::FAILURE}};
    }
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
    if arg.as_deref()==Some("--integration-info"){
        println!("{}",discovery::metadata());return std::process::ExitCode::SUCCESS;
    }
    if arg.as_deref()==Some("--integrations"){
        println!("{}",discovery::report());return std::process::ExitCode::SUCCESS;
    }
    if arg.as_deref()==Some("--tools"){
        println!("{}",engine::catalog());return std::process::ExitCode::SUCCESS;
    }
    if arg.as_deref()==Some("--plugins"){
        return match engine::plugins(){Ok(p)=>{println!("{}",p.list());std::process::ExitCode::SUCCESS},Err(e)=>{eprintln!("{e}");std::process::ExitCode::FAILURE}};
    }
    if arg.as_deref()==Some("--tasks"){
        return match tasks::list(){Ok(s)=>{println!("{s}");std::process::ExitCode::SUCCESS},Err(e)=>{eprintln!("{e}");std::process::ExitCode::FAILURE}};
    }
    if arg.as_deref() == Some("--about") {
        println!("Agent V {}\nCommit: {}\nKênh: {}\nUbuntu amd64 · Rust Core + GTK3\nPhạm vi: giám sát hệ thống và quản lý ứng dụng cục bộ\nPhát hành: https://github.com/VietHann/agent_V/releases\nMã nguồn: https://github.com/VietHann/agent_V", env!("CARGO_PKG_VERSION"), env!("AGENT_V_BUILD_SHA"), env!("AGENT_V_BUILD_CHANNEL"));
        return std::process::ExitCode::SUCCESS;
    }
    if arg.as_deref() == Some("--version") {
        println!("agent-v {}", env!("CARGO_PKG_VERSION"));
        return std::process::ExitCode::SUCCESS;
    }
    if arg.as_deref()==Some("--metrics"){
        match serde_json::to_string(&metrics::sample().await){Ok(s)=>println!("{s}"),Err(_)=>return std::process::ExitCode::FAILURE};
        return std::process::ExitCode::SUCCESS;
    }
    if arg.as_deref()==Some("--resource-history"){
        return match metrics::history(){Ok(s)=>{println!("{s}");std::process::ExitCode::SUCCESS},Err(_)=>{eprintln!("Không đọc được lịch sử tài nguyên.");std::process::ExitCode::FAILURE}};
    }
    if arg.as_deref() == Some("--status") {
        println!("{}", health::status().await);
        return std::process::ExitCode::SUCCESS;
    }
    let explicit_local=arg.as_deref()==Some("--local-service")&&args.len()==1;
    if arg.is_some()&&!explicit_local{
        eprintln!("Lệnh không được hỗ trợ.");return std::process::ExitCode::FAILURE;
    }
    let local_only=if explicit_local{true}else{
        match std::env::var("AGENT_V_MODE").as_deref(){
            Ok("local")=>true,Ok("telegram")|Err(std::env::VarError::NotPresent)=>false,
            _=>{eprintln!("AGENT_V_MODE phải là local hoặc telegram.");return std::process::ExitCode::FAILURE;}
        }
    };
    let _lock=match store::service_lock(){Ok(lock)=>lock,Err(_)=>{eprintln!("Không thể khóa service; kiểm tra instance đang chạy và thư mục dữ liệu.");return std::process::ExitCode::FAILURE;}};
    if local_only{
        let mut terminate=match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()){Ok(s)=>s,Err(_)=>return std::process::ExitCode::FAILURE};
        eprintln!("Agent V đang chạy cục bộ; không kết nối Telegram.");
        tokio::select!{_ = store::worker()=>{},_ = metrics::worker()=>{},_ = tokio::signal::ctrl_c()=>{},_ = terminate.recv()=>{}}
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
        _ = store::worker() => {},
        _ = metrics::worker() => {},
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
