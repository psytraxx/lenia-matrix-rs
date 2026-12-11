//! The creatures the curator shows, picked from the catalogue in [`super::zoo`]
//! by running them all on the host (`cargo run --release -- explore` in
//! tools/preview) and keeping the ones that live long and keep moving.

pub struct Species {
    /// Catalogue code, see [`super::zoo::ZOO`].
    pub code: &'static str,
    /// Index into [`super::render::PALETTES`].
    pub palette: u8,
    /// How many copies to release at once.
    pub copies: u8,
}

const fn s(code: &'static str, palette: u8, copies: u8) -> Species {
    Species { code, palette, copies }
}

pub const SPECIES: &[Species] = &[
    // Gliders.
    s("O2u", 0, 2),   // Orbium unicaudatus, the classic
    s("S1s", 1, 1),   // Scutium solidus
    s("2S1f", 2, 1),  // Scutium serratus fluens
    s("P4cs", 3, 1),  // Paraptera cavus saliens
    s("2P3ap", 4, 1), // Synptera serratus arcus pedes
    s("3P3sp", 0, 1), // Synptera serratus sinus pedes
    s("K4d", 1, 1),   // Kronium dividuus
    s("K7a", 2, 1),   // Aurokronium arcus
    s("K9a", 3, 1),   // Florakronium arcus
    // Rotators and dancers.
    s("H3as", 4, 1),  // Helicium arcus saliens
    s("OG2g", 0, 2),  // Gyrorbium gyrans
    s("KG4", 1, 2),   // Gyrokronium gyrans
    s("2D7s", 2, 1),  // Heptadentium scintillans
    s("2B7cg", 3, 1), // Heptabullium cavus gyrans
    // Shapes.
    s("3El", 4, 1),   // Echinium limus, spiky
    s("OG2r", 2, 1),  // Gyrorbium revolvens, fills the world with copies
    s("K6c", 3, 1),   // Ferrokronium circularis, a ring
    s("4B7al", 0, 1), // Heptabullium arcus laminae, concentric rings
];
