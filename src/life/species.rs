//! The creatures the curator shows, picked from the catalogue in [`super::zoo`]
//! by running them on the host (`cargo run --release -- species` in
//! tools/preview): scaled by [`super::SCALE`] in the mirrored world, where
//! they keep meeting their own reflections.

pub struct Species {
    /// Catalogue code, see [`super::zoo::ZOO`].
    pub code: &'static str,
    /// Hue offset step (see `render::colour::HUE_PER_SPECIES`), so consecutive
    /// species differ in colour.
    pub hue: u8,
}

const fn s(code: &'static str, hue: u8) -> Species {
    Species { code, hue }
}

pub const SPECIES: &[Species] = &[
    s("O2ui", 0),   // Orbium unicaudatus ignis
    s("O4i", 1),    // Synorbium ignis
    s("OG2g", 2),   // Gyrorbium gyrans
    s("OG2r", 3),   // Gyrorbium revolvens
    s("P3sp", 4),   // Synptera sinus pedes
    s("2C0l", 0),   // Cumulocircium lithos
    s("3El", 1),    // Echinium limus
    s("K4d", 2),    // Kronium dividuus
    s("K4dp", 3),   // Kronium dividuus pedes
    s("3K4s#2", 4), // Kronium saliens
    s("KG4", 0),    // Gyrokronium gyrans
    s("K7c", 1),    // Aurokronium cavus
    s("K8c", 2),    // Synkronium cavus
    s("V4", 3),     // Tetravolvium
    s("2D6s", 4),   // Hexadentium scintillans
    s("2D7s", 0),   // Heptadentium scintillans
    s("2L4m#2", 1), // Tetralapillium metamorpha
];
