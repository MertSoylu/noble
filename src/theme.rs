//! HUD themes. Each theme consists of a background, text, line and three accent colors.

use ratatui::style::{Color, Modifier, Style};

#[derive(Clone, Debug)]
pub struct Theme {
    pub name: &'static str,
    pub label: &'static str,
    /// App background (`Reset` in transparent mode).
    pub bg: Color,
    /// Slightly raised background inside panels.
    pub raised: Color,
    pub fg: Color,
    pub dim: Color,
    /// Frame / line color.
    pub line: Color,
    pub accent: Color,
    pub accent_dim: Color,
    pub accent2: Color,
    pub ok: Color,
    pub warn: Color,
    pub crit: Color,
    pub sel_bg: Color,
    /// Text color on top of the accent background.
    pub on_accent: Color,
}

const fn rgb(hex: u32) -> Color {
    Color::Rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

pub const THEMES: [Theme; 22] = [
    Theme {
        name: "amber",
        label: "Amber",
        bg: rgb(0x0c0a07),
        raised: rgb(0x16120c),
        fg: rgb(0xeadfc8),
        dim: rgb(0x8c7c62),
        line: rgb(0x3d3326),
        accent: rgb(0xffb020),
        accent_dim: rgb(0x7a5412),
        accent2: rgb(0x5fd7d0),
        ok: rgb(0x9bd67a),
        warn: rgb(0xff6a3d),
        crit: rgb(0xe8365f),
        sel_bg: rgb(0x2b2113),
        on_accent: rgb(0x0c0a07),
    },
    Theme {
        name: "ice",
        label: "Ice",
        bg: rgb(0x070b10),
        raised: rgb(0x0d141c),
        fg: rgb(0xd8e7f1),
        dim: rgb(0x6c8596),
        line: rgb(0x223340),
        accent: rgb(0x5ce1e6),
        accent_dim: rgb(0x1d5a60),
        accent2: rgb(0xffb86b),
        ok: rgb(0x7ee081),
        warn: rgb(0xffc857),
        crit: rgb(0xff5c7a),
        sel_bg: rgb(0x10283a),
        on_accent: rgb(0x071014),
    },
    Theme {
        name: "phosphor",
        label: "Phosphor",
        bg: rgb(0x040904),
        raised: rgb(0x0a140a),
        fg: rgb(0xc6f3bd),
        dim: rgb(0x5c8c55),
        line: rgb(0x1d321b),
        accent: rgb(0x7cff6b),
        accent_dim: rgb(0x2d6a27),
        accent2: rgb(0xe8e27a),
        ok: rgb(0x7cff6b),
        warn: rgb(0xe8e27a),
        crit: rgb(0xff6b5e),
        sel_bg: rgb(0x123012),
        on_accent: rgb(0x041004),
    },
    Theme {
        name: "synth",
        label: "Synthwave",
        bg: rgb(0x0d0714),
        raised: rgb(0x160d21),
        fg: rgb(0xecdcf6),
        dim: rgb(0x8b74a2),
        line: rgb(0x33244a),
        accent: rgb(0xff4fd8),
        accent_dim: rgb(0x6d2162),
        accent2: rgb(0x4fe3ff),
        ok: rgb(0x6bffb0),
        warn: rgb(0xffd84f),
        crit: rgb(0xff4f6b),
        sel_bg: rgb(0x2c1340),
        on_accent: rgb(0x12061a),
    },
    Theme {
        name: "catppuccin",
        label: "Catppuccin",
        bg: rgb(0x1e1e2e),
        raised: rgb(0x181825),
        fg: rgb(0xcdd6f4),
        dim: rgb(0x7f849c),
        line: rgb(0x45475a),
        accent: rgb(0xcba6f7),
        accent_dim: rgb(0x6c5a8a),
        accent2: rgb(0x89dceb),
        ok: rgb(0xa6e3a1),
        warn: rgb(0xf9e2af),
        crit: rgb(0xf38ba8),
        sel_bg: rgb(0x313244),
        on_accent: rgb(0x1e1e2e),
    },
    Theme {
        name: "tokyonight",
        label: "Tokyo Night",
        bg: rgb(0x1a1b26),
        raised: rgb(0x16161e),
        fg: rgb(0xc0caf5),
        dim: rgb(0x565f89),
        line: rgb(0x3b4261),
        accent: rgb(0x7aa2f7),
        accent_dim: rgb(0x3d59a1),
        accent2: rgb(0xbb9af7),
        ok: rgb(0x9ece6a),
        warn: rgb(0xe0af68),
        crit: rgb(0xf7768e),
        sel_bg: rgb(0x283457),
        on_accent: rgb(0x1a1b26),
    },
    Theme {
        name: "nord",
        label: "Nord",
        bg: rgb(0x2e3440),
        raised: rgb(0x3b4252),
        fg: rgb(0xeceff4),
        dim: rgb(0x7b88a1),
        line: rgb(0x4c566a),
        accent: rgb(0x88c0d0),
        accent_dim: rgb(0x4c7a8a),
        accent2: rgb(0xb48ead),
        ok: rgb(0xa3be8c),
        warn: rgb(0xebcb8b),
        crit: rgb(0xbf616a),
        sel_bg: rgb(0x434c5e),
        on_accent: rgb(0x2e3440),
    },
    Theme {
        name: "gruvbox",
        label: "Gruvbox",
        bg: rgb(0x282828),
        raised: rgb(0x1d2021),
        fg: rgb(0xebdbb2),
        dim: rgb(0x928374),
        line: rgb(0x504945),
        accent: rgb(0xfabd2f),
        accent_dim: rgb(0x7c6f24),
        accent2: rgb(0x83a598),
        ok: rgb(0xb8bb26),
        warn: rgb(0xfe8019),
        crit: rgb(0xfb4934),
        sel_bg: rgb(0x3c3836),
        on_accent: rgb(0x282828),
    },
    Theme {
        name: "dracula",
        label: "Dracula",
        bg: rgb(0x282a36),
        raised: rgb(0x21222c),
        fg: rgb(0xf8f8f2),
        dim: rgb(0x6272a4),
        line: rgb(0x44475a),
        accent: rgb(0xbd93f9),
        accent_dim: rgb(0x5a4a8a),
        accent2: rgb(0x8be9fd),
        ok: rgb(0x50fa7b),
        warn: rgb(0xf1fa8c),
        crit: rgb(0xff5555),
        sel_bg: rgb(0x3a3c4e),
        on_accent: rgb(0x282a36),
    },
    Theme {
        name: "rosepine",
        label: "Rosé Pine",
        bg: rgb(0x191724),
        raised: rgb(0x1f1d2e),
        fg: rgb(0xe0def4),
        dim: rgb(0x6e6a86),
        line: rgb(0x403d52),
        accent: rgb(0xebbcba),
        accent_dim: rgb(0x7a5c5a),
        accent2: rgb(0xc4a7e7),
        ok: rgb(0x9ccfd8),
        warn: rgb(0xf6c177),
        crit: rgb(0xeb6f92),
        sel_bg: rgb(0x26233a),
        on_accent: rgb(0x191724),
    },
    Theme {
        name: "onedark",
        label: "One Dark",
        bg: rgb(0x282c34),
        raised: rgb(0x21252b),
        fg: rgb(0xabb2bf),
        dim: rgb(0x6c7584),
        line: rgb(0x3e4451),
        accent: rgb(0x61afef),
        accent_dim: rgb(0x2f5d85),
        accent2: rgb(0xc678dd),
        ok: rgb(0x98c379),
        warn: rgb(0xe5c07b),
        crit: rgb(0xe06c75),
        sel_bg: rgb(0x2c313c),
        on_accent: rgb(0x282c34),
    },
    Theme {
        name: "everforest",
        label: "Everforest",
        bg: rgb(0x2d353b),
        raised: rgb(0x272e33),
        fg: rgb(0xd3c6aa),
        dim: rgb(0x859289),
        line: rgb(0x475258),
        accent: rgb(0xa7c080),
        accent_dim: rgb(0x5a6b45),
        accent2: rgb(0x7fbbb3),
        ok: rgb(0xa7c080),
        // #dbbc7f is only 23 CIE76 from the accent (the test needs 25); #deb97f is its nearest shade that passes.
        warn: rgb(0xdeb97f),
        crit: rgb(0xe67e80),
        sel_bg: rgb(0x3d484d),
        on_accent: rgb(0x2d353b),
    },
    Theme {
        name: "kanagawa",
        label: "Kanagawa",
        bg: rgb(0x1f1f28),
        raised: rgb(0x16161d),
        fg: rgb(0xdcd7ba),
        dim: rgb(0x727169),
        line: rgb(0x363646),
        accent: rgb(0x7e9cd8),
        accent_dim: rgb(0x3d4f75),
        accent2: rgb(0xe6c384),
        ok: rgb(0x98bb6c),
        warn: rgb(0xffa066),
        crit: rgb(0xe82424),
        sel_bg: rgb(0x2d4f67),
        on_accent: rgb(0x1f1f28),
    },
    Theme {
        name: "solarized",
        label: "Solarized Dark",
        bg: rgb(0x002b36),
        raised: rgb(0x073642),
        fg: rgb(0x93a1a1),
        dim: rgb(0x586e75),
        line: rgb(0x0f4552),
        accent: rgb(0xb58900),
        accent_dim: rgb(0x5c4a10),
        accent2: rgb(0x2aa198),
        ok: rgb(0x859900),
        warn: rgb(0xcb4b16),
        crit: rgb(0xd33682),
        sel_bg: rgb(0x0a4050),
        on_accent: rgb(0x002b36),
    },
    Theme {
        name: "monokai",
        label: "Monokai",
        bg: rgb(0x272822),
        raised: rgb(0x1e1f1c),
        fg: rgb(0xf8f8f2),
        dim: rgb(0x75715e),
        line: rgb(0x49483e),
        accent: rgb(0xa6e22e),
        accent_dim: rgb(0x55731a),
        accent2: rgb(0x66d9ef),
        ok: rgb(0xa6e22e),
        warn: rgb(0xe6db74),
        crit: rgb(0xf92672),
        sel_bg: rgb(0x3e3d32),
        on_accent: rgb(0x272822),
    },
    Theme {
        name: "github",
        label: "GitHub Dark",
        bg: rgb(0x0d1117),
        raised: rgb(0x161b22),
        fg: rgb(0xc9d1d9),
        dim: rgb(0x8b949e),
        line: rgb(0x30363d),
        accent: rgb(0x58a6ff),
        accent_dim: rgb(0x1f4f8a),
        accent2: rgb(0xd2a8ff),
        ok: rgb(0x3fb950),
        warn: rgb(0xd29922),
        crit: rgb(0xf85149),
        sel_bg: rgb(0x1f2a37),
        on_accent: rgb(0x0d1117),
    },
    Theme {
        name: "mono",
        label: "Mono",
        bg: rgb(0x111111),
        raised: rgb(0x1a1a1a),
        fg: rgb(0xe5e5e5),
        dim: rgb(0x7a7a7a),
        line: rgb(0x333333),
        accent: rgb(0xffffff),
        accent_dim: rgb(0x666666),
        accent2: rgb(0xbbbbbb),
        ok: rgb(0xd0d0d0),
        warn: rgb(0xf0c060),
        crit: rgb(0xff6060),
        sel_bg: rgb(0x262626),
        on_accent: rgb(0x111111),
    },
    Theme {
        name: "latte",
        label: "Catppuccin Latte",
        bg: rgb(0xeff1f5),
        raised: rgb(0xe6e9ef),
        fg: rgb(0x4c4f69),
        dim: rgb(0x8c8fa1),
        line: rgb(0xccd0da),
        accent: rgb(0x8839ef),
        accent_dim: rgb(0xc6a9f5),
        accent2: rgb(0x1e66f5),
        ok: rgb(0x40a02b),
        warn: rgb(0xdf8e1d),
        crit: rgb(0xd20f39),
        sel_bg: rgb(0xdce0e8),
        on_accent: rgb(0xeff1f5),
    },
    Theme {
        name: "solarlight",
        label: "Solarized Light",
        bg: rgb(0xfdf6e3),
        raised: rgb(0xeee8d5),
        fg: rgb(0x586e75),
        dim: rgb(0x829292),
        line: rgb(0xe0d9c3),
        accent: rgb(0x8f6c00),
        accent_dim: rgb(0xe0cc88),
        accent2: rgb(0x268bd2),
        ok: rgb(0x859900),
        warn: rgb(0xcb4b16),
        crit: rgb(0xd33682),
        sel_bg: rgb(0xf5e7b8),
        on_accent: rgb(0xfdf6e3),
    },
    Theme {
        name: "paper",
        label: "Paper",
        bg: rgb(0xfafafa),
        raised: rgb(0xf0f0f0),
        fg: rgb(0x2b2b2b),
        dim: rgb(0x8a8a8a),
        line: rgb(0xdcdcdc),
        accent: rgb(0x1f6feb),
        accent_dim: rgb(0xa8c7fa),
        accent2: rgb(0xd6336c),
        ok: rgb(0x2da44e),
        warn: rgb(0xbf8700),
        crit: rgb(0xcf222e),
        sel_bg: rgb(0xd6e4fb),
        on_accent: rgb(0xffffff),
    },
    Theme {
        name: "ayu",
        label: "Ayu Dark",
        bg: rgb(0x0b0e14),
        raised: rgb(0x0f131a),
        fg: rgb(0xbfbdb6),
        dim: rgb(0x646a72),
        line: rgb(0x1e232b),
        accent: rgb(0xe6b450),
        accent_dim: rgb(0x6b5427),
        accent2: rgb(0x59c2ff),
        ok: rgb(0xaad94c),
        warn: rgb(0xff8f40),
        crit: rgb(0xf07178),
        sel_bg: rgb(0x273747),
        on_accent: rgb(0x0b0e14),
    },
    Theme {
        name: "nightowl",
        label: "Night Owl",
        bg: rgb(0x011627),
        raised: rgb(0x0b2942),
        fg: rgb(0xd6deeb),
        dim: rgb(0x637777),
        line: rgb(0x122d42),
        accent: rgb(0x82aaff),
        accent_dim: rgb(0x2c4a80),
        accent2: rgb(0xc792ea),
        ok: rgb(0xaddb67),
        warn: rgb(0xecc48d),
        crit: rgb(0xef5350),
        sel_bg: rgb(0x1d3b53),
        on_accent: rgb(0x011627),
    },
];

impl Theme {
    /// Finds a theme by name; unknown names fall back to Amber.
    pub fn by_name(name: &str, transparent: bool) -> Theme {
        let mut theme = THEMES.iter().find(|t| t.name.eq_ignore_ascii_case(name.trim())).unwrap_or(&THEMES[0]).clone();
        if transparent {
            theme.bg = Color::Reset;
            theme.raised = Color::Reset;
        }
        theme
    }

    pub fn base(&self) -> Style {
        Style::default().fg(self.fg).bg(self.bg)
    }
    pub fn text(&self) -> Style {
        Style::default().fg(self.fg)
    }
    pub fn dim(&self) -> Style {
        Style::default().fg(self.dim)
    }
    /// Quiet text color that reaches 3:1 WCAG contrast on `bg`: keeps `self.dim` on `self.bg` (so
    /// unselected dim text keeps the theme's own shade) and whenever `self.dim` already passes on `bg`,
    /// otherwise mixes it toward `self.fg` only as far as needed. Returns `self.dim` for non-RGB
    /// backgrounds (transparent mode).
    pub fn dim_color_on(&self, bg: Color) -> Color {
        if bg == self.bg {
            return self.dim;
        }
        let Some(r) = contrast_rgb(self.dim, bg) else { return self.dim };
        if r >= 3.0 {
            return self.dim;
        }
        let (mut lo, mut hi) = (0.0f64, 1.0f64);
        for _ in 0..10 {
            let mid = (lo + hi) * 0.5;
            let c = Theme::mix(self.dim, self.fg, mid);
            if contrast_rgb(c, bg).is_some_and(|ratio| ratio >= 3.0) {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        Theme::mix(self.dim, self.fg, hi)
    }
    /// Quiet text style on `bg`, reaching at least 3:1 contrast against `bg`.
    pub fn dim_on(&self, bg: Color) -> Style {
        Style::default().fg(self.dim_color_on(bg)).bg(bg)
    }
    pub fn line(&self) -> Style {
        Style::default().fg(self.line)
    }
    pub fn accent(&self) -> Style {
        Style::default().fg(self.accent)
    }
    pub fn accent_bold(&self) -> Style {
        Style::default().fg(self.accent).add_modifier(Modifier::BOLD)
    }
    pub fn accent2(&self) -> Style {
        Style::default().fg(self.accent2)
    }
    pub fn chip(&self) -> Style {
        Style::default().fg(self.on_accent).bg(self.accent).add_modifier(Modifier::BOLD)
    }
    pub fn selected(&self) -> Style {
        Style::default().bg(self.sel_bg)
    }

    /// Background of the selected row in a main list (Home projects): a clearer tint than `sel_bg`,
    /// still weaker than `hover` so a hovered row stays distinct.
    pub fn sel_strong(&self) -> Color {
        match self.bg {
            Color::Rgb(..) => Theme::mix(self.sel_bg, self.accent, 0.10),
            _ => self.sel_bg,
        }
    }

    /// Background of a clickable item while it is hovered.
    pub fn hover(&self) -> Color {
        match self.bg {
            Color::Rgb(..) => Theme::mix(self.sel_bg, self.accent, 0.22),
            _ => self.sel_bg,
        }
    }

    /// Color by fill level: normal → warning (from 75%) → critical (from 90%). A disk, quota or core that is merely busy
    /// keeps the normal color, so the warning colors mean something when they show.
    pub fn level(&self, pct: f64) -> Color {
        if pct >= 90.0 {
            self.crit
        } else if pct >= 75.0 {
            self.warn
        } else {
            self.accent
        }
    }

    /// Linear blend between two colors (RGB colors only).
    pub fn mix(a: Color, b: Color, t: f64) -> Color {
        match (a, b) {
            (Color::Rgb(r1, g1, b1), Color::Rgb(r2, g2, b2)) => {
                let t = t.clamp(0.0, 1.0);
                let l = |x: u8, y: u8| (x as f64 + (y as f64 - x as f64) * t).round() as u8;
                Color::Rgb(l(r1, r2), l(g1, g2), l(b1, b2))
            }
            _ => {
                if t < 0.5 {
                    a
                } else {
                    b
                }
            }
        }
    }
}

/// The ordered list of theme names.
pub fn theme_names() -> Vec<&'static str> {
    THEMES.iter().map(|t| t.name).collect()
}

/// The next theme name (wraps around).
pub fn next_theme(current: &str) -> &'static str {
    let idx = THEMES.iter().position(|t| t.name == current).unwrap_or(0);
    THEMES[(idx + 1) % THEMES.len()].name
}

/// Color scheme of the terminal panes: background, text and 16 ANSI colors,
/// independent of the UI theme. Built-ins + the ones read from Windows Terminal (`crate::wt`).
#[derive(Clone, Debug, PartialEq)]
pub struct TermScheme {
    /// The id used in the config ("dark-plus", "windows-terminal", "wt:My scheme").
    pub name: String,
    pub label: String,
    pub bg: Color,
    pub fg: Color,
    /// ANSI 0–15: black, red, green, yellow, blue, magenta, cyan, white; then the bright ones.
    pub ansi: [Color; 16],
}

/// The id of the "follow the UI theme" option.
pub const FOLLOW_THEME: &str = "theme";
/// The option that follows the default (PowerShell) profile's scheme in Windows Terminal.
pub const WINDOWS_TERMINAL: &str = "windows-terminal";

type SchemeRow = (&'static str, &'static str, u32, u32, [u32; 16]);

/// Schemes that ship with Windows Terminal (same values) + NOBLE's own grays.
const BUILTIN_SCHEMES: [SchemeRow; 14] = [
    ("campbell", "Campbell", 0x0c0c0c, 0xcccccc, CAMPBELL),
    ("campbell-powershell", "Campbell Powershell", 0x012456, 0xcccccc, CAMPBELL),
    (
        "vintage",
        "Vintage",
        0x000000,
        0xc0c0c0,
        [
            0x000000, 0x800000, 0x008000, 0x808000, 0x000080, 0x800080, 0x008080, 0xc0c0c0, 0x808080, 0xff0000,
            0x00ff00, 0xffff00, 0x0000ff, 0xff00ff, 0x00ffff, 0xffffff,
        ],
    ),
    (
        "one-half-dark",
        "One Half Dark",
        0x282c34,
        0xdcdfe4,
        [
            0x282c34, 0xe06c75, 0x98c379, 0xe5c07b, 0x61afef, 0xc678dd, 0x56b6c2, 0xdcdfe4, 0x5a6374, 0xe06c75,
            0x98c379, 0xe5c07b, 0x61afef, 0xc678dd, 0x56b6c2, 0xdcdfe4,
        ],
    ),
    (
        "one-half-light",
        "One Half Light",
        0xfafafa,
        0x383a42,
        [
            0x383a42, 0xe45649, 0x50a14f, 0xc18301, 0x0184bc, 0xa626a4, 0x0997b3, 0xfafafa, 0x4f525d, 0xdf6c75,
            0x98c379, 0xe4c07a, 0x61afef, 0xc577dd, 0x56b5c1, 0xffffff,
        ],
    ),
    ("solarized-dark", "Solarized Dark", 0x002b36, 0x839496, SOLARIZED),
    ("solarized-light", "Solarized Light", 0xfdf6e3, 0x657b83, SOLARIZED),
    ("tango-dark", "Tango Dark", 0x000000, 0xd3d7cf, TANGO),
    ("tango-light", "Tango Light", 0xffffff, 0x555753, TANGO),
    (
        "dark-plus",
        "Dark+",
        0x1e1e1e,
        0xcccccc,
        [
            0x000000, 0xcd3131, 0x0dbc79, 0xe5e510, 0x2472c8, 0xbc3fbc, 0x11a8cd, 0xe5e5e5, 0x666666, 0xf14c4c,
            0x23d18b, 0xf5f543, 0x3b8eea, 0xd670d6, 0x29b8db, 0xe5e5e5,
        ],
    ),
    (
        "cga",
        "CGA",
        0x000000,
        0xaaaaaa,
        [
            0x000000, 0xaa0000, 0x00aa00, 0xaa5500, 0x0000aa, 0xaa00aa, 0x00aaaa, 0xaaaaaa, 0x555555, 0xff5555,
            0x55ff55, 0xffff55, 0x5555ff, 0xff55ff, 0x55ffff, 0xffffff,
        ],
    ),
    // Whites become dark gray so "white" text does not disappear on a gray background.
    (
        "light-gray",
        "Light Gray",
        0xc8c8c8,
        0x1e1e1e,
        [
            0x1e1e1e, 0xa3261b, 0x2e6b28, 0x7a5200, 0x234f9a, 0x76288c, 0x11636e, 0x4d4d4d, 0x5e5e5e, 0xbf3a2e,
            0x3a7f33, 0x8f6400, 0x2f63bd, 0x8c3fa8, 0x1a7581, 0x141414,
        ],
    ),
    (
        "graphite",
        "Graphite",
        0x2b2d30,
        0xd4d6d9,
        [
            0x3a3d41, 0xe06c6c, 0x98c379, 0xe5c07b, 0x6fa8e8, 0xc678dd, 0x56b6c2, 0xc8cacd, 0x6b6f75, 0xf08585,
            0xb1d88f, 0xf0d08e, 0x8cbcf2, 0xd694e6, 0x74cad4, 0xf2f3f4,
        ],
    ),
    (
        "paper",
        "Paper",
        0xfafafa,
        0x24292f,
        [
            0x24292f, 0xcf222e, 0x116329, 0x7d4e00, 0x0969da, 0x8250df, 0x1b7c83, 0x6e7781, 0x57606a, 0xa40e26,
            0x1a7f37, 0x633c01, 0x218bff, 0xa475f9, 0x3192aa, 0x2b2b2b,
        ],
    ),
];

/// The Campbell palette (Windows Terminal's default); `term::colors` reports it when the outer terminal's own is in use.
pub const CAMPBELL: [u32; 16] = [
    0x0c0c0c, 0xc50f1f, 0x13a10e, 0xc19c00, 0x0037da, 0x881798, 0x3a96dd, 0xcccccc, 0x767676, 0xe74856, 0x16c60c,
    0xf9f1a5, 0x3b78ff, 0xb4009e, 0x61d6d6, 0xf2f2f2,
];
const SOLARIZED: [u32; 16] = [
    0x002b36, 0xdc322f, 0x859900, 0xb58900, 0x268bd2, 0xd33682, 0x2aa198, 0xeee8d5, 0x073642, 0xcb4b16, 0x586e75,
    0x657b83, 0x839496, 0x6c71c4, 0x93a1a1, 0xfdf6e3,
];
const TANGO: [u32; 16] = [
    0x000000, 0xcc0000, 0x4e9a06, 0xc4a000, 0x3465a4, 0x75507b, 0x06989a, 0xd3d7cf, 0x555753, 0xef2929, 0x8ae234,
    0xfce94f, 0x729fcf, 0xad7fa8, 0x34e2e2, 0xeeeeec,
];

/// The built-in schemes.
pub fn builtin_schemes() -> Vec<TermScheme> {
    BUILTIN_SCHEMES
        .iter()
        .map(|(name, label, bg, fg, ansi)| TermScheme {
            name: name.to_string(),
            label: label.to_string(),
            bg: rgb(*bg),
            fg: rgb(*fg),
            ansi: ansi.map(rgb),
        })
        .collect()
}

/// Searches the scheme list by name; the display names used in Windows Terminal
/// ("Dark+", "Campbell Powershell") are accepted too.
pub fn find_scheme<'a>(list: &'a [TermScheme], name: &str) -> Option<&'a TermScheme> {
    let n = name.trim();
    list.iter()
        .find(|s| s.name.eq_ignore_ascii_case(n))
        .or_else(|| list.iter().find(|s| s.label.eq_ignore_ascii_case(n)))
}

/// "#rrggbb" or "rrggbb" → color.
pub fn parse_hex(text: &str) -> Option<Color> {
    let h = text.trim().trim_start_matches('#');
    if h.len() != 6 {
        return None;
    }
    u32::from_str_radix(h, 16).ok().map(rgb)
}

/// Resolved colors for drawing panes.
#[derive(Clone, Debug, PartialEq)]
pub struct TermPalette {
    pub bg: Color,
    pub fg: Color,
    /// `None`: ANSI colors are left to the outer terminal's palette (theme mode).
    pub ansi: Option<[Color; 16]>,
    pub sel_bg: Color,
    pub match_bg: Color,
}

impl TermPalette {
    /// The config's scheme + optional background/text color. An unknown scheme
    /// name or an invalid color silently falls back to the theme.
    pub fn resolve(
        schemes: &[TermScheme],
        scheme: &str,
        background: &str,
        foreground: &str,
        th: &Theme,
    ) -> TermPalette {
        let mut pal = match find_scheme(schemes, scheme) {
            Some(s) => TermPalette {
                bg: s.bg,
                fg: s.fg,
                ansi: Some(s.ansi),
                sel_bg: Theme::mix(s.bg, th.accent, 0.3),
                match_bg: Theme::mix(s.bg, th.accent, 0.45),
            },
            None => TermPalette {
                bg: th.bg,
                fg: th.fg,
                ansi: None,
                sel_bg: Theme::mix(th.accent_dim, th.bg, 0.2),
                match_bg: Theme::mix(th.accent_dim, th.bg, 0.45),
            },
        };
        if let Some(bg) = parse_hex(background) {
            pal.bg = bg;
            pal.sel_bg = Theme::mix(bg, th.accent, 0.3);
            pal.match_bg = Theme::mix(bg, th.accent, 0.45);
        }
        if let Some(fg) = parse_hex(foreground) {
            pal.fg = fg;
        }
        pal
    }

    /// Turns a vt100 color into a drawing color; `default` is the background/text default.
    pub fn color(&self, c: crate::vt100::Color, default: Color) -> Color {
        match c {
            crate::vt100::Color::Default => default,
            crate::vt100::Color::Idx(i) if i < 16 => self.ansi.map(|a| a[i as usize]).unwrap_or(Color::Indexed(i)),
            crate::vt100::Color::Idx(i) => Color::Indexed(i),
            crate::vt100::Color::Rgb(r, g, b) => Color::Rgb(r, g, b),
        }
    }
}

/// WCAG 2.x relative luminance of an RGB color.
fn luminance_rgb(c: Color) -> Option<f64> {
    let Color::Rgb(r, g, b) = c else { return None };
    let lin = |v: u8| {
        let s = v as f64 / 255.0;
        if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
    };
    Some(0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b))
}

/// WCAG contrast ratio (1.0 ..= 21.0) of two RGB colors.
fn contrast_rgb(a: Color, b: Color) -> Option<f64> {
    let (la, lb) = (luminance_rgb(a)?, luminance_rgb(b)?);
    Some((la.max(lb) + 0.05) / (la.min(lb) + 0.05))
}

/// The xterm 256-color index nearest to an RGB color: the 6×6×6 cube (16–231) or the gray ramp (232–255),
/// whichever is closer. Used where the terminal has no truecolor (`ui::to_256_colors`).
pub fn rgb_to_256(r: u8, g: u8, b: u8) -> u8 {
    const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
    let nearest =
        |v: u8| LEVELS.iter().enumerate().min_by_key(|(_, l)| (**l as i32 - v as i32).abs()).map_or(0, |(i, _)| i);
    let (ri, gi, bi) = (nearest(r), nearest(g), nearest(b));
    let cube = (LEVELS[ri], LEVELS[gi], LEVELS[bi]);
    let avg = (r as u32 + g as u32 + b as u32) / 3;
    let gray_i = ((avg.saturating_sub(8) + 5) / 10).min(23) as u8;
    let gray = 8 + 10 * gray_i;
    let dist = |(cr, cg, cb): (u8, u8, u8)| {
        let d = |a: u8, b: u8| (a as i32 - b as i32).pow(2);
        d(cr, r) + d(cg, g) + d(cb, b)
    };
    if dist((gray, gray, gray)) < dist(cube) { 232 + gray_i } else { 16 + 36 * ri as u8 + 6 * gi as u8 + bi as u8 }
}

#[cfg(test)]
mod term_tests {
    use super::*;

    #[test]
    fn palettes_resolve() {
        let th = Theme::by_name("amber", false);
        let list = builtin_schemes();
        let follow = TermPalette::resolve(&list, FOLLOW_THEME, "", "", &th);
        assert_eq!((follow.bg, follow.fg, follow.ansi), (th.bg, th.fg, None));
        assert_eq!(follow.color(crate::vt100::Color::Idx(1), th.fg), Color::Indexed(1));
        let gray = TermPalette::resolve(&list, "Light-Gray", "", "", &th);
        assert_eq!(gray.bg, rgb(0xc8c8c8));
        assert_eq!(gray.color(crate::vt100::Color::Idx(1), gray.fg), rgb(0xa3261b));
        assert_eq!(gray.color(crate::vt100::Color::Idx(200), gray.fg), Color::Indexed(200));
        let custom = TermPalette::resolve(&list, "light-gray", "#d0d0d0", "112233", &th);
        assert_eq!((custom.bg, custom.fg), (rgb(0xd0d0d0), rgb(0x112233)));
        assert_eq!(TermPalette::resolve(&list, "bogus", "nope", "", &th).bg, th.bg);
        assert_eq!(parse_hex("#abc"), None);
        // Also found by the display name used in Windows Terminal.
        assert_eq!(find_scheme(&list, "Dark+").map(|s| s.name.as_str()), Some("dark-plus"));
        assert_eq!(find_scheme(&list, "campbell powershell").map(|s| s.bg), Some(rgb(0x012456)));
    }
}

#[cfg(test)]
mod contrast_tests {
    use super::*;

    /// WCAG 2.x relative luminance of an RGB color.
    fn luminance(c: Color) -> f64 {
        let Color::Rgb(r, g, b) = c else { panic!("theme colors must be RGB: {c:?}") };
        let lin = |v: u8| {
            let s = v as f64 / 255.0;
            if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
    }

    /// WCAG contrast ratio (1.0 ..= 21.0).
    fn contrast(a: Color, b: Color) -> f64 {
        let (la, lb) = (luminance(a), luminance(b));
        (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
    }

    /// Pairs below threshold that are kept on purpose (theme, pair). An entry that starts passing must be
    /// removed, so the list only ever shrinks.
    /// All current entries are near misses (dim ≥ 2.7, text ≥ 4.2) that keep the original palette colors of
    /// the scheme the theme is named after.
    const ALLOWED: &[(&str, &str)] = &[
        ("tokyonight", "dim/bg"),    // 2.76, Tokyo Night comment color
        ("solarized", "dim/bg"),     // 2.79, Solarized base01
        ("solarized", "fg/sel_bg"),  // 4.22, Solarized base1 on the selection
        ("latte", "dim/bg"),         // 2.83, Catppuccin Latte overlay1
        ("solarlight", "fg/sel_bg"), // 4.36, Solarized base01 on selection
        ("paper", "accent/bg"),      // 4.44, GitHub-style blue
    ];

    /// Foreground/background pairs the UI draws, with their minimum ratio: body text, dim text (3:1, used
    /// for secondary labels), quiet text on raised/selected backgrounds (`dim_color_on`), accent text, text
    /// on the selection row, and chips (`on_accent` on `accent`).
    /// Glyphs and marks need 3:1 (WCAG non-text contrast): the error color (the hovered close button's
    /// chip) and `accent2` (search marks on the position bar).
    fn pairs(t: &Theme) -> [(&'static str, Color, Color, f64); 10] {
        [
            ("fg/bg", t.fg, t.bg, 4.5),
            ("dim/bg", t.dim, t.bg, 3.0),
            ("dim_on/sel_bg", t.dim_color_on(t.sel_bg), t.sel_bg, 3.0),
            ("dim_on/raised", t.dim_color_on(t.raised), t.raised, 3.0),
            ("dim_on/sel_strong", t.dim_color_on(t.sel_strong()), t.sel_strong(), 3.0),
            ("accent/bg", t.accent, t.bg, 4.5),
            ("fg/sel_bg", t.fg, t.sel_bg, 4.5),
            ("on_accent/accent", t.on_accent, t.accent, 4.5),
            ("crit/bg", t.crit, t.bg, 3.0),
            ("accent2/bg", t.accent2, t.bg, 3.0),
        ]
    }

    /// Popups and striped tables draw unselected rows on `raised` and the selected row on `sel_bg`, so the
    /// two backgrounds must read as distinct colors in truecolor and stay separate indices in 256-color mode.
    #[test]
    fn sel_bg_and_raised_are_distinguishable() {
        let mut failures = Vec::new();
        for t in THEMES.iter() {
            let de = delta_e2000(t.sel_bg, t.raised);
            if de < 2.0 {
                failures.push(format!(
                    "{}: sel_bg {} vs raised {} ΔE2000 {de:.2} < 2.0",
                    t.name,
                    hex(t.sel_bg),
                    hex(t.raised)
                ));
            }
            let (Color::Rgb(sr, sg, sb), Color::Rgb(rr, rg, rb)) = (t.sel_bg, t.raised) else {
                panic!("theme colors must be RGB");
            };
            let (si, ri) = (rgb_to_256(sr, sg, sb), rgb_to_256(rr, rg, rb));
            if si == ri {
                failures.push(format!(
                    "{}: sel_bg {} and raised {} both map to 256-color index {si}",
                    t.name,
                    hex(t.sel_bg),
                    hex(t.raised)
                ));
            }
        }
        assert!(failures.is_empty(), "selection highlight blends into raised:\n{}", failures.join("\n"));
    }

    /// `dim_color_on` keeps the theme's own `dim` color on `bg` and wherever it already passes 3:1,
    /// lifts low-contrast pairs toward `fg` only as far as needed, and falls back to `dim` on `Reset`.
    #[test]
    fn dim_color_on_lifts_only_where_needed() {
        let amber = Theme::by_name("amber", false);
        assert_eq!(amber.dim_color_on(amber.bg), amber.dim);
        assert_eq!(amber.dim_color_on(amber.sel_bg), amber.dim, "Amber already passes on sel_bg");
        assert_eq!(amber.dim_color_on(Color::Reset), amber.dim, "transparent keeps dim");
        for name in ["kanagawa", "tokyonight", "solarized", "latte"] {
            let t = Theme::by_name(name, false);
            assert_eq!(t.dim_color_on(t.bg), t.dim, "{name}: unselected dim text stays unchanged");
            assert_ne!(t.dim_color_on(t.sel_bg), t.dim, "{name}: lifted on sel_bg");
            assert!(contrast(t.dim_color_on(t.sel_bg), t.sel_bg) >= 3.0, "{name}");
            assert!(contrast(t.dim_color_on(t.raised), t.raised) >= 3.0, "{name}");
        }
    }

    /// The Home selected row (`sel_strong`): the bold project name (accent; kanagawa's accent is already
    /// near 3:1 on `sel_bg`) and the branch and time (fg; the Solarized pair is an allowed near miss on `sel_bg`
    /// already) stay readable on the stronger tint.
    #[test]
    fn strong_selection_stays_readable() {
        let mut failures = Vec::new();
        for t in THEMES.iter() {
            let bg = t.sel_strong();
            for (pair, fg, min) in [("accent", t.accent, 2.7), ("fg", t.fg, 3.8)] {
                let r = contrast(fg, bg);
                if r < min {
                    failures.push(format!("{} {pair}/sel_strong {r:.2}", t.name));
                }
            }
        }
        assert!(failures.is_empty(), "{failures:#?}");
    }

    #[test]
    fn theme_contrast_meets_wcag() {
        let mut failures = Vec::new();
        let mut stale = Vec::new();
        for t in THEMES.iter() {
            for (pair, fg, bg, min) in pairs(t) {
                let ratio = contrast(fg, bg);
                let allowed = ALLOWED.contains(&(t.name, pair));
                if ratio < min {
                    println!("{:<12} {:<18} {ratio:>5.2} (min {min})", t.name, pair);
                    if !allowed {
                        failures.push(format!("{} {pair} {ratio:.2} < {min}", t.name));
                    }
                } else if allowed {
                    stale.push(format!("{} {pair} now {ratio:.2}", t.name));
                }
            }
        }
        assert!(failures.is_empty(), "contrast below threshold:\n{}", failures.join("\n"));
        assert!(stale.is_empty(), "allow-list entries that now pass (remove them):\n{}", stale.join("\n"));
    }

    /// `warn` (changed files, bars from 60%) and `crit` (bars from 85%) must read as two colors, and `warn` must stay
    /// apart from the accent: CIEDE2000 of at least 18 and 12. A 64% bar and a 95% one looked alike before.
    #[test]
    fn warn_and_crit_are_distinguishable() {
        let mut failures = Vec::new();
        for t in THEMES.iter() {
            let (warn, crit, accent) = (hex(t.warn), hex(t.crit), hex(t.accent));
            let wc = delta_e2000(t.warn, t.crit);
            if wc < 18.0 {
                failures.push(format!("{}: warn {warn} vs crit {crit} ΔE2000 {wc:.1} < 18.0", t.name));
            }
            let wa = delta_e2000(t.warn, t.accent);
            if wa < 12.0 {
                failures.push(format!("{}: warn {warn} vs accent {accent} ΔE2000 {wa:.1} < 12.0", t.name));
            }
        }
        assert!(failures.is_empty(), "warn too close to crit or accent:\n{}", failures.join("\n"));
    }

    /// "#rrggbb" of an RGB color.
    fn hex(c: Color) -> String {
        let Color::Rgb(r, g, b) = c else { panic!("theme colors must be RGB: {c:?}") };
        format!("#{r:02x}{g:02x}{b:02x}")
    }

    /// CIE L*a*b* (D65) of an sRGB color.
    fn lab(c: Color) -> [f64; 3] {
        let Color::Rgb(r, g, b) = c else { panic!("theme colors must be RGB: {c:?}") };
        let lin = |v: u8| {
            let s = v as f64 / 255.0;
            if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
        };
        let (r, g, b) = (lin(r), lin(g), lin(b));
        let x = (0.4124 * r + 0.3576 * g + 0.1805 * b) / 0.95047;
        let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        let z = (0.0193 * r + 0.1192 * g + 0.9505 * b) / 1.08883;
        let f = |t: f64| if t > 216.0 / 24389.0 { t.cbrt() } else { (24389.0 / 27.0 * t + 16.0) / 116.0 };
        let (fx, fy, fz) = (f(x), f(y), f(z));
        [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
    }

    /// CIE76 color difference (Euclidean distance in L*a*b*).
    fn delta_e76(a: Color, b: Color) -> f64 {
        let (la, lb) = (lab(a), lab(b));
        ((la[0] - lb[0]).powi(2) + (la[1] - lb[1]).powi(2) + (la[2] - lb[2]).powi(2)).sqrt()
    }

    /// CIEDE2000 color difference (Sharma, Wu and Dalal, 2005) of two L*a*b* colors; kL = kC = kH = 1.
    fn delta_e2000_lab([l1, a1, b1]: [f64; 3], [l2, a2, b2]: [f64; 3]) -> f64 {
        let cbar = (a1.hypot(b1) + a2.hypot(b2)) / 2.0;
        // G stretches a* for low chroma, so grays and near-grays compare as the eye sees them.
        let g = 0.5 * (1.0 - (cbar.powi(7) / (cbar.powi(7) + 25f64.powi(7))).sqrt());
        let (a1p, a2p) = ((1.0 + g) * a1, (1.0 + g) * a2);
        let (c1p, c2p) = (a1p.hypot(b1), a2p.hypot(b2));
        // Hue angles in degrees, 0 to 360 (0 for a neutral color).
        let hue =
            |ap: f64, bp: f64| if ap == 0.0 && bp == 0.0 { 0.0 } else { bp.atan2(ap).to_degrees().rem_euclid(360.0) };
        let (h1p, h2p) = (hue(a1p, b1), hue(a2p, b2));
        let dhp_angle = if c1p * c2p == 0.0 {
            0.0
        } else if (h2p - h1p).abs() <= 180.0 {
            h2p - h1p
        } else if h2p - h1p > 180.0 {
            h2p - h1p - 360.0
        } else {
            h2p - h1p + 360.0
        };
        let dhp = 2.0 * (c1p * c2p).sqrt() * (dhp_angle / 2.0).to_radians().sin();
        let hbarp = if c1p * c2p == 0.0 {
            h1p + h2p
        } else if (h1p - h2p).abs() <= 180.0 {
            (h1p + h2p) / 2.0
        } else if h1p + h2p < 360.0 {
            (h1p + h2p + 360.0) / 2.0
        } else {
            (h1p + h2p - 360.0) / 2.0
        };
        let lbar = (l1 + l2) / 2.0;
        let cbarp = (c1p + c2p) / 2.0;
        let t = 1.0 - 0.17 * (hbarp - 30.0).to_radians().cos()
            + 0.24 * (2.0 * hbarp).to_radians().cos()
            + 0.32 * (3.0 * hbarp + 6.0).to_radians().cos()
            - 0.20 * (4.0 * hbarp - 63.0).to_radians().cos();
        let d_theta = 30.0 * (-((hbarp - 275.0) / 25.0).powi(2)).exp();
        let rc = 2.0 * (cbarp.powi(7) / (cbarp.powi(7) + 25f64.powi(7))).sqrt();
        let sl = 1.0 + 0.015 * (lbar - 50.0).powi(2) / (20.0 + (lbar - 50.0).powi(2)).sqrt();
        let sc = 1.0 + 0.045 * cbarp;
        let sh = 1.0 + 0.015 * cbarp * t;
        let rt = -(2.0 * d_theta).to_radians().sin() * rc;
        let (dl, dc) = (l2 - l1, c2p - c1p);
        ((dl / sl).powi(2) + (dc / sc).powi(2) + (dhp / sh).powi(2) + rt * (dc / sc) * (dhp / sh)).sqrt()
    }

    /// CIEDE2000 color difference of two RGB colors.
    fn delta_e2000(a: Color, b: Color) -> f64 {
        delta_e2000_lab(lab(a), lab(b))
    }

    /// The CIEDE2000 helper matches the published test pairs of Sharma, Wu and Dalal (2005) and the values the
    /// warn/crit rule was checked with (tolerance 0.3).
    #[test]
    fn delta_e2000_matches_reference_values() {
        for (p, q, want) in [
            ([50.0, 2.6772, -79.7751], [50.0, 0.0, -82.7485], 2.0425),
            ([50.0, 3.1571, -77.2803], [50.0, 0.0, -82.7485], 2.8615),
            ([50.0, 2.8361, -74.0200], [50.0, 0.0, -82.7485], 3.4412),
        ] {
            let got = delta_e2000_lab(p, q);
            assert!((got - want).abs() < 1e-3, "{p:?} vs {q:?}: {got:.4}, want {want}");
        }
        for (a, b, want) in [
            ("#ff6a3d", "#ff4f4f", 10.4),
            ("#ff6a3d", "#e8365f", 21.1),
            ("#fe8019", "#fb4934", 18.2),
            ("#cb4b16", "#d33682", 31.4),
            ("#dbbc7f", "#e67e80", 31.5),
        ] {
            let got = delta_e2000(parse_hex(a).unwrap(), parse_hex(b).unwrap());
            assert!((got - want).abs() <= 0.3, "{a} vs {b}: ΔE2000 {got:.2}, want {want}");
        }
    }

    /// `accent` (the active choice, e.g. the current branch) and `warn` (changed files, near-full bars) must
    /// look different: git's "changed" state would otherwise blend into the accent color.
    #[test]
    fn accent_and_warn_are_distinct() {
        let mut failures = Vec::new();
        for t in THEMES.iter() {
            let de = delta_e76(t.accent, t.warn);
            if de < 25.0 {
                failures.push(format!("{} accent/warn ΔE76 {de:.1} < 25", t.name));
            }
        }
        assert!(failures.is_empty(), "accent and warn too similar:\n{}", failures.join("\n"));
    }
}
