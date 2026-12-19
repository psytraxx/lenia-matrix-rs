//! The control API behind the page: what can be chosen (`/options`), what
//! is set and on now (the state), and changing it (`/set?key=value&…`).
//! Answers are JSON, written in place. The keys:
//!
//! - `effects`: the indices of those that are on, comma-separated (of more
//!   than two, the last two), `none`, or `auto`
//! - `palette`: an index, or `auto`
//! - `sparkle`: `on`, `off`, or `auto`
//! - `symbol`: an index, `none`, or `auto`
//! - `hold`: any of `trails`, `kaleido`, `symbol`, `blackout`,
//!   comma-separated, or `none`; lasts until let go, and at most 2.5 s
//!   unless sent again
//! - `audio`: react to the music; `freeze`: hold the picture still;
//!   both `on` or `off`
//! - `brightness`: percent

use core::fmt::{self, Write};
use core::sync::atomic::Ordering;

use embassy_time::Instant;

use crate::control::{self, HOLD_BLACKOUT, Settings};
use crate::life::effects::{Active, EFFECTS, HOLD_KALEIDO, HOLD_SYMBOL, HOLD_TRAILS};
use crate::life::palette::PALETTES;
use crate::life::symbols::SYMBOLS;

const HOLDS: [(&str, u8); 4] = [
    ("trails", HOLD_TRAILS),
    ("kaleido", HOLD_KALEIDO),
    ("symbol", HOLD_SYMBOL),
    ("blackout", HOLD_BLACKOUT),
];

/// The names of every choice, in index order.
pub(super) fn options(out: &mut impl Write) -> fmt::Result {
    write!(
        out,
        "{{\"effects\":{},\"palettes\":{},\"symbols\":{}}}",
        list(EFFECTS.iter(), "\""),
        list(PALETTES.iter(), "\""),
        list(SYMBOLS.iter().map(|(name, _)| name), "")
    )
}

/// What is on now, and whether that was chosen here or (`auto`) by the
/// show. An error before the show has started.
pub(super) fn state(out: &mut impl Write) -> fmt::Result {
    let s = control::settings();
    let look = control::look().ok_or(fmt::Error)?;
    let symbol = look
        .symbol
        .and_then(|s| SYMBOLS.iter().position(|(n, _)| *n == s));
    write!(
        out,
        "{{\"effects\":{{\"auto\":{},\"now\":{}}},\"sparkle\":{{\"auto\":{},\"now\":{}}},\
         \"palette\":{{\"auto\":{},\"now\":{}}},\"symbol\":{{\"auto\":{},\"now\":{}}},\
         \"audio\":{{\"on\":{},\"live\":{}}},\"brightness\":{},\"frozen\":{},\"fps\":{}}}",
        s.controls.effects.is_none(),
        list(
            look.effects
                .iter()
                .filter_map(|on| EFFECTS.iter().position(|&e| e == on)),
            ""
        ),
        s.controls.sparkle.is_none(),
        look.sparkle,
        s.controls.palette.is_none(),
        PALETTES
            .iter()
            .position(|&p| p == look.palette)
            .ok_or(fmt::Error)?,
        s.controls.symbol.is_none(),
        fmt::from_fn(|f| match symbol {
            Some(i) => write!(f, "{i}"),
            None => f.write_str("null"),
        }),
        s.audio,
        super::live(Instant::now().as_millis()).is_some(),
        s.brightness,
        s.frozen,
        crate::REFRESH_RATE.load(Ordering::Relaxed)
    )
}

/// Applies every `key=value` in `query`, or none if any is wrong.
pub(super) fn set(query: &str) -> Option<()> {
    let now_ms = Instant::now().as_millis();
    control::change(|s| apply(s, query, now_ms))
}

fn apply(s: &mut Settings, query: &str, now_ms: u64) -> Option<()> {
    for pair in query.split('&') {
        let (key, value) = pair.split_once('=')?;
        let c = &mut s.controls;
        match key {
            "effects" => c.effects = auto(value, active)?,
            "sparkle" => c.sparkle = auto(value, on_off)?,
            "palette" => c.palette = auto(value, |v| index(v, PALETTES.len()))?,
            "symbol" => {
                c.symbol = auto(value, |v| {
                    if v == "none" {
                        Some(None)
                    } else {
                        index(v, SYMBOLS.len()).map(Some)
                    }
                })?
            }
            "hold" => {
                c.hold = hold(value)?;
                s.held_ms = now_ms;
            }
            "audio" => s.audio = on_off(value)?,
            "freeze" => s.frozen = on_off(value)?,
            "brightness" => s.brightness = index(value, 101)? as u8,
            _ => return None,
        }
    }
    Some(())
}

/// `None` inside for `auto`, or what `parse` makes of it.
fn auto<T>(value: &str, parse: impl FnOnce(&str) -> Option<T>) -> Option<Option<T>> {
    if value == "auto" {
        Some(None)
    } else {
        parse(value).map(Some)
    }
}

fn index(value: &str, n: usize) -> Option<usize> {
    value.parse().ok().filter(|&i| i < n)
}

fn on_off(value: &str) -> Option<bool> {
    match value {
        "on" => Some(true),
        "off" => Some(false),
        _ => None,
    }
}

fn active(value: &str) -> Option<Active> {
    if value == "none" {
        return Some(Active::default());
    }
    value.split(',').try_fold(Active::default(), |on, i| {
        Some(on.with(EFFECTS[index(i, EFFECTS.len())?]))
    })
}

fn hold(value: &str) -> Option<u8> {
    if value == "none" {
        return Some(0);
    }
    value.split(',').try_fold(0, |bits, name| {
        Some(bits | HOLDS.iter().find(|h| h.0 == name)?.1)
    })
}

/// `items` as a JSON array, each between `quote`s.
fn list(items: impl Iterator<Item = impl fmt::Debug> + Clone, quote: &str) -> impl fmt::Display {
    fmt::from_fn(move |f| {
        f.write_str("[")?;
        for (i, item) in items.clone().enumerate() {
            write!(f, "{}{quote}{item:?}{quote}", if i > 0 { "," } else { "" })?;
        }
        f.write_str("]")
    })
}
