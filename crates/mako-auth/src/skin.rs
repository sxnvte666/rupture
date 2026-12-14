use serde::Deserialize;

use crate::{Auth, AuthError, texture_hash, valid_name, valid_uuid};

const TEXTURES: &str = "Minecraft textures";
const OPTIFINE: &str = "the OptiFine cape server";
// OptiFine serves capes over plain HTTP only.
const OPTIFINE_CAPES: &str = "http://s.optifine.net/capes/";
const PROFILES: &str = "the Mojang profile server";
const TEXTURES_PROPERTY: &str = "textures";

#[derive(Deserialize)]
struct ProfileId {
    id: String,
}

#[derive(Deserialize)]
struct ProfileReply {
    #[serde(default)]
    properties: Vec<Property>,
}

#[derive(Deserialize)]
struct Property {
    name: String,
    value: String,
}

impl Auth {
    pub fn fetch_skin(&self, skin_url: &str) -> Result<Vec<u8>, AuthError> {
        let hash = texture_hash(skin_url).ok_or(AuthError::Unexpected(TEXTURES))?;
        let url = format!("{}{hash}", self.endpoints().textures);
        let reply = self.send(self.http().get(url))?;
        if !reply.status.is_success() {
            return Err(AuthError::Status {
                service: TEXTURES,
                status: reply.status.as_u16(),
            });
        }
        Ok(reply.body)
    }

    /// The player's OptiFine cape PNG, or `None` when they have none.
    pub fn fetch_optifine_cape(&self, name: &str) -> Result<Option<Vec<u8>>, AuthError> {
        let url = optifine_cape_url(name).ok_or(AuthError::Unexpected(OPTIFINE))?;
        let reply = self.send(self.http().get(url))?;
        if reply.status == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !reply.status.is_success() {
            return Err(AuthError::Status {
                service: OPTIFINE,
                status: reply.status.as_u16(),
            });
        }
        Ok(Some(reply.body))
    }

    pub fn profile_textures(&self, uuid: &str) -> Result<Option<String>, AuthError> {
        if !valid_uuid(uuid) {
            return Err(AuthError::Unexpected(PROFILES));
        }
        let url = format!("{}{uuid}", self.endpoints().session_profile);
        let reply = self.send(self.http().get(url))?;
        if reply.status == reqwest::StatusCode::NO_CONTENT {
            return Ok(None);
        }
        if !reply.status.is_success() {
            return Err(AuthError::Status {
                service: PROFILES,
                status: reply.status.as_u16(),
            });
        }
        let profile: ProfileReply = reply.json(PROFILES)?;
        Ok(profile
            .properties
            .into_iter()
            .find(|p| p.name == TEXTURES_PROPERTY)
            .map(|p| p.value))
    }

    pub fn named_profile_textures(&self, name: &str) -> Result<Option<String>, AuthError> {
        if !valid_name(name) {
            return Err(AuthError::Unexpected(PROFILES));
        }
        let url = format!(
            "{}/minecraft/profile/lookup/name/{name}",
            self.endpoints().minecraft
        );
        let reply = self.send(self.http().get(url))?;
        match reply.status {
            reqwest::StatusCode::NOT_FOUND | reqwest::StatusCode::NO_CONTENT => Ok(None),
            status if status.is_success() => {
                let profile: ProfileId = reply.json(PROFILES)?;
                self.profile_textures(&profile.id)
            }
            status => Err(AuthError::Status {
                service: PROFILES,
                status: status.as_u16(),
            }),
        }
    }
}

/// Only real player names, so a name can never reach another path on the server.
fn optifine_cape_url(name: &str) -> Option<String> {
    valid_name(name).then(|| format!("{OPTIFINE_CAPES}{name}.png"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::microsoft::tests::auth;
    use crate::mock::MockServer;

    #[test]
    fn optifine_urls_accept_only_player_names() {
        assert_eq!(
            optifine_cape_url("Notch").as_deref(),
            Some("http://s.optifine.net/capes/Notch.png")
        );
        for bad in ["../escape", "", "abcdefghijklmnopq", "a b", "name?x=1"] {
            assert_eq!(optifine_cape_url(bad), None, "{bad}");
        }
    }

    #[test]
    fn only_minecraft_texture_urls_are_fetched_over_the_configured_host() {
        assert_eq!(
            texture_hash("http://textures.minecraft.net/texture/abc123"),
            Some("abc123")
        );
        for url in [
            "https://evil.example/texture/abc",
            "http://textures.minecraft.net/texture/../x",
            "http://textures.minecraft.net/texture/",
            "http://textures.minecraft.net.evil/texture/abc",
        ] {
            assert_eq!(texture_hash(url), None, "{url}");
        }
        let server = MockServer::start(|request| {
            assert_eq!(request.path, "/texture/abc123");
            (200, vec![1, 2, 3])
        });
        let auth = auth(&server);
        assert_eq!(
            auth.fetch_skin("http://textures.minecraft.net/texture/abc123")
                .unwrap(),
            [1, 2, 3]
        );
        assert!(auth.fetch_skin("https://evil.example/texture/abc").is_err());
        assert_eq!(server.paths().len(), 1);
    }

    #[test]
    fn profile_textures_come_from_the_public_profile_without_a_token() {
        let uuid = "069a79f444e94726a5befca90e38aaf5";
        let server = MockServer::start(|request| {
            assert_eq!(request.method, "GET");
            assert!(request.header("authorization").is_none());
            if request.path.ends_with("aaf5") {
                let body = r#"{"id":"x","name":"N","properties":[{"name":"other","value":"o"},{"name":"textures","value":"dGV4"}]}"#;
                (200, body.as_bytes().to_vec())
            } else {
                (204, Vec::new())
            }
        });
        let auth = auth(&server);
        assert_eq!(
            auth.profile_textures(uuid).unwrap().as_deref(),
            Some("dGV4")
        );
        let empty = "00000000000000000000000000000000";
        assert_eq!(auth.profile_textures(empty).unwrap(), None);
        assert!(auth.profile_textures("../etc").is_err());
        assert_eq!(
            server.paths(),
            [
                format!("GET /session/minecraft/profile/{uuid}"),
                format!("GET /session/minecraft/profile/{empty}"),
            ]
        );
    }

    #[test]
    fn a_name_resolves_through_the_two_public_endpoints() {
        let server = MockServer::start(|request| {
            assert_eq!(request.method, "GET");
            assert!(request.header("authorization").is_none());
            match request.path.as_str() {
                "/minecraft/profile/lookup/name/Valid_Name" => (
                    200,
                    br#"{"id":"0123456789abcdef0123456789abcdef"}"#.to_vec(),
                ),
                "/minecraft/profile/lookup/name/Missing" => (404, Vec::new()),
                "/minecraft/profile/lookup/name/Bad_Id" => {
                    (200, br#"{"id":"../../invalid"}"#.to_vec())
                }
                "/session/minecraft/profile/0123456789abcdef0123456789abcdef" => (
                    200,
                    br#"{"properties":[{"name":"textures","value":"dGV4"}]}"#.to_vec(),
                ),
                _ => panic!("unexpected endpoint"),
            }
        });
        let auth = auth(&server);
        assert_eq!(
            auth.named_profile_textures("Valid_Name")
                .unwrap()
                .as_deref(),
            Some("dGV4")
        );
        assert_eq!(auth.named_profile_textures("Missing").unwrap(), None);
        assert!(auth.named_profile_textures("Bad_Id").is_err());
        assert!(auth.named_profile_textures("../outside").is_err());
        assert_eq!(server.paths().len(), 4);
    }
}
