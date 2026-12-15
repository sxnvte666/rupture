use std::io::Read;

use super::login::{self, MAX_COOKIE_BYTES};
use super::nbt::{Nbt, read_network_nbt, write_network_nbt};
use super::{read_count, write_count};
use crate::codec::{
    MAX_STRING_CHARS, read_bool, read_byte_array, read_i8, read_i32, read_i64, read_remaining,
    read_string, read_u8, read_uuid, read_var_int, write_bool, write_byte_array, write_i8,
    write_i32, write_i64, write_string, write_u8, write_uuid, write_var_int,
};
use crate::error::{Error, Result};
use crate::frame::MAX_DECOMPRESSED_LEN;
use crate::packet::{Packet, packet_id};

pub const MAX_REGISTRIES: usize = 512;
pub const MAX_REGISTRY_ENTRIES: usize = 1 << 16;
pub const MAX_TAG_ENTRIES: usize = 1 << 20;
/// The most known packs we send back. Only our own reply is limited; the
/// server's list is bounded by its packet bytes.
pub const MAX_KNOWN_PACKS: usize = 1024;
pub const MAX_CLIENT_LOCALE: usize = 16;
const MAX_CHANNEL_DATA: usize = 1 << 20;
const MAX_RESOURCE_HASH: usize = 40;

pub const RESOURCE_PACK_DECLINED: i32 = 1;

fn len(r: &mut &[u8], max: usize) -> Result<usize> {
    let n = read_var_int(r)?;
    let n = usize::try_from(n).map_err(|_| Error::NegativeLength(i64::from(n)))?;
    if n > max {
        return Err(Error::TooManyEntries { len: n, max });
    }
    Ok(n)
}

fn write_len(out: &mut Vec<u8>, n: usize, max: usize) -> Result<()> {
    if n > max {
        return Err(Error::TooManyEntries { len: n, max });
    }
    write_var_int(out, n as i32);
    Ok(())
}

pub(super) fn whole_body<R: Read, T>(
    r: &mut R,
    f: impl FnOnce(&mut &[u8]) -> Result<T>,
) -> Result<T> {
    // A compressed packet can unpack to more than one frame holds; the
    // decompressed limit is the real bound on a packet body.
    let body = read_remaining(r, MAX_DECOMPRESSED_LEN)?;
    let mut slice = body.as_slice();
    let value = f(&mut slice)?;
    if !slice.is_empty() {
        return Err(Error::TrailingBytes(slice.len()));
    }
    Ok(value)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownPack {
    pub namespace: String,
    pub id: String,
    pub version: String,
}

fn read_known_packs(r: &mut &[u8]) -> Result<Vec<KnownPack>> {
    // A pack is at least three string lengths.
    let count = read_count(r, 3)?;
    let mut packs = Vec::with_capacity(count.min(64));
    for _ in 0..count {
        packs.push(KnownPack {
            namespace: read_string(r, MAX_STRING_CHARS)?,
            id: read_string(r, MAX_STRING_CHARS)?,
            version: read_string(r, MAX_STRING_CHARS)?,
        });
    }
    Ok(packs)
}

fn write_known_packs(out: &mut Vec<u8>, packs: &[KnownPack], max: usize) -> Result<()> {
    write_len(out, packs.len(), max)?;
    for pack in packs {
        write_string(out, &pack.namespace, MAX_STRING_CHARS)?;
        write_string(out, &pack.id, MAX_STRING_CHARS)?;
        write_string(out, &pack.version, MAX_STRING_CHARS)?;
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq)]
pub struct RegistryEntry {
    pub id: String,
    pub data: Option<Nbt>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Registry {
    pub id: String,
    pub entries: Vec<RegistryEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagSet {
    pub name: String,
    pub entries: Vec<i32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegistryTags {
    pub registry: String,
    pub tags: Vec<TagSet>,
}

pub mod clientbound {
    use super::*;

    macro_rules! empty_packet {
        ($name:ident, $id:expr) => {
            #[derive(Debug, Clone, Copy, PartialEq, Eq)]
            pub struct $name;

            impl Packet for $name {
                const ID: i32 = $id;

                fn encode_body(&self, _out: &mut Vec<u8>) -> Result<()> {
                    Ok(())
                }

                fn decode_body<R: Read>(_r: &mut R) -> Result<Self> {
                    Ok(Self)
                }
            }
        };
    }

    empty_packet!(FinishConfiguration, 0x03);
    empty_packet!(ResetChat, 0x06);
    empty_packet!(ClearDialog, 0x11);

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct CookieRequest(pub login::CookieRequest);

    impl Packet for CookieRequest {
        const ID: i32 = 0x00;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            self.0.write_fields(out)
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            login::CookieRequest::read_fields(r).map(Self)
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct PluginMessage {
        pub channel: String,
        pub data: Vec<u8>,
    }

    impl Packet for PluginMessage {
        const ID: i32 = 0x01;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_string(out, &self.channel, MAX_STRING_CHARS)?;
            out.extend_from_slice(&self.data);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            Ok(Self {
                channel: read_string(r, MAX_STRING_CHARS)?,
                data: read_remaining(r, MAX_CHANNEL_DATA)?,
            })
        }
    }

    #[derive(Debug, Clone, PartialEq)]
    pub struct Disconnect {
        pub reason: Nbt,
    }

    impl Packet for Disconnect {
        const ID: i32 = 0x02;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_network_nbt(out, &self.reason)?;
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    reason: read_network_nbt(s)?,
                })
            })
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct KeepAlive {
        pub id: i64,
    }

    impl Packet for KeepAlive {
        const ID: i32 = 0x04;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_i64(out, self.id);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            Ok(Self { id: read_i64(r)? })
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct Ping {
        pub id: i32,
    }

    impl Packet for Ping {
        const ID: i32 = 0x05;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_i32(out, self.id);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            Ok(Self { id: read_i32(r)? })
        }
    }

    #[derive(Debug, Clone, PartialEq)]
    pub struct RegistryData {
        pub registry: Registry,
    }

    impl Packet for RegistryData {
        const ID: i32 = 0x07;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_string(out, &self.registry.id, MAX_STRING_CHARS)?;
            write_len(out, self.registry.entries.len(), MAX_REGISTRY_ENTRIES)?;
            for entry in &self.registry.entries {
                write_string(out, &entry.id, MAX_STRING_CHARS)?;
                write_bool(out, entry.data.is_some());
                if let Some(data) = &entry.data {
                    write_network_nbt(out, data)?;
                }
            }
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                let id = read_string(s, MAX_STRING_CHARS)?;
                let count = len(s, MAX_REGISTRY_ENTRIES)?;
                let mut entries = Vec::with_capacity(count.min(1024));
                for _ in 0..count {
                    let entry_id = read_string(s, MAX_STRING_CHARS)?;
                    let data = if read_bool(s)? {
                        Some(read_network_nbt(s)?)
                    } else {
                        None
                    };
                    entries.push(RegistryEntry { id: entry_id, data });
                }
                Ok(Self {
                    registry: Registry { id, entries },
                })
            })
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct RemoveResourcePack {
        pub uuid: Option<u128>,
    }

    impl Packet for RemoveResourcePack {
        const ID: i32 = 0x08;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_bool(out, self.uuid.is_some());
            if let Some(uuid) = self.uuid {
                write_uuid(out, uuid);
            }
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            let uuid = if read_bool(r)? {
                Some(read_uuid(r)?)
            } else {
                None
            };
            Ok(Self { uuid })
        }
    }

    #[derive(Debug, Clone, PartialEq)]
    pub struct AddResourcePack {
        pub uuid: u128,
        pub url: String,
        pub hash: String,
        pub forced: bool,
        pub prompt: Option<Nbt>,
    }

    impl Packet for AddResourcePack {
        const ID: i32 = 0x09;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_uuid(out, self.uuid);
            write_string(out, &self.url, MAX_STRING_CHARS)?;
            write_string(out, &self.hash, MAX_RESOURCE_HASH)?;
            write_bool(out, self.forced);
            write_bool(out, self.prompt.is_some());
            if let Some(prompt) = &self.prompt {
                write_network_nbt(out, prompt)?;
            }
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                let uuid = read_uuid(s)?;
                let url = read_string(s, MAX_STRING_CHARS)?;
                let hash = read_string(s, MAX_RESOURCE_HASH)?;
                let forced = read_bool(s)?;
                let prompt = if read_bool(s)? {
                    Some(read_network_nbt(s)?)
                } else {
                    None
                };
                Ok(Self {
                    uuid,
                    url,
                    hash,
                    forced,
                    prompt,
                })
            })
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct StoreCookie {
        pub key: String,
        pub value: Vec<u8>,
    }

    impl Packet for StoreCookie {
        const ID: i32 = 0x0a;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_string(out, &self.key, MAX_STRING_CHARS)?;
            write_byte_array(out, &self.value, MAX_COOKIE_BYTES)
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            Ok(Self {
                key: read_string(r, MAX_STRING_CHARS)?,
                value: read_byte_array(r, MAX_COOKIE_BYTES)?,
            })
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Transfer {
        pub host: String,
        pub port: i32,
    }

    impl Packet for Transfer {
        const ID: i32 = 0x0b;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_string(out, &self.host, MAX_STRING_CHARS)?;
            write_var_int(out, self.port);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            Ok(Self {
                host: read_string(r, MAX_STRING_CHARS)?,
                port: read_var_int(r)?,
            })
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct FeatureFlags {
        pub features: Vec<String>,
    }

    impl Packet for FeatureFlags {
        const ID: i32 = 0x0c;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_count(out, self.features.len())?;
            for feature in &self.features {
                write_string(out, feature, MAX_STRING_CHARS)?;
            }
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                let count = read_count(s, 1)?;
                let mut features = Vec::with_capacity(count.min(64));
                for _ in 0..count {
                    features.push(read_string(s, MAX_STRING_CHARS)?);
                }
                Ok(Self { features })
            })
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct UpdateTags {
        pub registries: Vec<RegistryTags>,
    }

    impl Packet for UpdateTags {
        const ID: i32 = 0x0d;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_len(out, self.registries.len(), MAX_REGISTRIES)?;
            for registry in &self.registries {
                write_string(out, &registry.registry, MAX_STRING_CHARS)?;
                write_len(out, registry.tags.len(), MAX_REGISTRY_ENTRIES)?;
                for tag in &registry.tags {
                    write_string(out, &tag.name, MAX_STRING_CHARS)?;
                    write_len(out, tag.entries.len(), MAX_TAG_ENTRIES)?;
                    for entry in &tag.entries {
                        write_var_int(out, *entry);
                    }
                }
            }
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                let count = len(s, MAX_REGISTRIES)?;
                let mut registries = Vec::with_capacity(count.min(64));
                for _ in 0..count {
                    let registry = read_string(s, MAX_STRING_CHARS)?;
                    let tag_count = len(s, MAX_REGISTRY_ENTRIES)?;
                    let mut tags = Vec::with_capacity(tag_count.min(1024));
                    for _ in 0..tag_count {
                        let name = read_string(s, MAX_STRING_CHARS)?;
                        let entry_count = len(s, MAX_TAG_ENTRIES)?;
                        if entry_count > s.len() {
                            return Err(Error::UnexpectedEof);
                        }
                        let mut entries = Vec::with_capacity(entry_count);
                        for _ in 0..entry_count {
                            entries.push(read_var_int(s)?);
                        }
                        tags.push(TagSet { name, entries });
                    }
                    registries.push(RegistryTags { registry, tags });
                }
                Ok(Self { registries })
            })
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct KnownPacks {
        pub packs: Vec<KnownPack>,
    }

    impl Packet for KnownPacks {
        const ID: i32 = 0x0e;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_known_packs(out, &self.packs, i32::MAX as usize)
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    packs: read_known_packs(s)?,
                })
            })
        }
    }

    #[derive(Debug, Clone, PartialEq)]
    pub struct ShowDialog {
        pub dialog: Nbt,
    }

    impl Packet for ShowDialog {
        const ID: i32 = 0x12;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_network_nbt(out, &self.dialog)?;
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    dialog: read_network_nbt(s)?,
                })
            })
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct CodeOfConduct {
        pub text: String,
    }

    impl Packet for CodeOfConduct {
        const ID: i32 = 0x13;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_string(out, &self.text, MAX_STRING_CHARS)
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            Ok(Self {
                text: read_string(r, MAX_STRING_CHARS)?,
            })
        }
    }

    pub const CUSTOM_REPORT_DETAILS: i32 = 0x0f;
    pub const SERVER_LINKS: i32 = 0x10;

    #[derive(Debug, Clone, PartialEq)]
    pub enum ConfigPacket {
        CookieRequest(CookieRequest),
        PluginMessage(PluginMessage),
        Disconnect(Disconnect),
        FinishConfiguration,
        KeepAlive(KeepAlive),
        Ping(Ping),
        ResetChat,
        RegistryData(RegistryData),
        RemoveResourcePack(RemoveResourcePack),
        AddResourcePack(AddResourcePack),
        StoreCookie(StoreCookie),
        Transfer(Transfer),
        FeatureFlags(FeatureFlags),
        UpdateTags(UpdateTags),
        KnownPacks(KnownPacks),
        ClearDialog,
        ShowDialog,
        CodeOfConduct(CodeOfConduct),
        Ignored(i32),
    }

    pub fn decode(payload: &[u8]) -> Result<ConfigPacket> {
        Ok(match packet_id(payload)? {
            CookieRequest::ID => ConfigPacket::CookieRequest(CookieRequest::decode(payload)?),
            PluginMessage::ID => ConfigPacket::PluginMessage(PluginMessage::decode(payload)?),
            Disconnect::ID => ConfigPacket::Disconnect(Disconnect::decode(payload)?),
            FinishConfiguration::ID => {
                FinishConfiguration::decode(payload)?;
                ConfigPacket::FinishConfiguration
            }
            KeepAlive::ID => ConfigPacket::KeepAlive(KeepAlive::decode(payload)?),
            Ping::ID => ConfigPacket::Ping(Ping::decode(payload)?),
            ResetChat::ID => {
                ResetChat::decode(payload)?;
                ConfigPacket::ResetChat
            }
            RegistryData::ID => ConfigPacket::RegistryData(RegistryData::decode(payload)?),
            RemoveResourcePack::ID => {
                ConfigPacket::RemoveResourcePack(RemoveResourcePack::decode(payload)?)
            }
            AddResourcePack::ID => ConfigPacket::AddResourcePack(AddResourcePack::decode(payload)?),
            StoreCookie::ID => ConfigPacket::StoreCookie(StoreCookie::decode(payload)?),
            Transfer::ID => ConfigPacket::Transfer(Transfer::decode(payload)?),
            FeatureFlags::ID => ConfigPacket::FeatureFlags(FeatureFlags::decode(payload)?),
            UpdateTags::ID => ConfigPacket::UpdateTags(UpdateTags::decode(payload)?),
            KnownPacks::ID => ConfigPacket::KnownPacks(KnownPacks::decode(payload)?),
            ClearDialog::ID => {
                ClearDialog::decode(payload)?;
                ConfigPacket::ClearDialog
            }
            ShowDialog::ID => {
                ShowDialog::decode(payload)?;
                ConfigPacket::ShowDialog
            }
            CodeOfConduct::ID => ConfigPacket::CodeOfConduct(CodeOfConduct::decode(payload)?),
            id @ (CUSTOM_REPORT_DETAILS | SERVER_LINKS) => ConfigPacket::Ignored(id),
            id => {
                return Err(Error::UnknownPacket {
                    state: "configuration",
                    id,
                });
            }
        })
    }
}

pub mod serverbound {
    use super::*;

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct ClientInformation {
        pub locale: String,
        pub view_distance: i8,
        pub chat_mode: i32,
        pub chat_colors: bool,
        pub skin_parts: u8,
        pub main_hand: i32,
        pub text_filtering: bool,
        pub server_listings: bool,
        pub particle_status: i32,
    }

    impl Default for ClientInformation {
        fn default() -> Self {
            Self {
                locale: "en_us".into(),
                view_distance: 8,
                chat_mode: 0,
                chat_colors: true,
                skin_parts: 0x7f,
                main_hand: 1,
                text_filtering: false,
                server_listings: true,
                particle_status: 0,
            }
        }
    }

    impl ClientInformation {
        pub(in crate::v774) fn write_fields(&self, out: &mut Vec<u8>) -> Result<()> {
            write_string(out, &self.locale, MAX_CLIENT_LOCALE)?;
            write_i8(out, self.view_distance);
            write_var_int(out, self.chat_mode);
            write_bool(out, self.chat_colors);
            write_u8(out, self.skin_parts);
            write_var_int(out, self.main_hand);
            write_bool(out, self.text_filtering);
            write_bool(out, self.server_listings);
            write_var_int(out, self.particle_status);
            Ok(())
        }

        pub(in crate::v774) fn read_fields<R: Read>(r: &mut R) -> Result<Self> {
            Ok(Self {
                locale: read_string(r, MAX_CLIENT_LOCALE)?,
                view_distance: read_i8(r)?,
                chat_mode: read_var_int(r)?,
                chat_colors: read_bool(r)?,
                skin_parts: read_u8(r)?,
                main_hand: read_var_int(r)?,
                text_filtering: read_bool(r)?,
                server_listings: read_bool(r)?,
                particle_status: read_var_int(r)?,
            })
        }
    }

    impl Packet for ClientInformation {
        const ID: i32 = 0x00;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            self.write_fields(out)
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            Self::read_fields(r)
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct CookieResponse(pub login::CookieResponse);

    impl Packet for CookieResponse {
        const ID: i32 = 0x01;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            self.0.write_fields(out)
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            login::CookieResponse::read_fields(r).map(Self)
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct PluginMessage {
        pub channel: String,
        pub data: Vec<u8>,
    }

    impl Packet for PluginMessage {
        const ID: i32 = 0x02;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_string(out, &self.channel, MAX_STRING_CHARS)?;
            out.extend_from_slice(&self.data);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            Ok(Self {
                channel: read_string(r, MAX_STRING_CHARS)?,
                data: read_remaining(r, MAX_CHANNEL_DATA)?,
            })
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct AcknowledgeFinishConfiguration;

    impl Packet for AcknowledgeFinishConfiguration {
        const ID: i32 = 0x03;

        fn encode_body(&self, _out: &mut Vec<u8>) -> Result<()> {
            Ok(())
        }

        fn decode_body<R: Read>(_r: &mut R) -> Result<Self> {
            Ok(Self)
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct KeepAlive {
        pub id: i64,
    }

    impl Packet for KeepAlive {
        const ID: i32 = 0x04;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_i64(out, self.id);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            Ok(Self { id: read_i64(r)? })
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct Pong {
        pub id: i32,
    }

    impl Packet for Pong {
        const ID: i32 = 0x05;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_i32(out, self.id);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            Ok(Self { id: read_i32(r)? })
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct ResourcePackResponse {
        pub uuid: u128,
        pub result: i32,
    }

    impl Packet for ResourcePackResponse {
        const ID: i32 = 0x06;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_uuid(out, self.uuid);
            write_var_int(out, self.result);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            Ok(Self {
                uuid: read_uuid(r)?,
                result: read_var_int(r)?,
            })
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct KnownPacks {
        pub packs: Vec<KnownPack>,
    }

    impl Packet for KnownPacks {
        const ID: i32 = 0x07;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_known_packs(out, &self.packs, MAX_KNOWN_PACKS)
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    packs: read_known_packs(s)?,
                })
            })
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct AcceptCodeOfConduct;

    impl Packet for AcceptCodeOfConduct {
        const ID: i32 = 0x09;

        fn encode_body(&self, _out: &mut Vec<u8>) -> Result<()> {
            Ok(())
        }

        fn decode_body<R: Read>(_r: &mut R) -> Result<Self> {
            Ok(Self)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::clientbound::*;
    use super::*;

    fn round_trip<P: Packet + PartialEq + std::fmt::Debug>(p: P) {
        let bytes = p.encode().unwrap();
        assert_eq!(P::decode(&bytes).unwrap(), p);
    }

    #[test]
    fn packet_ids_match_the_774_table() {
        assert_eq!(FinishConfiguration::ID, 0x03);
        assert_eq!(RegistryData::ID, 0x07);
        assert_eq!(UpdateTags::ID, 0x0d);
        assert_eq!(KnownPacks::ID, 0x0e);
        assert_eq!(CodeOfConduct::ID, 0x13);
        assert_eq!(serverbound::ClientInformation::ID, 0x00);
        assert_eq!(serverbound::KnownPacks::ID, 0x07);
        assert_eq!(serverbound::AcceptCodeOfConduct::ID, 0x09);
    }

    #[test]
    fn client_information_bytes() {
        let p = serverbound::ClientInformation::default();
        let mut expected = vec![0x00, 5];
        expected.extend_from_slice(b"en_us");
        expected.extend_from_slice(&[8, 0, 1, 0x7f, 1, 0, 1, 0]);
        assert_eq!(p.encode().unwrap(), expected);
        round_trip(p);
    }

    #[test]
    fn simple_packets_round_trip() {
        round_trip(KeepAlive { id: -5 });
        round_trip(Ping { id: 9 });
        round_trip(serverbound::Pong { id: 9 });
        round_trip(serverbound::KeepAlive { id: 1 });
        round_trip(PluginMessage {
            channel: "minecraft:brand".into(),
            data: vec![4, b'v', b'a', b'n', b'i'],
        });
        round_trip(Transfer {
            host: "example.org".into(),
            port: 25565,
        });
        round_trip(StoreCookie {
            key: "a:b".into(),
            value: vec![1, 2, 3],
        });
        round_trip(CodeOfConduct {
            text: "be nice".into(),
        });
        round_trip(serverbound::ResourcePackResponse {
            uuid: 5,
            result: RESOURCE_PACK_DECLINED,
        });
        round_trip(RemoveResourcePack { uuid: None });
        round_trip(RemoveResourcePack { uuid: Some(3) });
        round_trip(FeatureFlags {
            features: vec!["minecraft:vanilla".into()],
        });
        assert_eq!(FinishConfiguration.encode().unwrap(), vec![0x03]);
        assert_eq!(
            serverbound::AcknowledgeFinishConfiguration
                .encode()
                .unwrap(),
            vec![0x03]
        );
    }

    #[test]
    fn registry_data_with_and_without_nbt() {
        round_trip(RegistryData {
            registry: Registry {
                id: "minecraft:dimension_type".into(),
                entries: vec![
                    RegistryEntry {
                        id: "minecraft:overworld".into(),
                        data: Some(Nbt::Compound(vec![
                            ("min_y".into(), Nbt::Int(-64)),
                            ("height".into(), Nbt::Int(384)),
                        ])),
                    },
                    RegistryEntry {
                        id: "minecraft:the_end".into(),
                        data: None,
                    },
                ],
            },
        });
    }

    #[test]
    fn tags_and_known_packs() {
        round_trip(UpdateTags {
            registries: vec![RegistryTags {
                registry: "minecraft:block".into(),
                tags: vec![TagSet {
                    name: "minecraft:mineable/pickaxe".into(),
                    entries: vec![1, 300, 70000],
                }],
            }],
        });
        round_trip(KnownPacks {
            packs: vec![KnownPack {
                namespace: "minecraft".into(),
                id: "core".into(),
                version: "1.21.11".into(),
            }],
        });
        round_trip(serverbound::KnownPacks { packs: Vec::new() });
        assert_eq!(
            serverbound::KnownPacks { packs: Vec::new() }
                .encode()
                .unwrap(),
            vec![0x07, 0]
        );
    }

    #[test]
    fn disconnect_reason_is_network_nbt() {
        let p = Disconnect {
            reason: Nbt::String("bye".into()),
        };
        let bytes = p.encode().unwrap();
        assert_eq!(bytes, vec![0x02, 8, 0, 3, b'b', b'y', b'e']);
        match decode(&bytes).unwrap() {
            ConfigPacket::Disconnect(d) => assert_eq!(d.reason.plain_text(), "bye"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn hostile_registry_and_tag_packets_are_rejected() {
        let mut huge = vec![0x07, 1, b'a'];
        write_var_int(&mut huge, i32::MAX);
        assert!(matches!(
            RegistryData::decode(&huge),
            Err(Error::TooManyEntries { .. })
        ));
        let mut negative = vec![0x0e];
        write_var_int(&mut negative, -1);
        assert!(matches!(
            KnownPacks::decode(&negative),
            Err(Error::NegativeLength(-1))
        ));
        let mut tags = vec![0x0d, 1, 1, b'r', 1, 1, b't'];
        write_var_int(&mut tags, 1 << 19);
        assert!(UpdateTags::decode(&tags).is_err());
        let mut trailing = FinishConfiguration.encode().unwrap();
        trailing.push(0);
        assert!(matches!(decode(&trailing), Err(Error::TrailingBytes(1))));
        assert!(matches!(
            decode(&[0x7f]),
            Err(Error::UnknownPacket { id: 0x7f, .. })
        ));
        let mut valid = RegistryData {
            registry: Registry {
                id: "a".into(),
                entries: vec![RegistryEntry {
                    id: "b".into(),
                    data: Some(Nbt::Int(1)),
                }],
            },
        }
        .encode()
        .unwrap();
        valid.truncate(valid.len() - 2);
        assert!(RegistryData::decode(&valid).is_err());
    }

    #[test]
    fn known_pack_limit_is_enforced_on_encode() {
        let pack = KnownPack {
            namespace: "a".into(),
            id: "b".into(),
            version: "c".into(),
        };
        let too_many = serverbound::KnownPacks {
            packs: vec![pack; MAX_KNOWN_PACKS + 1],
        };
        assert!(too_many.encode().is_err());
    }

    #[test]
    fn a_body_bigger_than_one_frame_decodes() {
        let flags = clientbound::FeatureFlags {
            features: vec!["x".repeat(30_000); 100],
        };
        let bytes = flags.encode().unwrap();
        assert!(bytes.len() > crate::frame::MAX_FRAME_LEN);
        assert_eq!(clientbound::FeatureFlags::decode(&bytes).unwrap(), flags);
    }

    #[test]
    fn long_known_pack_and_feature_flag_lists_decode() {
        let packs = clientbound::KnownPacks {
            packs: (0..2000)
                .map(|i| KnownPack {
                    namespace: "plugin".into(),
                    id: format!("pack{i}"),
                    version: "1".into(),
                })
                .collect(),
        };
        assert_eq!(
            clientbound::KnownPacks::decode(&packs.encode().unwrap()).unwrap(),
            packs
        );
        let flags = clientbound::FeatureFlags {
            features: (0..2000).map(|i| format!("plugin:f{i}")).collect(),
        };
        assert_eq!(
            clientbound::FeatureFlags::decode(&flags.encode().unwrap()).unwrap(),
            flags
        );

        let mut lying = vec![clientbound::KnownPacks::ID as u8];
        write_var_int(&mut lying, i32::MAX);
        lying.extend_from_slice(&[0; 9]);
        assert!(matches!(
            clientbound::KnownPacks::decode(&lying),
            Err(Error::TooManyEntries { max: 3, .. })
        ));
    }

    #[test]
    fn ignored_ids_are_known_but_not_parsed() {
        assert_eq!(
            decode(&[CUSTOM_REPORT_DETAILS as u8, 0]).unwrap(),
            ConfigPacket::Ignored(CUSTOM_REPORT_DETAILS)
        );
        assert_eq!(
            decode(&[SERVER_LINKS as u8, 0]).unwrap(),
            ConfigPacket::Ignored(SERVER_LINKS)
        );
    }
}
