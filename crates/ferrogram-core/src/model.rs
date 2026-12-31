//! Telegram domain types used across FerroGram UI controls, TreeDataGrid views,
//! FerroDock panes, and live transport adapters.

use serde::{Deserialize, Serialize};

/// Unique identifier for a Telegram chat or channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ChatId(pub u64);

/// Unique identifier for a Telegram user or bot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct UserId(pub u64);

/// Unique identifier for a message within the workspace.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct MessageId(pub u64);

/// Unique identifier for a forum topic inside a supergroup.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct TopicId(pub u64);

/// Unique identifier for a chat folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct FolderId(pub u64);

/// Classification of a Telegram conversation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChatKind {
    Private,
    Group,
    Supergroup { is_forum: bool },
    Channel,
    Bot,
    SavedMessages,
    SecretChat { fingerprint: String },
}

impl ChatKind {
    /// Human-readable short badge label for TreeDataGrid and headers.
    pub fn label(&self) -> &'static str {
        match self {
            Self::Private => "Direct",
            Self::Group => "Group",
            Self::Supergroup { is_forum: true } => "Forum",
            Self::Supergroup { is_forum: false } => "Supergroup",
            Self::Channel => "Channel",
            Self::Bot => "Bot",
            Self::SavedMessages => "Cloud",
            Self::SecretChat { .. } => "Secret E2E",
        }
    }

    /// True if this chat supports forum topics.
    pub fn is_forum(&self) -> bool {
        matches!(self, Self::Supergroup { is_forum: true })
    }
}

/// Real-time presence state of a peer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PeerPresence {
    Online,
    Typing(String),
    RecordingVoice,
    Recently,
    LastSeen(String),
    Bot,
    Service,
}

impl PeerPresence {
    pub fn display_text(&self) -> String {
        match self {
            Self::Online => "online".to_string(),
            Self::Typing(action) => format!("typing ({action})..."),
            Self::RecordingVoice => "recording voice note...".to_string(),
            Self::Recently => "last seen recently".to_string(),
            Self::LastSeen(when) => format!("last seen {when}"),
            Self::Bot => "bot".to_string(),
            Self::Service => "service notifications".to_string(),
        }
    }

    pub fn is_online(&self) -> bool {
        matches!(self, Self::Online | Self::Typing(_) | Self::RecordingVoice)
    }
}

/// Role of a member inside a group or channel.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MemberRole {
    Owner,
    Admin(String),
    Member,
    Bot,
}

impl MemberRole {
    pub fn label(&self) -> &str {
        match self {
            Self::Owner => "Owner",
            Self::Admin(title) => title.as_str(),
            Self::Member => "Member",
            Self::Bot => "Bot",
        }
    }
}

/// A Telegram user, contact, or bot profile.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct User {
    pub id: UserId,
    pub first_name: String,
    pub last_name: String,
    pub username: String,
    pub phone: String,
    pub bio: String,
    pub avatar_color: u32,
    pub initials: String,
    pub presence: PeerPresence,
    pub is_verified: bool,
    pub is_premium: bool,
    pub is_bot: bool,
    pub has_story: bool,
    pub mutual_groups: u32,
}

impl User {
    pub fn full_name(&self) -> String {
        if self.last_name.is_empty() {
            self.first_name.clone()
        } else {
            format!("{} {}", self.first_name, self.last_name)
        }
    }
}

/// A member entry inside a group or supergroup.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatMember {
    pub user_id: UserId,
    pub name: String,
    pub username: String,
    pub initials: String,
    pub avatar_color: u32,
    pub role: MemberRole,
    pub presence: PeerPresence,
}

/// A forum topic thread inside a supergroup.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForumTopic {
    pub id: TopicId,
    pub title: String,
    pub icon_color: u32,
    pub icon_badge: String,
    pub unread_count: u32,
    pub is_pinned: bool,
    pub last_message_preview: String,
    pub last_timestamp: String,
}

/// A Telegram chat folder (filter tab).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatFolder {
    pub id: FolderId,
    pub name: String,
    pub badge: String,
    pub include_archived: bool,
}

/// A poll option with live vote counts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PollOption {
    pub text: String,
    pub votes: u32,
    pub chosen_by_me: bool,
}

/// Rich structured attachment carried by a Telegram message.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Attachment {
    CodeSnippet {
        id: String,
        filename: String,
        language: String,
        code: String,
        description: String,
    },
    PdfDocument {
        id: String,
        title: String,
        filename: String,
        page_count: usize,
        size_kb: u32,
        author: String,
        bytes: Vec<u8>,
    },
    MarkdownArticle {
        id: String,
        title: String,
        subtitle: String,
        author: String,
        read_minutes: u32,
        markdown: String,
    },
    VoiceNote {
        id: String,
        duration_secs: u32,
        waveform: Vec<f32>,
        transcript: Option<String>,
        listened: bool,
    },
    Poll {
        id: String,
        question: String,
        options: Vec<PollOption>,
        is_anonymous: bool,
        allows_multiple: bool,
        is_quiz: bool,
        correct_option: Option<usize>,
        explanation: Option<String>,
        closed: bool,
    },
    PhotoCard {
        id: String,
        title: String,
        caption: String,
        width: u32,
        height: u32,
        accent_hex: u32,
        secondary_hex: u32,
        badge: String,
    },
    LinkPreview {
        url: String,
        site_name: String,
        title: String,
        description: String,
    },
}

impl Attachment {
    pub fn kind_badge(&self) -> &'static str {
        match self {
            Self::CodeSnippet { .. } => "CODE",
            Self::PdfDocument { .. } => "PDF",
            Self::MarkdownArticle { .. } => "ARTICLE",
            Self::VoiceNote { .. } => "VOICE",
            Self::Poll { .. } => "POLL",
            Self::PhotoCard { .. } => "MEDIA",
            Self::LinkPreview { .. } => "LINK",
        }
    }
}

/// Interactive bot inline keyboard button.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InlineButton {
    pub text: String,
    pub callback_data: String,
    pub accent: bool,
}

/// Emoji reaction counter on a message.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reaction {
    pub emoji: String,
    pub count: u32,
    pub chosen_by_me: bool,
}

/// Delivery & read state of an outgoing message.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeliveryStatus {
    Sending,
    Sent,
    Read,
    Scheduled(String),
    Failed(String),
}

/// Compact quoted reply reference shown above a message body.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplyPreview {
    pub message_id: MessageId,
    pub sender_name: String,
    pub excerpt: String,
}

/// A single Telegram message inside a chat (and optionally a forum topic).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Message {
    pub id: MessageId,
    pub chat_id: ChatId,
    pub topic_id: Option<TopicId>,
    pub sender_id: UserId,
    pub sender_name: String,
    pub sender_color: u32,
    pub is_outgoing: bool,
    pub timestamp: String,
    pub text: String,
    pub reply_to: Option<ReplyPreview>,
    pub forwarded_from: Option<String>,
    pub attachment: Option<Attachment>,
    pub reactions: Vec<Reaction>,
    pub inline_keyboard: Vec<Vec<InlineButton>>,
    pub status: DeliveryStatus,
    pub edited: bool,
    pub pinned: bool,
    pub views: Option<u32>,
}

/// A Telegram chat, supergroup, channel, bot, or cloud thread.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Chat {
    pub id: ChatId,
    pub kind: ChatKind,
    pub title: String,
    pub username: String,
    pub description: String,
    pub avatar_color: u32,
    pub initials: String,
    pub member_count: u32,
    pub online_count: u32,
    pub is_verified: bool,
    pub is_pinned: bool,
    pub is_muted: bool,
    pub is_archived: bool,
    pub unread_count: u32,
    pub unread_mentions: u32,
    pub draft: String,
    pub folder_ids: Vec<FolderId>,
    pub topics: Vec<ForumTopic>,
    pub active_topic_id: Option<TopicId>,
    pub members: Vec<ChatMember>,
    pub pinned_message_id: Option<MessageId>,
    pub messages: Vec<Message>,
}

impl Chat {
    /// Returns the preview snippet shown in the chat list TreeDataGrid.
    pub fn last_preview(&self) -> String {
        if !self.draft.trim().is_empty() {
            return format!("Draft: {}", self.draft.trim());
        }
        let Some(msg) = self.messages.last() else {
            return "No messages yet".to_string();
        };
        let prefix = if msg.is_outgoing {
            "You: ".to_string()
        } else if matches!(
            self.kind,
            ChatKind::Group | ChatKind::Supergroup { .. }
        ) {
            format!("{}: ", msg.sender_name.split_whitespace().next().unwrap_or(&msg.sender_name))
        } else {
            String::new()
        };
        let body = if !msg.text.trim().is_empty() {
            first_line_clean(&msg.text)
        } else if let Some(att) = &msg.attachment {
            match att {
                Attachment::CodeSnippet { filename, language, .. } => {
                    format!("[Code] {filename} ({language})")
                }
                Attachment::PdfDocument { filename, page_count, .. } => {
                    format!("[PDF] {filename} ({page_count} pp.)")
                }
                Attachment::MarkdownArticle { title, .. } => format!("[Article] {title}"),
                Attachment::VoiceNote { duration_secs, .. } => {
                    format!("[Voice] 0:{duration_secs:02}")
                }
                Attachment::Poll { question, .. } => format!("[Poll] {question}"),
                Attachment::PhotoCard { title, .. } => format!("[Media] {title}"),
                Attachment::LinkPreview { title, .. } => format!("[Link] {title}"),
            }
        } else {
            "Attachment".to_string()
        };
        format!("{prefix}{body}")
    }

    pub fn last_timestamp(&self) -> String {
        self.messages
            .last()
            .map(|m| m.timestamp.clone())
            .unwrap_or_else(|| "Now".to_string())
    }

    /// Messages filtered by the active forum topic (if any).
    pub fn visible_messages(&self) -> Vec<&Message> {
        match self.active_topic_id {
            Some(topic) => self
                .messages
                .iter()
                .filter(|m| m.topic_id == Some(topic))
                .collect(),
            None => self.messages.iter().collect(),
        }
    }
}

fn first_line_clean(input: &str) -> String {
    let line = input
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with("```"))
        .unwrap_or("");
    let cleaned = line
        .trim_start_matches('#')
        .trim_start_matches('>')
        .trim()
        .replace("**", "")
        .replace('`', "");
    if cleaned.chars().count() > 54 {
        let short: String = cleaned.chars().take(53).collect();
        format!("{short}…")
    } else {
        cleaned
    }
}

/// Participant in an active Telegram group voice chat / call.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VoiceParticipant {
    pub user_id: UserId,
    pub name: String,
    pub initials: String,
    pub avatar_color: u32,
    pub is_speaking: bool,
    pub is_muted: bool,
    pub hand_raised: bool,
    pub audio_level: f32,
}

/// Live group voice chat stage state.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VoiceCallState {
    pub active: bool,
    pub chat_id: ChatId,
    pub title: String,
    pub elapsed_secs: u32,
    pub self_muted: bool,
    pub self_deafened: bool,
    pub screen_sharing: bool,
    pub participants: Vec<VoiceParticipant>,
}

/// Active transport / backend mode.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConnectionMode {
    Disconnected,
    LocalWorkspace,
    MtProtoConnecting {
        dc_id: u8,
        status: String,
    },
    MtProtoLive {
        dc_id: u8,
        user_name: String,
        username: String,
        phone: String,
    },
    TelegramBotApi {
        bot_token: String,
        bot_username: String,
        api_base: String,
        default_chat_id: String,
        connected: bool,
        last_update_id: i64,
    },
    MtProtoGateway {
        endpoint: String,
        phone_number: String,
        dc_id: u8,
        connected: bool,
    },
}

impl ConnectionMode {
    pub fn short_label(&self) -> String {
        match self {
            Self::Disconnected => "Sign in to Telegram".to_string(),
            Self::LocalWorkspace => "Demo Mode (Offline)".to_string(),
            Self::MtProtoConnecting { dc_id, status } => {
                format!("DC{dc_id} · {status}")
            }
            Self::MtProtoLive {
                dc_id,
                user_name,
                username,
                ..
            } => {
                if !username.is_empty() {
                    format!("Telegram DC{dc_id} · @{username}")
                } else {
                    format!("Telegram DC{dc_id} · {user_name}")
                }
            }
            Self::TelegramBotApi {
                bot_username,
                connected,
                ..
            } => {
                if *connected {
                    format!("Bot API · @{bot_username}")
                } else {
                    "Bot API (Disconnected)".to_string()
                }
            }
            Self::MtProtoGateway {
                dc_id, connected, ..
            } => {
                if *connected {
                    format!("MTProto DC{dc_id} · Live")
                } else {
                    format!("MTProto DC{dc_id} (Standby)")
                }
            }
        }
    }

    pub fn is_live_connected(&self) -> bool {
        matches!(
            self,
            Self::MtProtoLive { .. }
                | Self::TelegramBotApi {
                    connected: true,
                    ..
                }
                | Self::MtProtoGateway {
                    connected: true,
                    ..
                }
        )
    }
}

/// Telemetry log entry shown in the Activity & Network TreeDataGrid.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActivityEvent {
    pub id: u64,
    pub timestamp: String,
    pub protocol: String,
    pub category: String,
    pub summary: String,
    pub latency_ms: u32,
    pub status: String,
}

/// A search hit across chats, messages, code snippets, and PDFs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchResult {
    pub chat_id: ChatId,
    pub chat_title: String,
    pub message_id: MessageId,
    pub sender_name: String,
    pub snippet: String,
    pub kind_badge: String,
    pub timestamp: String,
}

/// Categorized shared artifact for the Chat Inspector TreeDataGrid.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ArtifactKind {
    Pdf,
    Code,
    Article,
    Voice,
    Poll,
    Media,
    Link,
    Pinned,
}

impl ArtifactKind {
    pub fn category_name(&self) -> &'static str {
        match self {
            Self::Pdf => "PDF Documents",
            Self::Code => "Code Snippets",
            Self::Article => "Markdown Notes & Articles",
            Self::Voice => "Voice Messages",
            Self::Poll => "Polls & Quizzes",
            Self::Media => "Shared Media",
            Self::Link => "Shared Links",
            Self::Pinned => "Pinned Messages",
        }
    }
}

/// A shared item extracted from a chat for quick opening in FerroDock tabs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharedArtifact {
    pub id: String,
    pub chat_id: ChatId,
    pub message_id: MessageId,
    pub kind: ArtifactKind,
    pub title: String,
    pub subtitle: String,
    pub timestamp: String,
}
