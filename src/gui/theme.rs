//! Colours. Sector hues are the eight slots of a categorical palette that was
//! validated for a dark surface; in the tower map (where every hue can sit next to
//! every other) each sector also carries a letter or sprite, so identity never rests
//! on colour alone.

use bevy_egui::egui::Color32;
use life_towers::NUM_SECTORS;

pub const SECTOR_COLORS: [Color32; NUM_SECTORS] = [
    Color32::from_rgb(0x33, 0x8c, 0xed), // Retail   - blue
    Color32::from_rgb(0xe7, 0x66, 0x24), // Tech     - orange
    Color32::from_rgb(0x00, 0xa8, 0x88), // Finance  - aqua
    Color32::from_rgb(0xd2, 0x8e, 0x05), // Cafe     - yellow
    Color32::from_rgb(0xe2, 0x4d, 0x8b), // Freight  - magenta
    Color32::from_rgb(0x0a, 0xac, 0x23), // Health   - green
    Color32::from_rgb(0x98, 0x87, 0xef), // Consulting - violet
    Color32::from_rgb(0xeb, 0x62, 0x63), // Property - red
];
pub const SECTOR_GLYPHS: [&str; NUM_SECTORS] = ["R", "T", "F", "C", "L", "H", "M", "P"];

pub const SERIES_A: Color32 = Color32::from_rgb(0x33, 0x8c, 0xed);
pub const SERIES_B: Color32 = Color32::from_rgb(0xe7, 0x66, 0x24);
pub const SERIES_C: Color32 = Color32::from_rgb(0x00, 0xa8, 0x88);

pub const GOOD: Color32 = Color32::from_rgb(0x0a, 0xac, 0x23);
pub const WARNING: Color32 = Color32::from_rgb(0xfb, 0xb3, 0x15);
pub const CRITICAL: Color32 = Color32::from_rgb(0xdc, 0x3c, 0x3d);

/// Marks what the player owns. Not a sector hue and not a status colour.
pub const MINE: Color32 = Color32::from_rgb(0xd7, 0xf0, 0x6a);
/// Desks by the day: nobody's trade in particular.
pub const SHARED: Color32 = Color32::from_rgb(0xc9, 0xb8, 0x94);
/// Everything too small to have a colour of its own.
pub const OTHER: Color32 = Color32::from_rgb(0x6c, 0x70, 0x78);
pub const PAVEMENT: Color32 = Color32::from_rgb(0x3a, 0x3a, 0x3e);
pub const RECESSION_BAND: Color32 = Color32::from_rgb(0x38, 0x38, 0x3c);

pub const SURFACE: Color32 = Color32::from_rgb(0x19, 0x19, 0x19);
pub const VACANT: Color32 = Color32::from_rgb(0x2c, 0x2e, 0x33);
pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(0x9c, 0x9c, 0x9c);
pub const GLYPH_INK: Color32 = Color32::from_rgb(0x12, 0x12, 0x12);

pub fn lerp(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

fn ramp(stops: &[Color32], t: f32) -> Color32 {
    let t = if t.is_finite() { t.clamp(0.0, 1.0) } else { 0.0 } * (stops.len() - 1) as f32;
    let i = (t.floor() as usize).min(stops.len() - 2);
    lerp(stops[i], stops[i + 1], t - i as f32)
}

/// One hue, receding into the dark surface at zero and lightening with magnitude.
pub fn sequential(t: f32) -> Color32 {
    const STOPS: [Color32; 5] = [
        Color32::from_rgb(0x1c, 0x24, 0x30),
        Color32::from_rgb(0x17, 0x57, 0xac),
        Color32::from_rgb(0x33, 0x8c, 0xed),
        Color32::from_rgb(0x9d, 0xc8, 0xf7),
        Color32::from_rgb(0xe4, 0xf0, 0xfe),
    ];
    ramp(&STOPS, t)
}

/// Two hues around a neutral grey midpoint: red below zero, blue above. `t` in `[-1, 1]`.
pub fn diverging(t: f32) -> Color32 {
    const NEG: [Color32; 3] = [Color32::from_rgb(0x38, 0x38, 0x38), Color32::from_rgb(0xb0, 0x4a, 0x4b), Color32::from_rgb(0xf2, 0x8a, 0x8a)];
    const POS: [Color32; 3] = [Color32::from_rgb(0x38, 0x38, 0x38), Color32::from_rgb(0x23, 0x70, 0xcd), Color32::from_rgb(0x9d, 0xc8, 0xf7)];
    if t < 0.0 { ramp(&NEG, -t) } else { ramp(&POS, t) }
}

/// `1234567` -> `1,234,567`.
pub fn thousands(value: f64) -> String {
    let negative = value < 0.0;
    let digits = format!("{:.0}", value.abs());
    let mut out = String::with_capacity(digits.len() + digits.len() / 3 + 1);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    if negative && out != "0" { format!("-{out}") } else { out }
}

/// Compact form for stat tiles and axes: `1.2M`, `34.5k`, `812`.
pub fn compact(value: f64) -> String {
    let a = value.abs();
    if a >= 1.0e9 {
        format!("{:.2}B", value / 1.0e9)
    } else if a >= 1.0e6 {
        format!("{:.2}M", value / 1.0e6)
    } else if a >= 1.0e4 {
        format!("{:.1}k", value / 1.0e3)
    } else {
        thousands(value)
    }
}
