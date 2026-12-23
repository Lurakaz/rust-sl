//! Firearm.ServerSideAnimator and EventManagerModule: the AnimatorController
//! layers of each firearm that raise events or hold tagged states.
use serde::Deserialize;

/// Animator parameter types. A trigger is consumed by the transition it starts.
const TRIGGER: u8 = 9;

/// `[SerializeField]` animation events with a server side effect.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize)]
pub(super) enum Call {
    Equip,
    ServerCycleAction,
    ServerRemoveMagazine,
    ServerInsertMagazine,
    ServerInsertEmptyMagazine,
    ServerLoadAmmoFromInventory,
    ServerUnloadChambered,
    ServerLockBolt,
    StopReloadingAndUnloading,
    Pump,
    UnloadAllChambers,
    RotateCylinder,
    ServerWithholdAmmo,
    InsertAmmoFromClip,
    SetCocked,
    OnCockingAnimComplete,
    OnDecockingAnimComplete,
    ServerRandomize,
    EndSpin,
    SkipFrames,
    SetAttachmentReady,
    ServerDropClutter,
    PlayNormal,
    PlayQuiet,
    EndShootingAnimation,
    FinishReloading,
    ServerDropBatteryConditionally,
    ForceExitAds,
    EnableGripLayer,
    DisableGripLayer,
    ServerDestroyItem,
    /// Scp127AnimEventVoiceTrigger.Play.
    Play,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
pub(super) enum Tag {
    #[serde(rename = "")]
    None,
    Reload,
    Idle,
}

/// FirearmEvent: Frame, LengthFrames, the clip's frame rate and its calls.
#[derive(Deserialize)]
struct Event(f32, f32, f32, Vec<(Call, i32)>);

#[derive(Deserialize)]
struct Transition {
    to: usize,
    duration: f32,
    /// HasFixedDuration: seconds instead of a fraction of the source state.
    fixed: bool,
    offset: f32,
    exit: Option<f32>,
    /// CanTransitionToSelf.
    repeat: bool,
    when: Vec<(usize, u8, f32)>,
}

#[derive(Deserialize)]
struct State {
    hash: u32,
    speed: f32,
    multiplier: Option<usize>,
    tag: Tag,
    loops: bool,
    /// Blend parameter and the threshold and length of each child.
    motion: (Option<usize>, Vec<(f32, f32)>),
    events: Vec<Event>,
    transitions: Vec<Transition>,
}

#[derive(Deserialize)]
struct Layer {
    index: usize,
    /// EventManagerModule.AffectedLayers.
    events: bool,
    /// SimpleInspectorModule._inspectLayer.
    inspect: bool,
    default: usize,
    states: Vec<State>,
    any: Vec<Transition>,
}

#[derive(Deserialize)]
pub(super) struct Controller {
    params: Vec<(String, u8, f32)>,
    layers: Vec<Layer>,
    /// AnimatorSpectatorSyncModule._layers.
    synced: Vec<usize>,
}

impl State {
    fn length(&self, values: &[f32]) -> f32 {
        let children = &self.motion.1;
        let blend = self.motion.0.map_or(0., |p| values[p]);
        let length = match children.iter().position(|c| c.0 > blend) {
            Some(0) => children[0].1,
            Some(i) => {
                let ((a, low), (b, high)) = (children[i - 1], children[i]);
                low + (high - low) * (blend - a) / (b - a)
            }
            None => children.last().map_or(0., |c| c.1),
        };
        // A state without motion lasts one second.
        if length > 0. {
            length
        } else {
            1.
        }
    }
    fn param_speed(&self, values: &[f32]) -> f32 {
        self.multiplier.map_or(1., |p| values[p])
    }
    /// Normalized time per second.
    fn rate(&self, values: &[f32]) -> f32 {
        self.speed * self.param_speed(values) / self.length(values)
    }
}

/// The incoming side of a transition.
#[derive(Clone, Copy)]
struct Next {
    state: usize,
    time: f32,
    progress: f32,
    duration: f32,
    any: bool,
}

/// EventManagerModule.LayerEventProcessor.
#[derive(Default)]
struct Processor {
    state: Option<usize>,
    last: f32,
}

struct LayerState {
    state: usize,
    time: f32,
    next: Option<Next>,
    current_events: Processor,
    next_events: Processor,
    /// `_continuationTimes` by state.
    continued: Vec<f32>,
}

/// EventInvocationDetails of one persistent call.
pub(super) struct Fired {
    pub call: Call,
    pub arg: i32,
    pub param_speed: f32,
    /// Seconds per clip frame at the total speed of the state.
    pub frame: f32,
    /// The layer is moving into another state tagged Reload.
    pub continues: bool,
}

pub(super) struct Animator {
    controller: &'static Controller,
    values: Vec<f32>,
    layers: Vec<LayerState>,
}

impl Animator {
    /// Animator.Rebind.
    pub fn new(controller: &'static Controller) -> Self {
        Self {
            controller,
            values: controller.params.iter().map(|p| p.2).collect(),
            layers: controller
                .layers
                .iter()
                .map(|l| LayerState {
                    state: l.default,
                    time: 0.,
                    next: None,
                    current_events: Processor::default(),
                    next_events: Processor::default(),
                    continued: vec![0.; l.states.len()],
                })
                .collect(),
        }
    }

    /// Animator.SetFloat, SetInteger, SetBool and SetTrigger. Parameters that
    /// a controller lacks are ignored.
    pub fn set(&mut self, name: &str, value: f32) {
        if let Some(i) = self.controller.params.iter().position(|p| p.0 == name) {
            self.values[i] = value;
        }
    }
    pub fn trigger(&mut self, name: &str) {
        self.set(name, 1.);
    }

    /// Animator.GetCurrentAnimatorStateInfo(layer).tagHash.
    pub fn tag(&self, layer: usize) -> Tag {
        self.controller.layers[layer].states[self.layers[layer].state].tag
    }
    /// The first layer whose current state is tagged Reload.
    pub fn reload_layer(&self) -> Option<usize> {
        (0..self.layers.len()).find(|&l| self.tag(l) == Tag::Reload)
    }
    /// Whether a layer with the inspect animation is back on its Idle state.
    pub fn inspect_idle(&self) -> bool {
        let mut layers = self.controller.layers.iter().enumerate();
        layers.any(|(i, l)| l.inspect && self.tag(i) == Tag::Idle)
    }

    /// AnimatorSpectatorSyncModule.ServerWriteAnimator: the name hash and
    /// compressed normalized time of each synchronized layer.
    pub fn snapshot(&self) -> impl Iterator<Item = (i32, u8)> + '_ {
        self.controller.synced.iter().map(|index| {
            let i = self.controller.layers.iter().position(|l| l.index == *index).unwrap();
            let layer = &self.layers[i];
            let (state, time) = layer.next.map_or((layer.state, layer.time), |n| (n.state, n.time));
            let state = &self.controller.layers[i].states[state];
            let time = if state.loops { time.fract() } else { time.clamp(0., 1.) };
            (state.hash as i32, (time * 255.).round_ties_even() as u8)
        })
    }

    fn holds(&self, t: &Transition) -> bool {
        t.when.iter().all(|&(param, mode, threshold)| {
            let value = self.values[param];
            match mode {
                1 => value != 0.,
                2 => value == 0.,
                3 => value > threshold,
                4 => value < threshold,
                6 => value == threshold,
                _ => value != threshold,
            }
        })
    }

    /// Animator.Update.
    pub fn update(&mut self, dt: f32) {
        let controller = self.controller;
        for (i, layer) in controller.layers.iter().enumerate() {
            let before = self.layers[i].time;
            let current = &layer.states[self.layers[i].state];
            let step = current.rate(&self.values) * dt;
            let l = &mut self.layers[i];
            l.time += step;
            let mut before = before;
            if let Some(next) = &mut l.next {
                let start = next.time;
                next.time += layer.states[next.state].rate(&self.values) * dt;
                next.progress += if next.duration > 0. { dt / next.duration } else { 1. };
                if next.progress >= 1. {
                    before = start;
                    (l.state, l.time, l.next) = (next.state, next.time, None);
                }
            }
            // InterruptionSource.None leaves a transition open to AnyState only.
            let l = &self.layers[i];
            let (state, time) = (l.state, l.time);
            let source = &layer.states[state];
            let own = if l.next.is_none() { source.transitions.as_slice() } else { &[] };
            let any = if l.next.is_none_or(|n| !n.any) { layer.any.as_slice() } else { &[] };
            let crossed = |exit: f32| {
                if source.loops && exit <= 1. {
                    (time - exit).floor() > (before - exit).floor()
                } else {
                    before < exit && time >= exit
                }
            };
            let found = any.iter().map(|t| (t, true)).chain(own.iter().map(|t| (t, false))).find(|(t, any)| {
                (t.repeat || !*any || t.to != state) && t.exit.is_none_or(crossed) && self.holds(t)
            });
            let Some((t, any)) = found else {
                continue;
            };
            let rate = source.rate(&self.values);
            // The part of this step past the exit time already belongs to the transition.
            let over = match t.exit {
                Some(exit) if rate > 0. => {
                    let past = time - exit;
                    (if source.loops { past.fract() } else { past }) / rate
                }
                _ => 0.,
            };
            let duration = if t.fixed {
                t.duration
            } else if rate > 0. {
                t.duration / rate
            } else {
                0.
            };
            let entered = t.offset + layer.states[t.to].rate(&self.values) * over;
            let l = &mut self.layers[i];
            if over >= duration {
                (l.state, l.time, l.next) = (t.to, entered, None);
            } else {
                l.next = Some(Next { state: t.to, time: entered, progress: over / duration, duration, any });
            }
            for &(param, ..) in &t.when {
                if controller.params[param].1 == TRIGGER {
                    self.values[param] = 0.;
                }
            }
        }
    }

    /// EventManagerModule.LateUpdate: AnimatorEventProcessor.ProcessAll.
    pub fn events(&mut self) -> Vec<Fired> {
        let mut out = Vec::new();
        for (layer, l) in self.controller.layers.iter().zip(&mut self.layers) {
            if !layer.events {
                continue;
            }
            let continues = l.next.is_some_and(|n| layer.states[n.state].tag == Tag::Reload);
            let sides = [
                (&mut l.current_events, Some((l.state, l.time)), true),
                (&mut l.next_events, l.next.map(|n| (n.state, n.time)), false),
            ];
            for (processor, info, current) in sides {
                if processor.state != info.map(|i| i.0) {
                    processor.state = info.map(|i| i.0);
                    processor.last = 0.;
                    if let Some((state, _)) = info {
                        if current {
                            processor.last = l.continued[state];
                        }
                        l.continued[state] = 0.;
                    }
                }
                let Some((index, time)) = info else {
                    continue;
                };
                let state = &layer.states[index];
                let last = processor.last;
                for Event(frame, length, rate, calls) in &state.events {
                    processor.last = if state.loops { time.fract() } else { time } * length;
                    if last < *frame && processor.last >= *frame {
                        let param_speed = state.param_speed(&self.values);
                        let speed = state.speed * param_speed;
                        out.extend(calls.iter().map(|&(call, arg)| Fired {
                            call,
                            arg,
                            param_speed,
                            frame: if speed > 0. { 1. / (rate * speed) } else { 0. },
                            continues,
                        }));
                    }
                    if !current {
                        l.continued[index] = processor.last;
                    }
                }
            }
        }
        out
    }
}
