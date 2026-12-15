use serde::Deserialize;
use serde_json::json;

use crate::{Auth, AuthError, GameSession, Secret, valid_name, valid_uuid};

const BACKEND: &str = "the Mako account server";
const MAX_TOKEN_LEN: usize = 512;
const MAX_ITEMS: usize = 256;
const MAX_ITEM_LEN: usize = 64;
pub const MAX_LOOKUP: usize = 64;
pub const MAX_PLAY_REPORT: u32 = 60;
const MAX_COINS: u64 = 1_000_000_000;
const MAX_RULES: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub struct BackendConfig {
    pub beta_gate: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Me {
    pub uuid: String,
    pub name: String,
    pub entitlements: Vec<String>,
    pub cosmetics: Vec<String>,
    #[serde(default)]
    pub equipped: Equipped,
    #[serde(default)]
    pub coins: u64,
    /// The owner account: every cosmetic is unlocked and the badge has its own colour.
    #[serde(default)]
    pub owner: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct EarnRule {
    pub id: String,
    #[serde(default)]
    pub coins: Option<u64>,
    #[serde(default)]
    pub max: Option<u64>,
    #[serde(default)]
    pub step: Option<u64>,
    #[serde(default)]
    pub every: Option<String>,
    #[serde(default)]
    pub per_minutes: Option<u64>,
    #[serde(default)]
    pub max_per_day: Option<u64>,
    #[serde(default)]
    pub via: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct CoinStatus {
    pub balance: u64,
    pub earned_today: u64,
    pub daily_cap: u64,
    pub streak: u32,
    pub daily_claimed: bool,
    pub next_daily_at: u64,
    pub next_daily_coins: u64,
    pub earn: Vec<EarnRule>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Daily {
    Claimed {
        coins: u64,
        streak: u32,
        balance: u64,
    },
    Already {
        balance: u64,
        next_at: u64,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Played {
    pub coins: u64,
    pub minutes: u64,
    pub today: u64,
    pub cap: u64,
    pub balance: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Purchase {
    Bought { balance: u64 },
    NotEnough { price: u64, balance: u64 },
    Owned,
    NotForSale,
}

#[derive(Deserialize)]
struct DailyReply {
    claimed: bool,
    #[serde(default)]
    coins: u64,
    #[serde(default)]
    streak: u32,
    balance: u64,
    #[serde(default)]
    next_at: u64,
}

#[derive(Deserialize)]
struct BuyReply {
    item: String,
    balance: u64,
}

#[derive(Deserialize)]
struct NotEnoughReply {
    error: String,
    #[serde(default)]
    price: u64,
    #[serde(default)]
    balance: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Equipped {
    #[serde(default)]
    pub cape: Option<String>,
    #[serde(default)]
    pub hat: Option<String>,
}

impl Equipped {
    fn valid(&self) -> bool {
        self.cape.as_deref().is_none_or(valid_item) && self.hat.as_deref().is_none_or(valid_item)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct PlayerCosmetics {
    pub uuid: String,
    #[serde(default)]
    pub cape: Option<String>,
    #[serde(default)]
    pub hat: Option<String>,
    #[serde(default)]
    pub owner: bool,
}

#[derive(Deserialize)]
struct EquipReply {
    equipped: Equipped,
}

#[derive(Deserialize)]
struct LookupReply {
    players: Vec<PlayerCosmetics>,
}

impl Me {
    pub fn has(&self, entitlement: &str) -> bool {
        self.entitlements.iter().any(|item| item == entitlement)
    }
}

#[derive(Deserialize)]
struct Start {
    server_id: String,
}

#[derive(Deserialize)]
struct Finish {
    token: String,
}

fn valid_server_id(id: &str) -> bool {
    (1..=64).contains(&id.len()) && id.bytes().all(|c| c.is_ascii_hexdigit())
}

fn valid_item(item: &str) -> bool {
    (1..=MAX_ITEM_LEN).contains(&item.len())
        && item
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
}

fn status_error(status: u16) -> AuthError {
    match status {
        429 => AuthError::RateLimited,
        status => AuthError::Status {
            service: BACKEND,
            status,
        },
    }
}

pub const MAX_CODE_CHARS: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Redeem {
    Granted(Vec<String>),
    GrantedCoins {
        items: Vec<String>,
        coins: u64,
        balance: u64,
    },
    Invalid,
    Used,
    Owned,
}

#[derive(Deserialize)]
struct RedeemReply {
    granted: Vec<String>,
    #[serde(default)]
    coins: u64,
    #[serde(default)]
    balance: u64,
}

#[derive(Deserialize)]
struct ErrorReply {
    error: String,
}

fn valid_code(code: &str) -> bool {
    !code.is_empty()
        && code.len() <= MAX_CODE_CHARS
        && code
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b' ')
}

impl Auth {
    pub fn backend_config(&self) -> Result<BackendConfig, AuthError> {
        let url = format!("{}/v1/config", self.endpoints().backend);
        let reply = self.send(self.http().get(url))?;
        if !reply.status.is_success() {
            return Err(status_error(reply.status.as_u16()));
        }
        reply.json(BACKEND)
    }

    pub fn backend_login(&self, session: &GameSession) -> Result<Secret, AuthError> {
        let base = &self.endpoints().backend;
        let reply = self.send(self.http().post(format!("{base}/v1/login/start")))?;
        if !reply.status.is_success() {
            return Err(status_error(reply.status.as_u16()));
        }
        let start: Start = reply.json(BACKEND)?;
        if !valid_server_id(&start.server_id) {
            return Err(AuthError::Unexpected(BACKEND));
        }
        self.join_server(session, &start.server_id)?;
        let body = json!({"username": session.name, "server_id": start.server_id});
        let reply = self.send(
            self.http()
                .post(format!("{base}/v1/login/finish"))
                .json(&body),
        )?;
        if !reply.status.is_success() {
            return Err(status_error(reply.status.as_u16()));
        }
        let finish: Finish = reply.json(BACKEND)?;
        if finish.token.len() > MAX_TOKEN_LEN || !crate::valid_token(&finish.token) {
            return Err(AuthError::Unexpected(BACKEND));
        }
        Ok(Secret::new(finish.token))
    }

    pub fn backend_me(&self, token: &Secret) -> Result<Me, AuthError> {
        let url = format!("{}/v1/me", self.endpoints().backend);
        let reply = self.send(self.http().get(url).bearer_auth(token.expose()))?;
        match reply.status.as_u16() {
            200..=299 => {}
            401 => return Err(AuthError::InvalidSession),
            status => return Err(status_error(status)),
        }
        let me: Me = reply.json(BACKEND)?;
        let items_ok = |items: &[String]| {
            items.len() <= MAX_ITEMS && items.iter().all(|item| valid_item(item))
        };
        if !valid_uuid(&me.uuid)
            || !valid_name(&me.name)
            || !items_ok(&me.entitlements)
            || !items_ok(&me.cosmetics)
            || !me.equipped.valid()
            || me.coins > MAX_COINS
        {
            return Err(AuthError::Unexpected(BACKEND));
        }
        Ok(me)
    }

    pub fn backend_equip(
        &self,
        token: &Secret,
        cape: Option<&str>,
        hat: Option<&str>,
    ) -> Result<Equipped, AuthError> {
        if cape.into_iter().chain(hat).any(|item| !valid_item(item)) {
            return Err(AuthError::Unexpected(BACKEND));
        }
        let url = format!("{}/v1/me/equipped", self.endpoints().backend);
        let reply = self.send(
            self.http()
                .put(url)
                .bearer_auth(token.expose())
                .json(&json!({ "cape": cape, "hat": hat })),
        )?;
        match reply.status.as_u16() {
            200..=299 => {}
            401 => return Err(AuthError::InvalidSession),
            status => return Err(status_error(status)),
        }
        let EquipReply { equipped } = reply.json(BACKEND)?;
        if !equipped.valid() {
            return Err(AuthError::Unexpected(BACKEND));
        }
        Ok(equipped)
    }

    pub fn backend_redeem(&self, token: &Secret, code: &str) -> Result<Redeem, AuthError> {
        if !valid_code(code) {
            return Ok(Redeem::Invalid);
        }
        let url = format!("{}/v1/me/redeem", self.endpoints().backend);
        let reply = self.send(
            self.http()
                .post(url)
                .bearer_auth(token.expose())
                .json(&json!({ "code": code })),
        )?;
        match reply.status.as_u16() {
            200..=299 => {
                let RedeemReply {
                    granted,
                    coins,
                    balance,
                } = reply.json(BACKEND)?;
                if (granted.is_empty() && coins == 0)
                    || granted.len() > MAX_ITEMS
                    || !granted.iter().all(|item| valid_item(item))
                    || coins > MAX_COINS
                    || balance > MAX_COINS
                {
                    return Err(AuthError::Unexpected(BACKEND));
                }
                if coins > 0 {
                    return Ok(Redeem::GrantedCoins {
                        items: granted,
                        coins,
                        balance,
                    });
                }
                Ok(Redeem::Granted(granted))
            }
            401 => Err(AuthError::InvalidSession),
            429 => Err(AuthError::RateLimited),
            status @ (400 | 409) => match reply.json::<ErrorReply>(BACKEND)?.error.as_str() {
                "code_invalid" => Ok(Redeem::Invalid),
                "code_used" => Ok(Redeem::Used),
                "already_owned" => Ok(Redeem::Owned),
                _ => Err(status_error(status)),
            },
            status => Err(status_error(status)),
        }
    }

    pub fn backend_coins(&self, token: &Secret) -> Result<CoinStatus, AuthError> {
        let url = format!("{}/v1/me/coins", self.endpoints().backend);
        let reply = self.send(self.http().get(url).bearer_auth(token.expose()))?;
        match reply.status.as_u16() {
            200..=299 => {}
            401 => return Err(AuthError::InvalidSession),
            status => return Err(status_error(status)),
        }
        let status: CoinStatus = reply.json(BACKEND)?;
        if status.balance > MAX_COINS
            || status.earn.len() > MAX_RULES
            || !status.earn.iter().all(|rule| valid_item(&rule.id))
        {
            return Err(AuthError::Unexpected(BACKEND));
        }
        Ok(status)
    }

    pub fn backend_daily(&self, token: &Secret) -> Result<Daily, AuthError> {
        let url = format!("{}/v1/me/coins/daily", self.endpoints().backend);
        let reply = self.send(
            self.http()
                .post(url)
                .bearer_auth(token.expose())
                .json(&json!({})),
        )?;
        match reply.status.as_u16() {
            200..=299 => {}
            401 => return Err(AuthError::InvalidSession),
            status => return Err(status_error(status)),
        }
        let answer: DailyReply = reply.json(BACKEND)?;
        if answer.balance > MAX_COINS || answer.coins > MAX_COINS {
            return Err(AuthError::Unexpected(BACKEND));
        }
        Ok(if answer.claimed {
            Daily::Claimed {
                coins: answer.coins,
                streak: answer.streak,
                balance: answer.balance,
            }
        } else {
            Daily::Already {
                balance: answer.balance,
                next_at: answer.next_at,
            }
        })
    }

    pub fn backend_playtime(&self, token: &Secret, minutes: u32) -> Result<Played, AuthError> {
        if minutes == 0 || minutes > MAX_PLAY_REPORT {
            return Err(AuthError::Unexpected(BACKEND));
        }
        let url = format!("{}/v1/me/coins/playtime", self.endpoints().backend);
        let reply = self.send(
            self.http()
                .post(url)
                .bearer_auth(token.expose())
                .json(&json!({ "minutes": minutes })),
        )?;
        match reply.status.as_u16() {
            200..=299 => {}
            401 => return Err(AuthError::InvalidSession),
            status => return Err(status_error(status)),
        }
        let played: Played = reply.json(BACKEND)?;
        if played.balance > MAX_COINS || played.coins > MAX_COINS {
            return Err(AuthError::Unexpected(BACKEND));
        }
        Ok(played)
    }

    pub fn backend_buy(&self, token: &Secret, item: &str) -> Result<Purchase, AuthError> {
        if !valid_item(item) {
            return Err(AuthError::Unexpected(BACKEND));
        }
        let url = format!("{}/v1/me/buy", self.endpoints().backend);
        let reply = self.send(
            self.http()
                .post(url)
                .bearer_auth(token.expose())
                .json(&json!({ "item": item })),
        )?;
        match reply.status.as_u16() {
            200..=299 => {
                let bought: BuyReply = reply.json(BACKEND)?;
                if bought.item != item || bought.balance > MAX_COINS {
                    return Err(AuthError::Unexpected(BACKEND));
                }
                Ok(Purchase::Bought {
                    balance: bought.balance,
                })
            }
            401 => Err(AuthError::InvalidSession),
            429 => Err(AuthError::RateLimited),
            status @ (400 | 402 | 409) => {
                let refused: NotEnoughReply = reply.json(BACKEND)?;
                match refused.error.as_str() {
                    "not_enough_coins" => Ok(Purchase::NotEnough {
                        price: refused.price,
                        balance: refused.balance,
                    }),
                    "already_owned" => Ok(Purchase::Owned),
                    "not_for_sale" => Ok(Purchase::NotForSale),
                    _ => Err(status_error(status)),
                }
            }
            status => Err(status_error(status)),
        }
    }

    pub fn backend_lookup(&self, uuids: &[String]) -> Result<Vec<PlayerCosmetics>, AuthError> {
        if uuids.len() > MAX_LOOKUP || !uuids.iter().all(|uuid| valid_uuid(uuid)) {
            return Err(AuthError::Unexpected(BACKEND));
        }
        let url = format!("{}/v1/cosmetics/lookup", self.endpoints().backend);
        let reply = self.send(self.http().post(url).json(&json!({ "uuids": uuids })))?;
        if !reply.status.is_success() {
            return Err(status_error(reply.status.as_u16()));
        }
        let LookupReply { mut players } = reply.json(BACKEND)?;
        if players.len() > uuids.len() {
            return Err(AuthError::Unexpected(BACKEND));
        }
        for player in &mut players {
            player.uuid.make_ascii_lowercase();
        }
        players.retain(|player| {
            uuids
                .iter()
                .any(|uuid| uuid.eq_ignore_ascii_case(&player.uuid))
                && player.cape.as_deref().is_none_or(valid_item)
                && player.hat.as_deref().is_none_or(valid_item)
        });
        Ok(players)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::microsoft::tests::auth;
    use crate::minecraft::tests::UUID;
    use crate::mock::{MockServer, json};

    const SERVER_ID: &str = "0123456789abcdef0123456789abcdef01234567";

    fn session() -> GameSession {
        GameSession {
            name: "Notch".into(),
            uuid: UUID.into(),
            access_token: Secret::new("MC-TOKEN".into()),
        }
    }

    #[test]
    fn config_reads_the_gate() {
        let server = MockServer::start(|_| json(200, serde_json::json!({"beta_gate": true})));
        assert_eq!(
            auth(&server).backend_config(),
            Ok(BackendConfig { beta_gate: true })
        );
        assert_eq!(server.paths(), ["GET /v1/config"]);
    }

    #[test]
    fn config_errors_are_clear() {
        let server = MockServer::start(|_| json(503, serde_json::json!({})));
        assert_eq!(
            auth(&server).backend_config(),
            Err(AuthError::Status {
                service: BACKEND,
                status: 503
            })
        );
        let server = MockServer::start(|_| json(200, serde_json::json!({"beta_gate": "yes"})));
        assert_eq!(
            auth(&server).backend_config(),
            Err(AuthError::Unexpected(BACKEND))
        );
    }

    #[test]
    fn login_joins_at_mojang_and_sends_only_the_name_and_server_id_to_us() {
        let server = MockServer::start(|request| match request.path.as_str() {
            "/v1/login/start" => json(200, serde_json::json!({"server_id": SERVER_ID})),
            "/session/minecraft/join" => {
                assert_eq!(request.json()["accessToken"], "MC-TOKEN");
                assert_eq!(request.json()["serverId"], SERVER_ID);
                (204, Vec::new())
            }
            "/v1/login/finish" => {
                assert!(!request.body.contains("MC-TOKEN"));
                assert!(request.header("authorization").is_none());
                assert_eq!(
                    request.json(),
                    serde_json::json!({"username": "Notch", "server_id": SERVER_ID})
                );
                json(200, serde_json::json!({"token": "m1.payload.mac"}))
            }
            other => panic!("unexpected {other}"),
        });
        let token = auth(&server).backend_login(&session()).unwrap();
        assert_eq!(token.expose(), "m1.payload.mac");
        assert_eq!(
            server.paths(),
            [
                "POST /v1/login/start",
                "POST /session/minecraft/join",
                "POST /v1/login/finish"
            ]
        );
    }

    #[test]
    fn login_stops_when_the_join_fails_or_the_answers_are_bad() {
        let server = MockServer::start(|request| match request.path.as_str() {
            "/v1/login/start" => json(200, serde_json::json!({"server_id": SERVER_ID})),
            _ => json(
                403,
                serde_json::json!({"error": "ForbiddenOperationException"}),
            ),
        });
        assert_eq!(
            auth(&server).backend_login(&session()).err(),
            Some(AuthError::InvalidSession)
        );
        assert_eq!(server.paths().len(), 2);

        let server = MockServer::start(|_| json(200, serde_json::json!({"server_id": "not hex!"})));
        assert_eq!(
            auth(&server).backend_login(&session()).err(),
            Some(AuthError::Unexpected(BACKEND))
        );
        assert_eq!(server.paths().len(), 1);

        let server = MockServer::start(|request| match request.path.as_str() {
            "/v1/login/start" => json(200, serde_json::json!({"server_id": SERVER_ID})),
            "/session/minecraft/join" => (204, Vec::new()),
            _ => json(401, serde_json::json!({"error": "not_joined"})),
        });
        assert_eq!(
            auth(&server).backend_login(&session()).err(),
            Some(AuthError::Status {
                service: BACKEND,
                status: 401
            })
        );
    }

    #[test]
    fn me_sends_the_bearer_token_and_validates_the_answer() {
        let server = MockServer::start(|request| {
            assert_eq!(request.header("authorization"), Some("Bearer m1.a.b"));
            json(
                200,
                serde_json::json!({
                    "uuid": UUID,
                    "name": "Notch",
                    "entitlements": ["beta"],
                    "cosmetics": ["mako_beta"]
                }),
            )
        });
        let me = auth(&server)
            .backend_me(&Secret::new("m1.a.b".into()))
            .unwrap();
        assert!(me.has("beta"));
        assert!(!me.has("admin"));
        assert_eq!(me.cosmetics, ["mako_beta"]);
    }

    #[test]
    fn me_rejects_bad_answers_and_expired_tokens() {
        let token = Secret::new("m1.a.b".into());
        let server = MockServer::start(|_| json(401, serde_json::json!({})));
        assert_eq!(
            auth(&server).backend_me(&token).err(),
            Some(AuthError::InvalidSession)
        );
        let server = MockServer::start(|_| {
            json(
                200,
                serde_json::json!({
                    "uuid": UUID,
                    "name": "Notch",
                    "entitlements": ["Bad Item"],
                    "cosmetics": []
                }),
            )
        });
        assert_eq!(
            auth(&server).backend_me(&token).err(),
            Some(AuthError::Unexpected(BACKEND))
        );
    }

    #[test]
    fn me_reads_the_equipped_cape_and_hat() {
        let server = MockServer::start(|_| {
            json(
                200,
                serde_json::json!({
                    "uuid": UUID,
                    "name": "Notch",
                    "entitlements": [],
                    "cosmetics": ["mako_beta"],
                    "equipped": {"cape": "mako_beta", "hat": "mako_crown"}
                }),
            )
        });
        let me = auth(&server)
            .backend_me(&Secret::new("m1.a.b".into()))
            .unwrap();
        assert_eq!(me.equipped.cape.as_deref(), Some("mako_beta"));
        assert_eq!(me.equipped.hat.as_deref(), Some("mako_crown"));
    }

    #[test]
    fn equip_sends_the_cape_and_the_hat_with_the_token() {
        let server = MockServer::start(|request| {
            assert_eq!(request.header("authorization"), Some("Bearer m1.a.b"));
            assert_eq!(
                request.json(),
                serde_json::json!({"cape": "mako_beta", "hat": "mako_crown"})
            );
            json(
                200,
                serde_json::json!({"equipped": {"cape": "mako_beta", "hat": "mako_crown"}}),
            )
        });
        let token = Secret::new("m1.a.b".into());
        let equipped = auth(&server)
            .backend_equip(&token, Some("mako_beta"), Some("mako_crown"))
            .unwrap();
        assert_eq!(equipped.cape.as_deref(), Some("mako_beta"));
        assert_eq!(equipped.hat.as_deref(), Some("mako_crown"));
        assert_eq!(server.paths(), ["PUT /v1/me/equipped"]);

        let server = MockServer::start(|request| {
            assert_eq!(
                request.json(),
                serde_json::json!({"cape": null, "hat": null})
            );
            json(200, serde_json::json!({"equipped": {"cape": null}}))
        });
        assert_eq!(
            auth(&server).backend_equip(&token, None, None),
            Ok(Equipped::default())
        );
    }

    #[test]
    fn redeem_sends_the_code_and_reads_every_answer() {
        let token = Secret::new("m1.a.b".into());
        let server = MockServer::start(|request| {
            assert_eq!(request.header("authorization"), Some("Bearer m1.a.b"));
            assert_eq!(request.json(), serde_json::json!({"code": "MAKO-1"}));
            json(200, serde_json::json!({"granted": ["beta", "mako_beta"]}))
        });
        assert_eq!(
            auth(&server).backend_redeem(&token, "MAKO-1"),
            Ok(Redeem::Granted(vec!["beta".into(), "mako_beta".into()]))
        );
        assert_eq!(server.paths(), ["POST /v1/me/redeem"]);

        for (status, error, expected) in [
            (400, "code_invalid", Ok(Redeem::Invalid)),
            (409, "code_used", Ok(Redeem::Used)),
            (409, "already_owned", Ok(Redeem::Owned)),
            (401, "unauthorized", Err(AuthError::InvalidSession)),
            (429, "rate_limited", Err(AuthError::RateLimited)),
        ] {
            let server =
                MockServer::start(move |_| json(status, serde_json::json!({ "error": error })));
            assert_eq!(auth(&server).backend_redeem(&token, "A"), expected);
        }

        let server = MockServer::start(|_| json(200, serde_json::json!({"granted": ["Bad"]})));
        assert_eq!(
            auth(&server).backend_redeem(&token, "A"),
            Err(AuthError::Unexpected(BACKEND))
        );
        let server = MockServer::start(|_| panic!("must not be called"));
        for bad in ["", "a\u{e9}", &"A".repeat(65)] {
            assert_eq!(
                auth(&server).backend_redeem(&token, bad),
                Ok(Redeem::Invalid)
            );
        }
    }

    #[test]
    fn equip_errors_are_clear() {
        let token = Secret::new("m1.a.b".into());
        let server = MockServer::start(|_| json(403, serde_json::json!({"error": "not_owned"})));
        assert_eq!(
            auth(&server).backend_equip(&token, Some("mako_beta"), None),
            Err(AuthError::Status {
                service: BACKEND,
                status: 403
            })
        );
        let server = MockServer::start(|_| json(401, serde_json::json!({})));
        assert_eq!(
            auth(&server).backend_equip(&token, None, None),
            Err(AuthError::InvalidSession)
        );
        let server = MockServer::start(|_| panic!("must not be called"));
        assert_eq!(
            auth(&server).backend_equip(&token, Some("Bad Item"), None),
            Err(AuthError::Unexpected(BACKEND))
        );
        assert_eq!(
            auth(&server).backend_equip(&token, None, Some("Bad Item")),
            Err(AuthError::Unexpected(BACKEND))
        );
    }

    #[test]
    fn lookup_keeps_only_requested_players_with_valid_items() {
        let other = "f".repeat(32);
        let server = MockServer::start(move |request| {
            assert!(request.header("authorization").is_none());
            assert_eq!(request.json()["uuids"].as_array().map(Vec::len), Some(2));
            json(
                200,
                serde_json::json!({"players": [
                    {"uuid": UUID.to_uppercase(), "cape": "mako_beta", "hat": "mako_crown"},
                    {"uuid": "e".repeat(32), "cape": "mako_beta"}
                ]}),
            )
        });
        let players = auth(&server)
            .backend_lookup(&[UUID.to_string(), other])
            .unwrap();
        assert_eq!(
            players,
            [PlayerCosmetics {
                uuid: UUID.to_lowercase(),
                cape: Some("mako_beta".into()),
                hat: Some("mako_crown".into()),
                owner: false
            }]
        );
    }

    #[test]
    fn lookup_keeps_mako_players_without_a_cape() {
        let other = "f".repeat(32);
        let server = MockServer::start(|_| {
            json(
                200,
                serde_json::json!({"players": [{"uuid": "F".repeat(32)}]}),
            )
        });
        let players = auth(&server)
            .backend_lookup(&[UUID.to_string(), other.clone()])
            .unwrap();
        assert_eq!(
            players,
            [PlayerCosmetics {
                uuid: other,
                cape: None,
                hat: None,
                owner: false
            }]
        );
    }

    #[test]
    fn me_reads_the_coin_balance_and_defaults_to_zero() {
        let token = Secret::new("m1.a.b".into());
        let server = MockServer::start(|_| {
            json(
                200,
                serde_json::json!({
                    "uuid": UUID, "name": "Notch",
                    "entitlements": [], "cosmetics": [], "coins": 125
                }),
            )
        });
        assert_eq!(auth(&server).backend_me(&token).unwrap().coins, 125);
        let server = MockServer::start(|_| {
            json(
                200,
                serde_json::json!({
                    "uuid": UUID, "name": "Notch", "entitlements": [], "cosmetics": []
                }),
            )
        });
        assert_eq!(auth(&server).backend_me(&token).unwrap().coins, 0);
        let server = MockServer::start(|_| {
            json(
                200,
                serde_json::json!({
                    "uuid": UUID, "name": "Notch",
                    "entitlements": [], "cosmetics": [], "coins": 5_000_000_000u64
                }),
            )
        });
        assert_eq!(
            auth(&server).backend_me(&token).err(),
            Some(AuthError::Unexpected(BACKEND))
        );
    }

    #[test]
    fn coin_status_reads_the_numbers_and_the_earn_rules() {
        let token = Secret::new("m1.a.b".into());
        let server = MockServer::start(|request| {
            assert_eq!(request.header("authorization"), Some("Bearer m1.a.b"));
            json(
                200,
                serde_json::json!({
                    "balance": 80, "earned_today": 35, "daily_cap": 60, "streak": 2,
                    "daily_claimed": true, "next_daily_at": 1_800_000_000u64,
                    "next_daily_coins": 35,
                    "earn": [
                        {"id": "daily", "coins": 25, "max": 50, "step": 5, "every": "day"},
                        {"id": "playtime", "coins": 10, "per_minutes": 30, "max_per_day": 60},
                        {"id": "bug_report", "via": "code"}
                    ]
                }),
            )
        });
        let status = auth(&server).backend_coins(&token).unwrap();
        assert_eq!(status.balance, 80);
        assert_eq!(status.streak, 2);
        assert!(status.daily_claimed);
        assert_eq!(status.earn.len(), 3);
        assert_eq!(status.earn[1].per_minutes, Some(30));
        assert_eq!(status.earn[2].via.as_deref(), Some("code"));
        assert_eq!(server.paths(), ["GET /v1/me/coins"]);

        let server = MockServer::start(|_| json(401, serde_json::json!({})));
        assert_eq!(
            auth(&server).backend_coins(&token).err(),
            Some(AuthError::InvalidSession)
        );
        let server = MockServer::start(|_| {
            json(
                200,
                serde_json::json!({
                    "balance": 1, "earned_today": 0, "daily_cap": 60, "streak": 0,
                    "daily_claimed": false, "next_daily_at": 0, "next_daily_coins": 25,
                    "earn": [{"id": "Bad Rule"}]
                }),
            )
        });
        assert_eq!(
            auth(&server).backend_coins(&token).err(),
            Some(AuthError::Unexpected(BACKEND))
        );
    }

    #[test]
    fn daily_reads_both_answers() {
        let token = Secret::new("m1.a.b".into());
        let server = MockServer::start(|request| {
            assert_eq!(request.header("authorization"), Some("Bearer m1.a.b"));
            json(
                200,
                serde_json::json!({
                    "claimed": true, "coins": 30, "streak": 2, "next_at": 9, "balance": 55
                }),
            )
        });
        assert_eq!(
            auth(&server).backend_daily(&token),
            Ok(Daily::Claimed {
                coins: 30,
                streak: 2,
                balance: 55
            })
        );
        assert_eq!(server.paths(), ["POST /v1/me/coins/daily"]);
        let server = MockServer::start(|_| {
            json(
                200,
                serde_json::json!({
                    "claimed": false, "streak": 2, "next_at": 86400, "balance": 55
                }),
            )
        });
        assert_eq!(
            auth(&server).backend_daily(&token),
            Ok(Daily::Already {
                balance: 55,
                next_at: 86400
            })
        );
        let server = MockServer::start(|_| json(429, serde_json::json!({})));
        assert_eq!(
            auth(&server).backend_daily(&token),
            Err(AuthError::RateLimited)
        );
        let server = MockServer::start(|_| json(401, serde_json::json!({})));
        assert_eq!(
            auth(&server).backend_daily(&token),
            Err(AuthError::InvalidSession)
        );
    }

    #[test]
    fn playtime_sends_the_minutes_and_refuses_bad_ones() {
        let token = Secret::new("m1.a.b".into());
        let server = MockServer::start(|request| {
            assert_eq!(request.json(), serde_json::json!({"minutes": 10}));
            json(
                200,
                serde_json::json!({
                    "coins": 3, "minutes": 10, "today": 3, "cap": 60, "balance": 103
                }),
            )
        });
        assert_eq!(
            auth(&server).backend_playtime(&token, 10),
            Ok(Played {
                coins: 3,
                minutes: 10,
                today: 3,
                cap: 60,
                balance: 103
            })
        );
        assert_eq!(server.paths(), ["POST /v1/me/coins/playtime"]);
        let server = MockServer::start(|_| panic!("must not be called"));
        for minutes in [0, MAX_PLAY_REPORT + 1] {
            assert_eq!(
                auth(&server).backend_playtime(&token, minutes),
                Err(AuthError::Unexpected(BACKEND))
            );
        }
        let server = MockServer::start(|_| json(429, serde_json::json!({"error": "too_fast"})));
        assert_eq!(
            auth(&server).backend_playtime(&token, 5),
            Err(AuthError::RateLimited)
        );
    }

    #[test]
    fn buy_sends_the_item_and_reads_every_answer() {
        let token = Secret::new("m1.a.b".into());
        let server = MockServer::start(|request| {
            assert_eq!(request.header("authorization"), Some("Bearer m1.a.b"));
            assert_eq!(request.json(), serde_json::json!({"item": "some_cape"}));
            json(
                200,
                serde_json::json!({
                    "item": "some_cape", "price": 500, "balance": 20, "cosmetics": ["some_cape"]
                }),
            )
        });
        assert_eq!(
            auth(&server).backend_buy(&token, "some_cape"),
            Ok(Purchase::Bought { balance: 20 })
        );
        assert_eq!(server.paths(), ["POST /v1/me/buy"]);

        for (status, body, expected) in [
            (
                402,
                serde_json::json!({"error": "not_enough_coins", "price": 500, "balance": 12}),
                Ok(Purchase::NotEnough {
                    price: 500,
                    balance: 12,
                }),
            ),
            (
                409,
                serde_json::json!({"error": "already_owned"}),
                Ok(Purchase::Owned),
            ),
            (
                400,
                serde_json::json!({"error": "not_for_sale"}),
                Ok(Purchase::NotForSale),
            ),
            (
                400,
                serde_json::json!({"error": "invalid"}),
                Err(AuthError::Status {
                    service: BACKEND,
                    status: 400,
                }),
            ),
            (
                401,
                serde_json::json!({"error": "unauthorized"}),
                Err(AuthError::InvalidSession),
            ),
            (
                429,
                serde_json::json!({"error": "rate_limited"}),
                Err(AuthError::RateLimited),
            ),
        ] {
            let server = MockServer::start(move |_| json(status, body.clone()));
            assert_eq!(auth(&server).backend_buy(&token, "some_cape"), expected);
        }

        let server =
            MockServer::start(|_| json(200, serde_json::json!({"item": "other", "balance": 1})));
        assert_eq!(
            auth(&server).backend_buy(&token, "some_cape"),
            Err(AuthError::Unexpected(BACKEND))
        );
        let server = MockServer::start(|_| panic!("must not be called"));
        assert_eq!(
            auth(&server).backend_buy(&token, "Bad Item"),
            Err(AuthError::Unexpected(BACKEND))
        );
    }

    #[test]
    fn redeem_reads_coins_from_a_code() {
        let token = Secret::new("m1.a.b".into());
        let server = MockServer::start(|_| {
            json(
                200,
                serde_json::json!({"granted": [], "coins": 100, "balance": 130}),
            )
        });
        assert_eq!(
            auth(&server).backend_redeem(&token, "MAKO-1"),
            Ok(Redeem::GrantedCoins {
                items: Vec::new(),
                coins: 100,
                balance: 130
            })
        );
        let server = MockServer::start(|_| {
            json(
                200,
                serde_json::json!({"granted": [], "coins": 0, "balance": 5}),
            )
        });
        assert_eq!(
            auth(&server).backend_redeem(&token, "MAKO-1"),
            Err(AuthError::Unexpected(BACKEND))
        );
    }

    #[test]
    fn lookup_rejects_bad_requests_and_answers() {
        let server = MockServer::start(|_| panic!("must not be called"));
        let too_many = vec![UUID.to_string(); MAX_LOOKUP + 1];
        assert!(auth(&server).backend_lookup(&too_many).is_err());
        assert!(auth(&server).backend_lookup(&["nope".into()]).is_err());
        let server = MockServer::start(|_| {
            json(
                200,
                serde_json::json!({"players": [
                    {"uuid": UUID, "cape": "x"},
                    {"uuid": UUID, "cape": "y"}
                ]}),
            )
        });
        assert_eq!(
            auth(&server).backend_lookup(&[UUID.to_string()]),
            Err(AuthError::Unexpected(BACKEND))
        );
        let server = MockServer::start(|_| json(429, serde_json::json!({})));
        assert_eq!(
            auth(&server).backend_lookup(&[UUID.to_string()]),
            Err(AuthError::RateLimited)
        );
    }
}
