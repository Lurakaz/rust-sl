//! NetworkServer.ReplaceHandler and weaver command registrations in build 78f82a89.
use sl_mirror::{message_id, rpc::function_hash, NetworkWriter};

pub const AUTH: &str = "CentralAuth.AuthenticationResponse";
pub const ENVELOPE: &str = "EncryptedChannelManager+EncryptedMessageOutside";
pub const VERSION: &str = "15.0.0-public-beta-2-78f82a89";

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Command {
    Preferences,
    Nick,
    Password,
    Aspect,
    Interact,
    SelectItem,
    ConfirmAcquisition,
    DropItem,
    DropAmmo,
    Report,
}
pub fn command(component: u8, hash: u16) -> Option<Command> {
    const COMMANDS:&[(u8,&str,Command)]=&[
        (0,"System.Void ServerRoles::CmdSetLocalTagPreferences(ServerRoles/BadgePreferences,ServerRoles/BadgeVisibilityPreferences,ServerRoles/BadgeVisibilityPreferences,System.Boolean)",Command::Preferences),
        (3,"System.Void NicknameSync::CmdSetNick(System.String)",Command::Nick),
        (7,"System.Void CentralAuth.PlayerAuthenticationManager::CmdHandlePasswordAuthentication(System.String,System.Byte[],System.String)",Command::Password),
        (12,"System.Void CheaterReport::CmdReport(System.UInt32,System.String,System.Byte[],System.Boolean)",Command::Report),
        (17,"System.Void AspectRatioSync::CmdSetAspectRatio(System.Single)",Command::Aspect),
        (18,"System.Void Interactables.InteractionCoordinator::CmdServerInteract(Mirror.NetworkIdentity,System.Byte)",Command::Interact),
        (19,"System.Void InventorySystem.Inventory::CmdSelectItem(System.UInt16)",Command::SelectItem),
        (19,"System.Void InventorySystem.Inventory::CmdConfirmAcquisition(System.UInt16[])",Command::ConfirmAcquisition),
        (19,"System.Void InventorySystem.Inventory::CmdDropItem(System.UInt16,System.Boolean)",Command::DropItem),
        (19,"System.Void InventorySystem.Inventory::CmdDropAmmo(System.Byte,System.UInt16)",Command::DropAmmo),
    ];
    COMMANDS
        .iter()
        .find(|(i, name, _)| component == *i && function_hash(name) == hash)
        .map(|t| t.2)
}
pub const REQUEST:&str="System.Void CentralAuth.PlayerAuthenticationManager::RpcRequestAuthentication(System.String,System.String)";
pub const CHECK: &str =
    "System.Void VersionCheck::TargetCheckExactVersion(Mirror.NetworkConnection,System.String)";
pub const RESET: &str = "System.Void ServerRoles::RpcResetFixed()";
pub const HIDDEN: &str =
    "System.Void ServerRoles::TargetSetHiddenRole(Mirror.NetworkConnection,System.String)";
pub const REAL_ID:&str="System.Void CentralAuth.PlayerAuthenticationManager::TargetSetRealId(Mirror.NetworkConnection,System.String)";
pub const COMMAND_LIST:&str="System.Void RemoteAdmin.QueryProcessor::TargetUpdateCommandList(RemoteAdmin.QueryProcessor/CommandData[])";

pub const FINISH_EXCHANGE: &str =
    "System.Void CentralAuth.PlayerAuthenticationManager::RpcFinishExchange(System.String,System.Byte[])";
pub const INVALID_PASSWORD: &str =
    "System.Void CentralAuth.PlayerAuthenticationManager::RpcAnimateInvalidPassword()";

pub fn mute_message(flags: u8) -> NetworkWriter {
    let mut w = NetworkWriter::new();
    w.write_u16(message_id(
        "VoiceChat.VoiceChatMuteIndicator+SyncMuteMessage",
    ));
    w.write_u8(flags);
    w
}
pub const ADMIN: &str = "System.Void ServerRoles::TargetSetRemoteAdmin(System.Boolean)";
pub const GAMEPLAY:&str="System.Void RemoteAdmin.QueryProcessor::TargetSyncGameplayData(Mirror.NetworkConnection,System.Boolean)";

#[test]
fn registrations_match_weaver() {
    let mut ids = crate::incoming::handlers();
    ids.sort();
    ids.dedup_by_key(|p| p.0);
    assert_eq!(ids.len(), 31);
    assert_eq!(function_hash(REAL_ID), 295172299_i32 as u16);
    assert_eq!(function_hash(COMMAND_LIST), (-1693762298_i32) as u16);
    assert_eq!(&mute_message(0).as_slice()[2..], &[0]);
    assert_eq!(&mute_message(9).as_slice()[2..], &[9]);
    assert_eq!(function_hash(REQUEST), (-1619731460_i32) as u16);
    assert_eq!(function_hash(FINISH_EXCHANGE), 112993832_i32 as u16);
    assert_eq!(function_hash(INVALID_PASSWORD), 2027815992_i32 as u16);
    assert_eq!(function_hash(CHECK), 87233244_i32 as u16);
    assert_eq!(command(17, (-837572567_i32) as u16), Some(Command::Aspect));
}

pub enum Action {
    Preferences {
        preference: i32,
        global: i32,
        local: i32,
        refresh: bool,
    },
    Nick(Option<String>),
    Password(crate::join::Login),
    Report(crate::join::ReportRequest),
    Aspect(f32),
    Interact(u32, u8),
    SelectItem(u16),
    ConfirmAcquisition(Vec<u16>),
    // Read once pickups exist.
    #[allow(dead_code)]
    DropItem(u16, bool),
    #[allow(dead_code)]
    DropAmmo(u8, u16),
    Ignore,
}

pub fn decode(
    index: u8,
    hash: u16,
    r: &mut sl_mirror::NetworkReader<'_>,
) -> sl_mirror::Result<Action> {
    Ok(match command(index, hash) {
        Some(Command::Preferences) => {
            let preference = r.read_i32()?;
            let global = r.read_i32()?;
            let local = r.read_i32()?;
            Action::Preferences {
                preference,
                local,
                global,
                refresh: r.read_bool()?,
            }
        }
        Some(Command::Nick) => Action::Nick(r.read_string()?.map(str::to_owned)),
        Some(Command::Password) => Action::Password(crate::join::Login {
            salt: r.read_string()?.map(str::to_owned),
            signature: r.read_bytes_and_size()?.map(<[u8]>::to_vec),
            ecdh: r.read_string()?.map(str::to_owned),
        }),
        Some(Command::Interact) => Action::Interact(r.read_u32()?, r.read_u8()?),
        Some(Command::Aspect) => Action::Aspect(r.read_f32()?),
        Some(Command::SelectItem) => Action::SelectItem(r.read_u16()?),
        Some(Command::ConfirmAcquisition) => {
            // C# throws on a null array (-1) before any effect; here it reads as empty.
            let count = r.read_i32()?;
            let mut serials = Vec::with_capacity(count.clamp(0, 1024) as usize);
            for _ in 0..count.max(0) {
                serials.push(r.read_u16()?);
            }
            Action::ConfirmAcquisition(serials)
        }
        Some(Command::DropItem) => Action::DropItem(r.read_u16()?, r.read_bool()?),
        Some(Command::DropAmmo) => Action::DropAmmo(r.read_u8()?, r.read_u16()?),
        Some(Command::Report) => Action::Report(crate::join::ReportRequest {
            player: r.read_u32()?,
            reason: r.read_string()?.map(str::to_owned),
            signature: r.read_bytes_and_size()?.map(<[u8]>::to_vec),
            global: r.read_bool()?,
        }),
        None => Action::Ignore,
    })
}
