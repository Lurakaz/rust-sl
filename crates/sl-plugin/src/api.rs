//! Everything a plugin can ask the server and tell it to do.
//!
//! Questions are answered at once. Changes are queued and happen, in order, as soon as the
//! game is done with what it is doing now: at the end of the same frame at the latest. A
//! handler that sets the health of a player and then reads it still gets the old value.
//!
//! The handles ([`Player`], [`Door`], [`Item`]...) are small numbers that can be copied and
//! stored freely. They belong to the current round: a new one brings new players, doors and
//! items. A handle whose object is gone answers with empty values and ignores changes. Use
//! [`Player::user_id`] to remember somebody over rounds.
use crate::abi::{id, request};
use crate::math::{Color, Look, Quat, Vec3};
use crate::settings::Setting;
use crate::types::*;
use serde::{Deserialize, Serialize};

macro_rules! is_change {
    (get) => {
        false
    };
    (act) => {
        true
    };
}
macro_rules! objects {
    ($(
        $(#[$meta:meta])*
        $name:ident, $host:ident, $ids:ident {
            $( $(#[$fmeta:meta])* $kind:ident $func:ident($($arg:ident: $ty:ty),* $(,)?) $(-> $ret:ty)?; )*
        }
    )*) => {
        $(
            $(#[$meta])*
            #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
            pub struct $name(#[doc(hidden)] pub u32);
            impl $name {
                $( $(#[$fmeta])* pub fn $func(self, $($arg: $ty),*) $(-> $ret)? {
                    request($ids::$func, &(self.0, $($arg,)*))
                } )*
            }
            #[doc(hidden)]
            #[allow(clippy::too_many_arguments)]
            pub trait $host { $( fn $func(&mut self, this: $name, $($arg: $ty),*) $(-> $ret)?; )* }
            #[allow(non_upper_case_globals)]
            mod $ids {
                use super::id;
                $( pub const $func: u32 = id(concat!(
                    stringify!($name), ".", stringify!($func), "(", $(stringify!($ty), ",",)* ")" $(, stringify!($ret))?
                )); )*
            }
        )*
        mod objects {
            use super::*;
            pub const CALLS: &[(u32, &str)] = &[$($(($ids::$func, concat!(stringify!($name), ".", stringify!($func)))),*),*];
            pub fn is_change(id: u32) -> Option<bool> {
                match id {
                    $($( $ids::$func => Some(is_change!($kind)), )*)*
                    _ => None,
                }
            }
            #[allow(unused_parens)]
            pub fn canonical(id: u32, answer: bool, data: &[u8]) -> postcard::Result<Vec<u8>> {
                match id {
                    $($( $ids::$func if answer => super::canonical_as::<($($ret)?)>(data), )*)*
                    $($( $ids::$func => super::canonical_as::<($name, $($ty,)*)>(data), )*)*
                    _ => Err(postcard::Error::WontImplement),
                }
            }
            pub fn dispatch<H: $($host +)*>(host: &mut H, id: u32, args: &[u8], out: &mut Vec<u8>) -> postcard::Result<bool> {
                match id {
                    $($( $ids::$func => {
                        // One function with the code of all calls would need a huge stack.
                        #[inline(never)]
                        fn run<H: $host>(host: &mut H, args: &[u8], out: &mut Vec<u8>) -> postcard::Result<()> {
                            let (this, $($arg,)*): ($name, $($ty,)*) = postcard::from_bytes(args)?;
                            #[allow(clippy::let_unit_value)]
                            let answer = <H as $host>::$func(host, this, $($arg),*);
                            super::answer(out, &answer)
                        }
                        run(host, args, out)?;
                    } )*)*
                    _ => return Ok(false),
                }
                Ok(true)
            }
        }
    };
}
macro_rules! modules {
    ($(
        $(#[$meta:meta])*
        $name:ident, $host:ident {
            $( $(#[$fmeta:meta])* $kind:ident $func:ident($($arg:ident: $ty:ty),* $(,)?) $(-> $ret:ty)?; )*
        }
    )*) => {
        $(
            $(#[$meta])*
            pub mod $name {
                #[allow(unused_imports)]
                use super::*;
                $( $(#[$fmeta])* #[allow(clippy::too_many_arguments)] pub fn $func($($arg: $ty),*) $(-> $ret)? {
                    request(ids::$func, &($($arg,)*))
                } )*
                #[allow(non_upper_case_globals)]
                pub(super) mod ids {
                    use super::id;
                    $( pub const $func: u32 = id(concat!(
                        stringify!($name), "::", stringify!($func), "(", $(stringify!($ty), ",",)* ")" $(, stringify!($ret))?
                    )); )*
                }
            }
            #[doc(hidden)]
            #[allow(clippy::too_many_arguments)]
            pub trait $host { $( fn $func(&mut self, $($arg: $ty),*) $(-> $ret)?; )* }
        )*
        mod modules {
            use super::*;
            pub const CALLS: &[(u32, &str)] = &[$($(($name::ids::$func, concat!(stringify!($name), "::", stringify!($func)))),*),*];
            pub fn is_change(id: u32) -> Option<bool> {
                match id {
                    $($( $name::ids::$func => Some(is_change!($kind)), )*)*
                    _ => None,
                }
            }
            #[allow(unused_parens)]
            pub fn canonical(id: u32, answer: bool, data: &[u8]) -> postcard::Result<Vec<u8>> {
                match id {
                    $($( $name::ids::$func if answer => super::canonical_as::<($($ret)?)>(data), )*)*
                    $($( $name::ids::$func => super::canonical_as::<($($ty,)*)>(data), )*)*
                    _ => Err(postcard::Error::WontImplement),
                }
            }
            pub fn dispatch<H: $($host +)*>(host: &mut H, id: u32, args: &[u8], out: &mut Vec<u8>) -> postcard::Result<bool> {
                match id {
                    $($( $name::ids::$func => {
                        #[inline(never)]
                        fn run<H: $host>(host: &mut H, args: &[u8], out: &mut Vec<u8>) -> postcard::Result<()> {
                            #[allow(clippy::let_unit_value)]
                            let ($($arg,)*): ($($ty,)*) = postcard::from_bytes(args)?;
                            #[allow(clippy::let_unit_value)]
                            let answer = <H as $host>::$func(host, $($arg),*);
                            super::answer(out, &answer)
                        }
                        run(host, args, out)?;
                    } )*)*
                    _ => return Ok(false),
                }
                Ok(true)
            }
        }
    };
}
pub(crate) fn canonical_as<'a, T: Serialize + Deserialize<'a>>(data: &'a [u8]) -> postcard::Result<Vec<u8>> {
    postcard::to_stdvec(&postcard::from_bytes::<T>(data)?)
}
/// Reads the arguments of a call, or its answer, and writes them again. For the tests of the
/// API in other languages. `None` if the bytes are no good.
#[doc(hidden)]
pub fn canonical(id: u32, answer: bool, data: &[u8]) -> Option<Vec<u8>> {
    objects::canonical(id, answer, data).or_else(|_| modules::canonical(id, answer, data)).ok()
}
fn answer<T: Serialize>(out: &mut Vec<u8>, value: &T) -> postcard::Result<()> {
    *out = postcard::to_extend(value, std::mem::take(out))?;
    Ok(())
}

objects! {
    /// Somebody on the server: a player, a dummy or the server itself.
    Player, PlayerHost, player_ids {
        /// False once the player has left.
        get is_online() -> bool;
        get is_dummy() -> bool;
        /// Whether the player's account was checked, so [`Player::user_id`] can be trusted.
        get is_verified() -> bool;
        /// The name of the account.
        get nickname() -> String;
        /// The name others see, if it is not the nickname.
        get display_name() -> Option<String>;
        act set_display_name(name: Option<&str>);
        /// Like `76561198000000000@steam`. Empty until the player is verified.
        get user_id() -> String;
        /// The short number the Remote Admin panel shows.
        get player_id() -> i32;
        get ip_address() -> String;
        /// The round trip time in milliseconds.
        get ping() -> u32;
        /// Players who ask for this must not have anything about them stored.
        get do_not_track() -> bool;
        get is_northwood_staff() -> bool;

        get role() -> RoleTypeId;
        /// Counts up with every role change of anybody.
        get life_id() -> i32;
        /// The NTF unit, like `ALPHA-05`.
        get unit_name() -> Option<String>;
        /// Why the player got the role.
        get role_reason() -> RoleChangeReason;
        act set_role(role: RoleTypeId, reason: RoleChangeReason, flags: SpawnFlags);

        get health() -> f32;
        act set_health(value: f32);
        get max_health() -> f32;
        act set_max_health(value: f32);
        /// Adds health up to the maximum.
        act heal(amount: f32);
        /// Heals `per_second` for a while.
        act regenerate(per_second: f32, seconds: f32);
        get artificial_health() -> f32;
        get max_artificial_health() -> f32;
        /// Adds a layer of artificial health. It loses `decay` per second, takes `efficacy`
        /// (0 to 1) of the damage and starts to decay after `sustain` seconds. A `persistent`
        /// layer stays when it is empty.
        act add_artificial_health(amount: f32, limit: f32, decay: f32, efficacy: f32, sustain: f32, persistent: bool);
        act clear_artificial_health();
        get hume_shield() -> f32;
        act set_hume_shield(value: f32);
        get max_hume_shield() -> f32;
        /// From 0 to 1.
        get stamina() -> f32;
        act set_stamina(value: f32);

        /// Hurts the player. The text shows on the death screen.
        act damage(amount: f32, reason: &str);
        /// Hurts the player in the name of another one, who gets the kill.
        act damage_by(attacker: Player, amount: f32);
        act kill(reason: &str);
        /// Kills without leaving a body or any items.
        act vaporize();

        get position() -> Vec3;
        act teleport(position: Vec3);
        get look() -> Look;
        act set_look(look: Look);
        get velocity() -> Vec3;
        /// The eyes, from where the player looks and shoots.
        get eye_position() -> Vec3;
        get movement() -> MovementState;
        act jump(strength: f32);
        get gravity() -> Vec3;
        /// -19.6 down is normal.
        act set_gravity(gravity: Vec3);
        get scale() -> Vec3;
        act set_scale(scale: Vec3);
        get room() -> Option<Room>;
        get elevator() -> Option<Elevator>;

        get items() -> Vec<Item>;
        get held_item() -> Option<Item>;
        /// Takes an item in the hands, or puts it away.
        act hold(item: Option<Item>);
        act give(serial: u16, kind: ItemType);
        get ammo(kind: ItemType) -> u16;
        act set_ammo(kind: ItemType, amount: u16);
        act add_ammo(kind: ItemType, amount: u16);
        act drop_ammo(kind: ItemType, amount: u16);
        act give_candy(candy: Candy);
        /// Drops every item and all ammo.
        act drop_everything();
        act clear_items();
        act clear_ammo();

        /// The intensity of a status effect, 0 if it is off.
        get effect(effect: Effect) -> u8;
        /// The seconds left, 0 if the effect has no end.
        get effect_time_left(effect: Effect) -> f32;
        get effects() -> Vec<(Effect, u8)>;
        /// Sets a status effect. 0 seconds last until it is disabled.
        act enable_effect(effect: Effect, intensity: u8, seconds: f32);
        act disable_effect(effect: Effect);
        act clear_effects();

        /// Shows a text at the top of the screen.
        act broadcast(text: &str, seconds: u16, clear_previous: bool);
        act clear_broadcasts();
        /// Shows a text in the lower half of the screen. A new hint replaces the last one.
        act hint(text: &str, seconds: f32);
        /// Prints a line in the console of the player (the key under Esc).
        act console_message(text: &str, color: &str);
        /// Prints a line in the player's Remote Admin panel.
        act admin_message(text: &str, success: bool);
        /// Shows a hit marker. 1 is the usual size.
        act hitmarker(size: f32);

        act kick(reason: &str);
        /// Bans the account and the address, and kicks the player.
        act ban(seconds: u64, reason: &str);
        /// Closes the connection with a text.
        act disconnect(reason: &str);
        /// Sends the player to another port of the same address.
        act redirect(port: u16);
        act reconnect(after_seconds: f32);
        get is_muted() -> bool;
        get is_intercom_muted() -> bool;
        /// Mutes the voice of the player. A `lasting` mute is saved in the mute file.
        act set_muted(muted: bool, lasting: bool);
        act set_intercom_muted(muted: bool, lasting: bool);
        get is_speaking() -> bool;
        /// Lets everybody hear the player.
        act set_global_voice(enabled: bool);

        /// Whether the hands are tied.
        get is_cuffed() -> bool;
        get cuffed_by() -> Option<Player>;
        act cuff(by: Option<Player>);
        act uncuff();

        get god_mode() -> bool;
        act set_god_mode(enabled: bool);
        /// Bypass mode opens every door.
        get bypass_mode() -> bool;
        act set_bypass_mode(enabled: bool);
        /// Whether the player may use noclip.
        get can_noclip() -> bool;
        act allow_noclip(allowed: bool);
        get is_noclipping() -> bool;
        get overwatch() -> bool;
        act set_overwatch(enabled: bool);
        get can_be_spectated() -> bool;
        act allow_spectators(allowed: bool);
        /// Who a dead player is watching.
        get spectating() -> Option<Player>;

        /// The group of the player in the Remote Admin config.
        get group() -> Option<String>;
        /// Gives the player a group of the Remote Admin config until they leave.
        act set_group(name: Option<&str>);
        /// The text and the colour of the badge others see.
        get badge() -> Option<(String, String)>;
        act set_badge(text: &str, color: &str);
        /// Whether the player's group has a permission of the Remote Admin panel.
        get has_admin_permission(permission: Permission) -> bool;
        /// Whether `permissions.toml` gives the player's group a plugin permission.
        get has_permission(permission: &str) -> bool;
        /// The line under the name.
        get custom_info() -> Option<String>;
        act set_custom_info(text: Option<&str>);
        get info_area() -> InfoArea;
        act set_info_area(area: InfoArea);
        act set_emotion(emotion: Emotion);
        act grant_achievement(achievement: Achievement);
        /// Sends the settings of [`settings::define`] again, for a player who needs others.
        act send_settings(entries: Vec<Setting>);
        /// Sends the bytes of a Mirror message, for what this API does not cover.
        act send_raw(message: u16, payload: &[u8]);

        /// The look of a dummy, which plugins control.
        act dummy_look(look: Look);
        /// Makes a dummy walk `forward` and `right` metres per second, until told to stop.
        act dummy_walk(forward: f32, right: f32);
        /// Does one of [`Player::dummy_actions`].
        act dummy_action(name: &str);
        get dummy_actions() -> Vec<String>;
    }

    /// An item in the inventory of a player. The number is its serial, which it keeps when it
    /// is dropped.
    Item, ItemHost, item_ids {
        get exists() -> bool;
        get kind() -> ItemType;
        get owner() -> Option<Player>;
        get is_held() -> bool;
        /// Takes the item away.
        act remove();
        /// Drops the item where its owner stands.
        act drop();
        /// The rounds in the magazine, without the ones in the chamber.
        get magazine() -> u16;
        act set_magazine(rounds: u16);
        get magazine_size() -> u16;
        get chambered() -> u16;
        /// The attachments of a firearm as the number the game uses.
        get attachments() -> u32;
        act set_attachments(code: u32);
        /// The battery of a radio, from 0 to 100.
        get battery() -> u8;
        act set_battery(percent: u8);
        /// The energy of a Micro H.I.D., from 0 to 1.
        get energy() -> f32;
        act set_energy(value: f32);
        get candies() -> Vec<Candy>;
        act set_candies(candies: Vec<Candy>);
        get keycard_permissions() -> DoorPermissions;
        /// How much of the armour the bullets of a firearm ignore, from 0 to 1. Attachments do
        /// not count.
        get penetration() -> f32;
    }

    /// An item on the floor, in the air or in a locker.
    Pickup, PickupHost, pickup_ids {
        get exists() -> bool;
        get kind() -> ItemType;
        /// The item it becomes when somebody takes it.
        get item() -> Item;
        get position() -> Vec3;
        act set_position(position: Vec3);
        get rotation() -> Quat;
        act set_rotation(rotation: Quat);
        act set_velocity(velocity: Vec3, spin: Vec3);
        get previous_owner() -> Option<Player>;
        /// Nobody can take a locked pickup.
        get is_locked() -> bool;
        act set_locked(locked: bool);
        /// Whether somebody is picking it up.
        get is_in_use() -> bool;
        /// Whether it is a grenade or another projectile about to go off.
        get is_live() -> bool;
        /// Breaks SCP-244 or SCP-2176, as if it had fallen hard.
        act shatter();
        /// The amount in an ammo box.
        get ammo() -> u16;
        act set_ammo(amount: u16);
        act destroy();
    }

    /// A door, gate or checkpoint.
    Door, DoorHost, door_ids {
        get exists() -> bool;
        /// The name for commands, like `GATE_B`. Most doors have none.
        get name() -> Option<String>;
        get kind() -> DoorKind;
        get position() -> Vec3;
        get rooms() -> Vec<Room>;
        get zone() -> FacilityZone;
        get is_open() -> bool;
        /// From 0, closed, to 1, open.
        get openness() -> f32;
        act set_open(open: bool);
        get locks() -> DoorLock;
        /// Whether the game takes a press of its buttons right now: it has to be whole, and
        /// done with its last movement. Locks and permissions do not count. Like in the game,
        /// this stays true until the next frame when something moves the door. If two things can
        /// happen in one frame, compare [`Door::openness`] with [`Door::is_open`] too.
        get can_interact() -> bool;
        /// Adds a reason to be locked.
        act lock(reason: DoorLock);
        /// Lifts a reason to be locked. The door unlocks when none is left.
        act unlock(reason: DoorLock);
        get permissions() -> DoorPermissions;
        /// Whether a card needs every permission, not just one.
        get needs_all_permissions() -> bool;
        act set_permissions(permissions: DoorPermissions, need_all: bool);
        /// What a breakable door has left, 0 for others.
        get health() -> f32;
        act set_health(value: f32);
        get is_destroyed() -> bool;
        act destroy();
        act repair();
        /// Opens a gate the way SCP-096 does.
        act pry();
        /// Plays the sound and the lights of a refused card.
        act play_denied();
    }

    /// A lift.
    Elevator, ElevatorHost, elevator_ids {
        get exists() -> bool;
        get group() -> ElevatorGroup;
        get position() -> Vec3;
        get level() -> u32;
        get levels() -> u32;
        get sequence() -> ElevatorSequence;
        get is_ready() -> bool;
        /// Sends the lift to a level, after the ride it is on.
        act send(level: u32);
        get locks() -> DoorLock;
        act lock(reason: DoorLock);
        act unlock(reason: DoorLock);
    }

    Room, RoomHost, room_ids {
        get exists() -> bool;
        get name() -> RoomName;
        get shape() -> RoomShape;
        get zone() -> FacilityZone;
        get position() -> Vec3;
        get rotation() -> Quat;
        get doors() -> Vec<Door>;
        get is_dark() -> bool;
        /// Turns the lights off for a while. 0 turns them back on.
        act black_out(seconds: f32);
        /// Colours the lights, or gives them back their own colour.
        act set_light_color(color: Option<Color>);
    }

    /// A generator of the heavy containment zone.
    Generator, GeneratorHost, generator_ids {
        get exists() -> bool;
        get position() -> Vec3;
        get room() -> Option<Room>;
        get is_unlocked() -> bool;
        act set_unlocked(unlocked: bool);
        get is_open() -> bool;
        act set_open(open: bool);
        get is_activating() -> bool;
        act set_activating(activating: bool);
        get is_engaged() -> bool;
        /// Finishes the activation.
        act engage();
        /// The seconds until it engages, while it is activating.
        get time_left() -> f32;
        act set_time_left(seconds: f32);
    }

    /// A Tesla gate.
    Tesla, TeslaHost, tesla_ids {
        get exists() -> bool;
        get position() -> Vec3;
        get room() -> Option<Room>;
        /// Whether it is charging or shocking.
        get is_shocking() -> bool;
        act trigger();
        /// Turns the gate off for a while.
        act disable(seconds: f32);
    }

    /// A locker, cabinet or pedestal. Its doors are counted from 0.
    Locker, LockerHost, locker_ids {
        get exists() -> bool;
        get position() -> Vec3;
        get room() -> Option<Room>;
        get kind() -> LockerKind;
        get chambers() -> u32;
        get is_open(chamber: u32) -> bool;
        act set_open(chamber: u32, open: bool);
        /// Whether this chamber has a door, and it is done with its last movement.
        get can_interact(chamber: u32) -> bool;
        /// Plays the sound and the lights of a refused card.
        act play_denied(chamber: u32);
        get permissions(chamber: u32) -> DoorPermissions;
        /// The pickups inside a chamber.
        get contents(chamber: u32) -> Vec<Pickup>;
    }

    /// A body.
    Ragdoll, RagdollHost, ragdoll_ids {
        get exists() -> bool;
        get nickname() -> String;
        get role() -> RoleTypeId;
        get position() -> Vec3;
        /// The player who died, if they are still here.
        get owner() -> Option<Player>;
        /// What killed them.
        get cause() -> DamageKind;
        /// The seconds since the death.
        get age() -> f32;
        act destroy();
    }

    /// A pane of glass.
    Window, WindowHost, window_ids {
        get exists() -> bool;
        get position() -> Vec3;
        get health() -> f32;
        get is_broken() -> bool;
        act damage(amount: f32);
    }

    /// A camera of SCP-079.
    Camera, CameraHost, camera_ids {
        get exists() -> bool;
        get label() -> String;
        get position() -> Vec3;
        get room() -> Option<Room>;
        /// The computers that look through it.
        get users() -> Vec<Player>;
    }

    /// An object only plugins and admins place. See [`toys`].
    Toy, ToyHost, toy_ids {
        get exists() -> bool;
        get position() -> Vec3;
        act set_position(position: Vec3);
        get rotation() -> Quat;
        act set_rotation(rotation: Quat);
        get scale() -> Vec3;
        act set_scale(scale: Vec3);
        /// How smoothly clients follow changes: 0 jumps, 60 is smooth and 255 slow.
        act set_smoothing(value: u8);
        get kind() -> Option<ToyKind>;
        /// Changes what the toy looks like. The kind must stay the same.
        act set_kind(kind: ToyKind);
        act destroy();
    }

    /// A hazard on the floor, like the tantrum of SCP-173.
    Hazard, HazardHost, hazard_ids {
        get exists() -> bool;
        get kind() -> HazardKind;
        get position() -> Vec3;
        get owner() -> Option<Player>;
        act destroy();
    }
}

/// What a hazard is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum HazardKind {
    #[default]
    Tantrum,
    /// The cloud of SCP-939.
    AmnesticCloud,
    Sinkhole,
}

/// The kinds of toys and what can be chosen about them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ToyKind {
    Primitive { shape: PrimitiveShape, color: Color, flags: PrimitiveFlags },
    Light(Light),
    /// A text in the world. `{0}` and so on are left as they are.
    Text { text: String, size: [f32; 2] },
    /// An invisible object players can use with E, for `seconds` if it is not 0. See
    /// [`PlayerInteractedToy`](crate::events::PlayerInteractedToy).
    Interactable { shape: ColliderShape, seconds: f32, locked: bool },
    /// Plays the audio of [`server::send_audio`] with the same controller.
    Speaker { controller: u8, spatial: bool, volume: f32, min_distance: f32, max_distance: f32 },
    Capybara { collisions: bool },
    /// A shooting target. Everybody sees the results of a `shared` one.
    Target { model: TargetModel, shared: bool },
    /// A camera for SCP-079.
    Camera { model: CameraModel, label: String },
}
/// The light of a light toy.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Light {
    pub kind: LightKind,
    pub color: Color,
    pub intensity: f32,
    pub range: f32,
    pub shadows: LightShadows,
    pub shadow_strength: f32,
    /// The angles of the cone of a spot light, in degrees.
    pub spot_angle: f32,
    pub inner_spot_angle: f32,
}
impl Default for Light {
    fn default() -> Self {
        Self {
            kind: LightKind::Point,
            color: Color::WHITE,
            intensity: 1.,
            range: 10.,
            shadows: LightShadows::Hard,
            shadow_strength: 0.,
            spot_angle: 30.,
            inner_spot_angle: 0.,
        }
    }
}

/// What [`map::raycast`] ran into.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RayHit {
    pub position: Vec3,
    pub normal: Vec3,
    pub distance: f32,
}

/// What [`map::target`] found.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum Target {
    /// A wall, or something else that has no handle.
    #[default]
    Scenery,
    Player(Player),
    Pickup(Pickup),
    Window(Window),
    /// The door itself or its frame.
    Door(Door),
    /// A button or card reader of a door.
    DoorButton(Door),
    /// A panel in front of a lift or inside it.
    ElevatorPanel(Elevator),
    /// What opens a chamber of a locker: its door or, on pedestals, also the `keypad`.
    Locker { locker: Locker, chamber: u32, keypad: bool },
    /// The button on the surface.
    WarheadStart,
    /// The button in the warhead room.
    WarheadStop,
}

/// A ban of the ban lists.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Ban {
    pub kind: BanKind,
    /// The user id or the address.
    pub id: String,
    pub nickname: String,
    pub issuer: String,
    pub reason: String,
    /// The Unix times of the start and the end.
    pub issued: i64,
    pub expires: i64,
}

/// The numbers of [`round::stats`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoundStats {
    pub kills: i32,
    pub kills_by_scps: i32,
    pub escaped_class_d: i32,
    pub escaped_scientists: i32,
    pub turned_into_zombies: i32,
    pub surviving_scps: i32,
}

/// An explosion of [`map::explode`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExplosionKind {
    #[default]
    Grenade,
    Scp018,
    PinkCandy,
    Cola,
    Disruptor,
    Jailbird,
    Custom,
}
impl ExplosionKind {
    const ALL: [Self; 7] =
        [Self::Grenade, Self::Scp018, Self::PinkCandy, Self::Cola, Self::Disruptor, Self::Jailbird, Self::Custom];
    /// The game's number of the kind, which is also its place in the list.
    pub fn from_index(index: usize) -> Option<Self> {
        Self::ALL.get(index).copied()
    }
}

modules! {
    /// The server itself.
    server, ServerHost {
        get name() -> String;
        get port() -> u16;
        /// The address found at the start, or an empty text.
        get ip_address() -> String;
        get max_players() -> u32;
        /// Everybody on the server but the server itself, dummies included.
        get players() -> Vec<Player>;
        /// The frames per second right now.
        get tps() -> f32;
        /// Seconds since the server started.
        get uptime() -> f64;
        get friendly_fire() -> bool;
        act set_friendly_fire(enabled: bool);
        /// Runs a command as the server console, like `forcerole 2 0`. The answer goes to the
        /// console, and to [`CommandExecuted`](crate::events::CommandExecuted).
        act run_command(line: &str);
        /// Restarts the process once the round is over (or now).
        act restart(now: bool);
        act shutdown();
        /// Shows a text to everybody.
        act broadcast(text: &str, seconds: u16, clear_previous: bool);
        act clear_broadcasts();
        /// Writes in the chat of the admins.
        act admin_chat(text: &str);
        get bans() -> Vec<Ban>;
        act ban_user(user_id: &str, seconds: u64, reason: &str);
        act ban_address(address: &str, seconds: u64, reason: &str);
        act unban(kind: BanKind, id: &str);
        /// Whether an account has a reserved slot.
        get has_reserved_slot(user_id: &str) -> bool;
        get is_whitelisted(user_id: &str) -> bool;
        /// Plays a 10 ms Opus frame (48 kHz, mono) on the speaker toys with this controller.
        /// Without a list of players everybody hears it.
        act send_audio(controller: u8, frame: &[u8], players: Option<Vec<Player>>);
        /// Sends [`PluginMessage`](crate::events::PluginMessage) to every plugin.
        act publish(topic: &str, data: &[u8]);
        #[doc(hidden)]
        get next_serial() -> u16;
        #[doc(hidden)]
        get next_net_id() -> u32;
        #[doc(hidden)]
        act log(level: u8, text: &str);
        #[doc(hidden)]
        act spawn_dummy(id: u32, name: &str);
        #[doc(hidden)]
        get select(text: &str) -> Vec<Player>;
    }

    /// The round.
    round, RoundHost {
        get is_started() -> bool;
        get is_ended() -> bool;
        /// Seconds since the start.
        get duration() -> f64;
        act start();
        /// Restarts the round, for everybody to see.
        act restart();
        /// Ends the round with the usual summary, whoever is left.
        act end();
        /// A locked round does not end.
        get is_locked() -> bool;
        act set_locked(locked: bool);
        /// A locked lobby does not start the round.
        get is_lobby_locked() -> bool;
        act set_lobby_locked(locked: bool);
        /// The seconds until the round starts, once there are enough players.
        get lobby_time() -> Option<i16>;
        /// How many rounds this process has started.
        get count() -> i32;
        /// Extra enemies the SCPs have to get rid of, shown in their counter.
        get extra_targets() -> i32;
        act set_extra_targets(targets: i32);
        get stats() -> RoundStats;
    }

    /// The facility and what lies in it.
    map, MapHost {
        get seed() -> i32;
        get rooms() -> Vec<Room>;
        get doors() -> Vec<Door>;
        /// The door with a name like `GATE_B`.
        get door(name: &str) -> Option<Door>;
        get elevators() -> Vec<Elevator>;
        get generators() -> Vec<Generator>;
        get teslas() -> Vec<Tesla>;
        get lockers() -> Vec<Locker>;
        get windows() -> Vec<Window>;
        get cameras() -> Vec<Camera>;
        get pickups() -> Vec<Pickup>;
        get ragdolls() -> Vec<Ragdoll>;
        get toys() -> Vec<Toy>;
        get hazards() -> Vec<Hazard>;
        get room_at(position: Vec3) -> Option<Room>;
        /// The first wall, door or glass on the way.
        get raycast(from: Vec3, direction: Vec3, distance: f32) -> Option<RayHit>;
        /// The first thing a bullet or a hand would touch on the way, and where. The ray goes
        /// through `ignore`, which is usually the player whose eyes it starts from.
        get target(from: Vec3, direction: Vec3, distance: f32, ignore: Option<Player>) -> Option<(Target, RayHit)>;
        /// A spot where a role spawns.
        get spawn_point(role: RoleTypeId) -> Option<(Vec3, f32)>;
        /// Turns off the lights of a zone, or of the whole facility.
        act black_out(zone: Option<FacilityZone>, seconds: f32);
        /// Colours all lights, or gives them back their own colour.
        act set_light_color(color: Option<Color>);
        /// Makes something blow up, in the name of a player or of nobody.
        act explode(position: Vec3, kind: ExplosionKind, owner: Option<Player>);
        /// Leaves a tantrum of SCP-173.
        act spawn_tantrum(position: Vec3);
        #[doc(hidden)]
        act spawn_pickup(id: u32, serial: u16, kind: ItemType, position: Vec3, rotation: Quat);
        #[doc(hidden)]
        act spawn_projectile(id: u32, serial: u16, kind: ItemType, position: Vec3, velocity: Vec3, owner: Option<Player>, fuse: Option<f32>);
        #[doc(hidden)]
        act spawn_ragdoll(id: u32, role: RoleTypeId, nickname: &str, position: Vec3, rotation: Quat, reason: &str);
        #[doc(hidden)]
        act spawn_toy(id: u32, kind: ToyKind, position: Vec3, rotation: Quat, scale: Vec3);
    }

    /// The alpha warhead.
    warhead, WarheadHost {
        /// Whether the countdown is running.
        get is_started() -> bool;
        get is_detonated() -> bool;
        /// The seconds until the detonation, while the countdown is running.
        get time_left() -> Option<f32>;
        act set_time_left(seconds: f32);
        act start();
        act stop();
        act detonate();
        /// A locked warhead cannot be stopped.
        get is_locked() -> bool;
        act set_locked(locked: bool);
        /// The lever in the warhead room.
        get lever() -> bool;
        act set_lever(enabled: bool);
        /// Whether the button on the surface was unlocked with a card.
        get is_unlocked() -> bool;
        act set_unlocked(unlocked: bool);
        /// The seconds until the countdown can start again, after it was stopped.
        get cooldown() -> f32;
        act shake();
    }

    /// The decontamination of the light containment zone.
    decontamination, DecontaminationHost {
        get state() -> DecontaminationState;
        /// Seconds of the timer.
        get elapsed() -> f64;
        act set_enabled(enabled: bool);
        /// Skips the countdown.
        act begin();
    }

    /// C.A.S.S.I.E., the voice of the facility.
    cassie, CassieHost {
        get is_speaking() -> bool;
        /// Whether the voice knows a word.
        get knows(word: &str) -> bool;
        /// The seconds a message takes.
        get duration(text: &str) -> f32;
        /// Says words the voice knows. `subtitles` replaces the text on the screens; an empty
        /// one shows none. `chime` starts with the usual sound.
        act say(text: &str, subtitles: Option<&str>, chime: bool);
        act clear();
    }

    /// The waves that bring players back.
    respawn, RespawnHost {
        /// The seconds until a wave may spawn.
        get time_left(wave: WaveKind) -> f32;
        act set_time_left(wave: WaveKind, seconds: f32);
        get tokens(wave: WaveKind) -> i32;
        act set_tokens(wave: WaveKind, tokens: i32);
        get influence(faction: Faction) -> f32;
        act set_influence(faction: Faction, influence: f32);
        /// Spawns a wave now, without the vehicle.
        act spawn(wave: WaveKind);
        /// Sends the helicopter or the car, and then the wave.
        act arrive(wave: WaveKind);
    }

    /// SCP-914.
    scp914, Scp914Host {
        get knob() -> KnobSetting;
        act set_knob(setting: KnobSetting);
        get is_running() -> bool;
        act activate();
        get position() -> Option<Vec3>;
    }

    /// SCP-079. For players with another role everything is 0 and changes do nothing.
    scp079, Scp079Host {
        get experience(player: Player) -> u32;
        act set_experience(player: Player, experience: u32);
        /// From 1 to 5.
        get level(player: Player) -> u32;
        act set_level(player: Player, level: u32);
        /// The power for its abilities.
        get energy(player: Player) -> f32;
        act set_energy(player: Player, energy: f32);
        get max_energy(player: Player) -> f32;
        get camera(player: Player) -> Option<Camera>;
        act set_camera(player: Player, camera: Camera);
        /// Cuts the signal for a while. 0 gives it back.
        act cut_signal(player: Player, seconds: f32);
        get has_signal(player: Player) -> bool;
    }

    /// The intercom of the entrance zone.
    intercom, IntercomHost {
        get state() -> IntercomState;
        get speaker() -> Option<Player>;
        /// The seconds left of the speech or the cooldown.
        get time_left() -> f32;
        /// Replaces the text of the display.
        act set_text(text: Option<&str>);
        /// Ends the speech or the cooldown.
        act reset();
    }

    /// The menu of server-specific settings in the options of the game.
    settings, SettingsHost {
        /// Replaces the settings of this server, for everybody. The answers arrive as
        /// [`PlayerChangedSetting`](crate::events::PlayerChangedSetting).
        act define(entries: Vec<Setting>);
    }
}

/// The server side of every call.
#[doc(hidden)]
pub trait Host:
    PlayerHost + ItemHost + PickupHost + DoorHost + ElevatorHost + RoomHost + GeneratorHost + TeslaHost
    + LockerHost + RagdollHost + WindowHost + CameraHost + ToyHost + HazardHost + ServerHost + RoundHost
    + MapHost + WarheadHost + DecontaminationHost + CassieHost + RespawnHost + Scp914Host + Scp079Host
    + IntercomHost + SettingsHost
{
}
/// The call the loader answers itself, since it knows whose line it is.
#[doc(hidden)]
pub const LOG: u32 = server::ids::log;
/// The call the loader adds the settings of the other plugins to.
#[doc(hidden)]
pub const DEFINE_SETTINGS: u32 = settings::ids::define;
/// Whether a call changes the game, and so has to wait. `None` for unknown calls.
#[doc(hidden)]
pub fn is_change(id: u32) -> Option<bool> {
    objects::is_change(id).or_else(|| modules::is_change(id))
}
/// The number and the name of every call.
#[doc(hidden)]
pub fn calls() -> impl Iterator<Item = (u32, &'static str)> {
    objects::CALLS.iter().chain(modules::CALLS).copied()
}
/// Runs a call and appends its answer. False if it is unknown or its arguments are no good.
#[doc(hidden)]
pub fn dispatch<H: Host>(host: &mut H, id: u32, args: &[u8], out: &mut Vec<u8>) -> bool {
    let known = objects::dispatch(host, id, args, out);
    let known = match known {
        Ok(false) => modules::dispatch(host, id, args, out),
        known => known,
    };
    known.unwrap_or(false)
}

impl Player {
    /// Everybody on the server, dummies too.
    pub fn all() -> Vec<Player> {
        server::players()
    }
    /// The players an argument of a command selects, like the game does it: ids (`2.5.7`),
    /// names, user ids or `*` for everybody.
    pub fn select(text: &str) -> Vec<Player> {
        server::select(text)
    }
    pub fn by_user_id(user_id: &str) -> Option<Player> {
        Self::all().into_iter().find(|p| p.user_id() == user_id)
    }
    /// The display name, or the nickname.
    pub fn name(self) -> String {
        self.display_name().unwrap_or_else(|| self.nickname())
    }
    pub fn team(self) -> Team {
        self.role().team()
    }
    pub fn is_alive(self) -> bool {
        self.role().is_alive()
    }
    pub fn is_scp(self) -> bool {
        self.role().is_scp()
    }
    pub fn is_human(self) -> bool {
        self.role().is_human()
    }
    pub fn zone(self) -> FacilityZone {
        self.room().map_or(FacilityZone::None, Room::zone)
    }
    /// The players watching this one.
    pub fn spectators(self) -> Vec<Player> {
        Self::all().into_iter().filter(|p| p.spectating() == Some(self)).collect()
    }
    /// Gives the role with its items, at its spawn point.
    pub fn spawn_as(self, role: RoleTypeId) {
        self.set_role(role, RoleChangeReason::RemoteAdmin, SpawnFlags::ALL);
    }
    /// Gives an item. Nothing happens if the inventory is full.
    pub fn give_item(self, kind: ItemType) -> Item {
        let serial = server::next_serial();
        self.give(serial, kind);
        Item(serial.into())
    }
    pub fn has_item(self, kind: ItemType) -> bool {
        self.items().into_iter().any(|i| i.kind() == kind)
    }
    pub fn distance_to(self, position: Vec3) -> f32 {
        self.position().distance(position)
    }
    /// Turns the player towards a point.
    pub fn look_at(self, point: Vec3) {
        self.set_look(Look::at(self.eye_position(), point));
    }
    /// Adds a player controlled by the server.
    pub fn spawn_dummy(name: &str) -> Player {
        let id = server::next_net_id();
        server::spawn_dummy(id, name);
        Player(id)
    }
}
impl std::fmt::Display for Player {
    /// The nickname with the user id, for logs.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({})", self.nickname(), self.user_id())
    }
}

impl Pickup {
    /// Puts an item in the world.
    pub fn spawn(kind: ItemType, position: Vec3) -> Pickup {
        Self::spawn_rotated(kind, position, Quat::IDENTITY)
    }
    pub fn spawn_rotated(kind: ItemType, position: Vec3, rotation: Quat) -> Pickup {
        let id = server::next_net_id();
        map::spawn_pickup(id, server::next_serial(), kind, position, rotation);
        Pickup(id)
    }
    /// Throws a live grenade, SCP-018 or SCP-2176. `fuse` is in seconds; without it the usual
    /// time is used.
    pub fn throw(kind: ItemType, position: Vec3, velocity: Vec3, owner: Option<Player>, fuse: Option<f32>) -> Pickup {
        let id = server::next_net_id();
        map::spawn_projectile(id, server::next_serial(), kind, position, velocity, owner, fuse);
        Pickup(id)
    }
    pub fn room(self) -> Option<Room> {
        map::room_at(self.position())
    }
}

impl Door {
    /// Opens a closed door and closes an open one.
    pub fn toggle(self) {
        self.set_open(!self.is_open());
    }
    pub fn is_locked(self) -> bool {
        self.locks() != DoorLock::NONE
    }
}

impl Room {
    pub fn by_name(name: RoomName) -> Option<Room> {
        map::rooms().into_iter().find(|r| r.name() == name)
    }
    pub fn players(self) -> Vec<Player> {
        Player::all().into_iter().filter(|p| p.room() == Some(self)).collect()
    }
    /// Turns a point relative to the room into one of the world, wherever the room is.
    pub fn to_world(self, local: Vec3) -> Vec3 {
        self.position() + self.rotation().rotate(local)
    }
}

impl Ragdoll {
    /// Leaves a body.
    pub fn spawn(role: RoleTypeId, nickname: &str, position: Vec3, rotation: Quat, reason: &str) -> Ragdoll {
        let id = server::next_net_id();
        map::spawn_ragdoll(id, role, nickname, position, rotation, reason);
        Ragdoll(id)
    }
}

impl Toy {
    pub fn spawn(kind: ToyKind, position: Vec3) -> Toy {
        Self::spawn_with(kind, position, Quat::IDENTITY, Vec3::ONE)
    }
    pub fn spawn_with(kind: ToyKind, position: Vec3, rotation: Quat, scale: Vec3) -> Toy {
        let id = server::next_net_id();
        map::spawn_toy(id, kind, position, rotation, scale);
        Toy(id)
    }
    /// A coloured shape players can touch.
    pub fn primitive(shape: PrimitiveShape, color: Color, position: Vec3, scale: Vec3) -> Toy {
        let kind = ToyKind::Primitive { shape, color, flags: PrimitiveFlags::ALL };
        Self::spawn_with(kind, position, Quat::IDENTITY, scale)
    }
    pub fn light(color: Color, intensity: f32, range: f32, position: Vec3) -> Toy {
        Self::spawn(ToyKind::Light(Light { color, intensity, range, ..Light::default() }), position)
    }
    pub fn text(text: impl Into<String>, position: Vec3, rotation: Quat) -> Toy {
        let kind = ToyKind::Text { text: text.into(), size: [200., 50.] };
        Self::spawn_with(kind, position, rotation, Vec3::ONE)
    }
}
