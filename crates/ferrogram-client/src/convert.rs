//! Translates what the server sends into the model, and the model into what the server takes.

use ferrogram_core::text::{byte_offset, utf16_len};
use ferrogram_core::*;
use ferrogram_mtproto::{tl, Tl, TlObject, TlValue};
use std::rc::Rc;

/// The objects of a vector.
pub fn objects<'a>(object: &'a TlObject, field: &str) -> impl Iterator<Item = &'a TlObject> {
    object.vec(field).iter().filter_map(TlValue::as_obj)
}

pub fn text(object: &TlObject, field: &str) -> String {
    object.str(field).unwrap_or_default().to_string()
}

pub fn peer(object: &TlObject) -> Option<PeerId> {
    Some(match object.name {
        "peerUser" => PeerId::user(object.long("user_id")?),
        "peerChat" => PeerId::group(object.long("chat_id")?),
        "peerChannel" => PeerId::channel(object.long("channel_id")?),
        _ => return None,
    })
}

pub fn peer_of(object: &TlObject, field: &str) -> Option<PeerId> {
    object.obj(field).and_then(peer)
}

/// The chat a pinned or a folder entry names.
pub fn dialog_peer(value: &TlValue) -> Option<PeerId> {
    peer_of(value.as_obj()?, "peer")
}

/// The peer of an input peer, as folders hold them.
pub fn input_peer_id(object: &TlObject, me: i64) -> Option<PeerId> {
    Some(match object.name {
        "inputPeerSelf" => PeerId::user(me),
        "inputPeerUser" | "inputPeerUserFromMessage" => PeerId::user(object.long("user_id")?),
        "inputPeerChat" => PeerId::group(object.long("chat_id")?),
        "inputPeerChannel" | "inputPeerChannelFromMessage" => PeerId::channel(object.long("channel_id")?),
        _ => return None,
    })
}

// ---------------------------------------------------------------------------------------------
// Peers
// ---------------------------------------------------------------------------------------------

/// Makes a JPEG of the few bytes that come with a message. The header every such picture shares
/// is left out of them; the first bytes hold the size.
pub fn expand_stripped(bytes: &[u8]) -> Option<Vec<u8>> {
    const HEADER: &str = "ffd8ffe000104a46494600010100000100010000ffdb004300281c1e231e19282321232d2b28303c64413c37373c7b585d4964918099968f808c8aa0b4e6c3a0aadaad8a8cc8ffcbdaeef5ffffff9bc1fffffffaffe6fdfff8ffdb0043012b2d2d3c353c76414176f8a58ca5f8f8f8f8f8f8f8f8f8f8f8f8f8f8f8f8f8f8f8f8f8f8f8f8f8f8f8f8f8f8f8f8f8f8f8f8f8f8f8f8f8f8f8f8f8f8f8f8f8f8ffc00011080000000003012200021101031101ffc4001f0000010501010101010100000000000000000102030405060708090a0bffc400b5100002010303020403050504040000017d01020300041105122131410613516107227114328191a1082342b1c11552d1f02433627282090a161718191a25262728292a3435363738393a434445464748494a535455565758595a636465666768696a737475767778797a838485868788898a92939495969798999aa2a3a4a5a6a7a8a9aab2b3b4b5b6b7b8b9bac2c3c4c5c6c7c8c9cad2d3d4d5d6d7d8d9dae1e2e3e4e5e6e7e8e9eaf1f2f3f4f5f6f7f8f9faffc4001f0100030101010101010101010000000000000102030405060708090a0bffc400b51100020102040403040705040400010277000102031104052131061241510761711322328108144291a1b1c109233352f0156272d10a162434e125f11718191a262728292a35363738393a434445464748494a535455565758595a636465666768696a737475767778797a82838485868788898a92939495969798999aa2a3a4a5a6a7a8a9aab2b3b4b5b6b7b8b9bac2c3c4c5c6c7c8c9cad2d3d4d5d6d7d8d9dae2e3e4e5e6e7e8e9eaf2f3f4f5f6f7f8f9faffda000c03010002110311003f00";
    if bytes.len() < 3 || bytes[0] != 1 {
        return None;
    }
    let mut out = ferrogram_mtproto::hex_decode(HEADER).ok()?;
    out[164] = bytes[1];
    out[166] = bytes[2];
    out.extend_from_slice(&bytes[3..]);
    out.extend_from_slice(&[0xff, 0xd9]);
    Some(out)
}

fn tiny(bytes: Option<&[u8]>) -> Option<Blob> {
    expand_stripped(bytes?).map(Blob::new)
}

fn peer_photo(peer: PeerId, photo: Option<&TlObject>) -> Option<PeerPhoto> {
    let photo = photo?;
    let id = photo.long("photo_id")?;
    let dc = photo.int("dc_id").unwrap_or(0);
    let file = |big: bool| FileRef {
        key: format!("peer/{id}/{}", if big { "big" } else { "small" }).into(),
        source: FileSource::PeerPhoto { peer, photo_id: id, big },
        dc,
        size: 0,
    };
    Some(PeerPhoto { small: file(false), big: file(true), tiny: tiny(photo.bytes("stripped_thumb")) })
}

pub fn presence(status: Option<&TlObject>) -> Presence {
    match status {
        Some(status) => match status.name {
            "userStatusOnline" => Presence::Online { until: status.int("expires").unwrap_or(0) as i64 },
            "userStatusOffline" => Presence::Offline { was_online: status.int("was_online").unwrap_or(0) as i64 },
            "userStatusRecently" => Presence::Recently,
            "userStatusLastWeek" => Presence::LastWeek,
            "userStatusLastMonth" => Presence::LastMonth,
            _ => Presence::Hidden,
        },
        None => Presence::Hidden,
    }
}

fn username(object: &TlObject) -> String {
    match object.str("username") {
        Some(name) if !name.is_empty() => name.to_string(),
        _ => objects(object, "usernames").find(|name| name.flag("active")).map(|name| text(name, "username")).unwrap_or_default(),
    }
}

fn color(object: &TlObject, id: i64) -> i32 {
    object.obj("color").and_then(|color| color.int("color")).unwrap_or((id.rem_euclid(7)) as i32)
}

/// The picture somebody has chosen to stand beside their name, while it lasts.
pub fn emoji_status(object: Option<&TlObject>) -> Option<i64> {
    let object = object?;
    let over = object.int("until").is_some_and(|until| i64::from(until) <= time::now());
    object.long("document_id").filter(|_| !over)
}

pub fn user(object: &TlObject) -> Option<User> {
    if object.name != "user" {
        return None;
    }
    let id = object.long("id")?;
    Some(User {
        id,
        access_hash: object.long("access_hash").unwrap_or(0),
        first_name: text(object, "first_name"),
        last_name: text(object, "last_name"),
        username: username(object),
        phone: text(object, "phone"),
        bio: String::new(),
        photo: peer_photo(PeerId::user(id), object.obj("photo")),
        presence: presence(object.obj("status")),
        is_self: object.flag("self"),
        is_contact: object.flag("contact"),
        is_mutual: object.flag("mutual_contact"),
        is_bot: object.flag("bot"),
        is_verified: object.flag("verified"),
        is_premium: object.flag("premium"),
        status: emoji_status(object.obj("emoji_status")),
        is_scam: object.flag("scam") || object.flag("fake"),
        is_deleted: object.flag("deleted"),
        is_blocked: false,
        is_support: object.flag("support") || id == 777_000,
        commands: Vec::new(),
        menu: None,
        has_page: object.flag("bot_has_main_app"),
        has_menu_app: object.flag("bot_attach_menu"),
        stays_out: object.flag("bot_nochats"),
        inline_hint: object.str("bot_inline_placeholder").map(str::to_string),
        color: color(object, id),
        min: object.flag("min"),
    })
}

pub fn admin_rights(object: &TlObject) -> AdminRights {
    AdminRights {
        change_info: object.flag("change_info"),
        post_messages: object.flag("post_messages"),
        edit_messages: object.flag("edit_messages"),
        delete_messages: object.flag("delete_messages"),
        ban_users: object.flag("ban_users"),
        invite_users: object.flag("invite_users"),
        pin_messages: object.flag("pin_messages"),
        add_admins: object.flag("add_admins"),
        manage_call: object.flag("manage_call"),
        manage_topics: object.flag("manage_topics"),
    }
}

pub fn admin_rights_tl(rights: &AdminRights) -> Tl {
    tl("chatAdminRights")
        .flag("change_info", rights.change_info)
        .flag("post_messages", rights.post_messages)
        .flag("edit_messages", rights.edit_messages)
        .flag("delete_messages", rights.delete_messages)
        .flag("ban_users", rights.ban_users)
        .flag("invite_users", rights.invite_users)
        .flag("pin_messages", rights.pin_messages)
        .flag("add_admins", rights.add_admins)
        .flag("manage_call", rights.manage_call)
        .flag("manage_topics", rights.manage_topics)
}

pub fn restrictions(object: &TlObject) -> Restrictions {
    Restrictions {
        send_messages: object.flag("send_messages") || object.flag("send_plain"),
        send_media: object.flag("send_media") || object.flag("send_photos") && object.flag("send_docs"),
        send_stickers: object.flag("send_stickers"),
        send_polls: object.flag("send_polls"),
        embed_links: object.flag("embed_links"),
        invite_users: object.flag("invite_users"),
        pin_messages: object.flag("pin_messages"),
        change_info: object.flag("change_info"),
        until: object.int("until_date").unwrap_or(0) as i64,
    }
}

pub fn restrictions_tl(rights: &Restrictions) -> Tl {
    tl("chatBannedRights")
        .flag("send_messages", rights.send_messages)
        .flag("send_plain", rights.send_messages)
        .flag("send_media", rights.send_media)
        .flag("send_stickers", rights.send_stickers)
        .flag("send_gifs", rights.send_stickers)
        .flag("send_games", rights.send_stickers)
        .flag("send_inline", rights.send_stickers)
        .flag("send_polls", rights.send_polls)
        .flag("embed_links", rights.embed_links)
        .flag("invite_users", rights.invite_users)
        .flag("pin_messages", rights.pin_messages)
        .flag("change_info", rights.change_info)
        .arg("until_date", rights.until as i32)
}

/// A group or a channel, and whether the server sent only a part of it.
pub fn chat(object: &TlObject) -> Option<(Chat, bool)> {
    let id = object.long("id")?;
    let title = text(object, "title");
    match object.name {
        "chat" | "chatForbidden" => {
            let peer = PeerId::group(id);
            let mut chat = Chat::new(peer, ChatKind::Group, title);
            chat.creator = object.flag("creator");
            chat.left = object.flag("left") || object.flag("deactivated") || object.name == "chatForbidden";
            chat.protected = object.flag("noforwards");
            chat.member_count = object.int("participants_count").unwrap_or(0);
            chat.photo = peer_photo(peer, object.obj("photo"));
            chat.admin = object.obj("admin_rights").map(admin_rights);
            chat.default_restrictions = object.obj("default_banned_rights").map(restrictions).unwrap_or_default();
            chat.moved_to = object.obj("migrated_to").and_then(|to| to.long("channel_id")).map(PeerId::channel);
            Some((chat, false))
        }
        "channel" | "channelForbidden" => {
            let peer = PeerId::channel(id);
            let kind = if object.flag("broadcast") { ChatKind::Channel } else { ChatKind::Supergroup };
            let mut chat = Chat::new(peer, kind, title);
            chat.access_hash = object.long("access_hash").unwrap_or(0);
            chat.username = username(object);
            chat.creator = object.flag("creator");
            chat.left = object.flag("left") || object.name == "channelForbidden";
            chat.join_to_send = object.flag("join_to_send");
            chat.join_by_request = object.flag("join_request");
            chat.signatures = object.flag("signatures");
            chat.verified = object.flag("verified");
            chat.status = emoji_status(object.obj("emoji_status"));
            chat.scam = object.flag("scam") || object.flag("fake");
            chat.forum = object.flag("forum");
            chat.protected = object.flag("noforwards");
            chat.member_count = object.int("participants_count").unwrap_or(0);
            chat.photo = peer_photo(peer, object.obj("photo"));
            chat.color = color(object, id);
            chat.admin = object.obj("admin_rights").map(admin_rights);
            chat.restrictions = object.obj("banned_rights").map(restrictions).unwrap_or_default();
            chat.default_restrictions = object.obj("default_banned_rights").map(restrictions).unwrap_or_default();
            Some((chat, object.flag("min")))
        }
        _ => None,
    }
}

pub fn invite_link(object: &TlObject) -> Option<InviteLink> {
    // The other kind is that people ask without a link.
    (object.name == "chatInviteExported").then(|| InviteLink {
        link: text(object, "link"),
        title: text(object, "title"),
        creator: object.long("admin_id").unwrap_or(0),
        date: object.int("date").unwrap_or(0).into(),
        expires: object.int("expire_date").unwrap_or(0).into(),
        limit: object.int("usage_limit").unwrap_or(0),
        used: object.int("usage").unwrap_or(0),
        approval: object.flag("request_needed"),
        waiting: object.int("requested").unwrap_or(0),
        permanent: object.flag("permanent"),
        revoked: object.flag("revoked"),
    })
}

pub fn join_request(object: &TlObject) -> Option<JoinRequest> {
    Some(JoinRequest {
        user: object.long("user_id")?,
        about: text(object, "about"),
        date: object.int("date").unwrap_or(0).into(),
    })
}

pub fn member(object: &TlObject) -> Option<Member> {
    let user = object.long("user_id").or_else(|| peer_of(object, "peer").map(PeerId::bare))?;
    let (role, rights) = match object.name {
        "channelParticipantCreator" | "chatParticipantCreator" => (MemberRole::Owner, AdminRights::ALL),
        "channelParticipantAdmin" => {
            (MemberRole::Admin, object.obj("admin_rights").map(admin_rights).unwrap_or_default())
        }
        "chatParticipantAdmin" => (MemberRole::Admin, AdminRights::ALL),
        "channelParticipantBanned" => {
            let banned = object.obj("banned_rights").is_some_and(|rights| rights.flag("view_messages"));
            (if banned { MemberRole::Banned } else { MemberRole::Restricted }, AdminRights::default())
        }
        "channelParticipantLeft" => return None,
        _ => (MemberRole::Member, AdminRights::default()),
    };
    Some(Member { user, role, title: text(object, "rank"), joined: object.int("date").unwrap_or(0) as i64, rights })
}

/// The button of a bot beside the input, unless it only opens the commands.
pub fn bot_menu(button: &TlObject) -> Option<BotMenu> {
    (button.name == "botMenuButton").then(|| BotMenu { text: text(button, "text"), url: text(button, "url") })
}

pub fn bot_commands(info: &TlObject) -> Vec<BotCommand> {
    objects(info, "commands")
        .map(|command| BotCommand { command: text(command, "command"), description: text(command, "description") })
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Text
// ---------------------------------------------------------------------------------------------

/// Puts the entities of the server on a text. Their offsets count UTF-16 units.
pub fn rich_text(body: &str, entities: &[TlValue]) -> RichText {
    let mut out = RichText::plain(body);
    for entity in entities.iter().filter_map(TlValue::as_obj) {
        let kind = match entity.name {
            "messageEntityBold" => EntityKind::Bold,
            "messageEntityItalic" => EntityKind::Italic,
            "messageEntityUnderline" => EntityKind::Underline,
            "messageEntityStrike" => EntityKind::Strike,
            "messageEntitySpoiler" => EntityKind::Spoiler,
            "messageEntityCode" => EntityKind::Code,
            "messageEntityPre" => EntityKind::Pre(text(entity, "language")),
            "messageEntityBlockquote" => EntityKind::Quote,
            "messageEntityUrl" => EntityKind::Url,
            "messageEntityTextUrl" => EntityKind::TextUrl(text(entity, "url")),
            "messageEntityEmail" => EntityKind::Email,
            "messageEntityPhone" => EntityKind::Phone,
            "messageEntityMention" => EntityKind::Mention,
            "messageEntityMentionName" => EntityKind::MentionUser(entity.long("user_id").unwrap_or(0)),
            "messageEntityHashtag" | "messageEntityCashtag" => EntityKind::Hashtag,
            "messageEntityBotCommand" => EntityKind::Command,
            "messageEntityCustomEmoji" => EntityKind::CustomEmoji(entity.long("document_id").unwrap_or(0)),
            _ => continue,
        };
        let offset = entity.int("offset").unwrap_or(0).max(0) as usize;
        let length = entity.int("length").unwrap_or(0).max(0) as usize;
        let start = byte_offset(body, offset);
        let end = byte_offset(body, offset + length);
        if end > start {
            out.entities.push(TextEntity { start, len: end - start, kind });
        }
    }
    out.entities.sort_by_key(|entity| (entity.start, std::cmp::Reverse(entity.len)));
    out
}

/// The entities of a text for the server, or nothing when it finds them itself.
/// The form of a text on the wire. A person who is named needs what `person` makes of their id.
pub fn entities_tl(body: &RichText, person: impl Fn(i64) -> Tl) -> Option<Vec<Tl>> {
    let entities: Vec<Tl> = body
        .entities
        .iter()
        .filter_map(|entity| {
            let name = match &entity.kind {
                EntityKind::Bold => "messageEntityBold",
                EntityKind::Italic => "messageEntityItalic",
                EntityKind::Underline => "messageEntityUnderline",
                EntityKind::Strike => "messageEntityStrike",
                EntityKind::Spoiler => "messageEntitySpoiler",
                EntityKind::Code => "messageEntityCode",
                EntityKind::Pre(_) => "messageEntityPre",
                EntityKind::Quote => "messageEntityBlockquote",
                EntityKind::TextUrl(_) => "messageEntityTextUrl",
                EntityKind::CustomEmoji(_) => "messageEntityCustomEmoji",
                EntityKind::MentionUser(_) => "inputMessageEntityMentionName",
                _ => return None,
            };
            let offset = utf16_len(&body.text[..entity.start]) as i32;
            let length = utf16_len(&body.text[entity.start..entity.end()]) as i32;
            let value = tl(name).arg("offset", offset).arg("length", length);
            Some(match &entity.kind {
                EntityKind::Pre(language) => value.arg("language", language),
                EntityKind::TextUrl(link) => value.arg("url", text::with_scheme(link)),
                EntityKind::CustomEmoji(id) => value.arg("document_id", *id),
                EntityKind::MentionUser(id) => value.arg("user_id", person(*id)),
                _ => value,
            })
        })
        .collect();
    (!entities.is_empty()).then_some(entities)
}

pub fn text_with_entities(object: Option<&TlObject>) -> RichText {
    object.map(|object| rich_text(object.str("text").unwrap_or_default(), object.vec("entities"))).unwrap_or_default()
}

// ---------------------------------------------------------------------------------------------
// Media
// ---------------------------------------------------------------------------------------------

struct Size {
    kind: String,
    width: i32,
    height: i32,
    bytes: i64,
    cached: Option<Blob>,
}

fn sizes(values: &[TlValue]) -> (Vec<Size>, Option<Blob>) {
    let mut found = Vec::new();
    let mut small = None;
    for size in values.iter().filter_map(TlValue::as_obj) {
        let (width, height) = (size.int("w").unwrap_or(0), size.int("h").unwrap_or(0));
        let kind = text(size, "type");
        match size.name {
            "photoStrippedSize" => small = tiny(size.bytes("bytes")),
            "photoSize" => {
                let bytes = size.int("size").unwrap_or(0) as i64;
                found.push(Size { kind, width, height, bytes, cached: None });
            }
            "photoSizeProgressive" => {
                let bytes = size.vec("sizes").iter().filter_map(TlValue::as_int).max().unwrap_or(0) as i64;
                found.push(Size { kind, width, height, bytes, cached: None });
            }
            "photoCachedSize" => {
                let cached = size.bytes("bytes").map(|bytes| Blob::new(bytes.to_vec()));
                found.push(Size { kind, width, height, bytes: 0, cached });
            }
            _ => {}
        }
    }
    found.sort_by_key(|size| size.width as i64 * size.height as i64);
    (found, small)
}

/// The smallest size that is not blurred at `wanted` units.
fn fitting(sizes: &[Size], wanted: i32) -> Option<&Size> {
    sizes.iter().find(|size| size.width.max(size.height) >= wanted).or_else(|| sizes.last())
}

pub fn photo(object: &TlObject, spoiler: bool) -> Option<Photo> {
    if object.name != "photo" {
        return None;
    }
    let id = object.long("id")?;
    let access_hash = object.long("access_hash")?;
    let reference: Rc<[u8]> = object.bytes("file_reference").unwrap_or_default().into();
    let dc = object.int("dc_id").unwrap_or(0);
    let (sizes, small) = sizes(object.vec("sizes"));
    let picture = |size: &Size| Picture {
        file: FileRef {
            key: format!("photo/{id}/{}", size.kind).into(),
            source: match &size.cached {
                Some(blob) => FileSource::Memory(blob.clone()),
                None => FileSource::Photo {
                    id,
                    access_hash,
                    reference: reference.clone(),
                    size: size.kind.clone(),
                },
            },
            dc,
            size: size.bytes,
        },
        width: size.width,
        height: size.height,
        tiny: small.clone(),
    };
    Some(Photo { id, preview: picture(fitting(&sizes, 700)?), full: picture(sizes.last()?), spoiler })
}

pub fn document(object: &TlObject, spoiler: bool) -> Option<Document> {
    if object.name != "document" {
        return None;
    }
    let id = object.long("id")?;
    let access_hash = object.long("access_hash")?;
    let reference: Rc<[u8]> = object.bytes("file_reference").unwrap_or_default().into();
    let dc = object.int("dc_id").unwrap_or(0);
    let mime = text(object, "mime_type");
    let (sizes, small) = sizes(object.vec("thumbs"));
    let file = |thumb: &str, size: i64| FileRef {
        key: if thumb.is_empty() { format!("document/{id}") } else { format!("document/{id}/{thumb}") }.into(),
        source: FileSource::Document { id, access_hash, reference: reference.clone(), thumb: thumb.to_string() },
        dc,
        size,
    };
    let thumb = match fitting(&sizes, 320) {
        Some(size) => Some(Picture {
            file: match &size.cached {
                Some(blob) => FileRef {
                    source: FileSource::Memory(blob.clone()),
                    ..file(&size.kind, blob.0.len() as i64)
                },
                None => file(&size.kind, size.bytes),
            },
            width: size.width,
            height: size.height,
            tiny: small.clone(),
        }),
        None => None,
    };
    let mut out = Document {
        id,
        file: file("", object.long("size").unwrap_or(0)),
        name: String::new(),
        mime,
        width: 0,
        height: 0,
        duration: 0.0,
        thumb,
        kind: DocumentKind::File,
        spoiler,
    };
    let mut animated = false;
    for attribute in objects(object, "attributes") {
        match attribute.name {
            "documentAttributeFilename" => out.name = crate::host::plain_name(&text(attribute, "file_name")),
            "documentAttributeImageSize" => {
                out.width = attribute.int("w").unwrap_or(0);
                out.height = attribute.int("h").unwrap_or(0);
            }
            "documentAttributeAnimated" => animated = true,
            "documentAttributeVideo" => {
                out.width = attribute.int("w").unwrap_or(0);
                out.height = attribute.int("h").unwrap_or(0);
                out.duration = match attribute.get("duration") {
                    Some(TlValue::Double(seconds)) => *seconds,
                    _ => 0.0,
                };
                if !matches!(out.kind, DocumentKind::Sticker { .. }) {
                    out.kind = DocumentKind::Video { round: attribute.flag("round_message") };
                }
            }
            "documentAttributeAudio" => {
                out.duration = attribute.int("duration").unwrap_or(0) as f64;
                out.kind = if attribute.flag("voice") {
                    DocumentKind::Voice { waveform: waveform(attribute.bytes("waveform").unwrap_or_default()).into() }
                } else {
                    DocumentKind::Audio { title: text(attribute, "title"), performer: text(attribute, "performer") }
                };
            }
            "documentAttributeSticker" | "documentAttributeCustomEmoji" => {
                let set = attribute.obj("stickerset");
                out.kind = DocumentKind::Sticker {
                    emoji: text(attribute, "alt"),
                    set_id: set.and_then(|set| set.long("id")).unwrap_or(0),
                    set_hash: set.and_then(|set| set.long("access_hash")).unwrap_or(0),
                    format: match out.mime.as_str() {
                        "application/x-tgsticker" => StickerFormat::Animated,
                        "video/webm" => StickerFormat::Video,
                        _ => StickerFormat::Image,
                    },
                };
            }
            _ => {}
        }
    }
    if animated && !matches!(out.kind, DocumentKind::Sticker { .. }) {
        out.kind = DocumentKind::Gif;
    }
    if out.name.is_empty() {
        out.name = match &out.kind {
            DocumentKind::Video { .. } | DocumentKind::Gif => "video.mp4".into(),
            DocumentKind::Voice { .. } => "voice.ogg".into(),
            DocumentKind::Audio { .. } => "audio.mp3".into(),
            _ => "file".into(),
        };
    }
    Some(out)
}

/// The values of a waveform, which are packed in five bits each.
pub fn waveform(packed: &[u8]) -> Vec<u8> {
    let count = packed.len() * 8 / 5;
    (0..count)
        .map(|index| {
            let bit = index * 5;
            let low = packed[bit / 8] as u16;
            let high = packed.get(bit / 8 + 1).copied().unwrap_or(0) as u16;
            (((low | high << 8) >> (bit % 8)) & 31) as u8
        })
        .collect()
}

pub fn pack_waveform(values: &[u8]) -> Vec<u8> {
    let mut packed = vec![0u8; (values.len() * 5).div_ceil(8)];
    for (index, value) in values.iter().enumerate() {
        let bit = index * 5;
        let shifted = ((*value & 31) as u16) << (bit % 8);
        packed[bit / 8] |= shifted as u8;
        if let Some(next) = packed.get_mut(bit / 8 + 1) {
            *next |= (shifted >> 8) as u8;
        }
    }
    packed
}

pub fn task(object: &TlObject) -> Task {
    Task {
        id: object.int("id").unwrap_or(0),
        text: text_with_entities(object.obj("title")).text,
        ..Task::default()
    }
}

pub fn poll(object: &TlObject, results: Option<&TlObject>) -> Option<Poll> {
    let mut poll = Poll {
        id: object.long("id")?,
        question: text_with_entities(object.obj("question")).text,
        options: objects(object, "answers")
            .map(|answer| PollOption {
                text: text_with_entities(answer.obj("text")).text,
                data: answer.bytes("option").unwrap_or_default().to_vec(),
                voters: 0,
                chosen: false,
                correct: false,
            })
            .collect(),
        total_voters: 0,
        closed: object.flag("closed"),
        quiz: object.flag("quiz"),
        multiple: object.flag("multiple_choice"),
        public_voters: object.flag("public_voters"),
        solution: String::new(),
        close_date: object.int("close_date").unwrap_or(0) as i64,
    };
    if let Some(results) = results {
        poll_results(&mut poll, results);
    }
    Some(poll)
}

pub fn poll_results(poll: &mut Poll, results: &TlObject) {
    let partial = results.flag("min");
    if let Some(total) = results.int("total_voters") {
        poll.total_voters = total;
    }
    if let Some(solution) = results.str("solution") {
        poll.solution = solution.to_string();
    }
    for result in objects(results, "results") {
        let data = result.bytes("option").unwrap_or_default();
        if let Some(option) = poll.options.iter_mut().find(|option| option.data == data) {
            option.voters = result.int("voters").unwrap_or(0);
            if !partial {
                option.chosen = result.flag("chosen");
                option.correct = result.flag("correct");
            }
        }
    }
}

/// An amount of money in the smallest unit of its currency.
pub fn money(amount: i64, currency: &str) -> String {
    match currency {
        "XTR" => format!("{amount} Stars"),
        "JPY" | "KRW" | "VND" | "CLP" | "ISK" | "UGX" | "PYG" => format!("{amount} {currency}"),
        _ => format!("{}.{:02} {currency}", amount / 100, (amount % 100).abs()),
    }
}

/// What a link leads to, once the server has looked at it.
pub fn web_page(page: &TlObject) -> Option<WebPage> {
    (page.name == "webPage").then(|| WebPage {
        url: text(page, "url"),
        display_url: text(page, "display_url"),
        site_name: text(page, "site_name"),
        title: text(page, "title"),
        description: text(page, "description"),
        photo: page.obj("photo").and_then(|value| photo(value, false)),
        document: page.obj("document").and_then(|value| document(value, false)).map(Box::new),
        small: !page.flag("has_large_media"),
        article: page.get("cached_page").is_some(),
    })
}

pub fn media(object: &TlObject, date: i64) -> Option<Media> {
    let unsupported = |words: &str| Some(Media::Unsupported(words.to_string()));
    let lasts = object.int("ttl_seconds").and_then(Lasts::from_seconds);
    let whole = |media: Media| match lasts {
        Some(lasts) => Media::Passing { media: Box::new(media), lasts },
        None => media,
    };
    // Without what it was it can no longer be seen.
    let gone = |what: &str| Media::Gone(format!("{what} {}", if lasts.is_some() { "has expired" } else { "is no longer available" }));
    match object.name {
        "messageMediaEmpty" => None,
        "messageMediaPhoto" => match object.obj("photo").and_then(|value| photo(value, object.flag("spoiler"))) {
            Some(photo) => Some(whole(Media::Photo(photo))),
            None => Some(gone("Photo")),
        },
        "messageMediaDocument" => {
            match object.obj("document").and_then(|value| document(value, object.flag("spoiler"))) {
                Some(document) => Some(whole(Media::Document(document))),
                None => Some(gone(match () {
                    () if object.flag("voice") => "Voice message",
                    () if object.flag("round") => "Video message",
                    () if object.flag("video") => "Video",
                    () => "File",
                })),
            }
        }
        "messageMediaWebPage" => {
            let page = web_page(object.obj("webpage")?)?;
            let small = object.flag("force_small_media") || !object.flag("force_large_media") && page.small;
            Some(Media::WebPage(WebPage { small, ..page }))
        }
        "messageMediaContact" => Some(Media::Contact {
            first_name: text(object, "first_name"),
            last_name: text(object, "last_name"),
            phone: text(object, "phone_number"),
            user: object.long("user_id").filter(|&id| id != 0).map(PeerId::user),
        }),
        "messageMediaGeo" | "messageMediaVenue" | "messageMediaGeoLive" => {
            let geo = object.obj("geo").filter(|geo| geo.name == "geoPoint")?;
            let number = |field: &str| match geo.get(field) {
                Some(TlValue::Double(value)) => *value,
                _ => 0.0,
            };
            Some(Media::Location {
                latitude: number("lat"),
                longitude: number("long"),
                title: text(object, "title"),
                address: text(object, "address"),
                live_until: match object.int("period") {
                    Some(i32::MAX) => i64::MAX,
                    Some(period) => date + period as i64,
                    None => 0,
                },
            })
        }
        "messageMediaPoll" => object.obj("poll").and_then(|value| poll(value, object.obj("results"))).map(Media::Poll),
        "messageMediaDice" => {
            Some(Media::Dice { emoji: text(object, "emoticon"), value: object.int("value").unwrap_or(0) })
        }
        "messageMediaInvoice" => Some(Media::Invoice {
            title: text(object, "title"),
            description: text(object, "description"),
            amount: money(object.long("total_amount").unwrap_or(0), object.str("currency").unwrap_or_default()),
        }),
        "messageMediaGame" => object.obj("game").map(|game| Media::Game {
            title: text(game, "title"),
            description: text(game, "description"),
            photo: game.obj("photo").and_then(|value| photo(value, false)),
        }),
        "messageMediaStory" => {
            Some(Media::Story { peer: peer_of(object, "peer")?, id: object.int("id").unwrap_or(0) })
        }
        "messageMediaGiveaway" | "messageMediaGiveawayResults" => unsupported("Giveaway"),
        "messageMediaPaidMedia" => unsupported("Paid media"),
        "messageMediaToDo" => {
            let list = object.obj("todo")?;
            let mut out = Checklist {
                title: text_with_entities(list.obj("title")).text,
                tasks: objects(list, "list").map(task).collect(),
                others_add: list.flag("others_can_append"),
                others_finish: list.flag("others_can_complete"),
            };
            for done in objects(object, "completions") {
                out.mark(done.int("id").unwrap_or(0), peer_of(done, "completed_by"), done.int("date").unwrap_or(0).into());
            }
            Some(Media::Checklist(out))
        }
        "messageMediaVideoStream" => unsupported("Live stream"),
        _ => unsupported("Unsupported message"),
    }
}

// ---------------------------------------------------------------------------------------------
// Messages
// ---------------------------------------------------------------------------------------------

fn keyboard(object: &TlObject) -> Option<Keyboard> {
    let button = |button: &TlObject| {
        let action = match button.name {
            "keyboardButton" => ButtonAction::Text,
            "keyboardButtonUrl" | "keyboardButtonUrlAuth" => ButtonAction::Url(text(button, "url")),
            "keyboardButtonCallback" => ButtonAction::Callback(button.bytes("data").unwrap_or_default().to_vec()),
            "keyboardButtonSwitchInline" => {
                ButtonAction::SwitchInline { query: text(button, "query"), same_chat: button.flag("same_peer") }
            }
            "keyboardButtonWebView" => ButtonAction::WebApp { url: text(button, "url"), keyboard: false },
            "keyboardButtonSimpleWebView" => ButtonAction::WebApp { url: text(button, "url"), keyboard: true },
            "keyboardButtonCopy" => ButtonAction::Copy(text(button, "copy_text")),
            "keyboardButtonBuy" => ButtonAction::Buy,
            "keyboardButtonGame" => ButtonAction::Game,
            "keyboardButtonRequestPhone" => ButtonAction::RequestPhone,
            "keyboardButtonRequestGeoLocation" => ButtonAction::RequestLocation,
            "keyboardButtonRequestPoll" => ButtonAction::RequestPoll,
            _ => ButtonAction::Unsupported,
        };
        KeyboardButton { text: text(button, "text"), action }
    };
    let rows = || objects(object, "rows").map(|row| objects(row, "buttons").map(button).collect()).collect();
    Some(match object.name {
        "replyInlineMarkup" => Keyboard::Inline(rows()),
        "replyKeyboardMarkup" => Keyboard::Reply {
            rows: rows(),
            one_time: object.flag("single_use"),
            placeholder: text(object, "placeholder"),
        },
        "replyKeyboardHide" => Keyboard::Hide,
        "replyKeyboardForceReply" => Keyboard::ForceReply { placeholder: text(object, "placeholder") },
        _ => return None,
    })
}

pub fn reaction_kind(object: &TlObject) -> Option<ReactionKind> {
    Some(match object.name {
        "reactionEmoji" => ReactionKind::emoji(&text(object, "emoticon")),
        "reactionCustomEmoji" => ReactionKind::Custom(object.long("document_id")?),
        "reactionPaid" => ReactionKind::Paid,
        _ => return None,
    })
}

pub fn reaction_tl(kind: &ReactionKind) -> Tl {
    match kind {
        ReactionKind::Emoji(emoji) => tl("reactionEmoji").arg("emoticon", emoji),
        ReactionKind::Custom(id) => tl("reactionCustomEmoji").arg("document_id", *id),
        ReactionKind::Paid => tl("reactionPaid"),
    }
}

/// Who reacted last of those the user has not seen, with what and when.
pub fn newest_reaction(object: &TlObject) -> Option<(PeerId, ReactionKind, i64)> {
    objects(object, "recent_reactions")
        .filter(|reaction| reaction.flag("unread") && !reaction.flag("my"))
        .filter_map(|reaction| {
            let kind = reaction.obj("reaction").and_then(reaction_kind)?;
            Some((peer_of(reaction, "peer_id")?, kind, reaction.int("date")? as i64))
        })
        .max_by_key(|(_, _, date)| *date)
}

/// Somebody reacted since the user last looked.
pub fn has_new_reaction(object: &TlObject) -> bool {
    objects(object, "recent_reactions").any(|reaction| reaction.flag("unread"))
}

pub fn allowed_reactions(object: &TlObject) -> AllowedReactions {
    match object.name {
        "chatReactionsAll" => AllowedReactions::All,
        "chatReactionsSome" => AllowedReactions::Some(objects(object, "reactions").filter_map(reaction_kind).collect()),
        _ => AllowedReactions::None,
    }
}

pub fn allowed_reactions_tl(allowed: &AllowedReactions) -> Tl {
    match allowed {
        AllowedReactions::All => tl("chatReactionsAll").flag("allow_custom", true),
        AllowedReactions::Some(kinds) => {
            tl("chatReactionsSome").arg("reactions", kinds.iter().map(reaction_tl).collect::<Vec<Tl>>())
        }
        AllowedReactions::None => tl("chatReactionsNone"),
    }
}

pub fn reactions(object: &TlObject) -> Vec<Reaction> {
    objects(object, "results")
        .filter_map(|result| {
            Some(Reaction {
                kind: reaction_kind(result.obj("reaction")?)?,
                count: result.int("count").unwrap_or(0),
                chosen: result.get("chosen_order").is_some(),
            })
        })
        .collect()
}

fn reply_info(header: &TlObject, peer_id: PeerId) -> Option<ReplyInfo> {
    if header.name != "messageReplyHeader" {
        return None;
    }
    // A message of a topic that answers nobody names the topic only.
    if header.flag("forum_topic") && header.get("reply_to_top_id").is_none() && !header.flag("quote") {
        return None;
    }
    let other = peer_of(header, "reply_to_peer_id").filter(|&other| other != peer_id);
    let quote = text(header, "quote_text");
    let from = header.obj("reply_from");
    Some(ReplyInfo {
        message: MessageId::server(header.int("reply_to_msg_id").unwrap_or(0)),
        peer: other,
        excerpt: quote.clone(),
        quote,
        sender: from.map(|from| text(from, "from_name")).unwrap_or_default(),
    })
}

fn forward_info(header: &TlObject, store: &Store) -> ForwardInfo {
    let peer = peer_of(header, "from_id");
    let name = match header.str("from_name") {
        Some(name) if !name.is_empty() => name.to_string(),
        _ => peer.map(|peer| store.peer_name(peer)).unwrap_or_default(),
    };
    let author = text(header, "post_author");
    ForwardInfo {
        name: if author.is_empty() { name } else { format!("{name} ({author})") },
        peer,
        message: header.int("channel_post").map(MessageId::server),
        date: header.int("date").unwrap_or(0) as i64,
    }
}

fn topic_of(header: Option<&TlObject>) -> Option<i32> {
    let header = header.filter(|header| header.flag("forum_topic"))?;
    header.int("reply_to_top_id").or_else(|| header.int("reply_to_msg_id"))
}

/// A message of the server. The people it names have to be in the store already.
pub fn message(object: &TlObject, store: &Store) -> Option<Message> {
    if object.name != "message" && object.name != "messageService" {
        return None;
    }
    let peer = peer_of(object, "peer_id")?;
    let date = object.int("date").unwrap_or(0) as i64;
    let mut out = Message::new(MessageId::server(object.int("id")?), peer, date);
    let header = object.obj("reply_to");
    out.outgoing = object.flag("out");
    out.silent = object.flag("silent");
    out.effect = object.long("effect").unwrap_or(0);
    out.pinned = object.flag("pinned");
    out.mentioned = object.flag("mentioned");
    out.unheard = object.flag("media_unread");
    out.post = object.flag("post");
    out.protected = object.flag("noforwards");
    out.sender = peer_of(object, "from_id").or_else(|| {
        if peer.is_user() {
            Some(if out.outgoing { PeerId::user(store.me) } else { peer })
        } else if out.post {
            Some(peer)
        } else {
            None
        }
    });
    if peer.is_user() && peer.bare() == store.me {
        out.outgoing = object.obj("fwd_from").is_none();
    }
    out.saved_from = peer_of(object, "saved_peer_id").filter(|_| peer == store.self_peer());
    out.sender_name = out.sender.map(|sender| store.peer_name(sender)).unwrap_or_default();
    out.reply = header.and_then(|header| reply_info(header, peer));
    if store.chats.get(&peer).is_some_and(|chat| chat.forum) {
        out.topic = Some(topic_of(header).unwrap_or(1));
    } else if peer.is_channel() {
        // The comments of a post are the answers to it.
        out.topic = header.and_then(|header| header.int("reply_to_top_id").or_else(|| header.int("reply_to_msg_id")));
    }
    if object.name == "messageService" {
        let action = object.obj("action");
        let actor = if out.sender == Some(PeerId::user(store.me)) { "You".to_string() } else { out.sender_name.clone() };
        out.service = Some(action.map(|action| service_text(action, &actor, out.sender, store, peer)).unwrap_or_default());
        out.news = match action.map(|action| action.name) {
            Some("messageActionPinMessage") => Some(News::Pinned),
            Some("messageActionContactSignUp") => Some(News::ContactJoined),
            _ => None,
        };
        // One that says the other side uses it too shows nothing new.
        let chosen = action.filter(|action| action.name == "messageActionSetChatWallPaper" && !action.flag("same"));
        out.backdrop = chosen.and_then(|action| action.obj("wallpaper")).and_then(crate::backdrops::backdrop_of).map(Rc::new);
        return Some(out);
    }
    out.body = rich_text(object.str("message").unwrap_or_default(), object.vec("entities"));
    out.media = object.obj("media").and_then(|value| media(value, date));
    let passes = matches!(out.media, Some(Media::Passing { .. }));
    out.protected |= passes;
    let page = object.obj("media").and_then(|media| media.obj("webpage")).filter(|page| page.name == "webPagePending");
    out.page_to_come = page.and_then(|page| page.long("id")).unwrap_or(0);
    out.edited = object.int("edit_date").filter(|_| !object.flag("edit_hide")).map(|date| date as i64);
    out.signature = text(object, "post_author");
    out.forward = object.obj("fwd_from").map(|header| forward_info(header, store));
    out.via_bot = object
        .long("via_bot_id")
        .and_then(|id| store.users.get(&id))
        .map(|user| user.username.clone())
        .unwrap_or_default();
    out.album = object.long("grouped_id").filter(|_| !passes);
    out.news = (out.outgoing && object.flag("from_scheduled")).then_some(News::Scheduled);
    out.reactions = object.obj("reactions").map(reactions).unwrap_or_default();
    out.new_reaction = out.outgoing && object.obj("reactions").is_some_and(has_new_reaction);
    out.views = object.int("views").unwrap_or(0);
    out.forwards = object.int("forwards").unwrap_or(0);
    out.comments = object
        .obj("replies")
        .filter(|replies| replies.flag("comments"))
        .map(|replies| replies.int("replies").unwrap_or(0));
    out.keyboard = object.obj("reply_markup").and_then(keyboard);
    if out.media.is_none() && out.body.is_empty() && object.obj("media").is_some_and(|m| m.name != "messageMediaEmpty") {
        out.media = Some(Media::Unsupported("Unsupported message".into()));
    }
    Some(out)
}

/// The short forms of messages of private chats and basic groups.
pub fn short_message(object: &TlObject, store: &Store) -> Option<Message> {
    let (peer, sender) = match object.name {
        "updateShortMessage" => {
            let peer = PeerId::user(object.long("user_id")?);
            (peer, if object.flag("out") { PeerId::user(store.me) } else { peer })
        }
        "updateShortChatMessage" => {
            (PeerId::group(object.long("chat_id")?), PeerId::user(object.long("from_id")?))
        }
        _ => return None,
    };
    let mut out = Message::new(MessageId::server(object.int("id")?), peer, object.int("date").unwrap_or(0) as i64);
    out.outgoing = object.flag("out");
    out.silent = object.flag("silent");
    out.mentioned = object.flag("mentioned");
    out.unheard = object.flag("media_unread");
    out.sender = Some(sender);
    out.sender_name = store.peer_name(sender);
    out.body = rich_text(object.str("message").unwrap_or_default(), object.vec("entities"));
    out.reply = object.obj("reply_to").and_then(|header| reply_info(header, peer));
    out.forward = object.obj("fwd_from").map(|header| forward_info(header, store));
    Some(out)
}

fn period(seconds: i32) -> String {
    let (count, unit) = match seconds {
        ..=3599 => (seconds / 60, "minute"),
        3600..=86_399 => (seconds / 3600, "hour"),
        86_400..=604_799 => (seconds / 86_400, "day"),
        604_800..=2_591_999 => (seconds / 604_800, "week"),
        _ => (seconds / 2_592_000, "month"),
    };
    format!("{count} {unit}{}", if count == 1 { "" } else { "s" })
}

fn service_text(action: &TlObject, actor: &str, sender: Option<PeerId>, store: &Store, peer: PeerId) -> String {
    let name = |id: i64| {
        if id == store.me {
            "you".to_string()
        } else {
            store.peer_name(PeerId::user(id))
        }
    };
    let channel = store.chats.get(&peer).is_some_and(Chat::is_broadcast);
    let place = if channel { "channel" } else { "group" };
    let title = text(action, "title");
    let users: Vec<i64> = action.vec("users").iter().filter_map(TlValue::as_long).collect();
    match action.name {
        "messageActionChatCreate" => format!("{actor} created the group “{title}”"),
        "messageActionChannelCreate" if channel => "Channel created".into(),
        "messageActionChannelCreate" => format!("{actor} created the group “{title}”"),
        "messageActionChatEditTitle" => format!("{actor} changed the name of the {place} to “{title}”"),
        "messageActionChatEditPhoto" => format!("{actor} changed the photo of the {place}"),
        "messageActionChatDeletePhoto" => format!("{actor} removed the photo of the {place}"),
        "messageActionChatAddUser" => {
            if users.len() == 1 && sender == Some(PeerId::user(users[0])) {
                format!("{actor} joined the {place}")
            } else {
                let names: Vec<String> = users.into_iter().map(name).collect();
                format!("{actor} added {}", names.join(", "))
            }
        }
        "messageActionChatDeleteUser" => {
            let user = action.long("user_id").unwrap_or(0);
            if sender == Some(PeerId::user(user)) {
                format!("{actor} left the {place}")
            } else {
                format!("{actor} removed {}", name(user))
            }
        }
        "messageActionChatJoinedByLink" => format!("{actor} joined the {place} with an invite link"),
        "messageActionChatJoinedByRequest" => format!("{actor} was accepted to the {place}"),
        "messageActionChatMigrateTo" | "messageActionChannelMigrateFrom" => "The group was upgraded to a supergroup".into(),
        "messageActionPinMessage" => format!("{actor} pinned a message"),
        "messageActionHistoryClear" => "The history was cleared".into(),
        "messageActionPhoneCall" => {
            let duration = action.int("duration").unwrap_or(0);
            let kind = if action.flag("video") { "Video call" } else { "Call" };
            let missed = action.obj("reason").is_some_and(|reason| {
                matches!(reason.name, "phoneCallDiscardReasonMissed" | "phoneCallDiscardReasonBusy")
            });
            if missed {
                if actor == "You" { "Cancelled call".into() } else { "Missed call".into() }
            } else if duration > 0 {
                format!("{kind}, {}", time::duration(duration as f64))
            } else {
                kind.into()
            }
        }
        "messageActionGroupCall" => match action.int("duration") {
            Some(duration) => format!("The voice chat ended after {}", time::duration(duration as f64)),
            None => format!("{actor} started a voice chat"),
        },
        "messageActionGroupCallScheduled" => {
            format!("A voice chat is planned for {}", time::full(action.int("schedule_date").unwrap_or(0) as i64))
        }
        "messageActionInviteToGroupCall" => {
            let names: Vec<String> = users.into_iter().map(name).collect();
            format!("{actor} invited {} to the voice chat", names.join(", "))
        }
        "messageActionConferenceCall" => "Group call".into(),
        "messageActionScreenshotTaken" => format!("{actor} took a screenshot"),
        "messageActionCustomAction" => text(action, "message"),
        "messageActionBotAllowed" => "You allowed this bot to message you".into(),
        "messageActionContactSignUp" => format!("{actor} joined Telegram"),
        "messageActionSetMessagesTTL" => match action.int("period").unwrap_or(0) {
            0 => format!("{actor} disabled auto-delete"),
            seconds => format!("{actor} set messages to auto-delete after {}", period(seconds)),
        },
        "messageActionSetChatTheme" => match action.obj("theme").map(|theme| text(theme, "emoticon")) {
            Some(emoji) if !emoji.is_empty() => format!("{actor} changed the theme of the chat to {emoji}"),
            Some(_) if action.obj("theme").is_some_and(|theme| theme.name == "chatTheme") => format!("{actor} took the theme of the chat away"),
            _ => format!("{actor} changed the theme of the chat"),
        },
        "messageActionSetChatWallPaper" if action.flag("same") => format!("{actor} {} the same background", if actor == "You" { "use" } else { "uses" }),
        "messageActionSetChatWallPaper" => format!("{actor} changed the background of the chat"),
        "messageActionTopicCreate" => format!("{actor} created the topic “{title}”"),
        "messageActionTopicEdit" => match action.get("closed") {
            Some(TlValue::Bool(true)) => format!("{actor} closed the topic"),
            Some(TlValue::Bool(false)) => format!("{actor} opened the topic again"),
            _ if !title.is_empty() => format!("{actor} renamed the topic to “{title}”"),
            _ => format!("{actor} changed the topic"),
        },
        "messageActionGameScore" => format!("{actor} scored {}", action.int("score").unwrap_or(0)),
        "messageActionPaymentSent" | "messageActionPaymentSentMe" => format!(
            "{actor} paid {}",
            money(action.long("total_amount").unwrap_or(0), action.str("currency").unwrap_or_default())
        ),
        "messageActionPaymentRefunded" => "A payment was refunded".into(),
        "messageActionGiftPremium" | "messageActionGiftCode" => format!("{actor} gave Telegram Premium"),
        "messageActionGiftStars" | "messageActionPrizeStars" => "Stars were received".into(),
        "messageActionStarGift" | "messageActionStarGiftUnique" => format!("{actor} sent a gift"),
        "messageActionGiveawayLaunch" => format!("{actor} started a giveaway"),
        "messageActionGiveawayResults" => "The giveaway has ended".into(),
        "messageActionBoostApply" => format!("{actor} boosted the {place}"),
        "messageActionWebViewDataSent" | "messageActionWebViewDataSentMe" => "Data was sent to the bot".into(),
        "messageActionSuggestProfilePhoto" => format!("{actor} suggested a profile photo"),
        "messageActionGeoProximityReached" => "A user is nearby".into(),
        "messageActionRequestedPeer" | "messageActionRequestedPeerSentMe" => "A chat was shared with the bot".into(),
        "messageActionTodoCompletions" => {
            let count = |field| action.vec(field).len();
            match (count("completed"), count("incompleted")) {
                (1, 0) => format!("{actor} finished a task"),
                (0, 1) => format!("{actor} opened a task again"),
                (done, 0) => format!("{actor} finished {done} tasks"),
                _ => format!("{actor} changed the checklist"),
            }
        }
        "messageActionTodoAppendTasks" => match action.vec("list").len() {
            1 => format!("{actor} added a task"),
            count => format!("{actor} added {count} tasks"),
        },
        "messageActionEmpty" => String::new(),
        _ => format!("{actor} changed the chat"),
    }
}

// ---------------------------------------------------------------------------------------------
// The rest
// ---------------------------------------------------------------------------------------------

pub fn draft(object: &TlObject) -> Option<Draft> {
    if object.name != "draftMessage" {
        return None;
    }
    Some(Draft {
        body: rich_text(object.str("message").unwrap_or_default(), object.vec("entities")),
        reply_to: object
            .obj("reply_to")
            .and_then(|reply| reply.int("reply_to_msg_id"))
            .filter(|&id| id > 0)
            .map(MessageId::server),
        date: object.int("date").unwrap_or(0) as i64,
    })
}

pub fn folder(object: &TlObject, me: i64) -> Option<Folder> {
    if object.name != "dialogFilter" && object.name != "dialogFilterChatlist" {
        return None;
    }
    let peers = |field: &str| objects(object, field).filter_map(|peer| input_peer_id(peer, me)).collect();
    Some(Folder {
        id: object.int("id")?,
        title: text_with_entities(object.obj("title")).text,
        emoji: text(object, "emoticon"),
        contacts: object.flag("contacts"),
        non_contacts: object.flag("non_contacts"),
        groups: object.flag("groups"),
        channels: object.flag("broadcasts"),
        bots: object.flag("bots"),
        exclude_muted: object.flag("exclude_muted"),
        exclude_read: object.flag("exclude_read"),
        exclude_archived: object.flag("exclude_archived"),
        pinned: peers("pinned_peers"),
        include: peers("include_peers"),
        exclude: peers("exclude_peers"),
        shared: object.name == "dialogFilterChatlist",
        has_links: object.flag("has_my_invites"),
    })
}

pub fn topic(object: &TlObject) -> Option<Topic> {
    if object.name != "forumTopic" {
        return None;
    }
    Some(Topic {
        id: object.int("id")?,
        title: text(object, "title"),
        color: object.int("icon_color").unwrap_or(0) as u32,
        unread: object.int("unread_count").unwrap_or(0),
        pinned: object.flag("pinned"),
        closed: object.flag("closed"),
        read_inbox_max: object.int("read_inbox_max_id").unwrap_or(0),
        read_outbox_max: object.int("read_outbox_max_id").unwrap_or(0),
        top_message: None,
        draft: object.obj("draft").and_then(draft),
        notify: crate::notify::notify_settings(object.obj("notify_settings")),
    })
}

pub fn session(object: &TlObject) -> Option<Session> {
    let words = |fields: [&str; 2]| fields.map(|field| text(object, field)).join(" ").trim().to_string();
    let country = text(object, "country");
    let region = text(object, "region");
    Some(Session {
        hash: object.long("hash")?,
        current: object.flag("current"),
        app: words(["app_name", "app_version"]),
        device: text(object, "device_model"),
        platform: words(["platform", "system_version"]),
        location: [region, country].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(", "),
        ip: text(object, "ip"),
        active: object.int("date_active").unwrap_or(0) as i64,
    })
}

pub fn privacy_key(name: &str) -> Option<PrivacyKey> {
    Some(match name.trim_start_matches("privacyKey") {
        "StatusTimestamp" => PrivacyKey::LastSeen,
        "ProfilePhoto" => PrivacyKey::ProfilePhoto,
        "PhoneNumber" => PrivacyKey::PhoneNumber,
        "Forwards" => PrivacyKey::Forwards,
        "PhoneCall" => PrivacyKey::Calls,
        "ChatInvite" => PrivacyKey::Groups,
        "About" => PrivacyKey::Bio,
        _ => return None,
    })
}

pub fn privacy_key_tl(key: PrivacyKey) -> Tl {
    tl(match key {
        PrivacyKey::LastSeen => "inputPrivacyKeyStatusTimestamp",
        PrivacyKey::ProfilePhoto => "inputPrivacyKeyProfilePhoto",
        PrivacyKey::PhoneNumber => "inputPrivacyKeyPhoneNumber",
        PrivacyKey::Forwards => "inputPrivacyKeyForwards",
        PrivacyKey::Calls => "inputPrivacyKeyPhoneCall",
        PrivacyKey::Groups => "inputPrivacyKeyChatInvite",
        PrivacyKey::Bio => "inputPrivacyKeyAbout",
    })
}

pub fn privacy_rule(rules: &[TlValue]) -> PrivacyRule {
    let names: Vec<&str> = rules.iter().filter_map(TlValue::as_obj).map(|rule| rule.name).collect();
    if names.contains(&"privacyValueAllowAll") {
        PrivacyRule::Everybody
    } else if names.contains(&"privacyValueAllowContacts") {
        PrivacyRule::Contacts
    } else {
        PrivacyRule::Nobody
    }
}

pub fn privacy_rule_tl(rule: PrivacyRule) -> Vec<Tl> {
    match rule {
        PrivacyRule::Everybody => vec![tl("inputPrivacyValueAllowAll")],
        PrivacyRule::Contacts => vec![tl("inputPrivacyValueAllowContacts"), tl("inputPrivacyValueDisallowAll")],
        PrivacyRule::Nobody => vec![tl("inputPrivacyValueDisallowAll")],
    }
}

pub fn sticker_set(object: &TlObject) -> Option<StickerSet> {
    if object.name != "stickerSet" {
        return None;
    }
    Some(StickerSet {
        id: object.long("id")?,
        access_hash: object.long("access_hash").unwrap_or(0),
        title: text(object, "title"),
        short_name: text(object, "short_name"),
        count: object.int("count").unwrap_or(0),
        stickers: Vec::new(),
        loaded: false,
    })
}

pub fn story(object: &TlObject, read_up_to: i32) -> Option<Story> {
    if object.name == "storyItemDeleted" {
        return None;
    }
    let id = object.int("id")?;
    let date = object.int("date").unwrap_or(0) as i64;
    Some(Story {
        loaded: object.name == "storyItem",
        kept: object.flag("pinned"),
        id,
        date,
        expires: object.int("expire_date").unwrap_or(0) as i64,
        caption: rich_text(object.str("caption").unwrap_or_default(), object.vec("entities")),
        media: object.obj("media").and_then(|value| media(value, date)),
        seen: id <= read_up_to,
        views: object.obj("views").and_then(|views| views.int("views_count")).unwrap_or(0),
        reactions: object.obj("views").and_then(|views| views.int("reactions_count")).unwrap_or(0),
        shares: object.obj("views").and_then(|views| views.int("forwards_count")).unwrap_or(0),
        albums: object.vec("albums").iter().filter_map(TlValue::as_int).collect(),
    })
}

/// The offers of an inline bot.
pub fn inline_answer(object: &TlObject, bot: i64) -> InlineAnswer {
    let results = objects(object, "results")
        .filter_map(|result| {
            let send = result.obj("send_message");
            let body = send.map(|send| rich_text(send.str("message").unwrap_or_default(), send.vec("entities"))).unwrap_or_default();
            let photo = result.obj("photo").and_then(|value| photo(value, false));
            let document = result.obj("document").and_then(|value| document(value, false));
            let media = match (&photo, &document) {
                (Some(photo), _) => Some(Media::Photo(photo.clone())),
                (_, Some(document)) => Some(Media::Document(document.clone())),
                _ => send.and_then(|send| inline_media(send, result)),
            };
            Some(InlineResult {
                id: text(result, "id"),
                title: text(result, "title"),
                description: match result.str("description").filter(|text| !text.is_empty()) {
                    Some(description) => description.to_string(),
                    None => text(result, "url"),
                },
                photo,
                document,
                body,
                media,
            })
        })
        .collect();
    InlineAnswer {
        bot,
        query_id: object.long("query_id").unwrap_or(0),
        next: text(object, "next_offset"),
        gallery: object.flag("gallery"),
        switch: object.obj("switch_pm").map(|button| (text(button, "text"), text(button, "start_param"))),
        results,
    }
}

/// What a result without a file of Telegram becomes, as far as it is known before it is sent.
fn inline_media(send: &TlObject, result: &TlObject) -> Option<Media> {
    match send.name {
        "botInlineMessageMediaGeo" | "botInlineMessageMediaVenue" => {
            let geo = send.obj("geo").filter(|geo| geo.name == "geoPoint")?;
            let number = |field: &str| match geo.get(field) {
                Some(TlValue::Double(value)) => *value,
                _ => 0.0,
            };
            Some(Media::Location {
                latitude: number("lat"),
                longitude: number("long"),
                title: text(send, "title"),
                address: text(send, "address"),
                live_until: 0,
            })
        }
        "botInlineMessageMediaContact" => Some(Media::Contact {
            first_name: text(send, "first_name"),
            last_name: text(send, "last_name"),
            phone: text(send, "phone_number"),
            user: None,
        }),
        // A file the bot has somewhere else. Telegram fetches it when it is sent.
        "botInlineMessageMediaAuto" if result.get("content").is_some() => {
            Some(Media::Unsupported(match result.str("type") {
                Some("photo") => "Photo".into(),
                Some("gif") => "GIF".into(),
                Some("video") => "Video".into(),
                _ => "File".into(),
            }))
        }
        _ => None,
    }
}

/// Something an administrator did.
pub fn log_entry(event: &TlObject, store: &Store) -> Option<LogEntry> {
    let action = event.obj("action")?;
    let (text, message) = log_text(action, store);
    Some(LogEntry {
        id: event.long("id")?,
        date: event.int("date").unwrap_or(0) as i64,
        user: event.long("user_id").unwrap_or(0),
        text,
        message: message.map(MessageRef::new),
    })
}

fn log_text(action: &TlObject, store: &Store) -> (String, Option<Message>) {
    let of = |field: &str| action.obj(field).and_then(|value| message(value, store));
    let on = || action.flag("new_value");
    let switched = |what: &str| format!("turned {what} {}", if on() { "on" } else { "off" });
    let who = |field: &str| {
        let member = action.obj(field)?;
        let peer = member.long("user_id").map(PeerId::user).or_else(|| peer_of(member, "peer"))?;
        Some(store.peer_name(peer))
    };
    let person = |field: &str| who(field).unwrap_or_else(|| "somebody".into());
    let topic = |field: &str| action.obj(field).map(|topic| text(topic, "title")).unwrap_or_default();
    let changed = |what: &str| match action.str("new_value").unwrap_or_default() {
        "" => format!("removed the {what}"),
        value => format!("changed the {what} to “{value}”"),
    };
    let words = match action.name.trim_start_matches("channelAdminLogEventAction") {
        "ChangeTitle" => changed("name"),
        "ChangeAbout" => changed("description"),
        "ChangeUsername" => changed("public link"),
        "ChangeUsernames" => "changed the public links".into(),
        "ChangePhoto" => "changed the photo".into(),
        "ToggleInvites" => format!("{} members to add others", if on() { "allowed" } else { "forbade" }),
        "ToggleSignatures" | "ToggleSignatureProfiles" => switched("signatures"),
        "UpdatePinned" => {
            let pinned = of("message");
            let words = if pinned.as_ref().is_some_and(|message| message.pinned) { "pinned a message" } else { "unpinned a message" };
            return (words.into(), pinned);
        }
        "EditMessage" => return ("edited a message".into(), of("new_message")),
        "DeleteMessage" => return ("deleted a message".into(), of("message")),
        "SendMessage" => return ("sent a message".into(), of("message")),
        "StopPoll" => return ("stopped a poll".into(), of("message")),
        "ParticipantJoin" => "joined".into(),
        "ParticipantLeave" => "left".into(),
        "ParticipantInvite" => format!("added {}", person("participant")),
        "ParticipantToggleBan" => {
            let after = action.obj("new_participant");
            let name = person("new_participant");
            match after.map(|after| after.name) {
                Some("channelParticipantBanned") => {
                    let banned = after.and_then(|after| after.obj("banned_rights")).is_some_and(|rights| rights.flag("view_messages"));
                    match banned {
                        true => format!("banned {name}"),
                        false => format!("restricted {name}"),
                    }
                }
                _ => format!("lifted the restrictions of {name}"),
            }
        }
        "ParticipantToggleAdmin" => {
            let name = person("new_participant");
            match action.obj("new_participant").map(|after| after.name) {
                Some("channelParticipantAdmin") | Some("channelParticipantCreator") => match action.obj("prev_participant").map(|before| before.name) {
                    Some("channelParticipantAdmin") => format!("changed the rights of {name}"),
                    _ => format!("made {name} an administrator"),
                },
                _ => format!("took the rights of an administrator from {name}"),
            }
        }
        "ChangeStickerSet" | "ChangeEmojiStickerSet" => "changed the stickers of the group".into(),
        "TogglePreHistoryHidden" => match on() {
            true => "hid the history from new members".into(),
            false => "made the history visible for new members".into(),
        },
        "DefaultBannedRights" => "changed what members may do".into(),
        "ChangeLinkedChat" => match action.long("new_value").unwrap_or(0) {
            0 => "removed the discussion".into(),
            id => format!("linked the discussion with “{}”", store.peer_name(PeerId::channel(id))),
        },
        "ChangeLocation" => "changed the location".into(),
        "ToggleSlowMode" => match action.int("new_value").unwrap_or(0) {
            0 => "turned slow mode off".into(),
            seconds => format!("set slow mode to {}", period(seconds)),
        },
        "ChangeHistoryTTL" => match action.int("new_value").unwrap_or(0) {
            0 => "turned automatic deletion off".into(),
            seconds => format!("set messages to be deleted after {}", period(seconds)),
        },
        "StartGroupCall" => "started a call".into(),
        "DiscardGroupCall" => "ended a call".into(),
        "ParticipantMute" => "muted somebody in the call".into(),
        "ParticipantUnmute" => "unmuted somebody in the call".into(),
        "ParticipantVolume" => "changed a volume in the call".into(),
        "ToggleGroupCallSetting" => "changed the settings of the call".into(),
        "ParticipantJoinByInvite" => "joined with an invite link".into(),
        "ParticipantJoinByRequest" => {
            let by = store.peer_name(PeerId::user(action.long("approved_by").unwrap_or(0)));
            format!("joined, approved by {by}")
        }
        "ExportedInviteDelete" => "deleted an invite link".into(),
        "ExportedInviteRevoke" => "revoked an invite link".into(),
        "ExportedInviteEdit" => "changed an invite link".into(),
        "ToggleNoForwards" => match on() {
            true => "forbade to save and forward content".into(),
            false => "allowed to save and forward content".into(),
        },
        "ChangeAvailableReactions" => "changed the reactions that are allowed".into(),
        "ToggleForum" => switched("topics"),
        "CreateTopic" => format!("created the topic “{}”", topic("topic")),
        "EditTopic" => format!("changed the topic “{}”", topic("new_topic")),
        "DeleteTopic" => format!("deleted the topic “{}”", topic("topic")),
        "PinTopic" => match action.obj("new_topic") {
            Some(_) => format!("pinned the topic “{}”", topic("new_topic")),
            None => format!("unpinned the topic “{}”", topic("prev_topic")),
        },
        "ToggleAntiSpam" => switched("the filter for spam"),
        "ToggleAutotranslation" => switched("automatic translation"),
        "ChangePeerColor" | "ChangeProfilePeerColor" | "ChangeWallpaper" | "ChangeEmojiStatus" => "changed the look".into(),
        "ParticipantSubExtend" => format!("extended the subscription of {}", person("new_participant")),
        _ => "changed the settings".into(),
    };
    (words, None)
}

/// What somebody is doing, in the words after "is".
pub fn typing_action(object: &TlObject) -> &'static str {
    match object.name {
        "sendMessageTypingAction" | "sendMessageTextDraftAction" => "typing",
        "sendMessageRecordVideoAction" | "sendMessageRecordRoundAction" => "recording a video",
        "sendMessageUploadVideoAction" | "sendMessageUploadRoundAction" => "sending a video",
        "sendMessageRecordAudioAction" => "recording a voice message",
        "sendMessageUploadAudioAction" => "sending a voice message",
        "sendMessageUploadPhotoAction" => "sending a photo",
        "sendMessageUploadDocumentAction" => "sending a file",
        "sendMessageGeoLocationAction" => "choosing a location",
        "sendMessageChooseContactAction" => "choosing a contact",
        "sendMessageChooseStickerAction" => "choosing a sticker",
        "sendMessageGamePlayAction" => "playing a game",
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> Store {
        let mut store = Store::default();
        store.upsert_user(User { id: 1, is_self: true, first_name: "Me".into(), ..User::default() });
        store.upsert_user(User { id: 2, first_name: "Ada".into(), ..User::default() });
        store
    }

    #[test]
    fn a_message_keeps_its_parts() {
        let store = store();
        let value = tl("message")
            .arg("id", 9)
            .arg("peer_id", tl("peerUser").arg("user_id", 2i64))
            .arg("from_id", tl("peerUser").arg("user_id", 2i64))
            .arg("date", 100)
            .arg("message", "😀 bold")
            .arg("entities", vec![tl("messageEntityBold").arg("offset", 3).arg("length", 4)])
            .arg("reply_to", tl("messageReplyHeader").arg("reply_to_msg_id", 4))
            .arg(
                "reactions",
                tl("messageReactions").arg(
                    "results",
                    vec![tl("reactionCount")
                        .arg("chosen_order", 0)
                        .arg("reaction", tl("reactionEmoji").arg("emoticon", "👍"))
                        .arg("count", 3)],
                ),
            )
            .into_object();
        let message = message(&value, &store).unwrap();
        assert_eq!("Ada", message.sender_name);
        assert_eq!("bold", &message.body.text[message.body.entities[0].start..message.body.entities[0].end()]);
        assert_eq!(MessageId::server(4), message.reply.as_ref().unwrap().message);
        assert!(message.reactions[0].chosen && message.reactions[0].count == 3);
    }

    #[test]
    fn entities_go_to_the_server_in_its_units() {
        let body = text::parse_markup("😀 **bold** [site](ferroui.com)");
        let nobody = |_: i64| tl("inputUserEmpty");
        let entities = entities_tl(&body, nobody).unwrap();
        let first = entities[0].clone().into_object();
        assert_eq!(("messageEntityBold", Some(3), Some(4)), (first.name, first.int("offset"), first.int("length")));
        let second = entities[1].clone().into_object();
        assert_eq!(Some("https://ferroui.com"), second.str("url"));
        assert!(entities_tl(&text::parse_markup("see https://ferroui.com"), nobody).is_none());
        // A picture in the text goes there and back.
        let named = text::parse_markup("ask [Ada](tg://user?id=7)");
        let sent = entities_tl(&named, |id| tl("inputUser").arg("user_id", id).arg("access_hash", 3i64)).unwrap();
        let sent = sent.into_iter().next().unwrap().into_object();
        assert_eq!(("inputMessageEntityMentionName", Some(7)), (sent.name, sent.obj("user_id").and_then(|user| user.long("user_id"))));
        let body = text::parse_markup("so ![😎](tg://emoji?id=77)");
        let sent: Vec<TlValue> = entities_tl(&body, nobody).unwrap().into_iter().map(|one| TlValue::Object(one.into_object())).collect();
        assert_eq!(body, rich_text(&body.text, &sent));
    }

    #[test]
    fn service_messages_become_sentences() {
        let store = store();
        let sentence = |action: Tl, from: i64| {
            let value = tl("messageService")
                .arg("id", 1)
                .arg("peer_id", tl("peerChat").arg("chat_id", 5i64))
                .arg("from_id", tl("peerUser").arg("user_id", from))
                .arg("date", 1)
                .arg("action", action)
                .into_object();
            message(&value, &store).unwrap().service.unwrap()
        };
        assert_eq!("Ada joined the group", sentence(tl("messageActionChatAddUser").arg("users", vec![2i64]), 2));
        assert_eq!("Ada added you", sentence(tl("messageActionChatAddUser").arg("users", vec![1i64]), 2));
        assert_eq!("You left the group", sentence(tl("messageActionChatDeleteUser").arg("user_id", 1i64), 1));
        assert_eq!(
            "Ada set messages to auto-delete after 1 week",
            sentence(tl("messageActionSetMessagesTTL").arg("period", 604_800), 2)
        );
    }

    #[test]
    fn photos_offer_a_preview_and_the_largest_size() {
        let size = |kind: &str, side: i32| {
            tl("photoSize").arg("type", kind).arg("w", side).arg("h", side / 2).arg("size", side * 10)
        };
        let value = tl("photo")
            .arg("id", 3i64)
            .arg("access_hash", 4i64)
            .arg("file_reference", vec![1u8])
            .arg("sizes", vec![size("y", 1280), size("s", 90), size("x", 800), size("m", 320)])
            .arg("dc_id", 4)
            .into_object();
        let photo = photo(&value, false).unwrap();
        assert_eq!((800, 1280), (photo.preview.width, photo.full.width));
        assert_eq!(4, photo.full.file.dc);
        assert_eq!("photo/3/y", &*photo.full.file.key);
    }

    #[test]
    fn waveforms_survive_packing() {
        let values: Vec<u8> = (0..100).map(|index| (index * 7 % 32) as u8).collect();
        assert_eq!(values, waveform(&pack_waveform(&values))[..100]);
    }

    #[test]
    fn small_previews_become_jpeg_files() {
        let jpeg = expand_stripped(&[1, 30, 40, 9, 9]).unwrap();
        assert_eq!(&[0xff, 0xd8], &jpeg[..2]);
        assert_eq!(&[9, 9, 0xff, 0xd9], &jpeg[jpeg.len() - 4..]);
        // The size lies in the frame header, height before width.
        let frame = jpeg.windows(2).position(|pair| pair == [0xff, 0xc0]).unwrap();
        assert_eq!((30, 40), (jpeg[frame + 6], jpeg[frame + 8]));
        assert!(expand_stripped(&[2, 1, 1]).is_none());
    }

    #[test]
    fn documents_know_what_they_are() {
        let value = |attributes: Vec<Tl>, mime: &str| {
            tl("document")
                .arg("id", 1i64)
                .arg("access_hash", 1i64)
                .arg("mime_type", mime)
                .arg("size", 10i64)
                .arg("dc_id", 2)
                .arg("attributes", attributes)
                .into_object()
        };
        let video = || tl("documentAttributeVideo").arg("duration", 2.5).arg("w", 4).arg("h", 3);
        let gif = document(&value(vec![video(), tl("documentAttributeAnimated")], "video/mp4"), false).unwrap();
        assert_eq!(DocumentKind::Gif, gif.kind);
        assert_eq!(2.5, gif.duration);
        let sticker = tl("documentAttributeSticker")
            .arg("alt", "🙂")
            .arg("stickerset", tl("inputStickerSetID").arg("id", 7i64).arg("access_hash", 8i64));
        let sticker = document(&value(vec![sticker], "application/x-tgsticker"), false).unwrap();
        assert!(matches!(sticker.kind, DocumentKind::Sticker { format: StickerFormat::Animated, set_id: 7, .. }));
    }
}
