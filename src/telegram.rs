use reqwest::{Client, redirect::Policy};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::Duration;

#[derive(Deserialize)]
struct Envelope<T> {
    ok: bool,
    result: Option<T>,
}

#[derive(Deserialize)]
pub struct Update {
    pub update_id: i64,
    pub message: Option<Message>,
}
#[derive(Deserialize)]
pub struct Message {
    pub chat: Chat,
    #[serde(rename="from")]
    pub sender: Option<Sender>,
    pub date: u64,
    pub text: Option<String>,
    pub forward_origin: Option<Value>,
}
#[derive(Deserialize)]
pub struct Chat {
    pub id: i64,
    #[serde(rename="type")]
    pub kind: String,
}
#[derive(Deserialize)]
pub struct Sender {
    pub id: i64,
    pub is_bot: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BotError {
    Network, Unauthorized, Forbidden, BadRequest, Conflict, RateLimited, Server, InvalidResponse,
}
impl BotError {
    fn status(code: u16) -> Self {
        match code {
            400 => Self::BadRequest, 401 => Self::Unauthorized, 403 => Self::Forbidden,
            409 => Self::Conflict, 429 => Self::RateLimited,
            500..=599 => Self::Server, _ => Self::InvalidResponse,
        }
    }
    pub fn message(self) -> &'static str {
        match self {
            Self::Network => "Telegram: lỗi mạng hoặc hết thời gian kết nối.",
            Self::Unauthorized => "Telegram: token không hợp lệ (401).",
            Self::Forbidden => "Telegram: bị từ chối (403); hãy mở bot và gửi /start.",
            Self::BadRequest => "Telegram: yêu cầu không hợp lệ (400); kiểm tra User ID và gửi /start.",
            Self::Conflict => "Telegram: xung đột polling hoặc webhook (409).",
            Self::RateLimited => "Telegram: quá nhiều yêu cầu (429).",
            Self::Server => "Telegram: máy chủ tạm thời lỗi.",
            Self::InvalidResponse => "Telegram: phản hồi không hợp lệ.",
        }
    }
}

pub struct Bot {
    client: Client,
    base: String,
}

impl Bot {
    pub fn new(token: &str) -> Result<Self, ()> {
        let (id, secret) = token.split_once(':').ok_or(())?;
        if id.is_empty() || !id.bytes().all(|b|b.is_ascii_digit())
            || secret.is_empty() || !secret.bytes().all(|b|b.is_ascii_alphanumeric() || b == b'_' || b == b'-') {
            return Err(());
        }
        let client = Client::builder().redirect(Policy::none()).no_proxy()
            .connect_timeout(Duration::from_secs(10)).timeout(Duration::from_secs(45))
            .build().map_err(|_| ())?;
        Ok(Self { client, base: format!("https://api.telegram.org/bot{token}/") })
    }

    async fn call<T: serde::de::DeserializeOwned>(&self, method: &str, payload: Value) -> Result<T,BotError> {
        // Never log reqwest errors, API descriptions, or URLs: they may contain credentials.
        let response = self.client.post(format!("{}{method}",self.base))
            .json(&payload).send().await.map_err(|_| BotError::Network)?;
        if !response.status().is_success() { return Err(BotError::status(response.status().as_u16())); }
        let envelope: Envelope<T> = response.json().await.map_err(|_| BotError::InvalidResponse)?;
        if !envelope.ok { return Err(BotError::InvalidResponse); }
        envelope.result.ok_or(BotError::InvalidResponse)
    }

    pub async fn probe(&self) -> Result<(String, bool),BotError> {
        let me: Value = self.call("getMe", json!({})).await?;
        let username = me["username"].as_str()
            .filter(|s| !s.is_empty() && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
            .ok_or(BotError::InvalidResponse)?;
        let hook: Value = self.call("getWebhookInfo", json!({})).await?;
        let configured = !hook["url"].as_str().ok_or(BotError::InvalidResponse)?.is_empty();
        Ok((username.to_owned(), configured))
    }

    pub async fn updates(&self, offset: Option<i64>) -> Result<Vec<Update>,BotError> {
        let mut payload = json!({"timeout":30,"limit":20,"allowed_updates":["message"]});
        if let Some(offset) = offset { payload["offset"] = json!(offset); }
        self.call("getUpdates",payload).await
    }

    pub async fn send(&self, owner: i64, text: &str, show_menu: bool) -> Result<(),BotError> {
        let mut payload = json!({"chat_id":owner,"text":text});
        if show_menu {
            payload["reply_markup"] = menu();
        }
        let _: Value = self.call("sendMessage",payload).await?;
        Ok(())
    }
}

fn menu() -> Value {
    json!({
        "keyboard":[["/status","/cpu","/ram"],["/battery","/temp","/swap"],["/load","/uptime","/help"]],
        "resize_keyboard":true,
        "is_persistent":true,
        "input_field_placeholder":"Chọn mục hoặc nhắn tiếng Việt"
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn safe_error_categories() {
        assert_eq!(BotError::status(401), BotError::Unauthorized);
        assert_eq!(BotError::status(409), BotError::Conflict);
        assert_eq!(BotError::status(429), BotError::RateLimited);
        assert_eq!(BotError::status(503), BotError::Server);
    }
    #[test]
    fn menu_contains_only_read_only_intents() {
        for row in menu()["keyboard"].as_array().unwrap() {
            for button in row.as_array().unwrap() {
                assert_ne!(crate::intent::parse(button.as_str().unwrap()),crate::intent::Intent::Unknown);
            }
        }
    }
}
