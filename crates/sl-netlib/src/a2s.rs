//! Steam A2S_INFO responder (`SteamServerInfo.cs` + challenge logic in `LiteNetManager`).

pub const A2S_INFO_HEADER: u8 = b'T';
pub const S2C_CHALLENGE: u8 = b'A';

/// `FF FF FF FF 'A' <u32 challenge>`.
pub fn challenge_packet(challenge: u32) -> Vec<u8> {
    let mut v = vec![0xFF, 0xFF, 0xFF, 0xFF, S2C_CHALLENGE];
    v.extend_from_slice(&challenge.to_le_bytes());
    v
}

/// Challenge is the u32 right after the first NUL (end of "Source Engine Query\0").
pub fn extract_challenge(p: &[u8]) -> Option<u32> {
    let nul = p.iter().position(|&b| b == 0)? + 1;
    let s = p.get(nul..nul + 4)?;
    Some(u32::from_le_bytes(s.try_into().ok()?))
}

#[derive(Clone, Copy, Debug)]
#[repr(u8)]
pub enum ServerType {
    Dedicated = 100,
    Listen = 108,
    SourceTv = 112,
}

#[derive(Clone, Copy, Debug)]
#[repr(u8)]
pub enum ServerOs {
    Linux = 108,
    Windows = 119,
}

/// Mutable server info served over A2S.
#[derive(Clone, Debug)]
pub struct SteamServerInfo {
    pub server_name: String,
    pub version: String,
    pub online_players: i32,
    pub max_players: i32,
    pub bots: i32,
    pub tags: Option<String>,
    pub server_port: u16,
    pub password_protected: bool,
    pub secure: bool,
}

pub const APP_ID: i64 = 700_330;

impl Default for SteamServerInfo {
    fn default() -> Self {
        Self {
            server_name: "Default server name.".into(),
            version: "0.0.0".into(),
            online_players: 0,
            max_players: 25,
            bots: 0,
            tags: None,
            server_port: 7777,
            password_protected: false,
            secure: false,
        }
    }
}

impl SteamServerInfo {
    /// `SteamServerInfo.Serialize`.
    pub fn serialize(&self) -> Vec<u8> {
        fn cstr(v: &mut Vec<u8>, s: &str) {
            v.extend_from_slice(s.as_bytes());
            v.push(0);
        }
        let clamp = |x: i32| x.clamp(0, 255) as u8;
        let mut v = Vec::with_capacity(128);
        v.extend_from_slice(&(-1i32).to_le_bytes());
        v.push(b'I');
        v.push(17);
        cstr(&mut v, &self.server_name);
        cstr(&mut v, "Facility");
        cstr(&mut v, "scp secret laboratory");
        cstr(&mut v, "SCP: Secret Laboratory");
        v.extend_from_slice(&(APP_ID as i16).to_le_bytes());
        v.push(clamp(self.online_players));
        v.push(clamp(self.max_players));
        v.push(clamp(self.bots));
        v.push(ServerType::Dedicated as u8);
        v.push(if cfg!(target_os = "linux") { ServerOs::Linux } else { ServerOs::Windows } as u8);
        v.push(self.password_protected as u8);
        v.push(self.secure as u8);
        cstr(&mut v, &self.version);
        match self.tags.as_deref().filter(|t| !t.is_empty()) {
            None => {
                v.push(145);
                v.extend_from_slice(&(self.server_port as i16).to_le_bytes());
                v.extend_from_slice(&0i64.to_le_bytes());
                v.extend_from_slice(&APP_ID.to_le_bytes());
            }
            Some(t) => {
                v.push(177);
                v.extend_from_slice(&(self.server_port as i16).to_le_bytes());
                v.extend_from_slice(&0i64.to_le_bytes());
                cstr(&mut v, t);
                v.extend_from_slice(&APP_ID.to_le_bytes());
            }
        }
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn challenge_roundtrip() {
        let mut q = vec![0xFF, 0xFF, 0xFF, 0xFF, b'T'];
        q.extend_from_slice(b"Source Engine Query\0");
        q.extend_from_slice(&1234u32.to_le_bytes());
        assert_eq!(extract_challenge(&q), Some(1234));
    }
}
