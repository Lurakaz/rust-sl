//! The server's copies of the snake games on Chaos keycards, which only serve
//! to resynchronize new players (SnakeEngine without a delta sender).
use sl_mirror::{NetworkReader, NetworkWriter};
use std::collections::BTreeMap;

/// ChaosKeycardItem _snakeAreaSize, _snakeStartLength and _snakeMaxLength.
const AREA: (i8, i8) = (18, 11);
const START_LENGTH: i8 = 5;
const MAX_LENGTH: usize = 100;
/// The null food position of SnakeNetworkMessage.
const NO_FOOD: i8 = i8::MAX;

/// SnakeNetworkMessage.SyncFlags.
mod flags {
    pub const DELTA: u8 = 1;
    pub const NEW_FOOD: u8 = 2;
    pub const GAME_OVER: u8 = 4;
    pub const RESET: u8 = 8;
}

type Cell = (i8, i8);

struct Engine {
    segments: Vec<Cell>,
    food: Option<Cell>,
    game_over: bool,
}
impl Engine {
    /// SnakeEngine.ResetSnake from a network message.
    fn new(food: Option<Cell>) -> Self {
        let start = (AREA.0 / 2, AREA.1 / 2);
        Self {
            segments: (1..=START_LENGTH).map(|i| (start.0 - i, start.1)).collect(),
            food,
            game_over: false,
        }
    }
    /// SnakeEngine.ProcessMessage of a delta.
    fn apply(&mut self, flags: u8, food: Option<Cell>, offset: Cell) {
        if flags & flags::GAME_OVER != 0 {
            self.game_over = true;
            return;
        }
        self.game_over = false;
        if flags & flags::RESET != 0 {
            *self = Self::new(food);
            return;
        }
        let wrap = |at: i8, by: i8, size: i8| (i16::from(at) + i16::from(by)).rem_euclid(size.into()) as i8;
        let head = self.segments[0];
        self.segments.insert(0, (wrap(head.0, offset.0, AREA.0), wrap(head.1, offset.1, AREA.1)));
        let eaten = flags & flags::NEW_FOOD != 0;
        if eaten {
            self.food = food;
        }
        if !eaten || self.segments.len() >= MAX_LENGTH {
            self.segments.pop();
        }
    }
}

#[derive(Default)]
pub(super) struct Snakes(BTreeMap<u16, Engine>);

impl Snakes {
    pub fn remove(&mut self, serial: u16) {
        self.0.remove(&serial);
    }

    /// A SnakeNetworkMessage of the player, rewritten for everyone. Only
    /// deltas are relayed.
    pub fn process(&mut self, serial: u16, r: &mut NetworkReader) -> Option<Vec<u8>> {
        let flags = r.read_u8().ok()?;
        if flags & flags::DELTA == 0 {
            return None;
        }
        let offset = read_cell(r)?.unwrap_or_default();
        let food = if flags & flags::NEW_FOOD != 0 { read_cell(r)? } else { None };
        self.0.entry(serial).or_insert_with(|| Engine::new(None)).apply(flags, food, offset);
        let mut w = NetworkWriter::new();
        w.write_u8(flags);
        write_cell(&mut w, Some(offset));
        if flags & flags::NEW_FOOD != 0 {
            write_cell(&mut w, food);
        }
        Some(w.as_slice().to_vec())
    }

    /// The sessions of NewConnectionFullSync (SnakeEngine.WriteFullResyncMessage).
    pub fn full_sync(&self) -> Vec<u8> {
        let mut w = NetworkWriter::new();
        for (&serial, engine) in &self.0 {
            w.write_u16(serial);
            w.write_u8(flags::NEW_FOOD | if engine.game_over { flags::GAME_OVER } else { 0 });
            write_cell(&mut w, Some((0, 0)));
            write_cell(&mut w, engine.food);
            w.write_u8(engine.segments.len() as u8);
            for &segment in &engine.segments {
                write_cell(&mut w, Some(segment));
            }
        }
        w.as_slice().to_vec()
    }
}

/// ReadVector2CompressedNullable, or None when the message ends early.
fn read_cell(r: &mut NetworkReader) -> Option<Option<Cell>> {
    let x = r.read_u8().ok()? as i8;
    if x == NO_FOOD {
        return Some(None);
    }
    Some(Some((x, r.read_u8().ok()? as i8)))
}
/// WriteVector2Compressed.
fn write_cell(w: &mut NetworkWriter, cell: Option<Cell>) {
    match cell {
        Some((x, y)) => w.write_bytes(&[x as u8, y as u8]),
        None => w.write_u8(NO_FOOD as u8),
    }
}
