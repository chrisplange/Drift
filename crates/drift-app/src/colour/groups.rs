//! The picker's built-in swatch groups: the design industry's standard sets and a few
//! palettes of Drift's own. Each group is laid out in rows (a Tailwind family, an AutoCAD
//! hue), wrapped where a row is longer than the picker is wide.
//!
//! There is no Pantone group: Pantone's colours are licensed.

use std::sync::OnceLock;

/// A colour in a group, with its name in that set ("red-500", "RAL 3020 Traffic red").
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Swatch {
    pub rgb: [u8; 3],
    pub name: String,
}

/// A built-in group: its name, what it is, and its rows.
pub(crate) struct Group {
    pub name: &'static str,
    pub about: &'static str,
    pub rows: Vec<Vec<Swatch>>,
}

impl Group {
    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.rows.iter().map(Vec::len).sum()
    }
}

const fn rgb(hex: u32) -> [u8; 3] {
    [(hex >> 16) as u8, (hex >> 8) as u8, hex as u8]
}

fn named(list: &[(&str, u32)]) -> Vec<Swatch> {
    list.iter()
        .map(|&(name, hex)| Swatch {
            rgb: rgb(hex),
            name: name.to_owned(),
        })
        .collect()
}

/// Tailwind CSS (v3) colours: 22 families of 11 shades, 50 to 950.
const TAILWIND_SHADES: [&str; 11] = [
    "50", "100", "200", "300", "400", "500", "600", "700", "800", "900", "950",
];
#[rustfmt::skip]
const TAILWIND: [(&str, [u32; 11]); 22] = [
    ("slate", [0xf8fafc, 0xf1f5f9, 0xe2e8f0, 0xcbd5e1, 0x94a3b8, 0x64748b, 0x475569, 0x334155, 0x1e293b, 0x0f172a, 0x020617]),
    ("gray", [0xf9fafb, 0xf3f4f6, 0xe5e7eb, 0xd1d5db, 0x9ca3af, 0x6b7280, 0x4b5563, 0x374151, 0x1f2937, 0x111827, 0x030712]),
    ("zinc", [0xfafafa, 0xf4f4f5, 0xe4e4e7, 0xd4d4d8, 0xa1a1aa, 0x71717a, 0x52525b, 0x3f3f46, 0x27272a, 0x18181b, 0x09090b]),
    ("neutral", [0xfafafa, 0xf5f5f5, 0xe5e5e5, 0xd4d4d4, 0xa3a3a3, 0x737373, 0x525252, 0x404040, 0x262626, 0x171717, 0x0a0a0a]),
    ("stone", [0xfafaf9, 0xf5f5f4, 0xe7e5e4, 0xd6d3d1, 0xa8a29e, 0x78716c, 0x57534e, 0x44403c, 0x292524, 0x1c1917, 0x0c0a09]),
    ("red", [0xfef2f2, 0xfee2e2, 0xfecaca, 0xfca5a5, 0xf87171, 0xef4444, 0xdc2626, 0xb91c1c, 0x991b1b, 0x7f1d1d, 0x450a0a]),
    ("orange", [0xfff7ed, 0xffedd5, 0xfed7aa, 0xfdba74, 0xfb923c, 0xf97316, 0xea580c, 0xc2410c, 0x9a3412, 0x7c2d12, 0x431407]),
    ("amber", [0xfffbeb, 0xfef3c7, 0xfde68a, 0xfcd34d, 0xfbbf24, 0xf59e0b, 0xd97706, 0xb45309, 0x92400e, 0x78350f, 0x451a03]),
    ("yellow", [0xfefce8, 0xfef9c3, 0xfef08a, 0xfde047, 0xfacc15, 0xeab308, 0xca8a04, 0xa16207, 0x854d0e, 0x713f12, 0x422006]),
    ("lime", [0xf7fee7, 0xecfccb, 0xd9f99d, 0xbef264, 0xa3e635, 0x84cc16, 0x65a30d, 0x4d7c0f, 0x3f6212, 0x365314, 0x1a2e05]),
    ("green", [0xf0fdf4, 0xdcfce7, 0xbbf7d0, 0x86efac, 0x4ade80, 0x22c55e, 0x16a34a, 0x15803d, 0x166534, 0x14532d, 0x052e16]),
    ("emerald", [0xecfdf5, 0xd1fae5, 0xa7f3d0, 0x6ee7b7, 0x34d399, 0x10b981, 0x059669, 0x047857, 0x065f46, 0x064e3b, 0x022c22]),
    ("teal", [0xf0fdfa, 0xccfbf1, 0x99f6e4, 0x5eead4, 0x2dd4bf, 0x14b8a6, 0x0d9488, 0x0f766e, 0x115e59, 0x134e4a, 0x042f2e]),
    ("cyan", [0xecfeff, 0xcffafe, 0xa5f3fc, 0x67e8f9, 0x22d3ee, 0x06b6d4, 0x0891b2, 0x0e7490, 0x155e75, 0x164e63, 0x083344]),
    ("sky", [0xf0f9ff, 0xe0f2fe, 0xbae6fd, 0x7dd3fc, 0x38bdf8, 0x0ea5e9, 0x0284c7, 0x0369a1, 0x075985, 0x0c4a6e, 0x082f49]),
    ("blue", [0xeff6ff, 0xdbeafe, 0xbfdbfe, 0x93c5fd, 0x60a5fa, 0x3b82f6, 0x2563eb, 0x1d4ed8, 0x1e40af, 0x1e3a8a, 0x172554]),
    ("indigo", [0xeef2ff, 0xe0e7ff, 0xc7d2fe, 0xa5b4fc, 0x818cf8, 0x6366f1, 0x4f46e5, 0x4338ca, 0x3730a3, 0x312e81, 0x1e1b4b]),
    ("violet", [0xf5f3ff, 0xede9fe, 0xddd6fe, 0xc4b5fd, 0xa78bfa, 0x8b5cf6, 0x7c3aed, 0x6d28d9, 0x5b21b6, 0x4c1d95, 0x2e1065]),
    ("purple", [0xfaf5ff, 0xf3e8ff, 0xe9d5ff, 0xd8b4fe, 0xc084fc, 0xa855f7, 0x9333ea, 0x7e22ce, 0x6b21a8, 0x581c87, 0x3b0764]),
    ("fuchsia", [0xfdf4ff, 0xfae8ff, 0xf5d0fe, 0xf0abfc, 0xe879f9, 0xd946ef, 0xc026d3, 0xa21caf, 0x86198f, 0x701a75, 0x4a044e]),
    ("pink", [0xfdf2f8, 0xfce7f3, 0xfbcfe8, 0xf9a8d4, 0xf472b6, 0xec4899, 0xdb2777, 0xbe185d, 0x9d174d, 0x831843, 0x500724]),
    ("rose", [0xfff1f2, 0xffe4e6, 0xfecdd3, 0xfda4af, 0xfb7185, 0xf43f5e, 0xe11d48, 0xbe123c, 0x9f1239, 0x881337, 0x4c0519]),
];

/// Material Design (2014) colours: 19 hues at 300, 500 and 700.
#[rustfmt::skip]
const MATERIAL: [(&str, [u32; 3]); 19] = [
    ("Red", [0xe57373, 0xf44336, 0xd32f2f]),
    ("Pink", [0xf06292, 0xe91e63, 0xc2185b]),
    ("Purple", [0xba68c8, 0x9c27b0, 0x7b1fa2]),
    ("Deep Purple", [0x9575cd, 0x673ab7, 0x512da8]),
    ("Indigo", [0x7986cb, 0x3f51b5, 0x303f9f]),
    ("Blue", [0x64b5f6, 0x2196f3, 0x1976d2]),
    ("Light Blue", [0x4fc3f7, 0x03a9f4, 0x0288d1]),
    ("Cyan", [0x4dd0e1, 0x00bcd4, 0x0097a7]),
    ("Teal", [0x4db6ac, 0x009688, 0x00796b]),
    ("Green", [0x81c784, 0x4caf50, 0x388e3c]),
    ("Light Green", [0xaed581, 0x8bc34a, 0x689f38]),
    ("Lime", [0xdce775, 0xcddc39, 0xafb42b]),
    ("Yellow", [0xfff176, 0xffeb3b, 0xfbc02d]),
    ("Amber", [0xffd54f, 0xffc107, 0xffa000]),
    ("Orange", [0xffb74d, 0xff9800, 0xf57c00]),
    ("Deep Orange", [0xff8a65, 0xff5722, 0xe64a19]),
    ("Brown", [0xa1887f, 0x795548, 0x5d4037]),
    ("Grey", [0xe0e0e0, 0x9e9e9e, 0x616161]),
    ("Blue Grey", [0x90a4ae, 0x607d8b, 0x455a64]),
];

/// Apple's system colours (iOS and macOS), light and dark appearance.
#[rustfmt::skip]
const APPLE: [(&str, u32, u32); 19] = [
    ("Red", 0xff3b30, 0xff453a),
    ("Orange", 0xff9500, 0xff9f0a),
    ("Yellow", 0xffcc00, 0xffd60a),
    ("Green", 0x34c759, 0x30d158),
    ("Mint", 0x00c7be, 0x66d4cf),
    ("Teal", 0x30b0c7, 0x40c8e0),
    ("Cyan", 0x32ade6, 0x64d2ff),
    ("Blue", 0x007aff, 0x0a84ff),
    ("Indigo", 0x5856d6, 0x5e5ce6),
    ("Purple", 0xaf52de, 0xbf5af2),
    ("Pink", 0xff2d55, 0xff375f),
    ("Brown", 0xa2845e, 0xac8e68),
    ("Gray", 0x8e8e93, 0x8e8e93),
    ("Gray 2", 0xaeaeb2, 0x636366),
    ("Gray 3", 0xc7c7cc, 0x48484a),
    ("Gray 4", 0xd1d1d6, 0x3a3a3c),
    ("Gray 5", 0xe5e5ea, 0x2c2c2e),
    ("Gray 6", 0xf2f2f7, 0x1c1c1e),
    ("Label", 0x000000, 0xffffff),
];

/// RAL Classic: the most used colours, by number. RAL publishes no sRGB values; these are
/// the usual screen approximations, for picking by name, not for matching paint.
#[rustfmt::skip]
const RAL: [(u16, &str, u32); 129] = [
    (1000, "Green beige", 0xbebd7f), (1001, "Beige", 0xc2b078), (1002, "Sand yellow", 0xc6a664),
    (1003, "Signal yellow", 0xe5be01), (1004, "Golden yellow", 0xcda434), (1005, "Honey yellow", 0xa98307),
    (1006, "Maize yellow", 0xe4a010), (1007, "Daffodil yellow", 0xdc9d00), (1011, "Brown beige", 0x8a6642),
    (1013, "Oyster white", 0xeae6ca), (1014, "Ivory", 0xe1cc4f), (1015, "Light ivory", 0xe6d690),
    (1016, "Sulfur yellow", 0xedff21), (1018, "Zinc yellow", 0xf8f32b), (1021, "Rape yellow", 0xf3da0b),
    (1023, "Traffic yellow", 0xfad201), (1028, "Melon yellow", 0xf4a900),
    (2000, "Yellow orange", 0xed760e), (2001, "Red orange", 0xc93c20), (2002, "Vermilion", 0xcb2821),
    (2003, "Pastel orange", 0xff7514), (2004, "Pure orange", 0xf44611), (2008, "Bright red orange", 0xf75e25),
    (2009, "Traffic orange", 0xf54021), (2010, "Signal orange", 0xd84b20), (2011, "Deep orange", 0xec7c26),
    (3000, "Flame red", 0xaf2b1e), (3001, "Signal red", 0xa52019), (3002, "Carmine red", 0xa2231d),
    (3003, "Ruby red", 0x9b111e), (3004, "Purple red", 0x75151e), (3005, "Wine red", 0x5e2129),
    (3007, "Black red", 0x412227), (3009, "Oxide red", 0x642424), (3011, "Brown red", 0x781f19),
    (3012, "Beige red", 0xc1876b), (3013, "Tomato red", 0xa12312), (3014, "Antique pink", 0xd36e70),
    (3015, "Light pink", 0xea899a), (3016, "Coral red", 0xb32821), (3017, "Rose", 0xe63244),
    (3018, "Strawberry red", 0xd53032), (3020, "Traffic red", 0xcc0605), (3027, "Raspberry red", 0xc51d34),
    (4001, "Red lilac", 0x6d3f5b), (4002, "Red violet", 0x922b3e), (4003, "Heather violet", 0xde4c8a),
    (4004, "Claret violet", 0x641c34), (4005, "Blue lilac", 0x6c4675), (4006, "Traffic purple", 0xa03472),
    (4007, "Purple violet", 0x4a192c), (4008, "Signal violet", 0x924e7d), (4009, "Pastel violet", 0xa18594),
    (5000, "Violet blue", 0x354d73), (5001, "Green blue", 0x1f3438), (5002, "Ultramarine blue", 0x20214f),
    (5003, "Sapphire blue", 0x1d1e33), (5005, "Signal blue", 0x1e2460), (5007, "Brilliant blue", 0x3e5f8a),
    (5010, "Gentian blue", 0x0e294b), (5012, "Light blue", 0x3b83bd), (5013, "Cobalt blue", 0x1e213d),
    (5014, "Pigeon blue", 0x606e8c), (5015, "Sky blue", 0x2271b3), (5017, "Traffic blue", 0x063971),
    (5018, "Turquoise blue", 0x3f888f), (5024, "Pastel blue", 0x5d9b9b),
    (6001, "Emerald green", 0x287233), (6002, "Leaf green", 0x2d572c), (6005, "Moss green", 0x2f4538),
    (6009, "Fir green", 0x31372b), (6011, "Reseda green", 0x587246), (6018, "Yellow green", 0x57a639),
    (6019, "Pastel green", 0xbdecb6), (6021, "Pale green", 0x89ac76), (6024, "Traffic green", 0x308446),
    (6027, "Light green", 0x84c3be), (6029, "Mint green", 0x20603d), (6032, "Signal green", 0x317f43),
    (7001, "Silver grey", 0x8a9597), (7004, "Signal grey", 0x969992), (7011, "Iron grey", 0x434b4d),
    (7015, "Slate grey", 0x434750), (7016, "Anthracite grey", 0x293133), (7021, "Black grey", 0x23282b),
    (7022, "Umbra grey", 0x332f2c), (7024, "Graphite grey", 0x474a51), (7030, "Stone grey", 0x8b8c7a),
    (7032, "Pebble grey", 0xb8b799), (7035, "Light grey", 0xd7d7d7), (7036, "Platinum grey", 0x7f7679),
    (7037, "Dusty grey", 0x7d7f7d), (7038, "Agate grey", 0xb5b8b1), (7039, "Quartz grey", 0x6c6960),
    (7040, "Window grey", 0x9da1aa), (7042, "Traffic grey A", 0x8d948d), (7043, "Traffic grey B", 0x4e5452),
    (7044, "Silk grey", 0xcac4b0), (7045, "Telegrey 1", 0x909090), (7046, "Telegrey 2", 0x82898f),
    (7047, "Telegrey 4", 0xd0d0d0),
    (8001, "Ochre brown", 0x955f20), (8002, "Signal brown", 0x6c3b2a), (8003, "Clay brown", 0x734222),
    (8004, "Copper brown", 0x8e402a), (8007, "Fawn brown", 0x59351f), (8011, "Nut brown", 0x5b3a29),
    (8012, "Red brown", 0x592321), (8014, "Sepia brown", 0x382c1e), (8015, "Chestnut brown", 0x633a34),
    (8016, "Mahogany brown", 0x4c2f27), (8017, "Chocolate brown", 0x45322e), (8019, "Grey brown", 0x403a3a),
    (8022, "Black brown", 0x212121), (8023, "Orange brown", 0xa65e2e), (8024, "Beige brown", 0x79553d),
    (8025, "Pale brown", 0x755c48),
    (9001, "Cream", 0xfdf4e3), (9002, "Grey white", 0xe7ebda), (9003, "Signal white", 0xf4f4f4),
    (9004, "Signal black", 0x282828), (9005, "Jet black", 0x0a0a0a), (9006, "White aluminium", 0xa5a5a5),
    (9007, "Grey aluminium", 0x8f8f8f), (9010, "Pure white", 0xffffff), (9011, "Graphite black", 0x1c1c1c),
    (9016, "Traffic white", 0xf6f6f6), (9017, "Traffic black", 0x1e1e1e), (9018, "Papyrus white", 0xd7d7d7),
];

/// Drift's own palettes: quiet neutrals, earth tones and modern accents.
#[rustfmt::skip]
const NEUTRALS: [(&str, u32); 20] = [
    ("Chalk", 0xf7f5f2), ("Linen", 0xefebe5), ("Bone", 0xe3ded6), ("Putty", 0xd2cbc1),
    ("Greige", 0xb8b0a5), ("Taupe", 0x9a9288), ("Driftwood", 0x7a736b), ("Mole", 0x5c5650),
    ("Umber", 0x3f3b37), ("Soot", 0x26231f),
    ("Frost", 0xf4f6f8), ("Mist", 0xe6eaee), ("Cloud", 0xd3d9df), ("Pewter", 0xb7c0c9),
    ("Steel", 0x98a2ad), ("Slate", 0x778290), ("Storm", 0x5a6472), ("Graphite", 0x414a57),
    ("Gunmetal", 0x2b323c), ("Ink", 0x191e25),
];
#[rustfmt::skip]
const EARTH: [(&str, u32); 12] = [
    ("Terracotta", 0xc96f4a), ("Rust", 0xa65a3a), ("Ochre", 0xd9a066), ("Mustard", 0xb8893b),
    ("Clay", 0x8c6e4e), ("Walnut", 0x6b4f3a), ("Olive", 0x7d8c5c), ("Moss", 0x5e6e4a),
    ("Sage", 0x9aa585), ("Sand", 0xc9b79c), ("Oat", 0xe0d3bc), ("Espresso", 0x4a3b32),
];
#[rustfmt::skip]
const ACCENTS: [(&str, u32); 12] = [
    ("Coral", 0xff5a5f), ("Tangerine", 0xff8a3d), ("Sunflower", 0xffc83d), ("Mint", 0x00b894),
    ("Lagoon", 0x0fa3b1), ("Turquoise", 0x2ec4b6), ("Azure", 0x3a86ff), ("Iris", 0x5b5bd6),
    ("Violet", 0x8e44ef), ("Magenta", 0xe84393), ("Hot pink", 0xff006e), ("Midnight", 0x111827),
];
#[rustfmt::skip]
const PASTELS: [(&str, u32); 10] = [
    ("Blush", 0xf4c7c3), ("Peach", 0xf7d9b9), ("Butter", 0xf9ebb2), ("Pistachio", 0xd5e8c8),
    ("Seafoam", 0xc3e4e0), ("Powder", 0xc6d8f0), ("Lavender", 0xd7cdef), ("Orchid", 0xebc9e0),
    ("Shell", 0xf2e6dc), ("Fog", 0xe4e6ea),
];

/// The colour of an AutoCAD Color Index entry, as Drift reads it from DXF (`drift-io`'s
/// table: 1 to 9 named, 10 to 249 twenty-four hues in five shades, each full and half
/// strength, 250 to 255 greys). 7 (black or white by background) is Drift's Ink: `None`.
pub(crate) fn aci_rgb(index: u8) -> Option<[u8; 3]> {
    const NAMED: [(u8, [u8; 3]); 8] = [
        (1, [255, 0, 0]),
        (2, [255, 255, 0]),
        (3, [0, 255, 0]),
        (4, [0, 255, 255]),
        (5, [0, 0, 255]),
        (6, [255, 0, 255]),
        (8, [128, 128, 128]),
        (9, [192, 192, 192]),
    ];
    match index {
        0 | 7 => None,
        30 => Some([255, 127, 0]),
        250..=255 => {
            let v = [51, 80, 105, 130, 190, 255][usize::from(index - 250)];
            Some([v, v, v])
        }
        1..=9 => NAMED.iter().find(|(i, _)| *i == index).map(|(_, c)| *c),
        _ => {
            let hue = f64::from((index - 10) / 10) * 15.0;
            let value = [1.0, 0.8, 0.6, 0.5, 0.3][usize::from((index % 10) / 2)];
            let saturation = if index.is_multiple_of(2) { 1.0 } else { 0.5 };
            let c = value * saturation;
            let x = c * (1.0 - ((hue / 60.0) % 2.0 - 1.0).abs());
            let (r, g, b) = match (hue / 60.0) as i64 {
                0 => (c, x, 0.0),
                1 => (x, c, 0.0),
                2 => (0.0, c, x),
                3 => (0.0, x, c),
                4 => (x, 0.0, c),
                _ => (c, 0.0, x),
            };
            let m = value - c;
            let byte = |v: f64| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8;
            Some([byte(r), byte(g), byte(b)])
        }
    }
}

fn aci_row(range: impl Iterator<Item = u8>) -> Vec<Swatch> {
    range
        .filter_map(|i| {
            aci_rgb(i).map(|rgb| Swatch {
                rgb,
                name: format!("ACI {i}"),
            })
        })
        .collect()
}

/// Every built-in group, in the order the picker lists them.
pub(crate) fn builtin() -> &'static [Group] {
    static GROUPS: OnceLock<Vec<Group>> = OnceLock::new();
    GROUPS.get_or_init(|| {
        let tailwind = TAILWIND
            .iter()
            .map(|(family, shades)| {
                shades
                    .iter()
                    .zip(TAILWIND_SHADES)
                    .map(|(&hex, shade)| Swatch {
                        rgb: rgb(hex),
                        name: format!("{family}-{shade}"),
                    })
                    .collect()
            })
            .collect();
        // Three hues to a row, each 300, 500, 700.
        let material = MATERIAL
            .chunks(3)
            .map(|hues| {
                hues.iter()
                    .flat_map(|(name, shades)| {
                        shades
                            .iter()
                            .zip(["300", "500", "700"])
                            .map(move |(&hex, s)| Swatch {
                                rgb: rgb(hex),
                                name: format!("{name} {s}"),
                            })
                    })
                    .collect()
            })
            .collect();
        let apple_row = |dark: bool, range: std::ops::Range<usize>| -> Vec<Swatch> {
            APPLE[range]
                .iter()
                .map(|&(name, light, dk)| Swatch {
                    rgb: rgb(if dark { dk } else { light }),
                    name: format!("{name} ({})", if dark { "dark" } else { "light" }),
                })
                .collect()
        };
        let apple = vec![
            apple_row(false, 0..12),
            apple_row(true, 0..12),
            apple_row(false, 12..19),
            apple_row(true, 12..19),
        ];
        // RAL by its first digit: yellows, oranges, reds, violets, blues, greens, greys,
        // browns, whites and blacks.
        let mut ral: Vec<Vec<Swatch>> = Vec::new();
        for &(number, name, hex) in &RAL {
            let swatch = Swatch {
                rgb: rgb(hex),
                name: format!("RAL {number} {name}"),
            };
            match ral.last_mut() {
                Some(row) if row.last().is_some_and(|_| ral_family(row) == number / 1000) => {
                    row.push(swatch);
                }
                _ => ral.push(vec![swatch]),
            }
        }
        let mut aci = vec![aci_row(1..=9)];
        aci.extend((0..24u8).map(|h| aci_row(10 + h * 10..10 + h * 10 + 10)));
        aci.push(aci_row(250..=255));
        vec![
            Group {
                name: "Tailwind",
                about: "Tailwind CSS colors, 50 to 950",
                rows: tailwind,
            },
            Group {
                name: "Material",
                about: "Material Design colors at 300, 500 and 700",
                rows: material,
            },
            Group {
                name: "Apple",
                about: "Apple system colors, light and dark",
                rows: apple,
            },
            Group {
                name: "RAL Classic",
                about: "RAL Classic, screen approximations (RAL publishes no sRGB values)",
                rows: ral,
            },
            Group {
                name: "AutoCAD index",
                about: "The AutoCAD Color Index (ACI), as DWG and DXF files use it; 7 is Ink",
                rows: aci,
            },
            Group {
                name: "Soft neutrals",
                about: "Warm and cool neutrals, light to dark",
                rows: named(&NEUTRALS).chunks(10).map(<[_]>::to_vec).collect(),
            },
            Group {
                name: "Earth tones",
                about: "Muted earth tones",
                rows: vec![named(&EARTH)],
            },
            Group {
                name: "Accents",
                about: "Bright modern accents",
                rows: vec![named(&ACCENTS)],
            },
            Group {
                name: "Pastels",
                about: "Soft pastels",
                rows: vec![named(&PASTELS)],
            },
        ]
    })
}

/// The RAL family (first digit) of a row's colours.
fn ral_family(row: &[Swatch]) -> u16 {
    row.first()
        .and_then(|s| s.name.strip_prefix("RAL "))
        .and_then(|n| n.get(..1))
        .and_then(|d| d.parse().ok())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_are_whole() {
        let groups = builtin();
        let by_name = |n: &str| groups.iter().find(|g| g.name == n).unwrap();
        assert_eq!(by_name("Tailwind").len(), 242);
        assert_eq!(by_name("Material").len(), 57);
        assert_eq!(by_name("Apple").len(), 38);
        assert_eq!(by_name("RAL Classic").len(), RAL.len());
        assert_eq!(by_name("RAL Classic").rows.len(), 9);
        // 255 entries less 7 (Ink).
        assert_eq!(by_name("AutoCAD index").len(), 254);
        assert!(groups.iter().all(|g| g.len() > 0 && !g.about.is_empty()));
        let tw = &by_name("Tailwind").rows;
        assert_eq!(tw[5][5].name, "red-500");
        assert_eq!(tw[5][5].rgb, [0xef, 0x44, 0x44]);
        // No Pantone.
        assert!(groups.iter().all(|g| !g.name.contains("Pantone")));
    }

    #[test]
    fn ral_numbers_rise() {
        assert!(RAL.windows(2).all(|w| w[0].0 < w[1].0));
    }

    /// The AutoCAD group gives back the index it shows when written to DXF.
    #[test]
    fn aci_swatches_round_trip_through_dxf() {
        for i in 1..=255u8 {
            if let Some(c) = aci_rgb(i) {
                let back = drift_io::dxf::aci(drift_core::Rgb(c));
                // Where entries share a colour DXF keeps the lowest index, so compare
                // colours, not numbers.
                assert_eq!(aci_rgb(back), Some(c), "ACI {i} came back as {back}");
            }
        }
    }
}
