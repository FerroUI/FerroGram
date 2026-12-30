//! Live Telegram Bot API protocol models & cross-platform HTTP transport abstraction.
//!
//! Works identically on desktop (native HTTP) and browser (`window.fetch` via JS bridge)
//! without imposing any async runtime dependency on `ferrogram-core`.

use serde::{Deserialize, Serialize};
use std::rc::Rc;

/// HTTP verb for transport requests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HttpMethod {
    Get,
    Post,
}

/// Platform-independent HTTP request passed to the active host bridge.
#[derive(Clone, Debug)]
pub struct HttpRequest {
    pub method: HttpMethod,
    pub url: String,
    pub body_json: Option<String>,
}

/// Platform-independent HTTP response returned by the active host bridge.
#[derive(Clone, Debug)]
pub struct HttpResponse {
    pub status: u16,
    pub body: String,
}

/// Pluggable asynchronous HTTP fetcher implemented by desktop and browser hosts.
pub type HttpFetcher = Rc<dyn Fn(HttpRequest, Box<dyn FnOnce(Result<HttpResponse, String>)>)>;

/// Standard Telegram Bot API response envelope.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct TgApiResponse<T> {
    pub ok: bool,
    pub result: Option<T>,
    pub description: Option<String>,
    pub error_code: Option<i32>,
}

/// Telegram Bot API `User` object.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct TgUser {
    pub id: i64,
    pub is_bot: bool,
    pub first_name: String,
    #[serde(default)]
    pub last_name: Option<String>,
    #[serde(default)]
    pub username: Option<String>,
}

/// Telegram Bot API `Chat` object.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct TgChat {
    pub id: i64,
    #[serde(rename = "type")]
    pub chat_type: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub first_name: Option<String>,
    #[serde(default)]
    pub last_name: Option<String>,
}

/// Telegram Bot API `Message` object.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct TgMessage {
    pub message_id: i64,
    pub date: i64,
    pub chat: TgChat,
    #[serde(default)]
    pub from: Option<TgUser>,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub caption: Option<String>,
}

/// Telegram Bot API `Update` object returned by `getUpdates`.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct TgUpdate {
    pub update_id: i64,
    #[serde(default)]
    pub message: Option<TgMessage>,
    #[serde(default)]
    pub edited_message: Option<TgMessage>,
    #[serde(default)]
    pub channel_post: Option<TgMessage>,
}

/// Outgoing `sendMessage` request body.
#[derive(Clone, Debug, Serialize)]
pub struct TgSendMessagePayload {
    pub chat_id: String,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parse_mode: Option<String>,
}

/// Outgoing `sendPoll` request body.
#[derive(Clone, Debug, Serialize)]
pub struct TgSendPollPayload {
    pub chat_id: String,
    pub question: String,
    pub options: Vec<String>,
    pub is_anonymous: bool,
}

/// Helper for constructing Telegram Bot API requests.
#[derive(Clone, Debug)]
pub struct BotApiClient {
    pub api_base: String,
    pub token: String,
}

impl BotApiClient {
    pub fn new(api_base: impl Into<String>, token: impl Into<String>) -> Self {
        let base = api_base.into();
        let trimmed = base.trim_end_matches('/').to_string();
        Self {
            api_base: if trimmed.is_empty() {
                "https://api.telegram.org".to_string()
            } else {
                trimmed
            },
            token: token.into().trim().to_string(),
        }
    }

    pub fn method_url(&self, method: &str) -> String {
        format!("{}/bot{}/{}", self.api_base, self.token, method)
    }

    pub fn get_me_request(&self) -> HttpRequest {
        HttpRequest {
            method: HttpMethod::Get,
            url: self.method_url("getMe"),
            body_json: None,
        }
    }

    pub fn get_updates_request(&self, offset: i64) -> HttpRequest {
        let url = if offset > 0 {
            format!("{}?offset={offset}&limit=50&timeout=0", self.method_url("getUpdates"))
        } else {
            format!("{}?limit=50&timeout=0", self.method_url("getUpdates"))
        };
        HttpRequest {
            method: HttpMethod::Get,
            url,
            body_json: None,
        }
    }

    pub fn send_message_request(
        &self,
        chat_id: impl Into<String>,
        text: impl Into<String>,
    ) -> HttpRequest {
        let payload = TgSendMessagePayload {
            chat_id: chat_id.into(),
            text: text.into(),
            parse_mode: Some("Markdown".to_string()),
        };
        HttpRequest {
            method: HttpMethod::Post,
            url: self.method_url("sendMessage"),
            body_json: serde_json::to_string(&payload).ok(),
        }
    }

    pub fn send_poll_request(
        &self,
        chat_id: impl Into<String>,
        question: impl Into<String>,
        options: Vec<String>,
    ) -> HttpRequest {
        let payload = TgSendPollPayload {
            chat_id: chat_id.into(),
            question: question.into(),
            options,
            is_anonymous: false,
        };
        HttpRequest {
            method: HttpMethod::Post,
            url: self.method_url("sendPoll"),
            body_json: serde_json::to_string(&payload).ok(),
        }
    }

    pub fn parse_get_me(body: &str) -> Result<TgUser, String> {
        let parsed: TgApiResponse<TgUser> =
            serde_json::from_str(body).map_err(|e| format!("Invalid Telegram JSON: {e}"))?;
        if parsed.ok {
            parsed
                .result
                .ok_or_else(|| "Missing result in getMe response".to_string())
        } else {
            Err(parsed
                .description
                .unwrap_or_else(|| "Telegram API returned ok=false".to_string()))
        }
    }

    pub fn parse_updates(body: &str) -> Result<Vec<TgUpdate>, String> {
        let parsed: TgApiResponse<Vec<TgUpdate>> =
            serde_json::from_str(body).map_err(|e| format!("Invalid updates JSON: {e}"))?;
        if parsed.ok {
            Ok(parsed.result.unwrap_or_default())
        } else {
            Err(parsed
                .description
                .unwrap_or_else(|| "Telegram getUpdates failed".to_string()))
        }
    }
}
