//! What Telegram suggests about a chat: the bar at its top, and what is known about a stranger.

use crate::time;

/// What the server says about a chat. Only one suggestion of it is shown at a time.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PeerBar {
    pub report: bool,
    pub add: bool,
    pub block: bool,
    /// The other one added the user by name, and does not know the number.
    pub share_number: bool,
    /// Who adds this contact is asked to let it see the number.
    pub add_shares_number: bool,
    /// A group of a place may be somewhere else.
    pub wrong_place: bool,
    /// Telegram put the chat into the archive, because a stranger wrote.
    pub auto_archived: bool,
    /// The group is new and has room for more people.
    pub invite: bool,
    /// An administrator writes about a request to join.
    pub request: Option<AnsweredRequest>,
    /// How many metres away somebody is who was found nearby.
    pub distance: Option<i32>,
    pub about: Option<Stranger>,
    /// The bot that answers in this chat for the user.
    pub helper: Option<HelperBot>,
}

/// A bot that manages chats for the user, as a business lets one do.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HelperBot {
    pub bot: i64,
    /// Where it is set up.
    pub manage: String,
    pub paused: bool,
    /// It answers, and does not only read.
    pub answers: bool,
}

/// The chat somebody asked to join.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AnsweredRequest {
    pub title: String,
    pub date: i64,
    pub channel: bool,
}

/// What helps to tell a person from a fake one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stranger {
    /// The month and the year the account was made in.
    pub joined: Option<(u32, i32)>,
    /// The country of the number, as its two letters.
    pub country: String,
    /// When the name and the picture were changed last, or 0.
    pub name_changed: i64,
    pub photo_changed: i64,
}

/// The one suggestion that is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarKind {
    Helper,
    Request,
    /// Add, block or report somebody unknown.
    Stranger,
    Add,
    ShareNumber,
    Report,
    WrongPlace,
    Invite,
}

impl PeerBar {
    pub fn kind(&self) -> Option<BarKind> {
        Some(match self {
            Self { helper: Some(_), .. } => BarKind::Helper,
            Self { request: Some(_), .. } => BarKind::Request,
            Self { add: true, block: true, .. } => BarKind::Stranger,
            Self { report: true, .. } => BarKind::Report,
            Self { add: true, .. } => BarKind::Add,
            Self { share_number: true, .. } => BarKind::ShareNumber,
            Self { wrong_place: true, .. } => BarKind::WrongPlace,
            Self { invite: true, .. } => BarKind::Invite,
            _ => return None,
        })
    }

    /// Takes the suggestions away. What is known about a stranger stays true, and a bot goes on.
    pub fn hide(&mut self) {
        *self = Self { about: self.about.take(), helper: self.helper.take(), ..Self::default() };
    }
}

impl Stranger {
    /// Reads "06.2024".
    pub fn month(text: &str) -> Option<(u32, i32)> {
        let (month, year) = text.split_once('.')?;
        let (month, year) = (month.parse().ok()?, year.parse().ok()?);
        (1..=12).contains(&month).then_some((month, year))
    }

    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// What is known, as pairs of a name and a value.
    pub fn facts(&self, now: i64) -> Vec<(&'static str, String)> {
        let mut facts = Vec::new();
        if let Some((month, year)) = self.joined {
            facts.push(("Joined Telegram", format!("{} {year}", time::MONTHS[month as usize - 1])));
        }
        if !self.country.is_empty() {
            facts.push(("Phone number", country(&self.country)));
        }
        for (name, changed) in [("Name changed", self.name_changed), ("Photo changed", self.photo_changed)] {
            if changed > 0 {
                facts.push((name, ago(now - changed)));
            }
        }
        facts
    }
}

/// About how long ago something was.
fn ago(seconds: i64) -> String {
    let (count, one) = match seconds.max(0) {
        0..3600 => return "just now".into(),
        seconds @ 3600..86_400 => (seconds / 3600, "hour"),
        seconds @ 86_400..2_592_000 => (seconds / 86_400, "day"),
        seconds @ 2_592_000..31_536_000 => (seconds / 2_592_000, "month"),
        seconds => (seconds / 31_536_000, "year"),
    };
    format!("{count} {one}{} ago", if count == 1 { "" } else { "s" })
}

/// How far away somebody is.
pub fn distance(metres: i32) -> String {
    match metres {
        ..100 => "less than 100 m".into(),
        100..1000 => format!("{} m", metres / 100 * 100),
        _ => format!("{:.1} km", metres as f64 / 1000.0),
    }
}

/// The flag and the name of a country from its two letters.
pub fn country(code: &str) -> String {
    let code = code.trim().to_ascii_uppercase();
    // Numbers that are bought belong to no country.
    if code == "FT" {
        return "Anonymous number".into();
    }
    let name = COUNTRIES.split('|').find_map(|entry| entry.strip_prefix(code.as_str())?.strip_prefix(' '));
    match name.filter(|_| code.len() == 2) {
        Some(name) => {
            let flag: String = code.chars().filter_map(|letter| char::from_u32(0x1F1E6 + letter as u32 - 'A' as u32)).collect();
            format!("{flag} {name}")
        }
        None => code,
    }
}

const COUNTRIES: &str = "AD Andorra|AE United Arab Emirates|AF Afghanistan|AG Antigua and Barbuda|AI Anguilla|AL Albania|AM Armenia|\
AO Angola|AR Argentina|AS American Samoa|AT Austria|AU Australia|AW Aruba|AZ Azerbaijan|BA Bosnia and Herzegovina|BB Barbados|\
BD Bangladesh|BE Belgium|BF Burkina Faso|BG Bulgaria|BH Bahrain|BI Burundi|BJ Benin|BM Bermuda|BN Brunei|BO Bolivia|\
BQ Caribbean Netherlands|BR Brazil|BS Bahamas|BT Bhutan|BW Botswana|BY Belarus|BZ Belize|CA Canada|CD Congo (Kinshasa)|\
CF Central African Republic|CG Congo (Brazzaville)|CH Switzerland|CI C\u{f4}te d\u{2019}Ivoire|CK Cook Islands|CL Chile|CM Cameroon|\
CN China|CO Colombia|CR Costa Rica|CU Cuba|CV Cape Verde|CW Cura\u{e7}ao|CY Cyprus|CZ Czechia|DE Germany|DJ Djibouti|DK Denmark|\
DM Dominica|DO Dominican Republic|DZ Algeria|EC Ecuador|EE Estonia|EG Egypt|ER Eritrea|ES Spain|ET Ethiopia|FI Finland|FJ Fiji|\
FK Falkland Islands|FM Micronesia|FO Faroe Islands|FR France|GA Gabon|GB United Kingdom|GD Grenada|GE Georgia|GF French Guiana|\
GG Guernsey|GH Ghana|GI Gibraltar|GL Greenland|GM Gambia|GN Guinea|GP Guadeloupe|GQ Equatorial Guinea|GR Greece|GT Guatemala|GU Guam|\
GW Guinea-Bissau|GY Guyana|HK Hong Kong|HN Honduras|HR Croatia|HT Haiti|HU Hungary|ID Indonesia|IE Ireland|IL Israel|IM Isle of Man|\
IN India|IQ Iraq|IR Iran|IS Iceland|IT Italy|JE Jersey|JM Jamaica|JO Jordan|JP Japan|KE Kenya|KG Kyrgyzstan|KH Cambodia|KI Kiribati|\
KM Comoros|KN Saint Kitts and Nevis|KP North Korea|KR South Korea|KW Kuwait|KY Cayman Islands|KZ Kazakhstan|LA Laos|LB Lebanon|\
LC Saint Lucia|LI Liechtenstein|LK Sri Lanka|LR Liberia|LS Lesotho|LT Lithuania|LU Luxembourg|LV Latvia|LY Libya|MA Morocco|MC Monaco|\
MD Moldova|ME Montenegro|MG Madagascar|MH Marshall Islands|MK North Macedonia|ML Mali|MM Myanmar|MN Mongolia|MO Macau|\
MP Northern Mariana Islands|MQ Martinique|MR Mauritania|MS Montserrat|MT Malta|MU Mauritius|MV Maldives|MW Malawi|MX Mexico|MY Malaysia|\
MZ Mozambique|NA Namibia|NC New Caledonia|NE Niger|NF Norfolk Island|NG Nigeria|NI Nicaragua|NL Netherlands|NO Norway|NP Nepal|NR Nauru|\
NU Niue|NZ New Zealand|OM Oman|PA Panama|PE Peru|PF French Polynesia|PG Papua New Guinea|PH Philippines|PK Pakistan|PL Poland|\
PM Saint Pierre and Miquelon|PR Puerto Rico|PS Palestine|PT Portugal|PW Palau|PY Paraguay|QA Qatar|RE R\u{e9}union|RO Romania|RS Serbia|\
RU Russia|RW Rwanda|SA Saudi Arabia|SB Solomon Islands|SC Seychelles|SD Sudan|SE Sweden|SG Singapore|SH Saint Helena|SI Slovenia|\
SK Slovakia|SL Sierra Leone|SM San Marino|SN Senegal|SO Somalia|SR Suriname|SS South Sudan|ST S\u{e3}o Tom\u{e9} and Pr\u{ed}ncipe|\
SV El Salvador|SX Sint Maarten|SY Syria|SZ Eswatini|TC Turks and Caicos Islands|TD Chad|TG Togo|TH Thailand|TJ Tajikistan|TK Tokelau|\
TL Timor-Leste|TM Turkmenistan|TN Tunisia|TO Tonga|TR T\u{fc}rkiye|TT Trinidad and Tobago|TV Tuvalu|TW Taiwan|TZ Tanzania|UA Ukraine|\
UG Uganda|US United States|UY Uruguay|UZ Uzbekistan|VC Saint Vincent and the Grenadines|VE Venezuela|VG British Virgin Islands|\
VI US Virgin Islands|VN Vietnam|VU Vanuatu|WF Wallis and Futuna|WS Samoa|XK Kosovo|YE Yemen|YT Mayotte|ZA South Africa|ZM Zambia|\
ZW Zimbabwe";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_suggestion_is_shown_at_a_time() {
        let all = PeerBar { report: true, add: true, block: true, invite: true, ..PeerBar::default() };
        assert_eq!(all.kind(), Some(BarKind::Stranger));
        assert_eq!(PeerBar { report: true, ..PeerBar::default() }.kind(), Some(BarKind::Report));
        assert_eq!(PeerBar { add: true, ..PeerBar::default() }.kind(), Some(BarKind::Add));
        let request = Some(AnsweredRequest { title: "Team".into(), ..AnsweredRequest::default() });
        assert_eq!(PeerBar { request, ..all.clone() }.kind(), Some(BarKind::Request));
        assert_eq!(PeerBar::default().kind(), None);
        let mut helped = PeerBar { helper: Some(HelperBot { bot: 7, ..HelperBot::default() }), ..all };
        assert_eq!(helped.kind(), Some(BarKind::Helper));
        helped.hide();
        assert_eq!(helped.kind(), Some(BarKind::Helper), "hiding a suggestion does not stop a bot");
    }

    #[test]
    fn what_is_known_stays_when_the_bar_is_hidden() {
        let about = Some(Stranger { country: "PT".into(), ..Stranger::default() });
        let mut bar = PeerBar { add: true, block: true, auto_archived: true, about: about.clone(), ..PeerBar::default() };
        bar.hide();
        assert_eq!(bar, PeerBar { about, ..PeerBar::default() });
    }

    #[test]
    fn the_facts_about_a_stranger() {
        let now = 1_800_000_000;
        let stranger = Stranger {
            joined: Stranger::month("06.2024"),
            country: "PT".into(),
            name_changed: now - 3 * 86_400,
            photo_changed: now - 50,
        };
        let facts = stranger.facts(now);
        assert_eq!(facts[0], ("Joined Telegram", "June 2024".to_string()));
        assert_eq!(facts[1], ("Phone number", "\u{1F1F5}\u{1F1F9} Portugal".to_string()));
        assert_eq!(facts[2].1, "3 days ago");
        assert_eq!(facts[3].1, "just now");
        assert_eq!(Stranger::month("13.2024"), None);
        assert!(Stranger::default().facts(now).is_empty());
    }

    #[test]
    fn countries_and_distances() {
        assert_eq!(country("us"), "\u{1F1FA}\u{1F1F8} United States");
        assert_eq!(country("FT"), "Anonymous number");
        assert_eq!(country("QQ"), "QQ");
        assert_eq!(country(""), "");
        assert_eq!((distance(40), distance(350), distance(1240)), ("less than 100 m".into(), "300 m".into(), "1.2 km".into()));
    }
}
