//! Mirror readers run before handler dispatch, including before AddPlayer.
use crate::HashMap;
use crate::{
    auth::Response,
    channel::Envelope,
    wire::{AUTH, ENVELOPE},
};
use sl_mirror::{message_id, Error, NetworkReader, Result};

macro_rules! messages{
    ($($key:ident => $name:expr,)+)=>{
        #[derive(Clone,Copy,Debug)]
        enum Kind{$($key,)+}
        const MESSAGES:&[(Kind,&str)]=&[$((Kind::$key,$name),)+];
    }
}
messages! {
    Auth => AUTH,
    Dialog => "Dialogs.DialogStateMessage",
    Canvas => "DisplayKit.Messages.CanvasConstructedMessage",
    Envelope => ENVELOPE,
    Disarm => "InventorySystem.Disarming.DisarmMessage",
    Autosync => crate::inventory::AUTOSYNC,
    Attachments => "InventorySystem.Items.Firearms.Attachments.AttachmentsChangeRequest",
    Setup => "InventorySystem.Items.Firearms.Attachments.AttachmentsSetupPreference",
    Radio => "InventorySystem.Items.Radio.ClientRadioCommandMessage",
    Throwable => "InventorySystem.Items.ThrowableProjectiles.ThrowableNetworkHandler+ThrowableItemRequestMessage",
    Flashlight => "InventorySystem.Items.ToggleableLights.FlashlightNetworkHandler+FlashlightMessage",
    Scp1344 => "InventorySystem.Items.Usables.Scp1344.Scp1344StatusMessage",
    Scp330 => "InventorySystem.Items.Usables.Scp330.SelectScp330Message",
    Status => "InventorySystem.Items.Usables.StatusMessage",
    Invalidate => "InventorySystem.Searching.SearchInvalidation",
    Search => "InventorySystem.Searching.SearchRequest",
    Fpc => "PlayerRoles.FirstPersonControl.NetworkMessages.FpcFromClientMessage",
    Noclip => "PlayerRoles.FirstPersonControl.NetworkMessages.FpcNoclipToggleMessage",
    Emotion => crate::movement::EMOTION,
    Revive => "PlayerRoles.PlayableScps.Scp049.Zombies.ZombieConfirmationBox+ScpReviveBlockMessage",
    Spawn => "PlayerRoles.RoleAssign.ScpSpawnPreferences+SpawnPreferences",
    Overwatch => "PlayerRoles.Spectating.OverwatchSettingsController+OverwatchSettingsInfoMessage",
    Spectate => "PlayerRoles.Spectating.SpectatorNetworking+SpectatedNetIdSyncMessage",
    Subroutine => "PlayerRoles.Subroutines.SubroutineMessage",
    Phone => "PlayerRoles.Voice.LandlinePhones.LandlineCallManager+SelfReportMessage",
    GroupMute => "PlayerRoles.Voice.VoiceChatReceivePrefs+GroupMuteFlagsMessage",
    Tesla => "TeslaHitMsg",
    SettingsResponse => "UserSettings.ServerSpecific.SSSClientResponse",
    SettingsStatus => "UserSettings.ServerSpecific.SSSUserStatusReport",
    Voice => crate::voice::MESSAGE,
    Privacy => "VoiceChat.VoiceChatPrivacySettings+VcPrivacyMessage",
}
pub fn handlers() -> Vec<(u16, bool)> {
    MESSAGES
        .iter()
        .map(|(kind, name)| (message_id(name), !matches!(kind, Kind::Canvas)))
        .collect()
}
pub enum Incoming<'a> {
    Attachments(u32),
    /// DisarmMessage: PlayerId and whether to disarm.
    Disarm(u32, bool),
    Autosync { serial: u16, kind: u8, payload: &'a [u8] },
    Emotion { hub: u32, preset: u8 },
    Movement(crate::movement::Input),
    Search(crate::inventory::SearchRequest),
    Throwable(crate::inventory::ThrowRequest),
    SearchAbort(u8),
    /// UsableItems StatusMessage: status and item serial.
    UsableStatus(u8, u16),
    /// SelectScp330Message: bag serial and the signed candy index.
    Scp330Select(u16, i8),
    /// Scp1344StatusMessage: item serial and the requested Scp1344Status.
    Scp1344Status(u16, u8),
    Subroutine(crate::subroutines::Received),
    RefuseRevive,
    Noclip,
    Auth(Response),
    Voice {
        speaker: u32,
        channel: u8,
        data: &'a [u8],
    },
    Radio(u8),
    /// FlashlightMessage: serial and NewState.
    Flashlight(u16, bool),
    /// LandlineCallManager.SelfReportMessage.
    Landline(Option<sl_mirror::NetworkBehaviourRef>),
    /// TeslaHitMsg: the gate behaviour (null when unknown) and TriggerReason.
    TeslaHit { gate: Option<sl_mirror::NetworkBehaviourRef>, reason: u8 },
    Envelope(Envelope),
    Setting(Setting),
    Response { code: u8, id: i32, payload: Vec<u8> },
}
pub enum Setting {
    Privacy(u8),
    GroupMute(u8),
    Spawn(bool, Vec<(i8, i8)>),
    Setup(u8, u32),
    Overwatch(bool, u32, bool, bool),
    Spectate(u32),
    SettingsStatus(i32, bool),
    Dialog(u8, [Option<u16>; 4]),
    Canvas(i32),
}
#[derive(Default)]
pub struct Settings {
    pub specific: HashMap<(u8, i32), SettingValue>,
    pub privacy: Option<u8>,
    pub(crate) group_mute: u8,
    /// OptOutOfScp and the weight of each SCP, in the order of the client.
    pub(crate) spawn: Option<(bool, Vec<(i8, i8)>)>,
    pub(crate) attachments: HashMap<u8, u32>,
    pub(crate) overwatch: Option<(bool, u32, bool, bool)>,
    spectate: u32,
    status: Option<(i32, bool)>,
    dialogs: [(u8, [u16; 4]); 2],
    canvas: Option<i32>,
}
#[derive(Debug, PartialEq)]
pub enum SettingValue {
    Keybind(bool),
    Dropdown(u8),
    TwoButtons(bool),
    Slider(f32, bool),
    Text(Vec<u16>),
    Button(std::time::Instant),
}
impl Settings {
    pub fn response(
        &mut self,
        code: u8,
        id: i32,
        payload: &[u8],
        definitions: &HashMap<(u8, i32), usize>,
    ) -> Result<()> {
        let Some(&limit) = definitions.get(&(code, id)) else {
            return Ok(());
        };
        let mut r = NetworkReader::new(payload);
        let value = match code {
            1 => SettingValue::Keybind(r.read_bool()?),
            2 => SettingValue::Dropdown(r.read_u8()?),
            3 => SettingValue::TwoButtons(r.read_bool()?),
            4 => SettingValue::Slider(r.read_f32()?, r.read_bool()?),
            5 => SettingValue::Text(
                r.read_string()?
                    .unwrap_or_default()
                    .encode_utf16()
                    .take(limit)
                    .collect(),
            ),
            6 => SettingValue::Button(std::time::Instant::now()),
            _ => return Ok(()), // Group header and text area have no response.
        };
        self.specific.insert((code, id), value);
        Ok(())
    }

    pub fn apply(&mut self, s: Setting) {
        match s {
            Setting::Privacy(flags) => self.privacy = Some(flags),
            Setting::GroupMute(flags) => self.group_mute = flags,
            Setting::Spawn(opt, prefs) => self.spawn = Some((opt, prefs)),
            Setting::Setup(weapon, code) => {
                self.attachments.insert(weapon, code);
            }
            Setting::Overwatch(a, b, c, d) => self.overwatch = Some((a, b, c, d)),
            Setting::Spectate(id) => self.spectate = id,
            Setting::SettingsStatus(v, open) => self.status = Some((v, open)),
            Setting::Canvas(id) => self.canvas = Some(id),
            Setting::Dialog(header, sizes) => {
                let dialog = &mut self.dialogs[(header & 1) as usize];
                dialog.0 = (header >> 1) & 7;
                for (dst, src) in dialog.1.iter_mut().zip(sizes) {
                    if let Some(size) = src {
                        *dst = size;
                    }
                }
            }
        }
    }
}
fn hub(r: &mut NetworkReader<'_>) -> Result<u32> {
    let mut id = 0;
    loop {
        let b = r.read_u8()?;
        id += u32::from(b);
        if b < 255 {
            return Ok(id);
        }
    }
}
fn payload<'a>(r: &mut NetworkReader<'a>) -> Result<&'a [u8]> {
    let mut n = r.read_u8()? as usize;
    if n == 255 {
        n += r.read_u16()? as usize;
    }
    r.read_bytes(n)
}
pub fn read<'a>(id: u16, r: &mut NetworkReader<'a>) -> Result<Incoming<'a>> {
    static IDS: std::sync::OnceLock<HashMap<u16, Kind>> = std::sync::OnceLock::new();
    let ids = IDS.get_or_init(|| {
        MESSAGES
            .iter()
            .map(|&(kind, name)| (message_id(name), kind))
            .collect()
    });
    let kind = ids.get(&id).ok_or(Error::Invalid("unregistered message"))?;
    use Incoming::Setting as Save;
    let msg = match kind {
        Kind::Auth => Incoming::Auth(Response::read(r).map_err(Error::Invalid)?),
        Kind::Envelope => Incoming::Envelope(Envelope::read(r)?),
        Kind::Dialog => {
            let header = r.read_u8()?;
            let mut dims = [None; 4];
            for (i, d) in dims.iter_mut().enumerate() {
                if header & (16 << i) != 0 {
                    *d = Some(r.read_u16()?);
                }
            }
            Save(Setting::Dialog(header, dims))
        }
        Kind::Canvas => Save(Setting::Canvas(r.read_i32()?)),
        Kind::Disarm => {
            let player = hub(r)?;
            Incoming::Disarm(player, r.read_bool()?)
        }
        Kind::Autosync => Incoming::Autosync {
            serial: r.read_u16()?,
            kind: r.read_u8()?,
            payload: payload(r)?,
        },
        Kind::Attachments => {
            // AttachmentsServerHandler always uses the current equipped firearm.
            let _weapon_serial = r.read_u16()?;
            Incoming::Attachments(r.read_u32()?)
        }
        Kind::Setup => Save(Setting::Setup(r.read_u8()?, r.read_u32()?)),
        Kind::Radio => Incoming::Radio(r.read_u8()?),
        Kind::Invalidate => Incoming::SearchAbort(r.read_u8()?),
        Kind::Throwable => Incoming::Throwable(crate::inventory::read_throwable(r)?),
        Kind::Flashlight => Incoming::Flashlight(r.read_u16()?, r.read_bool()?),
        Kind::Scp1344 => Incoming::Scp1344Status(r.read_u16()?, r.read_u8()?),
        Kind::Scp330 => Incoming::Scp330Select(r.read_u16()?, r.read_i8()?),
        Kind::Status => Incoming::UsableStatus(r.read_u8()?, r.read_u16()?),
        Kind::Search => Incoming::Search(crate::inventory::read_search(r)?),
        Kind::Fpc => Incoming::Movement(crate::movement::Input::read(r)?),
        Kind::Noclip => Incoming::Noclip,
        Kind::Revive => Incoming::RefuseRevive,
        Kind::Emotion => Incoming::Emotion { hub: r.read_u32()?, preset: r.read_u8()? },
        Kind::Spawn => {
            let opt = r.read_bool()?;
            let mut prefs: Vec<(i8, i8)> = Vec::new();
            for _ in 0..r.read_u8()? {
                let (role, weight) = (r.read_i8()?, r.read_i8()?.clamp(-5, 5));
                match prefs.iter_mut().find(|(known, _)| *known == role) {
                    Some(known) => known.1 = weight,
                    None => prefs.push((role, weight)),
                }
            }
            Save(Setting::Spawn(opt, prefs))
        }
        Kind::Overwatch => Save(Setting::Overwatch(
            r.read_bool()?,
            r.read_u32()?,
            r.read_bool()?,
            r.read_bool()?,
        )),
        Kind::Spectate => Save(Setting::Spectate(r.read_u32()?)),
        Kind::Subroutine => Incoming::Subroutine(crate::subroutines::Received::read(r)?),
        Kind::Phone => Incoming::Landline(r.read_network_behaviour()?),
        Kind::GroupMute => Save(Setting::GroupMute(r.read_u8()?)),
        Kind::Tesla => Incoming::TeslaHit {
            gate: r.read_network_behaviour()?,
            reason: r.read_u8()?,
        },
        Kind::SettingsResponse => {
            let code = r.read_u8()?;
            if code >= 8 {
                return Err(Error::Invalid("unknown server setting type"));
            }
            let id = r.read_i32()?;
            let len = usize::try_from(r.read_i32()?).map_err(|_| Error::LengthLimit)?;
            Incoming::Response {
                code,
                id,
                payload: r.read_bytes(len)?.to_vec(),
            }
        }
        Kind::SettingsStatus => Save(Setting::SettingsStatus(r.read_i32()?, r.read_bool()?)),
        Kind::Voice => {
            let speaker = hub(r)?;
            let channel = r.read_u8()?;
            let len = r.read_u16()? as usize;
            if len > 512 {
                return Err(Error::LengthLimit);
            }
            let data = r.read_bytes(len)?;
            Incoming::Voice {
                speaker,
                channel,
                data,
            }
        }
        Kind::Privacy => Save(Setting::Privacy(r.read_u8()?)),
    };
    Ok(msg)
}

#[test]
fn every_handler_checks_its_body() {
    let sizes = [
        0, 1, 4, 5, 2, 4, 6, 5, 1, 3, 3, 3, 3, 3, 1, 21, 1, 0, 5, 0, 2, 7, 4, 1, 4, 1, 5, 9, 5, 4,
        1,
    ];
    assert_eq!(sizes.len(), MESSAGES.len());
    for ((_, name), size) in MESSAGES.iter().zip(sizes) {
        let mut body = vec![0; size];
        if *name == AUTH {
            body = vec![1, 1, 0, 1, 0, 1, 0, 1, 0, 0, 0, 0, 0];
        }
        let decode = |bytes: &[u8]| read(message_id(name), &mut NetworkReader::new(bytes)).map(drop);
        assert!(decode(&body).is_ok(), "{name}");
        for end in 0..body.len() {
            assert!(decode(&body[..end]).is_err(), "{name} at {end}");
        }
        body.push(0);
        assert!(decode(&body).is_ok(), "{name} trailing");
    }
}
#[test]
fn conditional_fields_and_join_preferences() {
    fn decode(index: usize, bytes: &[u8]) -> Result<Incoming<'_>> {
        read(
            message_id(MESSAGES[index].1),
            &mut NetworkReader::new(bytes),
        )
    }
    assert!(decode(1, &[0xf0, 0, 0]).is_err());
    assert!(decode(5, &[0, 0, 0, 255, 1, 0]).is_err());
    assert!(decode(9, &[0, 0, 2]).is_err());
    assert!(decode(16, &[96, 1, 0, 0, 0, 0]).is_err());
    assert!(decode(29, &[255, 1, 0, 1, 2]).is_err());
    let mut settings = Settings::default();
    for (i, data) in [
        (20, &[1, 1, 2, 110][..]),
        (25, &[9]),
        (30, &[5]),
        (7, &[2, 8, 0, 0, 0]),
    ] {
        let Incoming::Setting(s) = decode(i, data).unwrap() else {
            panic!()
        };
        settings.apply(s);
    }
    assert_eq!(settings.spawn.unwrap(), (true, vec![(2, 5)]));
    assert_eq!(settings.group_mute, 9);
    assert_eq!(settings.privacy, Some(5));
    assert_eq!(settings.attachments[&2], 8);
}

#[test]
fn settings_require_matching_type_and_id_before_reading() {
    let mut s = Settings::default();
    let defs = HashMap::from_iter([((4, 2), 0), ((5, 2), 2)]);
    s.response(4, 1, &[], &defs).unwrap();
    s.response(3, 2, &[], &defs).unwrap();
    assert!(s.specific.is_empty());
    assert!(s.response(4, 2, &[0; 4], &defs).is_err());
    s.response(4, 2, &[0, 0, 128, 63, 1, 2], &defs).unwrap();
    assert_eq!(s.specific[&(4, 2)], SettingValue::Slider(1., true));
    s.response(5, 2, &[4, 0, 65, 66, 67], &defs).unwrap();
    assert_eq!(s.specific[&(5, 2)], SettingValue::Text(vec![65, 66]));
}
