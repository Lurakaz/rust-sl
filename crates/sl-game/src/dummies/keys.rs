//! DummyKeyEmulator: the keys that dummy abilities and items listen to.

/// The ActionName values that something reads through a DummyKeyEmulator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Key {
    Shoot,
    Zoom,
    Reload,
    ToggleFlashlight,
    Interact,
    Run,
    Sneak,
    Inventory,
    InspectItem,
    WeaponAlt,
    Scp079Blackout,
    Scp079Lockdown,
    Scp953DisguiseMenu,
}

/// The dummy actions of one listener.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Press {
    Click,
    Hold,
    Release,
}

#[derive(Default)]
pub(crate) struct Keys {
    /// _registeredListeners.
    listeners: Vec<Key>,
    /// _firstFrameActions.
    first: Vec<Key>,
    /// _activeEntries and _scheduledEntries with OnlyOneClick.
    active: Vec<(Key, bool)>,
    scheduled: Vec<(Key, bool)>,
}
impl Keys {
    /// GetAction(action, firstFrameOnly: false).
    pub fn held(&mut self, key: Key) -> bool {
        if !self.listeners.contains(&key) {
            self.listeners.push(key);
        }
        self.is_held(key)
    }
    /// GetAction(action, firstFrameOnly: true).
    pub fn down(&mut self, key: Key) -> bool {
        self.held(key) && self.first.contains(&key)
    }
    /// Whether the key is held, without listening to it.
    pub fn is_held(&self, key: Key) -> bool {
        self.active.iter().any(|(k, _)| *k == key)
    }
    /// PopulateDummyActions.
    pub fn actions(&self) -> impl Iterator<Item = (Key, Press)> + '_ {
        self.listeners.iter().flat_map(|&key| {
            let toggle = if self.is_held(key) { Press::Release } else { Press::Hold };
            [(key, Press::Click), (key, toggle)]
        })
    }
    /// AnyListeners.
    pub fn any(&self) -> bool {
        !self.listeners.is_empty()
    }
    /// AddEntry and RemoveEntry.
    pub fn press(&mut self, key: Key, press: Press) {
        for list in [&mut self.active, &mut self.scheduled] {
            if let Some(i) = list.iter().position(|(k, _)| *k == key) {
                list.remove(i);
            }
        }
        if press != Press::Release {
            self.scheduled.push((key, press == Press::Click));
        }
    }
    pub fn late_update(&mut self) {
        self.first.clear();
        self.active.retain(|(_, click)| !click);
        self.first.extend(self.scheduled.iter().map(|(k, _)| *k));
        self.active.append(&mut self.scheduled);
    }
}

/// A KeySubroutine or AutosyncItem of a dummy with the state its owner's
/// client keeps.
#[derive(Default)]
pub(crate) struct Listener {
    pub keys: Keys,
    /// IsKeyHeld and KeyHeldTime.
    pub held: bool,
    pub time: f32,
    /// _ignoreInputsUntilNextPress.
    ignored: bool,
    /// The cooldown the client tracks.
    pub ready_at: f64,
    /// Start of the action in progress.
    pub started: Option<f64>,
    pub flag: bool,
    /// TestVoiceLineTrigger._curIndex while running and _remainingDelay.
    pub line: Option<usize>,
    pub delay: f32,
}

/// What KeySubroutine.Update invoked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Edge {
    None,
    Down,
    Up,
}

impl Listener {
    /// KeySubroutine.Update.
    pub fn update(&mut self, key: Key, pressable: bool, dt: f32) -> Edge {
        let mut down = self.keys.held(key);
        if !down {
            self.ignored = false;
        } else if self.ignored {
            down = false;
        }
        let edge = match (pressable && down, self.held) {
            (true, false) => Edge::Down,
            (false, true) => Edge::Up,
            _ => Edge::None,
        };
        if edge != Edge::None {
            self.held = edge == Edge::Down;
        }
        self.time = if self.held { self.time + dt } else { 0. };
        edge
    }
    /// ClientForceKeyRelease.
    pub fn force_release(&mut self) {
        self.ignored = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clicks_last_one_frame_and_holds_until_released() {
        let mut k = Keys::default();
        assert!(!k.down(Key::Shoot));
        assert_eq!(k.actions().collect::<Vec<_>>(), [(Key::Shoot, Press::Click), (Key::Shoot, Press::Hold)]);
        k.press(Key::Shoot, Press::Click);
        assert!(!k.held(Key::Shoot), "scheduled for the next frame");
        k.late_update();
        assert!(k.down(Key::Shoot) && k.held(Key::Shoot));
        k.late_update();
        assert!(!k.held(Key::Shoot));
        k.press(Key::Shoot, Press::Hold);
        k.late_update();
        assert!(k.down(Key::Shoot));
        k.late_update();
        assert!(k.held(Key::Shoot) && !k.down(Key::Shoot));
        assert_eq!(k.actions().nth(1), Some((Key::Shoot, Press::Release)));
        k.press(Key::Shoot, Press::Release);
        assert!(!k.held(Key::Shoot));
    }
}
