//! The control API behind the page: what can be chosen (`/options`), what
//! is pinned and on now (the state), and changing it (`/set?key=value&…`).
//! Values are strings: an index into `COMBOS`, `PALETTES` or `SYMBOLS`,
//! `auto`, `on`/`off` (sparkle, audio) or `none` (symbol). Audio has no
//! `auto`: on, the show reacts to audio whenever it comes in; `now` says
//! whether it does. Answers are JSON,
//! written in place.

use core::fmt::{self, Write};

use crate::console::println;
use crate::control;
use crate::life::effects::COMBOS;
use crate::life::palette::PALETTES;
use crate::life::symbols::SYMBOLS;

/// The names of every choice, in index order.
pub(super) fn options(out: &mut impl Write) -> fmt::Result {
    out.write_str("{\"effects\":[")?;
    for (i, combo) in COMBOS.iter().enumerate() {
        out.write_str(if i > 0 { ",\"" } else { "\"" })?;
        if combo.is_empty() {
            out.write_str("None")?;
        }
        for (j, e) in combo.iter().enumerate() {
            write!(out, "{}{:?}", if j > 0 { " + " } else { "" }, e)?;
        }
        out.write_str("\"")?;
    }
    out.write_str("],\"palettes\":[")?;
    for (i, p) in PALETTES.iter().enumerate() {
        write!(out, "{}\"{:?}\"", if i > 0 { "," } else { "" }, p)?;
    }
    out.write_str("],\"symbols\":[")?;
    for (i, (name, _)) in SYMBOLS.iter().enumerate() {
        write!(out, "{}\"{}\"", if i > 0 { "," } else { "" }, name)?;
    }
    out.write_str("]}")
}

/// Each group's pin (`auto` when unpinned) and what is on now, as the
/// fields of a JSON object (no braces: the caller may add more).
pub(super) fn state(out: &mut impl Write) -> fmt::Result {
    let c = control::controls();
    let look = control::look();
    let combo = look.and_then(|l| COMBOS.iter().position(|&c| c == l.effects));
    let palette = look.and_then(|l| PALETTES.iter().position(|&p| p == l.palette));
    let sparkle = look.map(|l| on_off(l.sparkle));
    let symbol = look.map(|l| l.symbol.and_then(|s| SYMBOLS.iter().position(|(n, _)| *n == s)));

    out.write_str("\"effects\":")?;
    group(out, Index(c.combo), combo.map(|i| Index(Some(i))))?;
    out.write_str(",\"palette\":")?;
    group(out, Index(c.palette), palette.map(|i| Index(Some(i))))?;
    out.write_str(",\"sparkle\":")?;
    group(out, c.sparkle.map_or("auto", on_off), sparkle)?;
    out.write_str(",\"symbol\":")?;
    group(out, c.symbol.map_or(Glyph::Auto, Glyph::from), symbol.map(Glyph::from))?;
    out.write_str(",\"audio\":")?;
    let live = super::live(embassy_time::Instant::now().as_millis()).is_some();
    group(out, on_off(control::audio()), Some(on_off(live && control::audio())))
}

/// Applies every `key=value` in `query`, or none if any is wrong.
pub(super) fn set(query: &str) -> Option<()> {
    let mut c = control::controls();
    let mut audio = None;
    for pair in query.split('&') {
        let (key, value) = pair.split_once('=')?;
        match key {
            "effects" => c.combo = pick(value, COMBOS.len())?,
            "palette" => c.palette = pick(value, PALETTES.len())?,
            "sparkle" => {
                c.sparkle = match value {
                    "auto" => None,
                    "on" => Some(true),
                    "off" => Some(false),
                    _ => return None,
                }
            }
            "symbol" => {
                c.symbol = match value {
                    "auto" => None,
                    "none" => Some(None),
                    _ => Some(Some(index(value, SYMBOLS.len())?)),
                }
            }
            "audio" => {
                audio = Some(match value {
                    "on" => true,
                    "off" => false,
                    _ => return None,
                })
            }
            _ => return None,
        }
    }
    control::set_controls(c);
    if let Some(on) = audio {
        control::set_audio(on);
    }
    println!("control: {}", query);
    Some(())
}

/// `auto`, or an index below `n`.
fn pick(value: &str, n: usize) -> Option<Option<usize>> {
    if value == "auto" { Some(None) } else { index(value, n).map(Some) }
}

fn index(value: &str, n: usize) -> Option<usize> {
    value.parse().ok().filter(|&i| i < n)
}

fn on_off(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}

/// `{"pin":"…","now":"…"}`, `now` null before the show has started.
fn group(out: &mut impl Write, pin: impl fmt::Display, now: Option<impl fmt::Display>) -> fmt::Result {
    write!(out, "{{\"pin\":\"{}\",\"now\":", pin)?;
    match now {
        Some(now) => write!(out, "\"{}\"}}", now),
        None => out.write_str("null}"),
    }
}

/// An index, or `auto` for none.
struct Index(Option<usize>);

impl fmt::Display for Index {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self.0 {
            Some(i) => write!(f, "{}", i),
            None => f.write_str("auto"),
        }
    }
}

/// A symbol choice: `auto`, `none` or an index.
enum Glyph {
    Auto,
    Pick(Option<usize>),
}

impl From<Option<usize>> for Glyph {
    fn from(g: Option<usize>) -> Self {
        Glyph::Pick(g)
    }
}

impl fmt::Display for Glyph {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Glyph::Auto => f.write_str("auto"),
            Glyph::Pick(None) => f.write_str("none"),
            Glyph::Pick(Some(i)) => write!(f, "{}", i),
        }
    }
}
