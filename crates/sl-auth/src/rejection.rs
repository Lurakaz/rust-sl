//! `RejectionReason.cs` — first byte of every reject payload. Also `CentralAuthPreauthFlags.cs`
//! and `ChallengeType.cs`.

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RejectionReason {
    NotSpecified = 0,
    ServerFull = 1,
    InvalidToken = 2,
    VersionMismatch = 3,
    Error = 4,
    AuthenticationRequired = 5,
    Banned = 6,
    NotWhitelisted = 7,
    GloballyBanned = 8,
    Geoblocked = 9,
    Custom = 10,
    ExpiredAuth = 11,
    RateLimit = 12,
    Challenge = 13,
    InvalidChallengeKey = 14,
    InvalidChallenge = 15,
    Redirect = 16,
    Delay = 17,
    VerificationAccepted = 18,
    VerificationRejected = 19,
    CentralServerAuthRejected = 20,
}

/// `CentralAuthPreauthFlags`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PreauthFlags(pub u8);

impl PreauthFlags {
    pub const NONE: u8 = 0;
    pub const RESERVED_SLOT: u8 = 1;
    pub const IGNORE_BANS: u8 = 2;
    pub const IGNORE_WHITELIST: u8 = 4;
    pub const IGNORE_GEOBLOCK: u8 = 8;
    pub const GLOBALLY_BANNED: u8 = 0x10;
    pub const NORTHWOOD_STAFF: u8 = 0x20;
    pub const AUTH_REJECTED: u8 = 0x40;

    #[inline]
    pub fn has(self, f: u8) -> bool {
        self.0 & f == f
    }
}

/// `ChallengeType`.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChallengeType {
    Reply = 0,
    Md5 = 1,
    Sha1 = 2,
}
