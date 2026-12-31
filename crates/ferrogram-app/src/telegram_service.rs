//! Real Telegram MTProto 2.0 Layer 222 application service & cross-platform host bridges.
//!
//! Bridges the pure-Rust Sans-IO [`MtProtoClient`] engine with:
//! - Browser WebSocket (`wss://*.web.telegram.org/apiws`, subprotocol `"binary"`) + `localStorage`
//! - Desktop TCP (`*:443`) + `~/.config/ferrogram/` persistent session storage
//! - Live QR Login (`auth.exportLoginToken` + `updateLoginToken` + DC migration),
//!   Phone + Country Code + OTP (`auth.sendCode` / `auth.signIn` / `auth.signUp`),
//!   2FA Cloud Password (SRP-6a `account.getPassword` / `auth.checkPassword`),
//!   and Bot Token MTProto login (`auth.importBotAuthorization`)
//! - Live Dialogs, Folders, Contacts, Chat History, Sending/Editing/Deleting Messages,
//!   Reactions, Polls, Global Search, Document Downloads (`upload.getFile` -> PDF/FerroText/Markdown),
//!   and Real-time Incoming `Updates`.

use crate::state::AppState;
use ferrogram_controls::OpenArtifactRequest;
use ferrogram_core::{
    Attachment, Chat, ChatFolder, ChatId, ChatKind, ConnectionMode, DeliveryStatus, FolderId,
    Message, MessageId, PeerPresence, PollOption, Reaction, ReplyPreview, SearchResult, User,
    UserId,
};
use ferrogram_mtproto::tl::{
    encode_account_get_password, encode_account_update_notify_settings, encode_auth_check_password,
    encode_auth_export_login_token, encode_auth_import_bot_authorization,
    encode_auth_import_login_token, encode_auth_log_out, encode_auth_send_code,
    encode_auth_sign_in, encode_auth_sign_up, encode_contacts_get_contacts,
    encode_folders_edit_peer_folders, encode_messages_delete_messages,
    encode_messages_edit_message, encode_messages_forward_messages,
    encode_messages_get_dialog_filters, encode_messages_get_dialogs, encode_messages_get_history,
    encode_messages_read_history, encode_messages_search_global, encode_messages_send_message,
    encode_messages_send_reaction, encode_messages_send_vote, encode_messages_toggle_dialog_pin,
    encode_messages_update_pinned_message, encode_upload_get_document_file, encode_users_get_self,
};
use ferrogram_mtproto::{
    base64url_encode, compute_srp_2fa, dc_endpoint, encode_qr, random_array, random_i64,
    InputPeer, MtProtoClient, MtProtoEvent, MtProtoSession, QrMatrix, RpcError, TlObject, TlValue,
};
use ferroui_base::ferro_thread_local;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use std::time::{SystemTime, UNIX_EPOCH};

const SESSION_STORAGE_KEY: &str = "ferrogram_mtproto_session_v1";

/// Optional compile-time API credentials injected via `FERROGRAM_API_ID` / `FERROGRAM_API_HASH`.
/// Respects Telegram ToS by never embedding another client's proprietary keys in source code.
pub fn build_default_api_credentials() -> (i32, String) {
    let api_id = option_env!("FERROGRAM_API_ID")
        .and_then(|s| s.trim().parse::<i32>().ok())
        .filter(|&id| id > 0)
        .unwrap_or(0);
    let api_hash = option_env!("FERROGRAM_API_HASH")
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    (api_id, api_hash)
}

// ============================================================================
// Platform Host Bridges (Socket, Storage, Clipboard/External URL)
// ============================================================================

/// Callbacks delivered on the UI thread by the platform socket implementation (WebSocket or TCP).
pub struct SocketCallbacks {
    pub on_open: Box<dyn Fn()>,
    pub on_bytes: Box<dyn Fn(Vec<u8>)>,
    pub on_error: Box<dyn Fn(String)>,
    pub on_close: Box<dyn Fn(String)>,
}

/// Platform transport bridge registered by `ferrogram-browser` (WebSocket) or `ferrogram-desktop` (TCP).
pub trait SocketBridge {
    fn open(&self, conn_id: u64, dc_id: i32, callbacks: SocketCallbacks);
    fn send(&self, conn_id: u64, bytes: Vec<u8>);
    fn close(&self, conn_id: u64);
}

/// Persistent key-value storage bridge (`localStorage` on browser, `~/.config/ferrogram/` on desktop).
pub trait StorageBridge {
    fn get(&self, key: &str) -> Option<String>;
    fn set(&self, key: &str, value: &str);
    fn remove(&self, key: &str);
}

/// Platform utility bridge (clipboard copy + opening external URLs like `https://my.telegram.org/apps`).
pub trait PlatformActions {
    fn copy_text(&self, text: &str);
    fn open_url(&self, url: &str);
}

ferro_thread_local! {
    static SOCKET_BRIDGE: RefCell<Option<Rc<dyn SocketBridge>>> = const { RefCell::new(None) };
    static STORAGE_BRIDGE: RefCell<Option<Rc<dyn StorageBridge>>> = const { RefCell::new(None) };
    static PLATFORM_ACTIONS: RefCell<Option<Rc<dyn PlatformActions>>> = const { RefCell::new(None) };
    static AUTO_CONNECT_MTPROTO: Cell<bool> = const { Cell::new(false) };
    static INITIAL_API_CREDS: RefCell<Option<(i32, String)>> = const { RefCell::new(None) };
}

pub fn set_socket_bridge(bridge: Rc<dyn SocketBridge>) {
    SOCKET_BRIDGE.with(|slot| *slot.borrow_mut() = Some(bridge));
}

pub fn set_storage_bridge(bridge: Rc<dyn StorageBridge>) {
    STORAGE_BRIDGE.with(|slot| *slot.borrow_mut() = Some(bridge));
}

pub fn set_platform_actions(actions: Rc<dyn PlatformActions>) {
    PLATFORM_ACTIONS.with(|slot| *slot.borrow_mut() = Some(actions));
}

/// Controls whether FerroGram eagerly performs the encrypted MTProto 2.0 DH handshake on boot
/// even before `api_id` is configured (enabled on live `https://` deployments, disabled on local
/// offline CI smoke hosts).
pub fn set_auto_connect_mtproto(enabled: bool) {
    AUTO_CONNECT_MTPROTO.with(|slot| slot.set(enabled));
}

/// Injects runtime initial Telegram API credentials (e.g. from `?api_id=...&api_hash=...`).
pub fn set_initial_api_credentials(api_id: i32, api_hash: String) {
    if api_id > 0 && !api_hash.trim().is_empty() {
        INITIAL_API_CREDS.with(|slot| *slot.borrow_mut() = Some((api_id, api_hash.trim().to_string())));
    }
}

pub fn storage_get(key: &str) -> Option<String> {
    STORAGE_BRIDGE.with(|slot| slot.borrow().as_ref().and_then(|s| s.get(key)))
}

pub fn storage_set(key: &str, value: &str) {
    STORAGE_BRIDGE.with(|slot| {
        if let Some(s) = slot.borrow().as_ref() {
            s.set(key, value);
        }
    });
}

pub fn storage_remove(key: &str) {
    STORAGE_BRIDGE.with(|slot| {
        if let Some(s) = slot.borrow().as_ref() {
            s.remove(key);
        }
    });
}

pub fn platform_copy_text(text: &str) {
    PLATFORM_ACTIONS.with(|slot| {
        if let Some(p) = slot.borrow().as_ref() {
            p.copy_text(text);
        }
    });
}

pub fn platform_open_url(url: &str) {
    PLATFORM_ACTIONS.with(|slot| {
        if let Some(p) = slot.borrow().as_ref() {
            p.open_url(url);
        }
    });
}

fn has_socket_bridge() -> bool {
    SOCKET_BRIDGE.with(|slot| slot.borrow().is_some())
}

// ============================================================================
// Authentication & Live Session State Types
// ============================================================================

/// High-level real Telegram authentication state machine displayed by `LoginView` and `SettingsView`.
#[derive(Clone, Debug)]
pub enum TelegramAuthState {
    Disconnected,
    Connecting {
        dc_id: i32,
        phase: String,
    },
    ReadyToSignIn {
        dc_id: i32,
    },
    QrCodePending {
        url: String,
        matrix: QrMatrix,
        expires_at: i64,
        dc_id: i32,
    },
    PhoneCodeSent {
        phone: String,
        phone_code_hash: String,
        code_type: String,
        timeout: i32,
        dc_id: i32,
    },
    PasswordRequired {
        hint: String,
        srp_id: i64,
        g: i32,
        p: Vec<u8>,
        salt1: Vec<u8>,
        salt2: Vec<u8>,
        srp_b: Vec<u8>,
        dc_id: i32,
    },
    SignUpRequired {
        phone: String,
        phone_code_hash: String,
        dc_id: i32,
    },
    Authorized {
        user_id: i64,
        name: String,
        handle: String,
        phone: String,
        dc_id: i32,
    },
}

impl TelegramAuthState {
    pub fn is_authorized(&self) -> bool {
        matches!(self, Self::Authorized { .. })
    }

    pub fn dc_id(&self) -> i32 {
        match *self {
            Self::Disconnected => 2,
            Self::Connecting { dc_id, .. }
            | Self::ReadyToSignIn { dc_id }
            | Self::QrCodePending { dc_id, .. }
            | Self::PhoneCodeSent { dc_id, .. }
            | Self::PasswordRequired { dc_id, .. }
            | Self::SignUpRequired { dc_id, .. }
            | Self::Authorized { dc_id, .. } => dc_id,
        }
    }

    pub fn status_badge(&self) -> String {
        match self {
            Self::Disconnected => "MTProto 2.0 · Ready".to_string(),
            Self::Connecting { dc_id, phase } => format!("DC{dc_id} · {phase}"),
            Self::ReadyToSignIn { dc_id } => format!("MTProto 2.0 · DC{dc_id}"),
            Self::QrCodePending { dc_id, .. } => format!("QR Ready · DC{dc_id}"),
            Self::PhoneCodeSent { dc_id, .. } => format!("Code Sent · DC{dc_id}"),
            Self::PasswordRequired { dc_id, .. } => format!("2FA SRP · DC{dc_id}"),
            Self::SignUpRequired { dc_id, .. } => format!("Sign Up · DC{dc_id}"),
            Self::Authorized { handle, dc_id, .. } => format!("@{handle} · DC{dc_id}"),
        }
    }
}

/// Reference to a downloadable Telegram document attachment so tapping it fetches via `upload.getFile`.
#[derive(Clone, Debug)]
pub struct TelegramDocRef {
    pub attachment_id: String,
    pub doc_id: i64,
    pub access_hash: i64,
    pub file_reference: Vec<u8>,
    pub dc_id: i32,
    pub filename: String,
    pub mime_type: String,
    pub size_bytes: i64,
}

/// Action deferred until the MTProto connection reaches `Ready` (e.g. after DC migration).
#[derive(Clone, Debug)]
enum DeferredAction {
    ExportQrToken,
    ImportQrToken(Vec<u8>),
    SendPhoneCode(String),
    ImportBotToken(String),
    LoadInitialWorkspace,
}

/// What each in-flight MTProto RPC request ID corresponds to.
#[derive(Clone, Debug)]
enum PendingOp {
    ExportQrToken,
    ImportQrToken,
    SendCode {
        phone: String,
    },
    SignIn {
        phone: String,
        phone_code_hash: String,
    },
    SignUp,
    GetPassword,
    CheckPassword,
    ImportBotAuth {
        token: String,
    },
    LogOut,
    GetSelf,
    GetDialogs,
    GetDialogFilters,
    GetContacts,
    GetHistory {
        chat_id: ChatId,
    },
    SendMessage {
        chat_id: ChatId,
        local_msg_id: MessageId,
    },
    EditMessage,
    DeleteMessages,
    SendReaction,
    SendVote,
    ReadHistory,
    ToggleDialogPin,
    UpdatePinnedMessage,
    ForwardMessages,
    UpdateNotifySettings,
    EditPeerFolders,
    SearchGlobal {
        query: String,
    },
    DownloadChunk {
        doc: TelegramDocRef,
        offset: i64,
        accumulated: Vec<u8>,
    },
}

// ============================================================================
// TelegramService Implementation
// ============================================================================

/// Live MTProto 2.0 session manager owned by [`AppState`].
pub struct TelegramService {
    app: RefCell<Weak<AppState>>,
    pub session: RefCell<MtProtoSession>,
    pub auth_state: RefCell<TelegramAuthState>,
    pub last_error: RefCell<Option<String>>,
    pub busy_label: RefCell<Option<String>>,
    client: RefCell<Option<MtProtoClient>>,
    active_conn_id: Cell<u64>,
    socket_open: Cell<bool>,
    qr_refresh_in_flight: Cell<bool>,
    pending_ops: RefCell<HashMap<u64, PendingOp>>,
    deferred_after_ready: RefCell<Option<DeferredAction>>,
    peers: RefCell<HashMap<ChatId, InputPeer>>,
    docs: RefCell<HashMap<String, TelegramDocRef>>,
    poll_options: RefCell<HashMap<(ChatId, MessageId), Vec<Vec<u8>>>>,
    users_cache: RefCell<HashMap<i64, User>>,
    chats_cache: RefCell<HashMap<i64, (String, String, ChatKind, bool)>>,
    last_search_query: RefCell<String>,
    live_search_results: RefCell<Vec<SearchResult>>,
    tick_counter: Cell<u64>,
}

/// Validates user-supplied Telegram `api_id` & `api_hash` from `my.telegram.org/apps`.
pub fn validate_api_credentials(api_id_raw: &str, api_hash_raw: &str) -> Result<(i32, String), String> {
    let id = api_id_raw
        .trim()
        .parse::<i32>()
        .map_err(|_| "api_id must be a positive number from my.telegram.org/apps.".to_string())?;
    if id <= 0 {
        return Err("api_id must be a positive number from my.telegram.org/apps.".to_string());
    }
    let hash = api_hash_raw.trim().to_ascii_lowercase();
    if hash.len() != 32 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("api_hash must be the exact 32-character hex string from my.telegram.org/apps.".to_string());
    }
    Ok((id, hash))
}

impl TelegramService {
    pub fn new() -> Rc<Self> {
        let (default_id, default_hash) = build_default_api_credentials();
        let runtime_creds = INITIAL_API_CREDS.with(|slot| slot.borrow().clone());
        let (eff_id, eff_hash) = match runtime_creds {
            Some((id, hash)) if id > 0 && !hash.is_empty() => (id, hash),
            _ => (default_id, default_hash),
        };
        let mut session = storage_get(SESSION_STORAGE_KEY)
            .and_then(|json| serde_json::from_str::<MtProtoSession>(&json).ok())
            .unwrap_or_else(|| MtProtoSession::new(eff_id, eff_hash.clone()));

        if (session.api_id == 0 || session.api_hash.trim().is_empty()) && eff_id > 0 {
            session.api_id = eff_id;
            if session.api_hash.trim().is_empty() {
                session.api_hash = eff_hash;
            }
        }
        if !(1..=5).contains(&session.active_dc) {
            session.active_dc = 2;
        }

        let initial_auth = if session.authorized {
            TelegramAuthState::Authorized {
                user_id: session.user_id.unwrap_or(0),
                name: session
                    .user_name
                    .clone()
                    .unwrap_or_else(|| "Telegram User".to_string()),
                handle: session
                    .user_handle
                    .clone()
                    .unwrap_or_else(|| "telegram".to_string()),
                phone: session.user_phone.clone().unwrap_or_default(),
                dc_id: session.active_dc,
            }
        } else {
            TelegramAuthState::Disconnected
        };

        Rc::new(Self {
            app: RefCell::new(Weak::new()),
            session: RefCell::new(session),
            auth_state: RefCell::new(initial_auth),
            last_error: RefCell::new(None),
            busy_label: RefCell::new(None),
            client: RefCell::new(None),
            active_conn_id: Cell::new(0),
            socket_open: Cell::new(false),
            qr_refresh_in_flight: Cell::new(false),
            pending_ops: RefCell::new(HashMap::new()),
            deferred_after_ready: RefCell::new(None),
            peers: RefCell::new(HashMap::new()),
            docs: RefCell::new(HashMap::new()),
            poll_options: RefCell::new(HashMap::new()),
            users_cache: RefCell::new(HashMap::new()),
            chats_cache: RefCell::new(HashMap::new()),
            last_search_query: RefCell::new(String::new()),
            live_search_results: RefCell::new(Vec::new()),
            tick_counter: Cell::new(0),
        })
    }

    /// Attaches weak reference back to [`AppState`] once `AppState` is constructed.
    pub fn attach_app(self: &Rc<Self>, state: &Rc<AppState>) {
        *self.app.borrow_mut() = Rc::downgrade(state);
    }

    fn app(&self) -> Option<Rc<AppState>> {
        self.app.borrow().upgrade()
    }

    fn persist_session(&self) {
        if let Ok(json) = serde_json::to_string(&*self.session.borrow()) {
            storage_set(SESSION_STORAGE_KEY, &json);
        }
    }

    fn notify_ui(&self) {
        if let Some(app) = self.app() {
            app.bump();
        }
    }

    fn set_error(&self, msg: impl Into<String>) {
        let s = msg.into();
        *self.last_error.borrow_mut() = Some(s.clone());
        *self.busy_label.borrow_mut() = None;
        if let Some(app) = self.app() {
            app.notify(s);
            app.bump();
        }
    }

    fn clear_error(&self) {
        *self.last_error.borrow_mut() = None;
    }

    pub fn has_api_credentials(&self) -> bool {
        let s = self.session.borrow();
        s.api_id > 0 && !s.api_hash.trim().is_empty()
    }

    pub fn api_credentials(&self) -> (i32, String, i32) {
        let s = self.session.borrow();
        (s.api_id, s.api_hash.clone(), s.active_dc)
    }

    pub fn is_authorized(&self) -> bool {
        self.auth_state.borrow().is_authorized()
    }

    pub fn is_transport_ready(&self) -> bool {
        self.client
            .borrow()
            .as_ref()
            .map(MtProtoClient::is_ready)
            .unwrap_or(false)
            && self.socket_open.get()
    }

    /// Saves updated `api_id`, `api_hash`, and preferred DC, then reconnects or refreshes cleanly.
    pub fn save_api_credentials(
        self: &Rc<Self>,
        api_id: i32,
        api_hash: String,
        preferred_dc: i32,
    ) {
        self.save_api_credentials_with_action(api_id, api_hash, preferred_dc, false);
    }

    /// Saves updated `api_id`, `api_hash`, and preferred DC; optionally triggers live QR login
    /// immediately once the encrypted MTProto 2.0 channel is ready.
    pub fn save_api_credentials_with_action(
        self: &Rc<Self>,
        api_id: i32,
        api_hash: String,
        preferred_dc: i32,
        start_qr_after: bool,
    ) {
        let prev_dc = self.session.borrow().active_dc;
        {
            let mut s = self.session.borrow_mut();
            s.api_id = api_id;
            s.api_hash = api_hash.trim().to_string();
            if (1..=5).contains(&preferred_dc) {
                s.active_dc = preferred_dc;
            }
        }
        self.persist_session();
        self.clear_error();
        let dc = self.session.borrow().active_dc;
        if let Some(app) = self.app() {
            app.notify(format!("Saved Telegram API settings (DC{dc})"));
        }

        let same_dc_client = self
            .client
            .borrow()
            .as_ref()
            .map(|c| c.dc_id == dc)
            .unwrap_or(false);

        if same_dc_client && dc == prev_dc && self.is_transport_ready() {
            if let Some(c) = self.client.borrow_mut().as_mut() {
                c.set_api_id(api_id);
            }
            if start_qr_after && !self.is_authorized() && self.has_api_credentials() {
                self.start_qr_login();
            } else {
                self.notify_ui();
            }
            return;
        }

        let deferred = if self.is_authorized() {
            Some(DeferredAction::LoadInitialWorkspace)
        } else if start_qr_after && self.has_api_credentials() {
            *self.busy_label.borrow_mut() = Some("Generating live Telegram QR code...".to_string());
            Some(DeferredAction::ExportQrToken)
        } else {
            None
        };
        self.connect_dc(dc, deferred);
    }

    /// Starts the initial MTProto 2.0 connection on app startup when the user already has an
    /// authorized session, configured API credentials, or live-deployment auto-connect enabled.
    pub fn connect_if_needed(self: &Rc<Self>) {
        if !has_socket_bridge() {
            return;
        }
        let auto_connect = AUTO_CONNECT_MTPROTO.with(|slot| slot.get());
        let (dc, authorized, has_creds) = {
            let s = self.session.borrow();
            (s.active_dc, s.authorized, s.api_id > 0 && !s.api_hash.trim().is_empty())
        };
        if !authorized && !has_creds && !auto_connect {
            return;
        }
        let deferred = if authorized {
            Some(DeferredAction::LoadInitialWorkspace)
        } else {
            None
        };
        self.connect_dc(dc, deferred);
    }

    fn is_connecting_to_dc(&self, dc_id: i32) -> bool {
        self.active_conn_id.get() != 0
            && !self.is_transport_ready()
            && self
                .client
                .borrow()
                .as_ref()
                .map(|c| c.dc_id == dc_id)
                .unwrap_or(false)
            && matches!(*self.auth_state.borrow(), TelegramAuthState::Connecting { .. })
    }

    /// Opens a fresh MTProto 2.0 socket to `dc_id` (reusing stored DC auth key if available).
    fn connect_dc(self: &Rc<Self>, dc_id: i32, after_ready: Option<DeferredAction>) {
        let prev_conn = self.active_conn_id.get();
        if prev_conn != 0 {
            SOCKET_BRIDGE.with(|slot| {
                if let Some(b) = slot.borrow().as_ref() {
                    b.close(prev_conn);
                }
            });
        }

        if !has_socket_bridge() {
            self.set_error("No MTProto socket transport available in this environment.");
            return;
        }

        let conn_id = prev_conn + 1;
        self.active_conn_id.set(conn_id);
        self.socket_open.set(false);
        self.qr_refresh_in_flight.set(false);
        self.pending_ops.borrow_mut().clear();
        *self.deferred_after_ready.borrow_mut() = after_ready;

        let (api_id, existing_auth, authorized) = {
            let mut s = self.session.borrow_mut();
            s.active_dc = dc_id;
            (s.api_id, s.auth_key_for(dc_id), s.authorized)
        };
        self.persist_session();

        let (device_model, system_version) = platform_device_strings();
        let client = MtProtoClient::new(
            dc_id,
            api_id,
            device_model,
            system_version,
            "0.2.0",
            existing_auth,
        );
        let already_has_key = client.is_ready();
        *self.client.borrow_mut() = Some(client);

        if !authorized {
            *self.auth_state.borrow_mut() = TelegramAuthState::Connecting {
                dc_id,
                phase: if already_has_key {
                    "Opening encrypted MTProto 2.0 stream...".to_string()
                } else {
                    "Negotiating 2048-bit DH key...".to_string()
                },
            };
        }
        if let Some(app) = self.app() {
            if !app.demo_mode.get() {
                let mut ws = app.workspace.borrow_mut();
                if !authorized {
                    ws.connection_mode = ConnectionMode::MtProtoConnecting {
                        dc_id: dc_id as u8,
                        status: format!("Connecting {}...", dc_endpoint(dc_id).label),
                    };
                }
                ws.push_event(
                    "MTProto",
                    "Connect",
                    format!(
                        "Connecting to Telegram {} ({})",
                        dc_endpoint(dc_id).label,
                        dc_endpoint(dc_id).ws_url
                    ),
                    0,
                    "SYNC",
                );
            }
        }
        self.notify_ui();

        let svc_open = Rc::downgrade(self);
        let svc_bytes = Rc::downgrade(self);
        let svc_err = Rc::downgrade(self);
        let svc_close = Rc::downgrade(self);

        let callbacks = SocketCallbacks {
            on_open: Box::new(move || {
                if let Some(svc) = svc_open.upgrade() {
                    svc.on_socket_open(conn_id);
                }
            }),
            on_bytes: Box::new(move |bytes| {
                if let Some(svc) = svc_bytes.upgrade() {
                    svc.on_socket_bytes(conn_id, bytes);
                }
            }),
            on_error: Box::new(move |err| {
                if let Some(svc) = svc_err.upgrade() {
                    svc.on_socket_error(conn_id, err);
                }
            }),
            on_close: Box::new(move |reason| {
                if let Some(svc) = svc_close.upgrade() {
                    svc.on_socket_close(conn_id, reason);
                }
            }),
        };

        SOCKET_BRIDGE.with(|slot| {
            if let Some(b) = slot.borrow().as_ref() {
                b.open(conn_id, dc_id, callbacks);
            }
        });
    }

    fn flush_outbound(&self) {
        if !self.socket_open.get() {
            return;
        }
        let conn_id = self.active_conn_id.get();
        let frames = {
            let mut guard = self.client.borrow_mut();
            match guard.as_mut() {
                Some(c) => c.drain_outbound(),
                None => return,
            }
        };
        SOCKET_BRIDGE.with(|slot| {
            if let Some(b) = slot.borrow().as_ref() {
                for frame in frames {
                    b.send(conn_id, frame);
                }
            }
        });
    }

    fn on_socket_open(self: &Rc<Self>, conn_id: u64) {
        if conn_id != self.active_conn_id.get() {
            return;
        }
        self.socket_open.set(true);
        self.flush_outbound();

        // If we already had a persisted auth_key for this DC, we are immediately Ready!
        let (is_ready, dc_id) = {
            let guard = self.client.borrow();
            match guard.as_ref() {
                Some(c) => (c.is_ready(), c.dc_id),
                None => (false, 2),
            }
        };
        if is_ready {
            self.on_transport_ready(dc_id);
        }
    }

    fn on_socket_bytes(self: &Rc<Self>, conn_id: u64, bytes: Vec<u8>) {
        if conn_id != self.active_conn_id.get() {
            return;
        }
        let events = {
            let mut guard = self.client.borrow_mut();
            match guard.as_mut() {
                Some(c) => c.on_transport_bytes(&bytes),
                None => return,
            }
        };
        // Send any immediate handshake next-step / ack frames right away
        self.flush_outbound();

        for ev in events {
            match ev {
                MtProtoEvent::Ready {
                    dc_id,
                    auth_key,
                    server_salt,
                    time_offset,
                } => {
                    self.session
                        .borrow_mut()
                        .set_dc_auth(dc_id, &auth_key, server_salt, time_offset);
                    self.persist_session();
                    self.on_transport_ready(dc_id);
                }
                MtProtoEvent::RpcResult { req_id, result } => {
                    self.handle_rpc_result(req_id, result);
                }
                MtProtoEvent::Update(val) => {
                    self.handle_incoming_update(&val);
                }
                MtProtoEvent::Error(err) => {
                    self.qr_refresh_in_flight.set(false);
                    self.set_error(format!("MTProto protocol error: {err}"));
                }
            }
        }
        self.flush_outbound();
    }

    fn on_socket_error(&self, conn_id: u64, err: String) {
        if conn_id != self.active_conn_id.get() {
            return;
        }
        self.socket_open.set(false);
        self.qr_refresh_in_flight.set(false);
        self.set_error(format!("Telegram connection error: {err}"));
    }

    fn on_socket_close(&self, conn_id: u64, reason: String) {
        if conn_id != self.active_conn_id.get() {
            return;
        }
        self.socket_open.set(false);
        self.qr_refresh_in_flight.set(false);
        // Preserve active multi-step sign-in UI (QR code, OTP code, 2FA password, Sign-Up)
        // across transient socket drops; only transition Connecting/ReadyToSignIn -> Disconnected.
        let should_mark_disconnected = matches!(
            *self.auth_state.borrow(),
            TelegramAuthState::Connecting { .. } | TelegramAuthState::ReadyToSignIn { .. }
        );
        if should_mark_disconnected {
            *self.auth_state.borrow_mut() = TelegramAuthState::Disconnected;
        }
        if !reason.is_empty() {
            *self.busy_label.borrow_mut() = None;
        }
        self.notify_ui();
    }

    fn on_transport_ready(self: &Rc<Self>, dc_id: i32) {
        let authorized = self.session.borrow().authorized;
        if !authorized && matches!(*self.auth_state.borrow(), TelegramAuthState::Connecting { .. } | TelegramAuthState::Disconnected) {
            *self.auth_state.borrow_mut() = TelegramAuthState::ReadyToSignIn { dc_id };
        }
        if let Some(app) = self.app() {
            if !app.demo_mode.get() {
                let mut ws = app.workspace.borrow_mut();
                if authorized {
                    let s = self.session.borrow();
                    ws.connection_mode = ConnectionMode::MtProtoLive {
                        dc_id: dc_id as u8,
                        user_name: s
                            .user_name
                            .clone()
                            .unwrap_or_else(|| "Telegram".to_string()),
                        username: s.user_handle.clone().unwrap_or_default(),
                        phone: s.user_phone.clone().unwrap_or_default(),
                    };
                } else {
                    ws.connection_mode = ConnectionMode::MtProtoConnecting {
                        dc_id: dc_id as u8,
                        status: format!("Encrypted DC{dc_id} · Ready"),
                    };
                }
                ws.push_event(
                    "MTProto",
                    "DH-2048",
                    format!("MTProto 2.0 encrypted channel ready on DC{dc_id}"),
                    18,
                    "LIVE",
                );
            }
        }

        // Execute any deferred action queued during DC connection/migration
        let deferred = self.deferred_after_ready.borrow_mut().take();
        match deferred {
            Some(DeferredAction::ExportQrToken) => self.invoke_export_qr_token(),
            Some(DeferredAction::ImportQrToken(token)) => self.invoke_import_qr_token(&token),
            Some(DeferredAction::SendPhoneCode(phone)) => self.invoke_send_phone_code(phone),
            Some(DeferredAction::ImportBotToken(token)) => self.invoke_import_bot_token(token),
            Some(DeferredAction::LoadInitialWorkspace) => self.sync_full_workspace(),
            None => {}
        }
        self.notify_ui();
    }

    fn send_rpc(&self, query: Vec<u8>, op: PendingOp) -> Result<u64, String> {
        let req_id = {
            let mut guard = self.client.borrow_mut();
            let client = guard
                .as_mut()
                .ok_or_else(|| "Not connected to Telegram yet".to_string())?;
            client.invoke_rpc(query)?
        };
        self.pending_ops.borrow_mut().insert(req_id, op);
        self.flush_outbound();
        Ok(req_id)
    }

    /// Returns seconds remaining before the current QR login token expires (using MTProto server time).
    pub fn qr_seconds_remaining(&self) -> Option<i64> {
        let expires_at = match &*self.auth_state.borrow() {
            TelegramAuthState::QrCodePending { expires_at, .. } => *expires_at,
            _ => return None,
        };
        let now = self
            .client
            .borrow()
            .as_ref()
            .map(MtProtoClient::server_unix_secs)
            .unwrap_or_else(now_unix_secs);
        Some((expires_at - now).max(0))
    }

    // ========================================================================
    // Public Real-Telegram Sign-In & Account Methods
    // ========================================================================

    /// Requests a live Telegram QR login token (`auth.exportLoginToken`) rendered as a ProGPU QR code.
    pub fn start_qr_login(self: &Rc<Self>) {
        self.clear_error();
        if !self.has_api_credentials() {
            self.set_error(
                "Enter your free Telegram api_id and api_hash from my.telegram.org/apps in API Settings below.",
            );
            return;
        }
        let (api_id, dc) = {
            let s = self.session.borrow();
            (s.api_id, s.active_dc)
        };
        if let Some(c) = self.client.borrow_mut().as_mut() {
            c.set_api_id(api_id);
        }
        *self.busy_label.borrow_mut() = Some("Generating live Telegram QR code...".to_string());
        if self.is_transport_ready() {
            self.invoke_export_qr_token();
        } else if self.is_connecting_to_dc(dc) {
            *self.deferred_after_ready.borrow_mut() = Some(DeferredAction::ExportQrToken);
        } else {
            self.connect_dc(dc, Some(DeferredAction::ExportQrToken));
        }
        self.notify_ui();
    }

    fn invoke_export_qr_token(&self) {
        let (api_id, api_hash) = {
            let s = self.session.borrow();
            (s.api_id, s.api_hash.clone())
        };
        if api_id <= 0 || api_hash.is_empty() {
            self.qr_refresh_in_flight.set(false);
            self.set_error("Telegram api_id and api_hash are required for QR sign-in.");
            return;
        }
        if let Some(c) = self.client.borrow_mut().as_mut() {
            c.set_api_id(api_id);
        }
        self.qr_refresh_in_flight.set(true);
        let q = encode_auth_export_login_token(api_id, &api_hash);
        if let Err(err) = self.send_rpc(q, PendingOp::ExportQrToken) {
            self.qr_refresh_in_flight.set(false);
            self.set_error(err);
        }
    }

    fn invoke_import_qr_token(&self, token: &[u8]) {
        self.qr_refresh_in_flight.set(true);
        let q = encode_auth_import_login_token(token);
        if let Err(err) = self.send_rpc(q, PendingOp::ImportQrToken) {
            self.qr_refresh_in_flight.set(false);
            self.set_error(err);
        }
    }

    /// Sends a real Telegram login verification code (`auth.sendCode`) to the user's phone number.
    pub fn send_phone_code(self: &Rc<Self>, raw_phone: String) {
        self.clear_error();
        let phone = normalize_phone(&raw_phone);
        if phone.len() < 7 {
            self.set_error("Enter a valid international phone number (e.g. +48 500 123 456).");
            return;
        }
        if !self.has_api_credentials() {
            self.set_error(
                "Enter your free Telegram api_id and api_hash from my.telegram.org/apps in API Settings below.",
            );
            return;
        }
        let (api_id, dc) = {
            let s = self.session.borrow();
            (s.api_id, s.active_dc)
        };
        if let Some(c) = self.client.borrow_mut().as_mut() {
            c.set_api_id(api_id);
        }
        *self.busy_label.borrow_mut() = Some(format!("Sending Telegram code to {phone}..."));
        if self.is_transport_ready() {
            self.invoke_send_phone_code(phone);
        } else if self.is_connecting_to_dc(dc) {
            *self.deferred_after_ready.borrow_mut() = Some(DeferredAction::SendPhoneCode(phone));
        } else {
            self.connect_dc(dc, Some(DeferredAction::SendPhoneCode(phone)));
        }
        self.notify_ui();
    }

    fn invoke_send_phone_code(&self, phone: String) {
        let (api_id, api_hash) = {
            let s = self.session.borrow();
            (s.api_id, s.api_hash.clone())
        };
        if let Some(c) = self.client.borrow_mut().as_mut() {
            c.set_api_id(api_id);
        }
        let q = encode_auth_send_code(&phone, api_id, &api_hash);
        if let Err(err) = self.send_rpc(q, PendingOp::SendCode { phone }) {
            self.set_error(err);
        }
    }

    /// Submits the 5-digit Telegram OTP code (`auth.signIn`). Automatically transitions to 2FA SRP if required.
    pub fn submit_phone_code(self: &Rc<Self>, code: String) {
        self.clear_error();
        let clean: String = code.chars().filter(|c| c.is_ascii_digit()).collect();
        if clean.len() < 4 {
            self.set_error("Enter the verification code sent to your Telegram app or SMS.");
            return;
        }
        let (phone, hash) = match &*self.auth_state.borrow() {
            TelegramAuthState::PhoneCodeSent {
                phone,
                phone_code_hash,
                ..
            } => (phone.clone(), phone_code_hash.clone()),
            _ => {
                self.set_error("Request a phone verification code first.");
                return;
            }
        };
        *self.busy_label.borrow_mut() = Some("Verifying login code...".to_string());
        let q = encode_auth_sign_in(&phone, &hash, &clean);
        if let Err(err) = self.send_rpc(
            q,
            PendingOp::SignIn {
                phone,
                phone_code_hash: hash,
            },
        ) {
            self.set_error(err);
        }
        self.notify_ui();
    }

    /// Submits a 2FA Cloud Password using real Telegram SRP-6a (`auth.checkPassword`).
    pub fn submit_2fa_password(self: &Rc<Self>, password: String) {
        self.clear_error();
        if password.is_empty() {
            self.set_error("Enter your Telegram two-step verification cloud password.");
            return;
        }
        let srp_params = match &*self.auth_state.borrow() {
            TelegramAuthState::PasswordRequired {
                srp_id,
                g,
                p,
                salt1,
                salt2,
                srp_b,
                ..
            } => Some((
                *srp_id,
                *g,
                p.clone(),
                salt1.clone(),
                salt2.clone(),
                srp_b.clone(),
            )),
            _ => None,
        };
        let Some((srp_id, g, p, salt1, salt2, srp_b)) = srp_params else {
            self.set_error("2FA password challenge is not active.");
            return;
        };
        *self.busy_label.borrow_mut() = Some("Computing SRP-6a proof...".to_string());
        let a_rand: [u8; 256] = random_array();
        let (m1, g_a) = compute_srp_2fa(
            &salt1,
            &salt2,
            &p,
            g,
            &srp_b,
            &a_rand,
            password.as_bytes(),
        );
        let q = encode_auth_check_password(srp_id, &g_a, &m1);
        if let Err(err) = self.send_rpc(q, PendingOp::CheckPassword) {
            self.set_error(err);
        }
        self.notify_ui();
    }

    /// Completes registration for a brand-new Telegram phone number (`auth.signUp`).
    pub fn submit_sign_up(self: &Rc<Self>, first_name: String, last_name: String) {
        self.clear_error();
        let first = first_name.trim().to_string();
        if first.is_empty() {
            self.set_error("Enter your first name to complete Telegram sign-up.");
            return;
        }
        let (phone, hash) = match &*self.auth_state.borrow() {
            TelegramAuthState::SignUpRequired {
                phone,
                phone_code_hash,
                ..
            } => (phone.clone(), phone_code_hash.clone()),
            _ => return,
        };
        *self.busy_label.borrow_mut() = Some("Creating Telegram account...".to_string());
        let q = encode_auth_sign_up(&phone, &hash, &first, last_name.trim());
        if let Err(err) = self.send_rpc(q, PendingOp::SignUp) {
            self.set_error(err);
        }
        self.notify_ui();
    }

    /// Signs in via MTProto `auth.importBotAuthorization` using a `@BotFather` bot token.
    pub fn login_bot_token(self: &Rc<Self>, token: String) {
        self.clear_error();
        let clean = token.trim().to_string();
        if !clean.contains(':') {
            self.set_error("Enter a valid bot token from @BotFather (e.g. 123456:AAH...).");
            return;
        }
        if !self.has_api_credentials() {
            self.set_error(
                "Enter your Telegram api_id and api_hash in API Settings (or use Bot API HTTPS).",
            );
            return;
        }
        let (api_id, dc) = {
            let s = self.session.borrow();
            (s.api_id, s.active_dc)
        };
        if let Some(c) = self.client.borrow_mut().as_mut() {
            c.set_api_id(api_id);
        }
        *self.busy_label.borrow_mut() = Some("Authorizing bot session via MTProto...".to_string());
        if self.is_transport_ready() {
            self.invoke_import_bot_token(clean);
        } else if self.is_connecting_to_dc(dc) {
            *self.deferred_after_ready.borrow_mut() = Some(DeferredAction::ImportBotToken(clean));
        } else {
            self.connect_dc(dc, Some(DeferredAction::ImportBotToken(clean)));
        }
        self.notify_ui();
    }

    fn invoke_import_bot_token(&self, token: String) {
        let (api_id, api_hash) = {
            let s = self.session.borrow();
            (s.api_id, s.api_hash.clone())
        };
        if let Some(c) = self.client.borrow_mut().as_mut() {
            c.set_api_id(api_id);
        }
        let q = encode_auth_import_bot_authorization(api_id, &api_hash, &token);
        if let Err(err) = self.send_rpc(q, PendingOp::ImportBotAuth { token }) {
            self.set_error(err);
        }
    }

    /// Resets in-progress login step (e.g. back to Phone/QR entry).
    pub fn reset_login_step(&self) {
        self.clear_error();
        self.qr_refresh_in_flight.set(false);
        *self.busy_label.borrow_mut() = None;
        let dc = self.session.borrow().active_dc;
        if self.is_transport_ready() {
            *self.auth_state.borrow_mut() = TelegramAuthState::ReadyToSignIn { dc_id: dc };
        } else {
            *self.auth_state.borrow_mut() = TelegramAuthState::Disconnected;
        }
        self.notify_ui();
    }

    /// Logs out of real Telegram (`auth.logOut`), clears persisted session, and returns to Sign-In.
    pub fn logout(self: &Rc<Self>) {
        if self.is_transport_ready() && self.is_authorized() {
            let _ = self.send_rpc(encode_auth_log_out(), PendingOp::LogOut);
        }
        let (api_id, api_hash, dc) = self.api_credentials();
        let mut fresh = MtProtoSession::new(api_id, api_hash);
        fresh.active_dc = dc;
        *self.session.borrow_mut() = fresh;
        self.persist_session();
        self.peers.borrow_mut().clear();
        self.docs.borrow_mut().clear();
        self.poll_options.borrow_mut().clear();
        self.live_search_results.borrow_mut().clear();
        self.last_search_query.borrow_mut().clear();
        self.qr_refresh_in_flight.set(false);
        *self.auth_state.borrow_mut() = TelegramAuthState::Disconnected;
        *self.busy_label.borrow_mut() = None;

        if let Some(app) = self.app() {
            if !app.demo_mode.get() {
                *app.workspace.borrow_mut() = ferrogram_core::TelegramWorkspace::new_live_empty();
                app.code_docs.borrow_mut().clear();
                app.pdf_docs.borrow_mut().clear();
                app.md_docs.borrow_mut().clear();
            }
            app.notify("Signed out of Telegram");
            app.bump();
        }
        self.connect_dc(dc, None);
    }

    // ========================================================================
    // Live Telegram Workspace Sync & Messaging Operations
    // ========================================================================

    /// Syncs current profile, dialogs, chat folders, and contacts from Telegram servers.
    pub fn sync_full_workspace(&self) {
        if !self.is_transport_ready() || !self.is_authorized() {
            return;
        }
        let _ = self.send_rpc(encode_users_get_self(), PendingOp::GetSelf);
        let _ = self.send_rpc(encode_messages_get_dialogs(45, None), PendingOp::GetDialogs);
        let _ = self.send_rpc(
            encode_messages_get_dialog_filters(),
            PendingOp::GetDialogFilters,
        );
        let _ = self.send_rpc(encode_contacts_get_contacts(), PendingOp::GetContacts);
    }

    /// Loads real message history for `chat_id` (`messages.getHistory`).
    pub fn load_chat_history(&self, chat_id: ChatId) {
        if !self.is_transport_ready() || !self.is_authorized() {
            return;
        }
        let Some(peer) = self.peers.borrow().get(&chat_id).cloned() else {
            return;
        };
        let _ = self.send_rpc(
            encode_messages_get_history(&peer, 0, 40),
            PendingOp::GetHistory { chat_id },
        );
    }

    /// Sends a real Telegram text message (`messages.sendMessage`).
    pub fn send_text_message(
        &self,
        chat_id: ChatId,
        local_msg_id: MessageId,
        text: &str,
        reply_to: Option<MessageId>,
    ) {
        if !self.is_transport_ready() || !self.is_authorized() || text.trim().is_empty() {
            return;
        }
        let Some(peer) = self.peers.borrow().get(&chat_id).cloned() else {
            return;
        };
        let reply_id = reply_to.map(|m| m.0 as i32);
        let _ = self.send_rpc(
            encode_messages_send_message(&peer, text, random_i64(), reply_id),
            PendingOp::SendMessage {
                chat_id,
                local_msg_id,
            },
        );
    }

    /// Edits a real Telegram message (`messages.editMessage`).
    pub fn edit_message(&self, chat_id: ChatId, msg_id: MessageId, new_text: &str) {
        if !self.is_transport_ready() || !self.is_authorized() {
            return;
        }
        let Some(peer) = self.peers.borrow().get(&chat_id).cloned() else {
            return;
        };
        let _ = self.send_rpc(
            encode_messages_edit_message(&peer, msg_id.0 as i32, new_text),
            PendingOp::EditMessage,
        );
    }

    /// Deletes a real Telegram message (`messages.deleteMessages`).
    pub fn delete_message(&self, msg_id: MessageId) {
        if !self.is_transport_ready() || !self.is_authorized() {
            return;
        }
        let _ = self.send_rpc(
            encode_messages_delete_messages(&[msg_id.0 as i32], true),
            PendingOp::DeleteMessages,
        );
    }

    /// Toggles a real emoji reaction (`messages.sendReaction`).
    pub fn send_reaction(&self, chat_id: ChatId, msg_id: MessageId, emoji: Option<&str>) {
        if !self.is_transport_ready() || !self.is_authorized() {
            return;
        }
        let Some(peer) = self.peers.borrow().get(&chat_id).cloned() else {
            return;
        };
        let _ = self.send_rpc(
            encode_messages_send_reaction(&peer, msg_id.0 as i32, emoji),
            PendingOp::SendReaction,
        );
    }

    /// Casts a vote in a real Telegram poll (`messages.sendVote`).
    pub fn send_poll_vote(&self, chat_id: ChatId, msg_id: MessageId, option_index: usize) {
        if !self.is_transport_ready() || !self.is_authorized() {
            return;
        }
        let Some(peer) = self.peers.borrow().get(&chat_id).cloned() else {
            return;
        };
        let opt_bytes = self
            .poll_options
            .borrow()
            .get(&(chat_id, msg_id))
            .and_then(|opts| opts.get(option_index).cloned());
        if let Some(opt) = opt_bytes {
            let _ = self.send_rpc(
                encode_messages_send_vote(&peer, msg_id.0 as i32, &[opt]),
                PendingOp::SendVote,
            );
        }
    }

    /// Marks messages in `chat_id` as read (`messages.readHistory`).
    pub fn mark_read(&self, chat_id: ChatId, max_id: MessageId) {
        if !self.is_transport_ready() || !self.is_authorized() {
            return;
        }
        let Some(peer) = self.peers.borrow().get(&chat_id).cloned() else {
            return;
        };
        let _ = self.send_rpc(
            encode_messages_read_history(&peer, max_id.0 as i32),
            PendingOp::ReadHistory,
        );
    }

    /// Pins or unpins a dialog in Telegram (`messages.toggleDialogPin`).
    pub fn toggle_pin_chat(&self, chat_id: ChatId, pinned: bool) {
        if !self.is_transport_ready() || !self.is_authorized() {
            return;
        }
        let Some(peer) = self.peers.borrow().get(&chat_id).cloned() else {
            return;
        };
        let _ = self.send_rpc(
            encode_messages_toggle_dialog_pin(&peer, pinned),
            PendingOp::ToggleDialogPin,
        );
    }

    /// Mutes or unmutes a dialog in Telegram (`account.updateNotifySettings`).
    pub fn toggle_mute_chat(&self, chat_id: ChatId, muted: bool) {
        if !self.is_transport_ready() || !self.is_authorized() {
            return;
        }
        let Some(peer) = self.peers.borrow().get(&chat_id).cloned() else {
            return;
        };
        let mute_until = if muted { i32::MAX } else { 0 };
        let _ = self.send_rpc(
            encode_account_update_notify_settings(&peer, mute_until),
            PendingOp::UpdateNotifySettings,
        );
    }

    /// Archives or unarchives a dialog in Telegram (`folders.editPeerFolders`).
    pub fn toggle_archive_chat(&self, chat_id: ChatId, archived: bool) {
        if !self.is_transport_ready() || !self.is_authorized() {
            return;
        }
        let Some(peer) = self.peers.borrow().get(&chat_id).cloned() else {
            return;
        };
        let folder_id = if archived { 1 } else { 0 };
        let _ = self.send_rpc(
            encode_folders_edit_peer_folders(&peer, folder_id),
            PendingOp::EditPeerFolders,
        );
    }

    /// Pins or unpins a message in Telegram (`messages.updatePinnedMessage`).
    pub fn toggle_pin_message(&self, chat_id: ChatId, msg_id: MessageId, unpin: bool) {
        if !self.is_transport_ready() || !self.is_authorized() {
            return;
        }
        let Some(peer) = self.peers.borrow().get(&chat_id).cloned() else {
            return;
        };
        let _ = self.send_rpc(
            encode_messages_update_pinned_message(&peer, msg_id.0 as i32, unpin),
            PendingOp::UpdatePinnedMessage,
        );
    }

    /// Forwards a message to Saved Messages (`messages.forwardMessages` with `inputPeerSelf`).
    pub fn forward_to_saved(&self, from_chat_id: ChatId, msg_id: MessageId) {
        if !self.is_transport_ready() || !self.is_authorized() {
            return;
        }
        let Some(from_peer) = self.peers.borrow().get(&from_chat_id).cloned() else {
            return;
        };
        let msg_ids = [msg_id.0 as i32];
        let rand_ids = [random_i64()];
        let _ = self.send_rpc(
            encode_messages_forward_messages(
                &from_peer,
                &InputPeer::SelfPeer,
                &msg_ids,
                &rand_ids,
            ),
            PendingOp::ForwardMessages,
        );
    }

    /// Runs live global Telegram search (`messages.searchGlobal`) deduplicated against the last query
    /// so UI renders never trigger an infinite RPC loop.
    pub fn search_global_debounced(&self, query: &str) {
        let q = query.trim().to_string();
        if q.len() < 2 {
            let mut last = self.last_search_query.borrow_mut();
            if !last.is_empty() {
                last.clear();
                self.live_search_results.borrow_mut().clear();
            }
            return;
        }
        if !self.is_transport_ready() || !self.is_authorized() {
            return;
        }
        {
            let mut last = self.last_search_query.borrow_mut();
            if *last == q {
                return;
            }
            *last = q.clone();
        }
        let _ = self.send_rpc(
            encode_messages_search_global(&q, 25),
            PendingOp::SearchGlobal { query: q },
        );
    }

    /// Returns cached results from the latest live `messages.searchGlobal` query.
    pub fn live_search_results(&self) -> Vec<SearchResult> {
        self.live_search_results.borrow().clone()
    }

    /// Downloads a real Telegram document (`upload.getFile`) and opens it in PDF Viewer, FerroText, or Markdown Studio!
    pub fn download_document(&self, attachment_id: &str) -> bool {
        if !self.is_transport_ready() || !self.is_authorized() {
            return false;
        }
        let Some(doc) = self.docs.borrow().get(attachment_id).cloned() else {
            return false;
        };
        if doc.size_bytes > 4 * 1024 * 1024 {
            self.set_error(format!(
                "{} is {:.1} MB (inline preview limit is 4 MB).",
                doc.filename,
                doc.size_bytes as f64 / (1024.0 * 1024.0)
            ));
            return true;
        }
        if let Some(app) = self.app() {
            app.notify(format!("Downloading {} from Telegram...", doc.filename));
        }
        let q = encode_upload_get_document_file(
            doc.doc_id,
            doc.access_hash,
            &doc.file_reference,
            0,
            131_072,
        );
        let _ = self.send_rpc(
            q,
            PendingOp::DownloadChunk {
                doc,
                offset: 0,
                accumulated: Vec::new(),
            },
        );
        true
    }

    /// Called once per second by the app timer to drive MTProto keepalive pings, live QR countdown,
    /// and server-clock-accurate QR token auto-refresh.
    pub fn tick_1s(self: &Rc<Self>) {
        let ticks = self.tick_counter.get().wrapping_add(1);
        self.tick_counter.set(ticks);

        // Send ping_delay_disconnect every 30s when socket is open
        if ticks % 30 == 0 && self.is_transport_ready() {
            if let Some(c) = self.client.borrow_mut().as_mut() {
                c.send_ping();
            }
            self.flush_outbound();
        }

        // Drive live QR countdown & auto-refresh expired QR code login token using server time
        let qr_info = match &*self.auth_state.borrow() {
            TelegramAuthState::QrCodePending {
                expires_at, dc_id, ..
            } => Some((*expires_at, *dc_id)),
            _ => None,
        };
        if let Some((expires_at, dc_id)) = qr_info {
            let server_now = self
                .client
                .borrow()
                .as_ref()
                .map(MtProtoClient::server_unix_secs)
                .unwrap_or_else(now_unix_secs);
            if server_now >= (expires_at - 3)
                && !self.qr_refresh_in_flight.get()
                && self.has_api_credentials()
            {
                if self.is_transport_ready() {
                    self.invoke_export_qr_token();
                } else if !self.is_connecting_to_dc(dc_id) {
                    self.qr_refresh_in_flight.set(true);
                    self.connect_dc(dc_id, Some(DeferredAction::ExportQrToken));
                }
            }
            // Keep the QR countdown badge ("Expires in 24s") ticking smoothly every second.
            self.notify_ui();
        }
    }

    // ========================================================================
    // RPC Response & Live Updates Handling
    // ========================================================================

    fn handle_rpc_result(self: &Rc<Self>, req_id: u64, result: Result<TlValue, RpcError>) {
        let Some(op) = self.pending_ops.borrow_mut().remove(&req_id) else {
            return;
        };

        match result {
            Ok(val) => {
                *self.busy_label.borrow_mut() = None;
                self.handle_rpc_ok(op, val);
            }
            Err(err) => {
                self.handle_rpc_err(op, err);
            }
        }
    }

    fn handle_rpc_err(self: &Rc<Self>, op: PendingOp, err: RpcError) {
        if matches!(op, PendingOp::ExportQrToken | PendingOp::ImportQrToken) {
            self.qr_refresh_in_flight.set(false);
        }

        // Automatic Telegram DC Migration (PHONE_MIGRATE_X / USER_MIGRATE_X / NETWORK_MIGRATE_X)
        if let Some(target_dc) = err.migrate_dc() {
            let deferred = match op {
                PendingOp::ExportQrToken => Some(DeferredAction::ExportQrToken),
                PendingOp::SendCode { phone } => Some(DeferredAction::SendPhoneCode(phone)),
                PendingOp::ImportBotAuth { token } => Some(DeferredAction::ImportBotToken(token)),
                _ => None,
            };
            if let Some(app) = self.app() {
                app.notify(format!("Switching to Telegram DC{target_dc}..."));
            }
            self.connect_dc(target_dc, deferred);
            return;
        }

        // QR token expired right as user scanned or we refreshed -> seamlessly export a fresh token!
        if err.message == "AUTH_TOKEN_EXPIRED"
            && matches!(op, PendingOp::ExportQrToken | PendingOp::ImportQrToken)
        {
            *self.busy_label.borrow_mut() = Some("QR token expired — refreshing...".to_string());
            self.invoke_export_qr_token();
            self.notify_ui();
            return;
        }

        // Two-Step Verification (2FA Cloud Password required)
        if err.is_session_password_needed() {
            *self.busy_label.borrow_mut() = Some("Loading 2FA password parameters...".to_string());
            let _ = self.send_rpc(encode_account_get_password(), PendingOp::GetPassword);
            self.notify_ui();
            return;
        }

        // Revoked / unregistered saved session -> clear & show Sign-In
        if err.is_auth_key_unregistered() && self.is_authorized() {
            self.logout();
            self.set_error("Telegram session expired — please sign in again.");
            return;
        }

        self.set_error(friendly_rpc_error(&err));
    }

    fn handle_rpc_ok(self: &Rc<Self>, op: PendingOp, val: TlValue) {
        match op {
            PendingOp::ExportQrToken | PendingOp::ImportQrToken => {
                self.qr_refresh_in_flight.set(false);
                let Some(obj) = val.as_obj() else { return };
                match obj.name {
                    "auth.loginToken" => {
                        let token = obj.bytes("token").unwrap_or_default();
                        let expires = obj.int("expires").unwrap_or(0) as i64;
                        let url = format!("tg://login?token={}", base64url_encode(token));
                        if let Ok(matrix) = encode_qr(url.as_bytes()) {
                            let dc_id = self.session.borrow().active_dc;
                            *self.auth_state.borrow_mut() = TelegramAuthState::QrCodePending {
                                url,
                                matrix,
                                expires_at: expires,
                                dc_id,
                            };
                            self.notify_ui();
                        }
                    }
                    "auth.loginTokenMigrateTo" => {
                        let dc_id = obj.int("dc_id").unwrap_or(2);
                        let token = obj.bytes("token").unwrap_or_default().to_vec();
                        *self.busy_label.borrow_mut() =
                            Some(format!("Confirming QR login on DC{dc_id}..."));
                        self.connect_dc(dc_id, Some(DeferredAction::ImportQrToken(token)));
                    }
                    "auth.loginTokenSuccess" => {
                        if let Some(auth) = obj.get("authorization").and_then(TlValue::as_obj) {
                            self.complete_authorization(auth);
                        }
                    }
                    _ => {}
                }
            }
            PendingOp::SendCode { phone } => {
                if let Some(obj) = val.as_obj() {
                    let hash = obj.str("phone_code_hash").unwrap_or_default().to_string();
                    let timeout = obj.int("timeout").unwrap_or(60);
                    let code_type = obj
                        .get("type")
                        .and_then(TlValue::as_obj)
                        .map(|t| match t.name {
                            "auth.sentCodeTypeApp" => "Telegram app message".to_string(),
                            "auth.sentCodeTypeSms" => "SMS".to_string(),
                            "auth.sentCodeTypeCall" => "Phone call".to_string(),
                            "auth.sentCodeTypeFragmentSms" => "Fragment SMS".to_string(),
                            other => other.to_string(),
                        })
                        .unwrap_or_else(|| "Telegram app".to_string());
                    let dc_id = self.session.borrow().active_dc;
                    *self.auth_state.borrow_mut() = TelegramAuthState::PhoneCodeSent {
                        phone,
                        phone_code_hash: hash,
                        code_type,
                        timeout,
                        dc_id,
                    };
                    self.notify_ui();
                }
            }
            PendingOp::SignIn {
                phone,
                phone_code_hash,
            } => {
                if let Some(obj) = val.as_obj() {
                    if obj.name == "auth.authorizationSignUpRequired" {
                        let dc_id = self.session.borrow().active_dc;
                        *self.auth_state.borrow_mut() = TelegramAuthState::SignUpRequired {
                            phone,
                            phone_code_hash,
                            dc_id,
                        };
                        self.notify_ui();
                    } else {
                        self.complete_authorization(obj);
                    }
                }
            }
            PendingOp::SignUp | PendingOp::CheckPassword | PendingOp::ImportBotAuth { .. } => {
                if let Some(obj) = val.as_obj() {
                    self.complete_authorization(obj);
                }
            }
            PendingOp::GetPassword => {
                if let Some(obj) = val.as_obj() {
                    let hint = obj.str("hint").unwrap_or_default().to_string();
                    let srp_id = obj.long("srp_id").unwrap_or(0);
                    let srp_b = obj.bytes("srp_B").unwrap_or_default().to_vec();
                    let algo = obj.get("current_algo").and_then(TlValue::as_obj);
                    if let Some(algo) = algo {
                        let salt1 = algo.bytes("salt1").unwrap_or_default().to_vec();
                        let salt2 = algo.bytes("salt2").unwrap_or_default().to_vec();
                        let g = algo.int("g").unwrap_or(3);
                        let p = algo.bytes("p").unwrap_or_default().to_vec();
                        let dc_id = self.session.borrow().active_dc;
                        *self.auth_state.borrow_mut() = TelegramAuthState::PasswordRequired {
                            hint,
                            srp_id,
                            g,
                            p,
                            salt1,
                            salt2,
                            srp_b,
                            dc_id,
                        };
                        self.notify_ui();
                    } else {
                        self.set_error("Unsupported 2FA password algorithm returned by Telegram.");
                    }
                }
            }
            PendingOp::LogOut => {}
            PendingOp::GetSelf => {
                if let Some(users) = val.as_vec() {
                    if let Some(u) = users.first().and_then(TlValue::as_obj) {
                        self.update_self_profile_from_tl(u);
                    }
                }
            }
            PendingOp::GetDialogs => {
                if let Some(obj) = val.as_obj() {
                    self.ingest_dialogs_response(obj);
                }
            }
            PendingOp::GetDialogFilters => {
                self.ingest_dialog_filters(&val);
            }
            PendingOp::GetContacts => {
                if let Some(obj) = val.as_obj() {
                    self.ingest_contacts_response(obj);
                }
            }
            PendingOp::GetHistory { chat_id } => {
                if let Some(obj) = val.as_obj() {
                    self.ingest_history_response(chat_id, obj);
                }
            }
            PendingOp::SendMessage {
                chat_id,
                local_msg_id,
            } => {
                let server_id = extract_sent_message_id(&val);
                if let Some(app) = self.app() {
                    if !app.demo_mode.get() {
                        let mut ws = app.workspace.borrow_mut();
                        if let Some(chat) = ws.chat_mut(chat_id) {
                            if let Some(msg) =
                                chat.messages.iter_mut().find(|m| m.id == local_msg_id)
                            {
                                msg.status = DeliveryStatus::Sent;
                                if let Some(sid) = server_id {
                                    msg.id = MessageId(sid as u64);
                                }
                            }
                        }
                        ws.push_event(
                            "MTProto",
                            "Send",
                            format!("Delivered message to chat {}", chat_id.0),
                            42,
                            "LIVE",
                        );
                    }
                    app.bump();
                }
            }
            PendingOp::EditMessage
            | PendingOp::DeleteMessages
            | PendingOp::SendReaction
            | PendingOp::SendVote
            | PendingOp::ReadHistory
            | PendingOp::ToggleDialogPin
            | PendingOp::UpdatePinnedMessage
            | PendingOp::ForwardMessages
            | PendingOp::UpdateNotifySettings
            | PendingOp::EditPeerFolders => {
                self.notify_ui();
            }
            PendingOp::SearchGlobal { query } => {
                if let Some(obj) = val.as_obj() {
                    self.ingest_users_and_chats(obj);
                    let my_uid = self.session.borrow().user_id.unwrap_or(0);
                    let mut parsed = Vec::new();
                    for mv in obj.vec("messages") {
                        if let Some(m) = mv.as_obj() {
                            if let Some((cid, msg)) = self.tl_message_to_model(m, my_uid) {
                                let chat_title = self
                                    .app()
                                    .and_then(|a| {
                                        a.workspace
                                            .borrow()
                                            .chat(cid)
                                            .map(|c| c.title.clone())
                                    })
                                    .unwrap_or_else(|| msg.sender_name.clone());
                                let kind_badge = match &msg.attachment {
                                    Some(Attachment::PdfDocument { .. }) => "PDF",
                                    Some(Attachment::CodeSnippet { .. }) => "CODE",
                                    Some(Attachment::MarkdownArticle { .. }) => "ARTICLE",
                                    Some(Attachment::VoiceNote { .. }) => "VOICE",
                                    Some(Attachment::Poll { .. }) => "POLL",
                                    _ => "CLOUD",
                                }
                                .to_string();
                                let snippet = if !msg.text.is_empty() {
                                    msg.text.clone()
                                } else {
                                    format!("[{kind_badge}]")
                                };
                                parsed.push(SearchResult {
                                    chat_id: cid,
                                    chat_title,
                                    message_id: msg.id,
                                    sender_name: msg.sender_name,
                                    snippet,
                                    kind_badge,
                                    timestamp: msg.timestamp,
                                });
                            }
                        }
                    }
                    let count = parsed.len();
                    *self.live_search_results.borrow_mut() = parsed;
                    if let Some(app) = self.app() {
                        app.notify(format!("Telegram search \"{query}\": {count} results"));
                        app.bump();
                    }
                }
            }
            PendingOp::DownloadChunk {
                doc,
                offset,
                mut accumulated,
            } => {
                if let Some(obj) = val.as_obj() {
                    let chunk = obj.bytes("bytes").unwrap_or_default();
                    accumulated.extend_from_slice(chunk);
                    let next_offset = offset + chunk.len() as i64;
                    if chunk.len() >= 131_072 && next_offset < doc.size_bytes {
                        let q = encode_upload_get_document_file(
                            doc.doc_id,
                            doc.access_hash,
                            &doc.file_reference,
                            next_offset,
                            131_072,
                        );
                        let _ = self.send_rpc(
                            q,
                            PendingOp::DownloadChunk {
                                doc,
                                offset: next_offset,
                                accumulated,
                            },
                        );
                    } else {
                        self.open_downloaded_document(doc, accumulated);
                    }
                }
            }
        }
    }

    fn complete_authorization(&self, auth_obj: &TlObject) {
        let user_obj = auth_obj.get("user").and_then(TlValue::as_obj);
        let (uid, name, handle, phone) = if let Some(u) = user_obj {
            let uid = u.long("id").unwrap_or(0);
            let first = u.str("first_name").unwrap_or("Telegram");
            let last = u.str("last_name").unwrap_or("");
            let full = if last.is_empty() {
                first.to_string()
            } else {
                format!("{first} {last}")
            };
            let uname = u.str("username").unwrap_or("telegram").to_string();
            let ph = u.str("phone").unwrap_or("").to_string();
            (uid, full, uname, ph)
        } else {
            (0, "Telegram User".to_string(), "telegram".to_string(), String::new())
        };

        let dc_id = self.session.borrow().active_dc;
        {
            let mut s = self.session.borrow_mut();
            s.authorized = true;
            s.user_id = Some(uid);
            s.user_name = Some(name.clone());
            s.user_handle = Some(handle.clone());
            s.user_phone = Some(phone.clone());
        }
        self.persist_session();

        *self.auth_state.borrow_mut() = TelegramAuthState::Authorized {
            user_id: uid,
            name: name.clone(),
            handle: handle.clone(),
            phone: phone.clone(),
            dc_id,
        };
        *self.busy_label.borrow_mut() = None;
        self.clear_error();

        if let Some(app) = self.app() {
            // If user signs in to real Telegram, ensure Demo Mode is OFF so they see their real chats!
            if app.demo_mode.get() {
                app.set_demo_mode(false);
            }
            {
                let mut ws = app.workspace.borrow_mut();
                ws.current_user = User {
                    id: UserId(uid.max(1) as u64),
                    first_name: name.clone(),
                    last_name: String::new(),
                    username: handle.clone(),
                    phone: phone.clone(),
                    bio: "Signed in via FerroGram MTProto 2.0".to_string(),
                    avatar_color: color_for_id(uid),
                    initials: make_initials(&name),
                    presence: PeerPresence::Online,
                    is_verified: false,
                    is_premium: false,
                    is_bot: false,
                    has_story: false,
                    mutual_groups: 0,
                };
                ws.connection_mode = ConnectionMode::MtProtoLive {
                    dc_id: dc_id as u8,
                    user_name: name.clone(),
                    username: handle.clone(),
                    phone,
                };
                ws.push_event(
                    "MTProto",
                    "Auth",
                    format!("Signed in live as {name} (@{handle}) on DC{dc_id}"),
                    64,
                    "LIVE",
                );
            }
            app.notify(format!("Signed in to Telegram as {name}"));
            app.bump();
        }

        // Immediately sync real Telegram dialogs, folders, and contacts!
        self.sync_full_workspace();
    }

    fn update_self_profile_from_tl(&self, u: &TlObject) {
        let uid = u.long("id").unwrap_or(0);
        let first = u.str("first_name").unwrap_or("Telegram").to_string();
        let last = u.str("last_name").unwrap_or("").to_string();
        let full = if last.is_empty() {
            first.clone()
        } else {
            format!("{first} {last}")
        };
        let handle = u.str("username").unwrap_or("telegram").to_string();
        let phone = u.str("phone").unwrap_or("").to_string();
        let dc_id = self.session.borrow().active_dc;

        {
            let mut s = self.session.borrow_mut();
            s.user_id = Some(uid);
            s.user_name = Some(full.clone());
            s.user_handle = Some(handle.clone());
            s.user_phone = Some(phone.clone());
        }
        self.persist_session();
        *self.auth_state.borrow_mut() = TelegramAuthState::Authorized {
            user_id: uid,
            name: full.clone(),
            handle: handle.clone(),
            phone: phone.clone(),
            dc_id,
        };
        if let Some(app) = self.app() {
            if !app.demo_mode.get() {
                let mut ws = app.workspace.borrow_mut();
                ws.current_user.id = UserId(uid.max(1) as u64);
                ws.current_user.first_name = first;
                ws.current_user.last_name = last;
                ws.current_user.username = handle.clone();
                ws.current_user.phone = phone.clone();
                ws.current_user.initials = make_initials(&full);
                ws.current_user.avatar_color = color_for_id(uid);
                ws.connection_mode = ConnectionMode::MtProtoLive {
                    dc_id: dc_id as u8,
                    user_name: full,
                    username: handle,
                    phone,
                };
            }
            app.bump();
        }
    }

    fn ingest_users_and_chats(&self, obj: &TlObject) {
        let mut ucache = self.users_cache.borrow_mut();
        for uv in obj.vec("users") {
            if let Some(u) = uv.as_obj() {
                if u.name == "user" {
                    let uid = u.long("id").unwrap_or(0);
                    let access_hash = u.long("access_hash").unwrap_or(0);
                    let parsed = tl_user_to_model(u);
                    let cid = peer_chat_id_user(uid);
                    self.peers.borrow_mut().insert(
                        cid,
                        InputPeer::User {
                            user_id: uid,
                            access_hash,
                        },
                    );
                    ucache.insert(uid, parsed);
                }
            }
        }
        drop(ucache);

        let mut ccache = self.chats_cache.borrow_mut();
        for cv in obj.vec("chats") {
            if let Some(c) = cv.as_obj() {
                let id = c.long("id").unwrap_or(0);
                let title = c.str("title").unwrap_or("Chat").to_string();
                let uname = c.str("username").unwrap_or("").to_string();
                let flags = c.int("flags").unwrap_or(0) as u32;
                match c.name {
                    "chat" => {
                        let cid = peer_chat_id_chat(id);
                        self.peers
                            .borrow_mut()
                            .insert(cid, InputPeer::Chat { chat_id: id });
                        ccache.insert(id, (title, uname, ChatKind::Group, false));
                    }
                    "channel" => {
                        let access_hash = c.long("access_hash").unwrap_or(0);
                        let is_megagroup = (flags & (1 << 8)) != 0;
                        let is_verified = (flags & (1 << 7)) != 0;
                        let is_forum = (flags & (1 << 30)) != 0;
                        let kind = if is_megagroup {
                            ChatKind::Supergroup { is_forum }
                        } else {
                            ChatKind::Channel
                        };
                        let cid = peer_chat_id_channel(id);
                        self.peers.borrow_mut().insert(
                            cid,
                            InputPeer::Channel {
                                channel_id: id,
                                access_hash,
                            },
                        );
                        ccache.insert(id, (title, uname, kind, is_verified));
                    }
                    _ => {}
                }
            }
        }
    }

    fn ingest_dialogs_response(&self, obj: &TlObject) {
        self.ingest_users_and_chats(obj);
        let my_uid = self.session.borrow().user_id.unwrap_or(0);

        // Index top messages by (chat_id, msg_id)
        let mut top_messages: HashMap<(ChatId, i32), Message> = HashMap::new();
        for mv in obj.vec("messages") {
            if let Some(m) = mv.as_obj() {
                if let Some((cid, msg)) = self.tl_message_to_model(m, my_uid) {
                    top_messages.insert((cid, msg.id.0 as i32), msg);
                }
            }
        }

        let mut chats_out = Vec::new();
        let ucache = self.users_cache.borrow();
        let ccache = self.chats_cache.borrow();

        for dv in obj.vec("dialogs") {
            let Some(d) = dv.as_obj() else { continue };
            if d.name != "dialog" {
                continue;
            }
            let Some(peer_obj) = d.get("peer").and_then(TlValue::as_obj) else {
                continue;
            };
            let Some((cid, raw_id, peer_kind)) = decode_tl_peer(peer_obj) else {
                continue;
            };

            let flags = d.int("flags").unwrap_or(0) as u32;
            let is_pinned = (flags & (1 << 2)) != 0;
            let unread_count = d.int("unread_count").unwrap_or(0).max(0) as u32;
            let unread_mentions = d.int("unread_mentions_count").unwrap_or(0).max(0) as u32;
            let folder_id = d.int("folder_id").unwrap_or(0);
            let is_archived = folder_id == 1;
            let top_mid = d.int("top_message").unwrap_or(0);
            let is_muted = d
                .get("notify_settings")
                .and_then(TlValue::as_obj)
                .and_then(|ns| ns.int("mute_until"))
                .map(|m| m as i64 > now_unix_secs())
                .unwrap_or(false);

            let (title, username, kind, is_verified, avatar_color) = match peer_kind {
                PeerType::User => {
                    if raw_id == my_uid {
                        (
                            "Saved Messages".to_string(),
                            "saved".to_string(),
                            ChatKind::SavedMessages,
                            false,
                            0xFF0088CC,
                        )
                    } else if let Some(u) = ucache.get(&raw_id) {
                        let k = if u.is_bot {
                            ChatKind::Bot
                        } else {
                            ChatKind::Private
                        };
                        (
                            u.full_name(),
                            u.username.clone(),
                            k,
                            u.is_verified,
                            u.avatar_color,
                        )
                    } else {
                        (
                            format!("User {raw_id}"),
                            String::new(),
                            ChatKind::Private,
                            false,
                            color_for_id(raw_id),
                        )
                    }
                }
                PeerType::Chat | PeerType::Channel => {
                    if let Some((t, un, k, ver)) = ccache.get(&raw_id) {
                        (
                            t.clone(),
                            un.clone(),
                            k.clone(),
                            *ver,
                            color_for_id(raw_id),
                        )
                    } else {
                        (
                            format!("Chat {raw_id}"),
                            String::new(),
                            ChatKind::Group,
                            false,
                            color_for_id(raw_id),
                        )
                    }
                }
            };

            let mut folder_ids = vec![FolderId(0)];
            if matches!(kind, ChatKind::Private | ChatKind::Bot | ChatKind::SavedMessages) {
                folder_ids.push(FolderId(1));
            }
            if matches!(kind, ChatKind::Group | ChatKind::Supergroup { .. }) {
                folder_ids.push(FolderId(2));
            }
            if matches!(kind, ChatKind::Channel) {
                folder_ids.push(FolderId(3));
            }

            let mut messages = Vec::new();
            if let Some(m) = top_messages.remove(&(cid, top_mid)) {
                messages.push(m);
            }

            chats_out.push(Chat {
                id: cid,
                kind,
                title: title.clone(),
                username,
                description: String::new(),
                avatar_color,
                initials: make_initials(&title),
                member_count: 0,
                online_count: 0,
                is_verified,
                is_pinned,
                is_muted,
                is_archived,
                unread_count,
                unread_mentions,
                draft: String::new(),
                folder_ids,
                topics: Vec::new(),
                active_topic_id: None,
                members: Vec::new(),
                pinned_message_id: None,
                messages,
            });
        }
        drop(ucache);
        drop(ccache);

        let first_chat = chats_out.first().map(|c| c.id);
        if let Some(app) = self.app() {
            if !app.demo_mode.get() {
                let mut ws = app.workspace.borrow_mut();
                let prev_active = ws.active_chat_id;
                ws.chats = chats_out;
                if ws.chat(prev_active).is_none() {
                    if let Some(first) = first_chat {
                        ws.active_chat_id = first;
                    }
                }
                let active_id = ws.active_chat_id;
                let count = ws.chats.len();
                ws.push_event(
                    "MTProto",
                    "Sync",
                    format!("Loaded {count} live Telegram dialogs"),
                    95,
                    "LIVE",
                );
                drop(ws);
                if active_id.0 != 0 {
                    self.load_chat_history(active_id);
                }
            }
            app.bump();
        }
    }

    fn ingest_dialog_filters(&self, val: &TlValue) {
        let filter_list = val
            .as_obj()
            .map(|o| o.vec("filters"))
            .or_else(|| val.as_vec())
            .unwrap_or(&[]);

        let mut custom_folders = vec![
            ChatFolder {
                id: FolderId(0),
                name: "All Chats".to_string(),
                badge: "ALL".to_string(),
                include_archived: false,
            },
            ChatFolder {
                id: FolderId(1),
                name: "Personal".to_string(),
                badge: "DM".to_string(),
                include_archived: false,
            },
            ChatFolder {
                id: FolderId(2),
                name: "Groups".to_string(),
                badge: "GRP".to_string(),
                include_archived: false,
            },
            ChatFolder {
                id: FolderId(3),
                name: "Channels".to_string(),
                badge: "CH".to_string(),
                include_archived: false,
            },
        ];

        for fv in filter_list {
            if let Some(f) = fv.as_obj() {
                if f.name == "dialogFilter" || f.name == "dialogFilterChatlist" {
                    let fid = f.int("id").unwrap_or(0);
                    let title = f
                        .get("title")
                        .and_then(|v| {
                            v.as_str()
                                .or_else(|| v.as_obj().and_then(|o| o.str("text")))
                        })
                        .unwrap_or("Folder");
                    if fid > 0 && !title.is_empty() {
                        custom_folders.push(ChatFolder {
                            id: FolderId(100 + fid as u64),
                            name: title.to_string(),
                            badge: title.chars().take(3).collect::<String>().to_uppercase(),
                            include_archived: false,
                        });
                    }
                }
            }
        }
        custom_folders.push(ChatFolder {
            id: FolderId(99),
            name: "Archive".to_string(),
            badge: "ARC".to_string(),
            include_archived: true,
        });

        if let Some(app) = self.app() {
            if !app.demo_mode.get() {
                app.workspace.borrow_mut().folders = custom_folders;
            }
            app.bump();
        }
    }

    fn ingest_contacts_response(&self, obj: &TlObject) {
        self.ingest_users_and_chats(obj);
        let mut contacts = Vec::new();
        for uv in obj.vec("users") {
            if let Some(u) = uv.as_obj() {
                if u.name == "user" {
                    contacts.push(tl_user_to_model(u));
                }
            }
        }
        if let Some(app) = self.app() {
            if !app.demo_mode.get() {
                app.workspace.borrow_mut().users = contacts;
            }
            app.bump();
        }
    }

    fn ingest_history_response(&self, chat_id: ChatId, obj: &TlObject) {
        self.ingest_users_and_chats(obj);
        let my_uid = self.session.borrow().user_id.unwrap_or(0);

        let mut msgs = Vec::new();
        for mv in obj.vec("messages") {
            if let Some(m) = mv.as_obj() {
                if let Some((_, msg)) = self.tl_message_to_model(m, my_uid) {
                    msgs.push(msg);
                }
            }
        }
        // Telegram returns messages newest-first; reverse for chronological display
        msgs.reverse();

        let max_id = msgs.last().map(|m| m.id);
        if let Some(app) = self.app() {
            if !app.demo_mode.get() {
                let mut ws = app.workspace.borrow_mut();
                if let Some(chat) = ws.chat_mut(chat_id) {
                    chat.messages = msgs;
                    chat.unread_count = 0;
                }
            }
            app.bump();
        }
        if let Some(mid) = max_id {
            self.mark_read(chat_id, mid);
        }
    }

    fn handle_incoming_update(self: &Rc<Self>, val: &TlValue) {
        let Some(obj) = val.as_obj() else { return };
        match obj.name {
            "updateShort" => {
                if let Some(u) = obj.get("update").and_then(TlValue::as_obj) {
                    self.handle_single_update(u);
                }
            }
            "updateLoginToken" => {
                self.handle_single_update(obj);
            }
            "updates" | "updatesCombined" => {
                self.ingest_users_and_chats(obj);
                for uv in obj.vec("updates") {
                    if let Some(u) = uv.as_obj() {
                        self.handle_single_update(u);
                    }
                }
            }
            "updateShortMessage" => {
                let uid = obj.long("user_id").unwrap_or(0);
                let text = obj.str("message").unwrap_or("").to_string();
                let mid = obj.int("id").unwrap_or(0).max(1) as u64;
                let flags = obj.int("flags").unwrap_or(0) as u32;
                let is_out = (flags & (1 << 1)) != 0;
                let date = obj.int("date").unwrap_or(0) as i64;
                let cid = peer_chat_id_user(uid);
                let sender_name = self
                    .users_cache
                    .borrow()
                    .get(&uid)
                    .map(User::full_name)
                    .unwrap_or_else(|| format!("User {uid}"));
                let msg = Message {
                    id: MessageId(mid),
                    chat_id: cid,
                    topic_id: None,
                    sender_id: UserId(uid.max(1) as u64),
                    sender_name: if is_out { "You".to_string() } else { sender_name },
                    sender_color: color_for_id(uid),
                    is_outgoing: is_out,
                    timestamp: format_unix_hm(date),
                    text,
                    reply_to: None,
                    forwarded_from: None,
                    attachment: None,
                    reactions: Vec::new(),
                    inline_keyboard: Vec::new(),
                    status: DeliveryStatus::Read,
                    edited: false,
                    pinned: false,
                    views: None,
                };
                self.push_live_message(cid, msg);
            }
            "updateShortChatMessage" => {
                let chat_id_raw = obj.long("chat_id").unwrap_or(0);
                let from_id = obj.long("from_id").unwrap_or(0);
                let text = obj.str("message").unwrap_or("").to_string();
                let mid = obj.int("id").unwrap_or(0).max(1) as u64;
                let flags = obj.int("flags").unwrap_or(0) as u32;
                let is_out = (flags & (1 << 1)) != 0;
                let date = obj.int("date").unwrap_or(0) as i64;
                let cid = peer_chat_id_chat(chat_id_raw);
                let sender_name = self
                    .users_cache
                    .borrow()
                    .get(&from_id)
                    .map(User::full_name)
                    .unwrap_or_else(|| format!("User {from_id}"));
                let msg = Message {
                    id: MessageId(mid),
                    chat_id: cid,
                    topic_id: None,
                    sender_id: UserId(from_id.max(1) as u64),
                    sender_name: if is_out { "You".to_string() } else { sender_name },
                    sender_color: color_for_id(from_id),
                    is_outgoing: is_out,
                    timestamp: format_unix_hm(date),
                    text,
                    reply_to: None,
                    forwarded_from: None,
                    attachment: None,
                    reactions: Vec::new(),
                    inline_keyboard: Vec::new(),
                    status: DeliveryStatus::Read,
                    edited: false,
                    pinned: false,
                    views: None,
                };
                self.push_live_message(cid, msg);
            }
            _ => {}
        }
    }

    fn handle_single_update(self: &Rc<Self>, u: &TlObject) {
        match u.name {
            "updateLoginToken" => {
                // User scanned the QR code on their phone! Immediately call auth.exportLoginToken
                // again to retrieve `auth.loginTokenSuccess` (or `loginTokenMigrateTo`).
                if matches!(*self.auth_state.borrow(), TelegramAuthState::QrCodePending { .. }) {
                    *self.busy_label.borrow_mut() =
                        Some("QR scanned! Completing Telegram sign-in...".to_string());
                    self.invoke_export_qr_token();
                    self.notify_ui();
                }
            }
            "updateNewMessage" | "updateNewChannelMessage" => {
                let my_uid = self.session.borrow().user_id.unwrap_or(0);
                if let Some(m) = u.get("message").and_then(TlValue::as_obj) {
                    if let Some((cid, msg)) = self.tl_message_to_model(m, my_uid) {
                        self.push_live_message(cid, msg);
                    }
                }
            }
            _ => {}
        }
    }

    fn push_live_message(&self, cid: ChatId, msg: Message) {
        if let Some(app) = self.app() {
            if !app.demo_mode.get() {
                let mut ws = app.workspace.borrow_mut();
                let is_active = ws.active_chat_id == cid;
                if let Some(chat) = ws.chat_mut(cid) {
                    if !chat.messages.iter().any(|existing| existing.id == msg.id) {
                        let outgoing = msg.is_outgoing;
                        chat.messages.push(msg);
                        if !is_active && !outgoing {
                            chat.unread_count += 1;
                        }
                    }
                }
            }
            app.bump();
        }
    }

    fn tl_message_to_model(&self, m: &TlObject, my_uid: i64) -> Option<(ChatId, Message)> {
        if m.name != "message" && m.name != "messageService" {
            return None;
        }
        let peer_obj = m.get("peer_id").and_then(TlValue::as_obj)?;
        let (cid, _, _) = decode_tl_peer(peer_obj)?;
        let mid = m.int("id").unwrap_or(0).max(1) as u64;
        let flags = m.int("flags").unwrap_or(0) as u32;
        let is_out = (flags & (1 << 1)) != 0;
        let edited = (flags & (1 << 15)) != 0;
        let pinned = (flags & (1 << 24)) != 0;
        let date = m.int("date").unwrap_or(0) as i64;
        let views = m.int("views").map(|v| v.max(0) as u32);

        let sender_raw = m
            .get("from_id")
            .and_then(TlValue::as_obj)
            .and_then(decode_tl_peer)
            .map(|(_, id, _)| id)
            .unwrap_or(if is_out { my_uid } else { 0 });

        let sender_name = if is_out {
            self.session
                .borrow()
                .user_name
                .clone()
                .unwrap_or_else(|| "You".to_string())
        } else if let Some(u) = self.users_cache.borrow().get(&sender_raw) {
            u.full_name()
        } else if let Some((title, ..)) = self.chats_cache.borrow().get(&sender_raw) {
            title.clone()
        } else {
            format!("Peer {sender_raw}")
        };

        let text = if m.name == "messageService" {
            let act = m
                .get("action")
                .and_then(TlValue::as_obj)
                .map(|a| a.name)
                .unwrap_or("service event");
            format!("• {act}")
        } else {
            m.str("message").unwrap_or("").to_string()
        };

        let reply_to = m
            .get("reply_to")
            .and_then(TlValue::as_obj)
            .and_then(|r| r.int("reply_to_msg_id"))
            .map(|rid| ReplyPreview {
                message_id: MessageId(rid.max(1) as u64),
                sender_name: "Reply".to_string(),
                excerpt: format!("Message #{rid}"),
            });

        let forwarded_from = m
            .get("fwd_from")
            .and_then(TlValue::as_obj)
            .map(|fwd| {
                fwd.str("from_name")
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| "Forwarded".to_string())
            });

        let attachment = m
            .get("media")
            .and_then(TlValue::as_obj)
            .and_then(|media| self.tl_media_to_attachment(cid, MessageId(mid), media));

        let reactions = m
            .get("reactions")
            .and_then(TlValue::as_obj)
            .map(|rx| {
                rx.vec("results")
                    .iter()
                    .filter_map(TlValue::as_obj)
                    .filter_map(|rc| {
                        let em = rc
                            .get("reaction")
                            .and_then(TlValue::as_obj)
                            .and_then(|r| r.str("emoticon"))?;
                        let count = rc.int("count").unwrap_or(1).max(1) as u32;
                        let chosen = rc.int("chosen_order").is_some();
                        Some(Reaction {
                            emoji: em.to_string(),
                            count,
                            chosen_by_me: chosen,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();

        Some((
            cid,
            Message {
                id: MessageId(mid),
                chat_id: cid,
                topic_id: None,
                sender_id: UserId(sender_raw.max(1) as u64),
                sender_name,
                sender_color: color_for_id(sender_raw),
                is_outgoing: is_out,
                timestamp: format_unix_hm(date),
                text,
                reply_to,
                forwarded_from,
                attachment,
                reactions,
                inline_keyboard: Vec::new(),
                status: DeliveryStatus::Read,
                edited,
                pinned,
                views,
            },
        ))
    }

    fn tl_media_to_attachment(
        &self,
        cid: ChatId,
        mid: MessageId,
        media: &TlObject,
    ) -> Option<Attachment> {
        match media.name {
            "messageMediaDocument" => {
                let doc = media.get("document").and_then(TlValue::as_obj)?;
                let doc_id = doc.long("id").unwrap_or(0);
                let access_hash = doc.long("access_hash").unwrap_or(0);
                let file_reference = doc.bytes("file_reference").unwrap_or_default().to_vec();
                let dc_id = doc.int("dc_id").unwrap_or(2);
                let mime = doc.str("mime_type").unwrap_or("application/octet-stream").to_string();
                let size_bytes = doc.long("size").unwrap_or(0);
                let mut filename = format!("doc_{doc_id}");
                let mut voice_secs: Option<u32> = None;

                for attr_v in doc.vec("attributes") {
                    if let Some(attr) = attr_v.as_obj() {
                        if attr.name == "documentAttributeFilename" {
                            if let Some(fn_s) = attr.str("file_name") {
                                filename = fn_s.to_string();
                            }
                        } else if attr.name == "documentAttributeAudio" {
                            let flags = attr.int("flags").unwrap_or(0) as u32;
                            if (flags & (1 << 10)) != 0 {
                                voice_secs = Some(attr.int("duration").unwrap_or(5).max(1) as u32);
                            }
                        }
                    }
                }

                let att_id = format!("tgdoc-{doc_id}");
                self.docs.borrow_mut().insert(
                    att_id.clone(),
                    TelegramDocRef {
                        attachment_id: att_id.clone(),
                        doc_id,
                        access_hash,
                        file_reference,
                        dc_id,
                        filename: filename.clone(),
                        mime_type: mime.clone(),
                        size_bytes,
                    },
                );

                if let Some(dur) = voice_secs {
                    return Some(Attachment::VoiceNote {
                        id: att_id,
                        duration_secs: dur,
                        waveform: vec![
                            0.25, 0.55, 0.85, 0.45, 0.72, 0.92, 0.38, 0.65, 0.80, 0.50, 0.62,
                            0.35, 0.74, 0.88, 0.42, 0.30,
                        ],
                        transcript: None,
                        listened: false,
                    });
                }

                let lower = filename.to_ascii_lowercase();
                if mime == "application/pdf" || lower.ends_with(".pdf") {
                    return Some(Attachment::PdfDocument {
                        id: att_id,
                        title: filename.clone(),
                        filename,
                        page_count: 1,
                        size_kb: ((size_bytes + 1023) / 1024).max(1) as u32,
                        author: "Telegram Cloud".to_string(),
                        bytes: Vec::new(), // Downloaded on demand via upload.getFile!
                    });
                }
                if lower.ends_with(".md") || lower.ends_with(".markdown") {
                    return Some(Attachment::MarkdownArticle {
                        id: att_id,
                        title: filename,
                        subtitle: format!("{} KB · Tap to download from Telegram", (size_bytes + 1023) / 1024),
                        author: "Telegram Cloud".to_string(),
                        read_minutes: 2,
                        markdown: String::new(),
                    });
                }
                if let Some(lang) = infer_code_language(&lower) {
                    return Some(Attachment::CodeSnippet {
                        id: att_id,
                        filename,
                        language: lang.to_string(),
                        code: format!("// Tap 'Open in FerroText' to download ({size_bytes} bytes from Telegram Cloud)"),
                        description: "Telegram document attachment".to_string(),
                    });
                }
                Some(Attachment::PhotoCard {
                    id: att_id,
                    title: filename,
                    caption: format!("{mime} · {} KB", (size_bytes + 1023) / 1024),
                    width: 640,
                    height: 360,
                    accent_hex: 0xFF0088CC,
                    secondary_hex: 0xFF1E293B,
                    badge: "FILE".to_string(),
                })
            }
            "messageMediaPhoto" => Some(Attachment::PhotoCard {
                id: format!("tgphoto-{}", mid.0),
                title: "Telegram Photo".to_string(),
                caption: "Cloud photo attachment".to_string(),
                width: 1280,
                height: 720,
                accent_hex: 0xFF2AABEE,
                secondary_hex: 0xFF1D4ED8,
                badge: "PHOTO".to_string(),
            }),
            "messageMediaPoll" => {
                let poll = media.get("poll").and_then(TlValue::as_obj)?;
                let question = poll
                    .get("question")
                    .and_then(|v| {
                        v.as_str()
                            .or_else(|| v.as_obj().and_then(|o| o.str("text")))
                    })
                    .unwrap_or("Telegram Poll")
                    .to_string();
                let mut raw_opts = Vec::new();
                let mut options = Vec::new();
                for av in poll.vec("answers") {
                    if let Some(a) = av.as_obj() {
                        let txt = a
                            .get("text")
                            .and_then(|v| {
                                v.as_str()
                                    .or_else(|| v.as_obj().and_then(|o| o.str("text")))
                            })
                            .unwrap_or("Option")
                            .to_string();
                        raw_opts.push(a.bytes("option").unwrap_or_default().to_vec());
                        options.push(PollOption {
                            text: txt,
                            votes: 0,
                            chosen_by_me: false,
                        });
                    }
                }
                if let Some(results) = media.get("results").and_then(TlValue::as_obj) {
                    for rv in results.vec("results") {
                        if let Some(r) = rv.as_obj() {
                            let opt = r.bytes("option").unwrap_or_default();
                            let voters = r.int("voters").unwrap_or(0).max(0) as u32;
                            let chosen = (r.int("flags").unwrap_or(0) & 1) != 0;
                            if let Some(idx) = raw_opts.iter().position(|o| o.as_slice() == opt) {
                                options[idx].votes = voters;
                                options[idx].chosen_by_me = chosen;
                            }
                        }
                    }
                }
                self.poll_options.borrow_mut().insert((cid, mid), raw_opts);
                Some(Attachment::Poll {
                    id: format!("tgpoll-{}", mid.0),
                    question,
                    options,
                    is_anonymous: true,
                    allows_multiple: false,
                    is_quiz: false,
                    correct_option: None,
                    explanation: None,
                    closed: false,
                })
            }
            "messageMediaWebPage" => {
                let wp = media.get("webpage").and_then(TlValue::as_obj)?;
                if wp.name != "webPage" {
                    return None;
                }
                Some(Attachment::LinkPreview {
                    url: wp.str("url").unwrap_or("").to_string(),
                    site_name: wp.str("site_name").unwrap_or("Link").to_string(),
                    title: wp.str("title").unwrap_or("Web Preview").to_string(),
                    description: wp.str("description").unwrap_or("").to_string(),
                })
            }
            _ => None,
        }
    }

    fn open_downloaded_document(&self, doc: TelegramDocRef, bytes: Vec<u8>) {
        let Some(app) = self.app() else { return };
        let lower = doc.filename.to_ascii_lowercase();
        if doc.mime_type == "application/pdf" || lower.ends_with(".pdf") {
            app.open_artifact(OpenArtifactRequest::Pdf {
                id: doc.attachment_id,
                title: doc.filename.clone(),
                filename: doc.filename,
                bytes: Rc::new(bytes),
            });
        } else if lower.ends_with(".md") || lower.ends_with(".markdown") {
            let markdown = String::from_utf8_lossy(&bytes).into_owned();
            app.open_artifact(OpenArtifactRequest::Markdown {
                id: doc.attachment_id,
                title: doc.filename,
                markdown,
            });
        } else {
            let code = String::from_utf8_lossy(&bytes).into_owned();
            let language = infer_code_language(&lower).unwrap_or("text").to_string();
            app.open_artifact(OpenArtifactRequest::Code {
                id: doc.attachment_id,
                filename: doc.filename,
                language,
                code,
            });
        }
    }
}

// ============================================================================
// Helpers
// ============================================================================

#[derive(Clone, Copy)]
enum PeerType {
    User,
    Chat,
    Channel,
}

fn peer_chat_id_user(id: i64) -> ChatId {
    ChatId(10_000_000_000 + id.unsigned_abs())
}

fn peer_chat_id_chat(id: i64) -> ChatId {
    ChatId(20_000_000_000 + id.unsigned_abs())
}

fn peer_chat_id_channel(id: i64) -> ChatId {
    ChatId(30_000_000_000 + id.unsigned_abs())
}

fn decode_tl_peer(obj: &TlObject) -> Option<(ChatId, i64, PeerType)> {
    match obj.name {
        "peerUser" => {
            let id = obj.long("user_id")?;
            Some((peer_chat_id_user(id), id, PeerType::User))
        }
        "peerChat" => {
            let id = obj.long("chat_id")?;
            Some((peer_chat_id_chat(id), id, PeerType::Chat))
        }
        "peerChannel" => {
            let id = obj.long("channel_id")?;
            Some((peer_chat_id_channel(id), id, PeerType::Channel))
        }
        _ => None,
    }
}

fn tl_user_to_model(u: &TlObject) -> User {
    let uid = u.long("id").unwrap_or(0);
    let first_name = u.str("first_name").unwrap_or("User").to_string();
    let last_name = u.str("last_name").unwrap_or("").to_string();
    let username = u.str("username").unwrap_or("").to_string();
    let phone = u.str("phone").unwrap_or("").to_string();
    let flags = u.int("flags").unwrap_or(0) as u32;
    let is_bot = (flags & (1 << 14)) != 0;
    let is_verified = (flags & (1 << 17)) != 0;
    let is_premium = (flags & (1 << 28)) != 0;
    let presence = match u
        .get("status")
        .and_then(TlValue::as_obj)
        .map(|s| s.name)
    {
        Some("userStatusOnline") => PeerPresence::Online,
        Some("userStatusRecently") => PeerPresence::Recently,
        Some("userStatusOffline") => PeerPresence::LastSeen("offline".to_string()),
        _ if is_bot => PeerPresence::Bot,
        _ => PeerPresence::Recently,
    };
    let full = if last_name.is_empty() {
        first_name.clone()
    } else {
        format!("{first_name} {last_name}")
    };
    User {
        id: UserId(uid.max(1) as u64),
        first_name,
        last_name,
        username,
        phone,
        bio: String::new(),
        avatar_color: color_for_id(uid),
        initials: make_initials(&full),
        presence,
        is_verified,
        is_premium,
        is_bot,
        has_story: false,
        mutual_groups: 0,
    }
}

fn extract_sent_message_id(val: &TlValue) -> Option<i32> {
    let obj = val.as_obj()?;
    if let Some(id) = obj.int("id") {
        return Some(id);
    }
    for uv in obj.vec("updates") {
        if let Some(u) = uv.as_obj() {
            if u.name == "updateMessageID" {
                if let Some(id) = u.int("id") {
                    return Some(id);
                }
            }
        }
    }
    None
}

fn normalize_phone(raw: &str) -> String {
    let mut out = String::new();
    for ch in raw.chars() {
        if ch == '+' && out.is_empty() {
            out.push('+');
        } else if ch.is_ascii_digit() {
            out.push(ch);
        }
    }
    if !out.starts_with('+') && !out.is_empty() {
        out.insert(0, '+');
    }
    out
}

fn friendly_rpc_error(err: &RpcError) -> String {
    match err.message.as_str() {
        "API_ID_INVALID" => {
            "Invalid Telegram api_id / api_hash — check your credentials at my.telegram.org/apps."
                .to_string()
        }
        "PHONE_NUMBER_INVALID" => "Invalid phone number format. Include country code (e.g. +48...).".to_string(),
        "PHONE_CODE_INVALID" => "Incorrect verification code — please try again.".to_string(),
        "PHONE_CODE_EXPIRED" => "Verification code expired — request a fresh code.".to_string(),
        "PASSWORD_HASH_INVALID" => "Incorrect 2FA cloud password — please try again.".to_string(),
        "AUTH_TOKEN_EXPIRED" => "QR code expired — refreshing automatically...".to_string(),
        "ACCESS_TOKEN_INVALID" => "Invalid @BotFather bot token.".to_string(),
        other if other.starts_with("FLOOD_WAIT_") => {
            let secs = other.trim_start_matches("FLOOD_WAIT_");
            format!("Telegram rate limit: please wait {secs}s before retrying.")
        }
        other => format!("Telegram error ({}): {other}", err.code),
    }
}

fn infer_code_language(filename_lower: &str) -> Option<&'static str> {
    if filename_lower.ends_with(".rs") {
        Some("rust")
    } else if filename_lower.ends_with(".ts") || filename_lower.ends_with(".tsx") {
        Some("typescript")
    } else if filename_lower.ends_with(".js") || filename_lower.ends_with(".mjs") {
        Some("javascript")
    } else if filename_lower.ends_with(".py") {
        Some("python")
    } else if filename_lower.ends_with(".json") {
        Some("json")
    } else if filename_lower.ends_with(".toml") {
        Some("toml")
    } else if filename_lower.ends_with(".wgsl") {
        Some("wgsl")
    } else if filename_lower.ends_with(".sh") {
        Some("bash")
    } else if filename_lower.ends_with(".c")
        || filename_lower.ends_with(".h")
        || filename_lower.ends_with(".cpp")
    {
        Some("cpp")
    } else {
        None
    }
}

fn make_initials(name: &str) -> String {
    let mut chars = Vec::new();
    for word in name.split_whitespace().take(2) {
        if let Some(c) = word.chars().next() {
            chars.push(c.to_ascii_uppercase());
        }
    }
    if chars.is_empty() {
        "TG".to_string()
    } else {
        chars.into_iter().collect()
    }
}

fn color_for_id(id: i64) -> u32 {
    const PALETTE: [u32; 8] = [
        0xFF2AABEE, 0xFF6366F1, 0xFF10B981, 0xFFF59E0B, 0xFFEC4899, 0xFF06B6D4, 0xFF8B5CF6,
        0xFFEF4444,
    ];
    PALETTE[(id.unsigned_abs() as usize) % PALETTE.len()]
}

fn now_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(1_700_000_000)
}

fn format_unix_hm(secs: i64) -> String {
    if secs <= 0 {
        return "Now".to_string();
    }
    let day_secs = secs.rem_euclid(86_400);
    let h = day_secs / 3600;
    let m = (day_secs % 3600) / 60;
    format!("{h:02}:{m:02}")
}

fn platform_device_strings() -> (&'static str, &'static str) {
    #[cfg(target_os = "emscripten")]
    {
        ("FerroGram WebGPU", "Browser WASM")
    }
    #[cfg(all(not(target_os = "emscripten"), target_os = "macos"))]
    {
        ("FerroGram macOS", "macOS")
    }
    #[cfg(all(not(target_os = "emscripten"), windows))]
    {
        ("FerroGram Windows", "Windows 11")
    }
    #[cfg(all(not(target_os = "emscripten"), target_os = "linux"))]
    {
        ("FerroGram Linux", "Linux")
    }
    #[cfg(not(any(
        target_os = "emscripten",
        target_os = "macos",
        windows,
        target_os = "linux"
    )))]
    {
        ("FerroGram", "Desktop")
    }
}
