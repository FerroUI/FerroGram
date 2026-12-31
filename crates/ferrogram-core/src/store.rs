//! Complete mutable Telegram workspace state & operations engine.

use crate::model::*;
use crate::sample_pdfs::progpu_architecture_pdf;
use crate::seed::{
    initial_activity_events, initial_chats, initial_folders, initial_users, initial_voice_call,
    FOLDER_ALL, FOLDER_ARCHIVED, FOLDER_DIRECT,
};
use crate::transport::TgUpdate;

/// Complete state of a FerroGram Telegram session.
#[derive(Clone, Debug)]
pub struct TelegramWorkspace {
    pub current_user: User,
    pub users: Vec<User>,
    pub folders: Vec<ChatFolder>,
    pub chats: Vec<Chat>,
    pub active_folder_id: FolderId,
    pub active_chat_id: ChatId,
    pub voice_call: VoiceCallState,
    pub connection_mode: ConnectionMode,
    pub activity_log: Vec<ActivityEvent>,
    next_message_id: u64,
    next_chat_id: u64,
    next_event_id: u64,
    clock_minute: u32,
}

impl Default for TelegramWorkspace {
    fn default() -> Self {
        Self::new()
    }
}

impl TelegramWorkspace {
    /// Creates a freshly seeded demo workspace (enabled only via the Settings -> Demo Mode switch).
    pub fn new() -> Self {
        let users = initial_users();
        let current_user = users[0].clone();
        let folders = initial_folders();
        let chats = initial_chats();
        let activity_log = initial_activity_events();
        let voice_call = initial_voice_call();
        Self {
            current_user,
            users,
            folders,
            chats,
            active_folder_id: FOLDER_ALL,
            active_chat_id: ChatId(1001),
            voice_call,
            connection_mode: ConnectionMode::LocalWorkspace,
            activity_log,
            next_message_id: 200_000,
            next_chat_id: 2_000,
            next_event_id: 100,
            clock_minute: 31,
        }
    }

    /// Creates a clean, empty real-Telegram workspace with zero seeded demo data.
    /// Populated exclusively from live Telegram MTProto 2.0 dialogs, messages, and contacts.
    pub fn new_live_empty() -> Self {
        Self {
            current_user: User {
                id: UserId(0),
                first_name: "Telegram".to_string(),
                last_name: "User".to_string(),
                username: String::new(),
                phone: String::new(),
                bio: String::new(),
                avatar_color: 0xFF2AABEE,
                initials: "TG".to_string(),
                presence: PeerPresence::Recently,
                is_verified: false,
                is_premium: false,
                is_bot: false,
                has_story: false,
                mutual_groups: 0,
            },
            users: Vec::new(),
            folders: vec![
                ChatFolder {
                    id: FOLDER_ALL,
                    name: "All Chats".to_string(),
                    badge: "ALL".to_string(),
                    include_archived: false,
                },
                ChatFolder {
                    id: FOLDER_ARCHIVED,
                    name: "Archived".to_string(),
                    badge: "ARC".to_string(),
                    include_archived: true,
                },
            ],
            chats: Vec::new(),
            active_folder_id: FOLDER_ALL,
            active_chat_id: ChatId(0),
            voice_call: VoiceCallState {
                active: false,
                chat_id: ChatId(0),
                title: "Voice Stage".to_string(),
                elapsed_secs: 0,
                self_muted: true,
                self_deafened: false,
                screen_sharing: false,
                participants: Vec::new(),
            },
            connection_mode: ConnectionMode::Disconnected,
            activity_log: Vec::new(),
            next_message_id: 1,
            next_chat_id: 1,
            next_event_id: 1,
            clock_minute: 0,
        }
    }

    fn next_timestamp(&mut self) -> String {
        let hour = 17 + (self.clock_minute / 60) % 7;
        let minute = self.clock_minute % 60;
        self.clock_minute += 1;
        format!("{hour:02}:{minute:02}")
    }

    pub fn push_event(
        &mut self,
        protocol: impl Into<String>,
        category: impl Into<String>,
        summary: impl Into<String>,
        latency_ms: u32,
        status: impl Into<String>,
    ) {
        self.next_event_id += 1;
        let ts = format!("17:{:02}:{:02}", (30 + self.next_event_id / 60) % 60, self.next_event_id % 60);
        self.activity_log.insert(
            0,
            ActivityEvent {
                id: self.next_event_id,
                timestamp: ts,
                protocol: protocol.into(),
                category: category.into(),
                summary: summary.into(),
                latency_ms,
                status: status.into(),
            },
        );
        if self.activity_log.len() > 200 {
            self.activity_log.truncate(200);
        }
    }

    /// Returns total unread message count across non-archived chats.
    pub fn total_unread(&self) -> u32 {
        self.chats
            .iter()
            .filter(|c| !c.is_archived)
            .map(|c| c.unread_count)
            .sum()
    }

    /// Looks up a chat by ID.
    pub fn chat(&self, id: ChatId) -> Option<&Chat> {
        self.chats.iter().find(|c| c.id == id)
    }

    /// Mutable lookup of a chat by ID.
    pub fn chat_mut(&mut self, id: ChatId) -> Option<&mut Chat> {
        self.chats.iter_mut().find(|c| c.id == id)
    }

    /// Returns chats matching a folder and optional filter query, pinned first.
    pub fn filtered_chats(&self, folder_id: FolderId, query: &str) -> Vec<&Chat> {
        let q = query.trim().to_ascii_lowercase();
        let include_archived = self
            .folders
            .iter()
            .find(|f| f.id == folder_id)
            .is_some_and(|f| f.include_archived);

        let mut list: Vec<&Chat> = self
            .chats
            .iter()
            .filter(|chat| {
                if include_archived {
                    chat.is_archived
                } else {
                    !chat.is_archived
                        && (folder_id == FOLDER_ALL || chat.folder_ids.contains(&folder_id))
                }
            })
            .filter(|chat| {
                if q.is_empty() {
                    return true;
                }
                chat.title.to_ascii_lowercase().contains(&q)
                    || chat.username.to_ascii_lowercase().contains(&q)
                    || chat.last_preview().to_ascii_lowercase().contains(&q)
                    || chat
                        .topics
                        .iter()
                        .any(|t| t.title.to_ascii_lowercase().contains(&q))
            })
            .collect();

        list.sort_by(|a, b| {
            b.is_pinned
                .cmp(&a.is_pinned)
                .then_with(|| b.unread_count.cmp(&a.unread_count))
                .then_with(|| a.id.cmp(&b.id))
        });
        list
    }

    /// Selects a chat, clears its unread count, and optionally selects a forum topic.
    pub fn select_chat(&mut self, chat_id: ChatId, topic_id: Option<TopicId>) {
        self.active_chat_id = chat_id;
        if let Some(chat) = self.chat_mut(chat_id) {
            chat.active_topic_id = topic_id;
            chat.unread_count = 0;
            chat.unread_mentions = 0;
            if let Some(tid) = topic_id {
                if let Some(topic) = chat.topics.iter_mut().find(|t| t.id == tid) {
                    topic.unread_count = 0;
                }
            }
        }
    }

    /// Persists an unsent draft message for a chat.
    pub fn set_draft(&mut self, chat_id: ChatId, draft: String) {
        if let Some(chat) = self.chat_mut(chat_id) {
            chat.draft = draft;
        }
    }

    /// Sends a new outgoing text/Markdown message (with optional reply, attachment, or schedule).
    pub fn send_message(
        &mut self,
        chat_id: ChatId,
        text: String,
        reply_to: Option<ReplyPreview>,
        attachment: Option<Attachment>,
        scheduled_label: Option<String>,
    ) -> Option<MessageId> {
        let trimmed = text.trim().to_string();
        if trimmed.is_empty() && attachment.is_none() {
            return None;
        }
        let timestamp = self.next_timestamp();
        self.next_message_id += 1;
        let msg_id = MessageId(self.next_message_id);

        let (topic_id, chat_kind, chat_title) = {
            let chat = self.chat(chat_id)?;
            (chat.active_topic_id, chat.kind.clone(), chat.title.clone())
        };

        let status = match scheduled_label {
            Some(when) => DeliveryStatus::Scheduled(when),
            None => DeliveryStatus::Read,
        };

        let msg = Message {
            id: msg_id,
            chat_id,
            topic_id,
            sender_id: self.current_user.id,
            sender_name: self.current_user.full_name(),
            sender_color: self.current_user.avatar_color,
            is_outgoing: true,
            timestamp: timestamp.clone(),
            text: trimmed.clone(),
            reply_to,
            forwarded_from: None,
            attachment,
            reactions: vec![],
            inline_keyboard: vec![],
            status,
            edited: false,
            pinned: false,
            views: matches!(chat_kind, ChatKind::Channel).then_some(1),
        };

        if let Some(chat) = self.chat_mut(chat_id) {
            chat.messages.push(msg);
            chat.draft.clear();
            if let Some(tid) = topic_id {
                if let Some(topic) = chat.topics.iter_mut().find(|t| t.id == tid) {
                    topic.last_message_preview = trimmed.chars().take(48).collect();
                    topic.last_timestamp = timestamp;
                }
            }
        }

        self.push_event(
            "Telegram",
            "Message",
            format!("Sent message to {chat_title}"),
            8,
            "SENT",
        );

        // If sent to @FerroBot or starts with a slash command, produce an instant smart bot reply.
        if matches!(chat_kind, ChatKind::Bot) || trimmed.starts_with('/') {
            self.handle_bot_command(chat_id, &trimmed);
        }

        Some(msg_id)
    }

    /// Handles built-in interactive bot slash commands and callback buttons.
    pub fn handle_bot_command(&mut self, chat_id: ChatId, command: &str) {
        let cmd = command.split_whitespace().next().unwrap_or("").to_ascii_lowercase();
        let (reply_text, attachment, keyboard) = match cmd.as_str() {
            "/start" | "/help" => (
                "**@FerroBot Commands**\n\n- `/code` — Generate a syntax-highlighted Rust snippet for **FerroText**\n- `/pdf` — Deliver a fresh multi-page **ProGPU** PDF report\n- `/poll` — Create a live interactive poll\n- `/stats` — Show live workspace metrics\n- `/ping` — Check ProGPU & transport latency".to_string(),
                None,
                vec![vec![
                    InlineButton { text: "🦀 /code".to_string(), callback_data: "bot:gen_code".to_string(), accent: true },
                    InlineButton { text: "⬒ /pdf".to_string(), callback_data: "bot:send_pdf".to_string(), accent: false },
                    InlineButton { text: "◆ /stats".to_string(), callback_data: "bot:stats".to_string(), accent: false },
                ]],
            ),
            "/code" | "bot:gen_code" => (
                "Generated a ready-to-edit **Declarative RSX Component** snippet — click **Open in FerroText** to customize it!".to_string(),
                Some(Attachment::CodeSnippet {
                    id: format!("bot-code-{}", self.next_message_id),
                    filename: "bot_component.rs".to_string(),
                    language: "rust".to_string(),
                    code: r##"use ferroui_view::prelude::*;

#[component(rerender)]
pub fn StatusBadge(label: String, online: bool) -> Element {
    let color = if online { "#22C55E" } else { "#94A3B8" };
    rsx! {
        Border { corner_radius: 10.0, background: color, padding: (8.0, 3.0),
            TextBlock { text: label, foreground: "White", font_size: 11.0 }
        }
    }
}
"##
                    .to_string(),
                    description: "Generated by @FerroBot for FerroText".to_string(),
                }),
                vec![],
            ),
            "/pdf" | "bot:send_pdf" => {
                let pdf = progpu_architecture_pdf();
                (
                    "Attached a live **3-page PDF 1.4 Architecture Report** — click **Open in PDF Viewer** to inspect vector pages, outline bookmarks, and full-text search!".to_string(),
                    Some(Attachment::PdfDocument {
                        id: format!("bot-pdf-{}", self.next_message_id),
                        title: pdf.title,
                        filename: pdf.filename,
                        page_count: pdf.page_count,
                        size_kb: ((pdf.bytes.len() / 1024).max(1)) as u32,
                        author: "FerroBot Generator".to_string(),
                        bytes: pdf.bytes,
                    }),
                    vec![],
                )
            }
            "/poll" | "bot:poll" => (
                "Created an instant interactive poll:".to_string(),
                Some(Attachment::Poll {
                    id: format!("bot-poll-{}", self.next_message_id),
                    question: "Favorite FerroGram Workspace Preset?".to_string(),
                    options: vec![
                        PollOption { text: "Developer IDE (Chat + FerroText + Inspector)".to_string(), votes: 12, chosen_by_me: false },
                        PollOption { text: "Telegram Classic (3-Column WinUI 3)".to_string(), votes: 9, chosen_by_me: false },
                        PollOption { text: "Document & PDF Studio".to_string(), votes: 7, chosen_by_me: false },
                        PollOption { text: "Focus Mode (Pinned Auto-Hide Tools)".to_string(), votes: 5, chosen_by_me: false },
                    ],
                    is_anonymous: false,
                    allows_multiple: false,
                    is_quiz: false,
                    correct_option: None,
                    explanation: None,
                    closed: false,
                }),
                vec![],
            ),
            "/stats" | "bot:stats" => {
                let total_msgs: usize = self.chats.iter().map(|c| c.messages.len()).sum();
                let total_chats = self.chats.len();
                let total_contacts = self.users.len();
                (
                    format!(
                        "### FerroGram Telemetry\n\n| Metric | Value |\n| :--- | ---: |\n| Conversations | **{total_chats}** |\n| Indexed Messages | **{total_msgs}** |\n| Contacts & Bots | **{total_contacts}** |\n| Unread Counter | **{}** |\n| Transport | `{}` |",
                        self.total_unread(),
                        self.connection_mode.short_label(),
                    ),
                    None,
                    vec![],
                )
            }
            "/ping" => (
                "◆ **Pong!** ProGPU command pipeline active · local dispatch `< 1 ms`.".to_string(),
                None,
                vec![],
            ),
            _ => {
                if !matches!(self.chat(chat_id).map(|c| &c.kind), Some(ChatKind::Bot)) {
                    return;
                }
                (
                    format!(
                        "Received: *\"{command}\"*. Use `/help`, `/code`, `/pdf`, `/poll`, or `/stats` — or click a quick button below!"
                    ),
                    None,
                    vec![vec![
                        InlineButton { text: "🦀 Generate Code".to_string(), callback_data: "bot:gen_code".to_string(), accent: true },
                        InlineButton { text: "◆ Workspace Stats".to_string(), callback_data: "bot:stats".to_string(), accent: false },
                    ]],
                )
            }
        };

        let ts = self.next_timestamp();
        self.next_message_id += 1;
        let msg_id = MessageId(self.next_message_id);
        let topic_id = self.chat(chat_id).and_then(|c| c.active_topic_id);

        if let Some(chat) = self.chat_mut(chat_id) {
            chat.messages.push(Message {
                id: msg_id,
                chat_id,
                topic_id,
                sender_id: UserId(7),
                sender_name: "FerroBot".to_string(),
                sender_color: 0xFF06B6D4,
                is_outgoing: false,
                timestamp: ts,
                text: reply_text,
                reply_to: None,
                forwarded_from: None,
                attachment,
                reactions: vec![],
                inline_keyboard: keyboard,
                status: DeliveryStatus::Read,
                edited: false,
                pinned: false,
                views: None,
            });
        }
        self.push_event("BotAPI", "Reply", format!("@FerroBot handled {cmd}"), 3, "OK");
    }

    /// Edits the text of an existing message.
    pub fn edit_message(&mut self, chat_id: ChatId, message_id: MessageId, new_text: String) -> bool {
        let trimmed = new_text.trim().to_string();
        if trimmed.is_empty() {
            return false;
        }
        if let Some(chat) = self.chat_mut(chat_id) {
            if let Some(msg) = chat.messages.iter_mut().find(|m| m.id == message_id) {
                msg.text = trimmed;
                msg.edited = true;
                self.push_event("Telegram", "Edit", format!("Edited message #{}", message_id.0), 4, "OK");
                return true;
            }
        }
        false
    }

    /// Deletes a message from a chat.
    pub fn delete_message(&mut self, chat_id: ChatId, message_id: MessageId) -> bool {
        if let Some(chat) = self.chat_mut(chat_id) {
            let before = chat.messages.len();
            chat.messages.retain(|m| m.id != message_id);
            if chat.pinned_message_id == Some(message_id) {
                chat.pinned_message_id = None;
            }
            if chat.messages.len() < before {
                self.push_event("Telegram", "Delete", format!("Deleted message #{}", message_id.0), 2, "OK");
                return true;
            }
        }
        false
    }

    /// Pins or unpins a message in a chat.
    pub fn toggle_pin_message(&mut self, chat_id: ChatId, message_id: MessageId) -> bool {
        if let Some(chat) = self.chat_mut(chat_id) {
            let mut now_pinned = false;
            for msg in &mut chat.messages {
                if msg.id == message_id {
                    msg.pinned = !msg.pinned;
                    now_pinned = msg.pinned;
                } else {
                    msg.pinned = false;
                }
            }
            chat.pinned_message_id = now_pinned.then_some(message_id);
            self.push_event(
                "Telegram",
                "Pin",
                if now_pinned {
                    format!("Pinned message #{}", message_id.0)
                } else {
                    format!("Unpinned message #{}", message_id.0)
                },
                2,
                "OK",
            );
            return now_pinned;
        }
        false
    }

    /// Forwards a message into a target chat (defaults to Saved Messages if target == source).
    pub fn forward_message(
        &mut self,
        source_chat_id: ChatId,
        message_id: MessageId,
        target_chat_id: ChatId,
    ) -> Option<MessageId> {
        let orig = self
            .chat(source_chat_id)?
            .messages
            .iter()
            .find(|m| m.id == message_id)?
            .clone();
        let target_title = self.chat(target_chat_id)?.title.clone();
        let ts = self.next_timestamp();
        self.next_message_id += 1;
        let new_id = MessageId(self.next_message_id);

        let forwarded = Message {
            id: new_id,
            chat_id: target_chat_id,
            topic_id: self.chat(target_chat_id).and_then(|c| c.active_topic_id),
            sender_id: self.current_user.id,
            sender_name: self.current_user.full_name(),
            sender_color: self.current_user.avatar_color,
            is_outgoing: true,
            timestamp: ts,
            text: orig.text,
            reply_to: None,
            forwarded_from: Some(orig.sender_name),
            attachment: orig.attachment,
            reactions: vec![],
            inline_keyboard: vec![],
            status: DeliveryStatus::Read,
            edited: false,
            pinned: false,
            views: None,
        };
        if let Some(target) = self.chat_mut(target_chat_id) {
            target.messages.push(forwarded);
        }
        self.push_event(
            "Telegram",
            "Forward",
            format!("Forwarded message to {target_title}"),
            5,
            "SENT",
        );
        Some(new_id)
    }

    /// Toggles an emoji reaction on a message.
    pub fn toggle_reaction(&mut self, chat_id: ChatId, message_id: MessageId, emoji: &str) {
        if let Some(chat) = self.chat_mut(chat_id) {
            if let Some(msg) = chat.messages.iter_mut().find(|m| m.id == message_id) {
                if let Some(pos) = msg.reactions.iter().position(|r| r.emoji == emoji) {
                    if msg.reactions[pos].chosen_by_me {
                        msg.reactions[pos].chosen_by_me = false;
                        if msg.reactions[pos].count <= 1 {
                            msg.reactions.remove(pos);
                        } else {
                            msg.reactions[pos].count -= 1;
                        }
                    } else {
                        msg.reactions[pos].chosen_by_me = true;
                        msg.reactions[pos].count += 1;
                    }
                } else {
                    msg.reactions.push(Reaction {
                        emoji: emoji.to_string(),
                        count: 1,
                        chosen_by_me: true,
                    });
                }
            }
        }
    }

    /// Casts or retracts a vote on an interactive poll attachment.
    pub fn vote_poll(&mut self, chat_id: ChatId, message_id: MessageId, option_index: usize) {
        if let Some(chat) = self.chat_mut(chat_id) {
            if let Some(msg) = chat.messages.iter_mut().find(|m| m.id == message_id) {
                if let Some(Attachment::Poll {
                    options,
                    allows_multiple,
                    closed,
                    ..
                }) = &mut msg.attachment
                {
                    if *closed || option_index >= options.len() {
                        return;
                    }
                    let already = options[option_index].chosen_by_me;
                    if !*allows_multiple {
                        for opt in options.iter_mut() {
                            if opt.chosen_by_me {
                                opt.chosen_by_me = false;
                                opt.votes = opt.votes.saturating_sub(1);
                            }
                        }
                    }
                    if already && *allows_multiple {
                        options[option_index].chosen_by_me = false;
                        options[option_index].votes = options[option_index].votes.saturating_sub(1);
                    } else if !already {
                        options[option_index].chosen_by_me = true;
                        options[option_index].votes += 1;
                    }
                }
            }
        }
        self.push_event("Telegram", "Poll", format!("Updated poll vote on #{}", message_id.0), 2, "OK");
    }

    /// Marks a chat pinned/unpinned, muted/unmuted, or archived/unarchived.
    pub fn toggle_pin_chat(&mut self, chat_id: ChatId) {
        if let Some(chat) = self.chat_mut(chat_id) {
            chat.is_pinned = !chat.is_pinned;
        }
    }

    pub fn toggle_mute_chat(&mut self, chat_id: ChatId) {
        if let Some(chat) = self.chat_mut(chat_id) {
            chat.is_muted = !chat.is_muted;
        }
    }

    pub fn toggle_archive_chat(&mut self, chat_id: ChatId) {
        if let Some(chat) = self.chat_mut(chat_id) {
            chat.is_archived = !chat.is_archived;
            if chat.is_archived && !chat.folder_ids.contains(&FOLDER_ARCHIVED) {
                chat.folder_ids.push(FOLDER_ARCHIVED);
            }
        }
    }

    /// Creates a brand-new chat, group, or channel and activates it.
    pub fn create_chat(&mut self, title: String, kind: ChatKind, description: String) -> ChatId {
        self.next_chat_id += 1;
        let id = ChatId(self.next_chat_id);
        let initials: String = title
            .split_whitespace()
            .filter_map(|w| w.chars().next())
            .take(2)
            .collect::<String>()
            .to_uppercase();
        let initials = if initials.is_empty() {
            "FG".to_string()
        } else {
            initials
        };
        let handle = title
            .to_ascii_lowercase()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .collect::<String>();
        let palette = [0xFF2AABEE, 0xFF8B5CF6, 0xFF10B981, 0xFFF59E0B, 0xFFEC4899];
        let avatar_color = palette[(id.0 as usize) % palette.len()];

        let chat = Chat {
            id,
            kind: kind.clone(),
            title: title.clone(),
            username: format!("@{handle}"),
            description,
            avatar_color,
            initials,
            member_count: 1,
            online_count: 1,
            is_verified: false,
            is_pinned: false,
            is_muted: false,
            is_archived: false,
            unread_count: 0,
            unread_mentions: 0,
            draft: String::new(),
            folder_ids: vec![FOLDER_ALL, FOLDER_DIRECT],
            topics: vec![],
            active_topic_id: None,
            members: vec![],
            pinned_message_id: None,
            messages: vec![],
        };
        self.chats.insert(0, chat);
        self.active_chat_id = id;
        self.push_event(
            "Telegram",
            "Create",
            format!("Created {} \"{}\"", kind.label(), title),
            4,
            "OK",
        );
        id
    }

    /// Ensures a direct chat exists for a contact user and returns its ChatId.
    pub fn open_or_create_direct_chat(&mut self, user_id: UserId) -> ChatId {
        if user_id == self.current_user.id {
            return ChatId(1005); // Saved Messages
        }
        let Some(user) = self.users.iter().find(|u| u.id == user_id).cloned() else {
            return self.active_chat_id;
        };
        let handle = format!("@{}", user.username);
        if let Some(existing) = self
            .chats
            .iter()
            .find(|c| c.username.eq_ignore_ascii_case(&handle))
        {
            let id = existing.id;
            self.select_chat(id, None);
            return id;
        }
        let kind = if user.is_bot {
            ChatKind::Bot
        } else {
            ChatKind::Private
        };
        self.create_chat(user.full_name(), kind, user.bio)
    }

    /// Full-text search across every chat, message body, code snippet, PDF title, and Markdown note.
    pub fn search_all(&self, query: &str) -> Vec<SearchResult> {
        let q = query.trim().to_ascii_lowercase();
        let mut results = Vec::new();

        for chat in &self.chats {
            for msg in &chat.messages {
                let att_haystack = msg.attachment.as_ref().map(|a| match a {
                    Attachment::CodeSnippet { filename, language, code, description, .. } => {
                        format!("{filename} {language} {description} {code}")
                    }
                    Attachment::PdfDocument { title, filename, author, .. } => {
                        format!("{title} {filename} {author}")
                    }
                    Attachment::MarkdownArticle { title, subtitle, markdown, .. } => {
                        format!("{title} {subtitle} {markdown}")
                    }
                    Attachment::VoiceNote { transcript, .. } => {
                        transcript.clone().unwrap_or_default()
                    }
                    Attachment::Poll { question, options, .. } => {
                        let opts = options.iter().map(|o| o.text.as_str()).collect::<Vec<_>>().join(" ");
                        format!("{question} {opts}")
                    }
                    Attachment::PhotoCard { title, caption, .. } => format!("{title} {caption}"),
                    Attachment::LinkPreview { url, title, description, .. } => {
                        format!("{url} {title} {description}")
                    }
                });

                let matched = q.is_empty()
                    || msg.text.to_ascii_lowercase().contains(&q)
                    || msg.sender_name.to_ascii_lowercase().contains(&q)
                    || chat.title.to_ascii_lowercase().contains(&q)
                    || att_haystack
                        .as_ref()
                        .is_some_and(|h| h.to_ascii_lowercase().contains(&q));

                if matched {
                    let kind_badge = msg
                        .attachment
                        .as_ref()
                        .map(|a| a.kind_badge())
                        .unwrap_or("MSG")
                        .to_string();
                    let snippet_raw = if !msg.text.trim().is_empty() {
                        msg.text.replace('\n', " ")
                    } else {
                        att_haystack.unwrap_or_else(|| "Attachment".to_string())
                    };
                    let snippet: String = snippet_raw.chars().take(88).collect();
                    results.push(SearchResult {
                        chat_id: chat.id,
                        chat_title: chat.title.clone(),
                        message_id: msg.id,
                        sender_name: msg.sender_name.clone(),
                        snippet,
                        kind_badge,
                        timestamp: msg.timestamp.clone(),
                    });
                }
            }
        }
        results
    }

    /// Collects all shared PDFs, code snippets, Markdown articles, voice notes, polls, and pinned messages for a chat.
    pub fn collect_shared_artifacts(&self, chat_id: ChatId) -> Vec<SharedArtifact> {
        let Some(chat) = self.chat(chat_id) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for msg in &chat.messages {
            if msg.pinned {
                out.push(SharedArtifact {
                    id: format!("pin-{}", msg.id.0),
                    chat_id,
                    message_id: msg.id,
                    kind: ArtifactKind::Pinned,
                    title: format!("Pinned by {}", msg.sender_name),
                    subtitle: msg.text.lines().next().unwrap_or("Pinned").chars().take(54).collect(),
                    timestamp: msg.timestamp.clone(),
                });
            }
            if let Some(att) = &msg.attachment {
                match att {
                    Attachment::PdfDocument { id, title, filename, page_count, size_kb, .. } => {
                        out.push(SharedArtifact {
                            id: id.clone(),
                            chat_id,
                            message_id: msg.id,
                            kind: ArtifactKind::Pdf,
                            title: title.clone(),
                            subtitle: format!("{filename} · {page_count} pp · {size_kb} KB"),
                            timestamp: msg.timestamp.clone(),
                        });
                    }
                    Attachment::CodeSnippet { id, filename, language, code, .. } => {
                        let lines = code.lines().count();
                        out.push(SharedArtifact {
                            id: id.clone(),
                            chat_id,
                            message_id: msg.id,
                            kind: ArtifactKind::Code,
                            title: filename.clone(),
                            subtitle: format!("{language} · {lines} lines"),
                            timestamp: msg.timestamp.clone(),
                        });
                    }
                    Attachment::MarkdownArticle { id, title, author, read_minutes, .. } => {
                        out.push(SharedArtifact {
                            id: id.clone(),
                            chat_id,
                            message_id: msg.id,
                            kind: ArtifactKind::Article,
                            title: title.clone(),
                            subtitle: format!("{author} · {read_minutes} min read"),
                            timestamp: msg.timestamp.clone(),
                        });
                    }
                    Attachment::VoiceNote { id, duration_secs, .. } => {
                        out.push(SharedArtifact {
                            id: id.clone(),
                            chat_id,
                            message_id: msg.id,
                            kind: ArtifactKind::Voice,
                            title: format!("Voice note from {}", msg.sender_name),
                            subtitle: format!("0:{duration_secs:02}"),
                            timestamp: msg.timestamp.clone(),
                        });
                    }
                    Attachment::Poll { id, question, options, .. } => {
                        let votes: u32 = options.iter().map(|o| o.votes).sum();
                        out.push(SharedArtifact {
                            id: id.clone(),
                            chat_id,
                            message_id: msg.id,
                            kind: ArtifactKind::Poll,
                            title: question.clone(),
                            subtitle: format!("{votes} votes"),
                            timestamp: msg.timestamp.clone(),
                        });
                    }
                    Attachment::PhotoCard { id, title, width, height, .. } => {
                        out.push(SharedArtifact {
                            id: id.clone(),
                            chat_id,
                            message_id: msg.id,
                            kind: ArtifactKind::Media,
                            title: title.clone(),
                            subtitle: format!("{width}×{height}"),
                            timestamp: msg.timestamp.clone(),
                        });
                    }
                    Attachment::LinkPreview { url, title, .. } => {
                        out.push(SharedArtifact {
                            id: url.clone(),
                            chat_id,
                            message_id: msg.id,
                            kind: ArtifactKind::Link,
                            title: title.clone(),
                            subtitle: url.clone(),
                            timestamp: msg.timestamp.clone(),
                        });
                    }
                }
            }
        }
        out
    }

    /// Finds an attachment by its ID across all chats.
    pub fn find_attachment(&self, attachment_id: &str) -> Option<(ChatId, MessageId, Attachment)> {
        for chat in &self.chats {
            for msg in &chat.messages {
                if let Some(att) = &msg.attachment {
                    let id = match att {
                        Attachment::CodeSnippet { id, .. }
                        | Attachment::PdfDocument { id, .. }
                        | Attachment::MarkdownArticle { id, .. }
                        | Attachment::VoiceNote { id, .. }
                        | Attachment::Poll { id, .. }
                        | Attachment::PhotoCard { id, .. } => id.as_str(),
                        Attachment::LinkPreview { url, .. } => url.as_str(),
                    };
                    if id == attachment_id {
                        return Some((chat.id, msg.id, att.clone()));
                    }
                }
            }
        }
        None
    }

    /// Ingests real live updates returned by Telegram Bot API `getUpdates`.
    pub fn ingest_bot_api_updates(&mut self, updates: Vec<TgUpdate>) -> usize {
        let mut ingested = 0;
        let mut max_update_id = 0_i64;
        for upd in updates {
            max_update_id = max_update_id.max(upd.update_id);
            let Some(tg_msg) = upd.message.or(upd.edited_message).or(upd.channel_post) else {
                continue;
            };
            let chat_id = ChatId(tg_msg.chat.id.unsigned_abs().max(50_000));
            let title = tg_msg
                .chat
                .title
                .clone()
                .or_else(|| {
                    tg_msg.chat.first_name.as_ref().map(|f| {
                        match &tg_msg.chat.last_name {
                            Some(l) if !l.is_empty() => format!("{f} {l}"),
                            _ => f.clone(),
                        }
                    })
                })
                .unwrap_or_else(|| format!("Telegram #{}", tg_msg.chat.id));

            if self.chat(chat_id).is_none() {
                let initials: String = title
                    .split_whitespace()
                    .filter_map(|w| w.chars().next())
                    .take(2)
                    .collect::<String>()
                    .to_uppercase();
                let kind = match tg_msg.chat.chat_type.as_str() {
                    "channel" => ChatKind::Channel,
                    "supergroup" => ChatKind::Supergroup { is_forum: false },
                    "group" => ChatKind::Group,
                    _ => ChatKind::Private,
                };
                self.chats.insert(
                    0,
                    Chat {
                        id: chat_id,
                        kind,
                        title: title.clone(),
                        username: tg_msg
                            .chat
                            .username
                            .map(|u| format!("@{u}"))
                            .unwrap_or_else(|| format!("id:{}", tg_msg.chat.id)),
                        description: "Live Telegram Bot API chat".to_string(),
                        avatar_color: 0xFF0EA5E9,
                        initials: if initials.is_empty() { "TG".to_string() } else { initials },
                        member_count: 2,
                        online_count: 1,
                        is_verified: false,
                        is_pinned: false,
                        is_muted: false,
                        is_archived: false,
                        unread_count: 0,
                        unread_mentions: 0,
                        draft: String::new(),
                        folder_ids: vec![FOLDER_ALL],
                        topics: vec![],
                        active_topic_id: None,
                        members: vec![],
                        pinned_message_id: None,
                        messages: vec![],
                    },
                );
            }

            let sender_name = tg_msg
                .from
                .as_ref()
                .map(|u| u.first_name.clone())
                .unwrap_or_else(|| title.clone());
            let text = tg_msg
                .text
                .or(tg_msg.caption)
                .unwrap_or_else(|| "[Media update]".to_string());
            let msg_id = MessageId(tg_msg.message_id.unsigned_abs() + 900_000);
            let ts = self.next_timestamp();

            let is_active_chat = self.active_chat_id == chat_id;
            if let Some(chat) = self.chat_mut(chat_id) {
                if !chat.messages.iter().any(|m| m.id == msg_id) {
                    chat.messages.push(Message {
                        id: msg_id,
                        chat_id,
                        topic_id: None,
                        sender_id: UserId(tg_msg.from.as_ref().map(|u| u.id.unsigned_abs()).unwrap_or(99)),
                        sender_name,
                        sender_color: 0xFF38BDF8,
                        is_outgoing: false,
                        timestamp: ts,
                        text,
                        reply_to: None,
                        forwarded_from: None,
                        attachment: None,
                        reactions: vec![],
                        inline_keyboard: vec![],
                        status: DeliveryStatus::Read,
                        edited: false,
                        pinned: false,
                        views: None,
                    });
                    if !is_active_chat {
                        chat.unread_count += 1;
                    }
                    ingested += 1;
                }
            }
        }
        if let ConnectionMode::TelegramBotApi { last_update_id, .. } = &mut self.connection_mode {
            if max_update_id >= *last_update_id {
                *last_update_id = max_update_id + 1;
            }
        }
        if ingested > 0 {
            self.push_event(
                "BotAPI",
                "Sync",
                format!("Ingested {ingested} live update(s) from api.telegram.org"),
                42,
                "LIVE",
            );
        }
        ingested
    }

    /// Advances the active voice call timer and animates simulated speaking levels.
    pub fn tick_voice_call(&mut self) {
        if !self.voice_call.active {
            return;
        }
        self.voice_call.elapsed_secs += 1;
        let t = self.voice_call.elapsed_secs;
        for (i, p) in self.voice_call.participants.iter_mut().enumerate() {
            if p.user_id == self.current_user.id {
                p.is_muted = self.voice_call.self_muted;
                p.is_speaking = !self.voice_call.self_muted && (t % 3 == 0);
                p.audio_level = if p.is_speaking { 0.65 } else { 0.0 };
            } else if !p.is_muted {
                let phase = ((t as usize) + i * 2) % 5;
                p.is_speaking = phase < 2;
                p.audio_level = if p.is_speaking {
                    0.45 + ((t * 17 + (i as u32) * 31) % 50) as f32 / 100.0
                } else {
                    0.06
                };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::BotApiClient;

    #[test]
    fn seeded_workspace_has_rich_chats_topics_pdfs_and_code() {
        let ws = TelegramWorkspace::new();
        assert!(ws.chats.len() >= 10);
        assert!(ws.total_unread() > 0);

        let core_chat = ws.chat(ChatId(1001)).expect("FerroUI Core Dev chat");
        assert!(core_chat.kind.is_forum());
        assert_eq!(core_chat.topics.len(), 4);

        let artifacts = ws.collect_shared_artifacts(ChatId(1001));
        assert!(artifacts.iter().any(|a| a.kind == ArtifactKind::Pdf));
        assert!(artifacts.iter().any(|a| a.kind == ArtifactKind::Code));
        assert!(artifacts.iter().any(|a| a.kind == ArtifactKind::Poll));
        assert!(artifacts.iter().any(|a| a.kind == ArtifactKind::Voice));
    }

    #[test]
    fn embedded_pdfs_are_valid_pdf_1_4_documents() {
        let pdf = progpu_architecture_pdf();
        assert!(pdf.bytes.starts_with(b"%PDF-1.4"));
        let text = String::from_utf8_lossy(&pdf.bytes);
        assert!(text.contains("/Type /Catalog"));
        assert!(text.contains("/Type /Outlines"));
        assert!(text.contains("ProGPU Rendering Pipeline"));
        assert!(text.contains("%%EOF"));
        assert_eq!(pdf.page_count, 3);
    }

    #[test]
    fn send_edit_pin_react_forward_delete_and_poll_vote_work() {
        let mut ws = TelegramWorkspace::new();
        let msg_id = ws
            .send_message(ChatId(1001), "Testing **ProGPU** message!".to_string(), None, None, None)
            .expect("message id");
        assert!(ws.edit_message(ChatId(1001), msg_id, "Edited **ProGPU** message!".to_string()));
        assert!(ws.toggle_pin_message(ChatId(1001), msg_id));
        ws.toggle_reaction(ChatId(1001), msg_id, "⭐");
        let fwd_id = ws
            .forward_message(ChatId(1001), msg_id, ChatId(1005))
            .expect("forwarded");
        let saved = ws.chat(ChatId(1005)).unwrap();
        assert!(saved.messages.iter().any(|m| m.id == fwd_id && m.forwarded_from.is_some()));

        ws.vote_poll(ChatId(1001), MessageId(10004), 1);
        assert!(ws.delete_message(ChatId(1001), msg_id));
    }

    #[test]
    fn bot_commands_and_search_work() {
        let mut ws = TelegramWorkspace::new();
        let before = ws.chat(ChatId(1004)).unwrap().messages.len();
        ws.send_message(ChatId(1004), "/code".to_string(), None, None, None);
        let after = ws.chat(ChatId(1004)).unwrap().messages.len();
        assert_eq!(after, before + 2);

        let hits = ws.search_all("ProGPU");
        assert!(!hits.is_empty());
    }

    #[test]
    fn bot_api_json_parsing_and_update_ingestion() {
        let json = r#"{
            "ok": true,
            "result": [{
                "update_id": 77,
                "message": {
                    "message_id": 9,
                    "date": 1735580000,
                    "chat": { "id": 555123, "type": "private", "first_name": "Ada", "username": "adalovelace" },
                    "from": { "id": 555123, "is_bot": false, "first_name": "Ada" },
                    "text": "Hello from live Telegram Bot API!"
                }
            }]
        }"#;
        let updates = BotApiClient::parse_updates(json).expect("valid updates");
        assert_eq!(updates.len(), 1);
        let mut ws = TelegramWorkspace::new();
        assert_eq!(ws.ingest_bot_api_updates(updates), 1);
        assert!(!ws.search_all("live Telegram Bot API").is_empty());
    }
}
