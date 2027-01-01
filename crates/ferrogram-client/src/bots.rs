//! Bots that answer while their name is written, and the pages they open.

use crate::convert;
use crate::host::host;
use crate::{explain, Client, SendOptions};
use ferrogram_core::*;
use ferrogram_mtproto::{call, random_i64, tl};

impl Client {
    /// The bot a text starts with, when it offers something for the words after its name.
    pub fn inline_bot(&self, text: &str) -> Option<(i64, String, String)> {
        let (name, words) = split_inline(text)?;
        let store = self.store.borrow();
        let user = store.users.get(&store.find_username(name).filter(|peer| peer.is_user())?.bare())?;
        let hint = user.inline_hint.clone()?;
        Some((user.id, hint, words.to_string()))
    }

    /// Asks the server about a name that is not known yet. It may belong to an inline bot.
    pub fn look_up_bot(&self, text: &str) {
        let Some((name, _)) = split_inline(text) else { return };
        if !self.is_live() || self.store.borrow().find_username(name).is_some() {
            return;
        }
        if !name.to_lowercase().ends_with("bot") && !matches!(name, "gif" | "pic" | "vid" | "bing" | "wiki" | "imdb" | "sticker") {
            return;
        }
        if self.first_time(format!("name {}", name.to_lowercase())) {
            self.try_ask(call("contacts.resolveUsername").arg("username", name), |client, answer| {
                if let Some(object) = answer.as_ref().ok().and_then(|value| value.as_obj()) {
                    client.take_people(object);
                }
            });
        }
    }

    /// What a bot offers for some words.
    pub fn ask_inline(
        &self,
        peer: PeerId,
        bot: i64,
        words: &str,
        from: &str,
        done: impl FnOnce(Result<InlineAnswer, String>) + 'static,
    ) {
        if !self.is_live() {
            return done(Ok(demo::inline_answer(words)));
        }
        let query = call("messages.getInlineBotResults")
            .arg("bot", self.input_user(bot))
            .arg("peer", self.input_peer(peer))
            .arg("query", words)
            .arg("offset", from);
        self.try_ask(query, move |client, answer| match answer {
            Ok(value) => {
                let Some(object) = value.as_obj() else { return done(Err("The bot did not answer.".into())) };
                client.take_people(object);
                done(Ok(convert::inline_answer(object, bot)));
            }
            Err(error) if error.message == "BOT_RESPONSE_TIMEOUT" => done(Err("The bot did not answer in time.".into())),
            Err(error) => done(Err(explain(&error))),
        });
    }

    /// Sends what was chosen from the offers of a bot.
    pub fn send_inline(&self, key: ThreadKey, answer: &InlineAnswer, result: &InlineResult, options: SendOptions) {
        let mut message = self.outgoing(key, &options);
        message.body = result.body.clone();
        message.media = result.media.clone();
        message.via_bot =
            self.store.borrow().users.get(&answer.bot).map(|user| user.username.clone()).unwrap_or_default();
        self.show_outgoing(message.clone(), &options);
        if !self.is_live() {
            return self.demo_sent(key, message, &options);
        }
        let query = call("messages.sendInlineBotResult")
            .flag("silent", options.silent)
            .flag("clear_draft", true)
            .arg("peer", self.input_peer(key.peer))
            .arg("reply_to", self.input_reply(key, &options))
            .arg("random_id", message.random_id)
            .arg("query_id", answer.query_id)
            .arg("id", &result.id)
            .arg("schedule_date", options.schedule.map(|date| date as i32));
        self.post(query, vec![message.random_id], options.schedule.is_some());
    }

    /// Opens the page of a bot, signed in with this account.
    pub fn open_web_app(&self, peer: PeerId, bot: i64, url: &str, simple: bool) {
        if !self.is_live() {
            return self.say("The demo has no mini apps.");
        }
        let look = tl("dataJSON").arg("data", "{}");
        let query = match simple {
            true => call("messages.requestSimpleWebView").arg("bot", self.input_user(bot)),
            false => call("messages.requestWebView").arg("peer", self.input_peer(peer)).arg("bot", self.input_user(bot)),
        };
        let query = query.arg("url", url).arg("theme_params", look).arg("platform", "web");
        self.ask(query, |client, value| {
            match value.as_obj().and_then(|object| object.str("url")).filter(|url| url.starts_with("https://")) {
                Some(url) => host().open_url(url),
                None => client.complain("The mini app did not open."),
            }
        });
    }

    /// Starts a bot in a group, as its links do.
    pub fn add_bot_to(&self, bot: i64, peer: PeerId, parameter: &str) {
        if !self.is_live() {
            return self.add_members(peer, &[bot]);
        }
        let query = call("messages.startBot")
            .arg("bot", self.input_user(bot))
            .arg("peer", self.input_peer(peer))
            .arg("random_id", random_i64())
            .arg("start_param", parameter);
        self.act(query);
    }
}

/// Splits "@name words" into the name and the words.
fn split_inline(text: &str) -> Option<(&str, &str)> {
    let (name, words) = text.strip_prefix('@')?.split_once([' ', '\n'])?;
    let fits = name.len() >= 3 && name.len() <= 32 && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_');
    fits.then_some((name, words))
}

#[cfg(test)]
mod tests {
    use super::split_inline;

    #[test]
    fn a_name_at_the_start_asks_an_inline_bot() {
        assert_eq!(Some(("gif", "cat")), split_inline("@gif cat"));
        assert_eq!(Some(("gif", "")), split_inline("@gif "));
        assert_eq!(None, split_inline("@gif"));
        assert_eq!(None, split_inline("hello @gif cat"));
        assert_eq!(None, split_inline("@a cat"));
    }
}
