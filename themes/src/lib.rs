//! Studio design tokens, theme palettes, typography scale, and Material 3 elevation system.

pub mod metrics;
pub mod typography;

pub use metrics::*;
pub use typography::*;

use ui_core::Color;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeMode {
    #[default]
    Dark,
    StudioGraphite,
    Light,
    /// Calm blue-black workspace with a warm copper accent.
    MidnightGraphite,
    /// Warm natural charcoal workspace with sunlit honey-amber accent and sage status.
    WarmEspresso,
    /// Warm light paper surfaces for daylight work.
    WarmPaper,
}

impl ThemeMode {
    pub const fn is_dark(self) -> bool {
        !matches!(self, ThemeMode::Light | ThemeMode::WarmPaper)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThemePalette {
    pub canvas: Color,        // Surface Level 0 (Deepest background)
    pub surface: Color,       // Surface Level 1 (Panel backgrounds)
    pub elevated: Color,      // Surface Level 2 (Cards, popovers, dropdowns)
    pub elevated_high: Color, // Surface Level 3 (Highest modals, tooltips)
    pub border: Color,        // Dividers, panel outlines
    pub text: Color,          // Primary readable text (≥7:1 contrast)
    pub text_muted: Color,    // Secondary text
    pub accent: Color,        // Primary brand/focus accent
    pub accent_hover: Color,  // Interactive hover state
    pub danger: Color,        // Destructive actions, errors
    pub success: Color,       // Verification passes, ready status
    pub warning: Color,       // Warnings, running jobs
}

impl ThemePalette {
    /// Warm charcoal workspace: neutral surfaces and copper accents, not blue-tinted panels.
    pub const fn dark() -> Self {
        Self {
            canvas: Color::rgb(16, 18, 19),
            surface: Color::rgb(25, 27, 28),
            elevated: Color::rgb(36, 39, 40),
            elevated_high: Color::rgb(49, 52, 53),
            border: Color::rgb(65, 69, 70),
            text: Color::rgb(242, 239, 232),
            text_muted: Color::rgb(168, 172, 171),
            accent: Color::rgb(221, 170, 104),
            accent_hover: Color::rgb(239, 191, 126),
            danger: Color::rgb(222, 102, 95),
            success: Color::rgb(116, 192, 153),
            warning: Color::rgb(229, 176, 94),
        }
    }

    /// Unified Studio Neutral / Graphite theme shared with Chobi and KS-MotionFlow.
    pub const fn studio_graphite() -> Self {
        Self {
            canvas: Color::rgb(0x1C, 0x1C, 0x1F),  // Deep inset well #1C1C1F
            surface: Color::rgb(0x22, 0x22, 0x26), // Warm dark graphite chrome #222226
            elevated: Color::rgb(0x2A, 0x2A, 0x2F), // Distinct toolbar surface #2A2A2F
            elevated_high: Color::rgb(0x32, 0x32, 0x38), // Rich graphite panel body #323238
            border: Color::rgb(0x3D, 0x3D, 0x46),  // 1px panel boundary #3D3D46
            text: Color::rgb(0xEA, 0xEA, 0xEE),    // Crisp readable text #EAEAEE
            text_muted: Color::rgb(0xB2, 0xB2, 0xBC), // Clean secondary labels #B2B2BC
            accent: Color::rgb(0x38, 0x75, 0xB0),  // Vibrant studio blue #3875B0
            accent_hover: Color::rgb(0x5B, 0xA0, 0xE0), // Focused outline #5BA0E0
            danger: Color::rgb(220, 65, 65),       // Actionable error
            success: Color::rgb(55, 180, 115),     // Ready/verified state
            warning: Color::rgb(235, 160, 45),     // In-progress notification
        }
    }

    pub const fn light() -> Self {
        Self {
            canvas: Color::rgb(245, 247, 252),
            surface: Color::rgb(255, 255, 255),
            elevated: Color::rgb(238, 242, 250),
            elevated_high: Color::rgb(228, 234, 245),
            border: Color::rgb(215, 222, 235),
            text: Color::rgb(20, 25, 38),
            text_muted: Color::rgb(100, 112, 133),
            accent: Color::rgb(60, 100, 240),
            accent_hover: Color::rgb(80, 120, 255),
            danger: Color::rgb(215, 60, 60),
            success: Color::rgb(40, 165, 105),
            warning: Color::rgb(210, 130, 20),
        }
    }

    /// Midnight Graphite: canvas #10141B, panel #171D27, elevated #202837, accent #E5A073.
    pub const fn midnight_graphite() -> Self {
        Self {
            canvas: Color::rgb(0x10, 0x14, 0x1B),
            surface: Color::rgb(0x17, 0x1D, 0x27),
            elevated: Color::rgb(0x20, 0x28, 0x37),
            elevated_high: Color::rgb(0x29, 0x32, 0x43),
            border: Color::rgb(0x31, 0x3D, 0x4C),
            text: Color::rgb(0xE9, 0xEE, 0xF5),
            text_muted: Color::rgb(0xA4, 0xB1, 0xC2),
            accent: Color::rgb(0xE5, 0xA0, 0x73),
            accent_hover: Color::rgb(0xF0, 0xB5, 0x8D),
            danger: Color::rgb(0xEA, 0x77, 0x7E),
            success: Color::rgb(0x68, 0xC5, 0x9E),
            warning: Color::rgb(0xE9, 0xBE, 0x6D),
        }
    }

    /// Warm Espresso: natural warm charcoal surfaces (#141211 -> #332E2A), warm alabaster
    /// text (#F6F1E9), sunlit honey-amber accent (#F0A868), and fresh sage-jade status.
    pub const fn warm_espresso() -> Self {
        Self {
            canvas: Color::rgb(0x14, 0x12, 0x11),
            surface: Color::rgb(0x1D, 0x1A, 0x18),
            elevated: Color::rgb(0x27, 0x23, 0x20),
            elevated_high: Color::rgb(0x33, 0x2E, 0x2A),
            border: Color::rgb(0x3D, 0x36, 0x31),
            text: Color::rgb(0xF6, 0xF1, 0xE9),
            text_muted: Color::rgb(0xB0, 0xA6, 0x9B),
            accent: Color::rgb(0xF0, 0xA8, 0x68),
            accent_hover: Color::rgb(0xF7, 0xBE, 0x86),
            danger: Color::rgb(0xE8, 0x71, 0x67),
            success: Color::rgb(0x46, 0xC9, 0x94),
            warning: Color::rgb(0xEB, 0xB8, 0x5C),
        }
    }

    /// Strictly neutral matte viewport backing `(top, bottom)` for colour-critical video,
    /// painting, and 3D stages so warm or cool UI chrome never skews footage perception.
    pub fn neutral_stage(&self) -> (Color, Color) {
        let is_light =
            u32::from(self.canvas.r) + u32::from(self.canvas.g) + u32::from(self.canvas.b)
                > 3 * 128;
        if is_light {
            (self.surface, self.canvas)
        } else {
            (Color::rgb(0x19, 0x19, 0x1A), Color::rgb(0x11, 0x11, 0x12))
        }
    }

    /// Warm Paper: soft sand surfaces (no glaring white), ink text and a deeper copper
    /// accent that stays legible.
    pub const fn warm_paper() -> Self {
        Self {
            canvas: Color::rgb(0xE4, 0xDD, 0xD1),
            surface: Color::rgb(0xEB, 0xE5, 0xDA),
            elevated: Color::rgb(0xF0, 0xEB, 0xE2),
            elevated_high: Color::rgb(0xF4, 0xF0, 0xE8),
            border: Color::rgb(0xCB, 0xC0, 0xAF),
            text: Color::rgb(0x24, 0x20, 0x1B),
            text_muted: Color::rgb(0x5C, 0x54, 0x4A),
            accent: Color::rgb(0x97, 0x4E, 0x22),
            accent_hover: Color::rgb(0x7E, 0x40, 0x1B),
            danger: Color::rgb(0xA3, 0x34, 0x3A),
            success: Color::rgb(0x27, 0x6E, 0x50),
            warning: Color::rgb(0x86, 0x5C, 0x0F),
        }
    }

    /// Interaction state colours derived from this palette (hover, pressed, focus,
    /// disabled). Derived rather than stored so every existing palette literal stays valid
    /// and custom palettes get consistent states for free.
    pub fn states(&self) -> StateTokens {
        let dark = self.text.luminance() > self.canvas.luminance();
        // Pressed sinks toward the canvas on dark themes and toward the text on light ones.
        let sink = if dark { self.canvas } else { self.text };
        StateTokens {
            hover: self.elevated_high,
            pressed: self.elevated.lerp(sink, 0.35),
            accent_pressed: self.accent.lerp(sink, 0.18),
            focus: self.accent_hover,
            disabled_fill: self.surface,
            disabled_text: self.text_muted.lerp(self.surface, 0.2),
        }
    }

    /// Android Material 3 inspired surface elevation mapper (Levels 0 through 4).
    pub fn surface_at_elevation(&self, level: u8) -> Color {
        match level {
            0 => self.canvas,
            1 => self.surface,
            2 => self.elevated,
            _ => self.elevated_high,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StudioTheme {
    pub mode: ThemeMode,
    pub palette: ThemePalette,
}

impl Default for StudioTheme {
    fn default() -> Self {
        Self {
            mode: ThemeMode::Dark,
            palette: ThemePalette::dark(),
        }
    }
}

impl StudioTheme {
    /// Compose an application palette without adding another global theme variant.
    pub const fn custom(mode: ThemeMode, palette: ThemePalette) -> Self {
        Self { mode, palette }
    }

    pub fn new(mode: ThemeMode) -> Self {
        let palette = match mode {
            ThemeMode::Dark => ThemePalette::dark(),
            ThemeMode::StudioGraphite => ThemePalette::studio_graphite(),
            ThemeMode::Light => ThemePalette::light(),
            ThemeMode::MidnightGraphite => ThemePalette::midnight_graphite(),
            ThemeMode::WarmEspresso => ThemePalette::warm_espresso(),
            ThemeMode::WarmPaper => ThemePalette::warm_paper(),
        };
        Self { mode, palette }
    }

    pub fn extended(&self) -> ExtendedTokens {
        let mut tokens = ExtendedTokens::for_mode(self.mode);
        tokens.focus = self.palette.states().focus;
        tokens.selection = self.palette.accent.with_alpha(46);
        let l = self.palette.accent.luminance();
        tokens.on_accent = if (l + 0.05) / 0.05 >= 1.05 / (l + 0.05) {
            Color::rgb(0, 0, 0)
        } else {
            Color::rgb(255, 255, 255)
        };
        tokens
    }
}

/// Colours for interactive states, from [`ThemePalette::states`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StateTokens {
    /// Fill of a neutral control under the pointer.
    pub hover: Color,
    /// Fill of a neutral control while the pointer button is held on it.
    pub pressed: Color,
    /// Fill of an accent (primary) control while pressed.
    pub accent_pressed: Color,
    /// Keyboard focus ring.
    pub focus: Color,
    /// Fill of a control that cannot be used right now.
    pub disabled_fill: Color,
    /// Label of a disabled control: readable, but clearly quieter than muted text.
    pub disabled_text: Color,
}

/// Tokens beyond the base palette. Kept separate so existing `ThemePalette` literals stay valid.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ExtendedTokens {
    /// Keyboard focus ring.
    pub focus: Color,
    /// Selected row / text selection fill.
    pub selection: Color,
    /// Neutral informational status.
    pub info: Color,
    /// "Agent is working" status. Distinct from the accent so brand colour never means busy.
    pub working: Color,
    /// Text drawn on top of an accent fill.
    pub on_accent: Color,
    /// Modal backdrop.
    pub scrim: Color,
}

impl ExtendedTokens {
    pub const fn for_mode(mode: ThemeMode) -> Self {
        if mode.is_dark() {
            Self {
                focus: Color::rgb(0xF0, 0xB5, 0x8D),
                selection: Color::rgba(0xE5, 0xA0, 0x73, 0x2E),
                info: Color::rgb(0x8F, 0xAE, 0xE8),
                working: Color::rgb(0x6F, 0xC3, 0xD6),
                on_accent: Color::rgb(0x1A, 0x12, 0x0C),
                scrim: Color::rgba(0x05, 0x07, 0x0B, 0xB8),
            }
        } else {
            Self {
                focus: Color::rgb(0x7E, 0x40, 0x1B),
                selection: Color::rgba(0x97, 0x4E, 0x22, 0x26),
                info: Color::rgb(0x2F, 0x5C, 0xA8),
                working: Color::rgb(0x1A, 0x66, 0x79),
                on_accent: Color::rgb(0xFF, 0xFB, 0xF5),
                scrim: Color::rgba(0x26, 0x22, 0x1D, 0x66),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_palettes_exceed_wcag_contrast_requirements() {
        for mode in [
            ThemeMode::Dark,
            ThemeMode::StudioGraphite,
            ThemeMode::Light,
            ThemeMode::MidnightGraphite,
            ThemeMode::WarmEspresso,
            ThemeMode::WarmPaper,
        ] {
            let t = StudioTheme::new(mode);
            let text_contrast = t.palette.text.contrast_ratio(t.palette.canvas);
            assert!(
                text_contrast >= 7.0,
                "Text contrast {:.2} must meet WCAG AAA (>= 7.0) for mode {:?}",
                text_contrast,
                mode
            );
        }
    }

    #[test]
    fn state_tokens_stay_distinct_and_legible() {
        for mode in [
            ThemeMode::Dark,
            ThemeMode::StudioGraphite,
            ThemeMode::Light,
            ThemeMode::MidnightGraphite,
            ThemeMode::WarmEspresso,
            ThemeMode::WarmPaper,
        ] {
            let p = StudioTheme::new(mode).palette;
            let s = p.states();
            assert_ne!(
                s.pressed, p.elevated,
                "{mode:?}: pressed must differ from rest"
            );
            assert_ne!(
                s.pressed, s.hover,
                "{mode:?}: pressed must differ from hover"
            );
            assert_ne!(s.accent_pressed, p.accent, "{mode:?}");
            // Text stays readable on a pressed control, and the focus ring is visible.
            let pressed_text = p.text.contrast_ratio(s.pressed);
            assert!(
                pressed_text >= 4.5,
                "{mode:?} text/pressed {pressed_text:.2}"
            );
            let ring = s.focus.contrast_ratio(p.surface);
            assert!(ring >= 3.0, "{mode:?} focus/surface {ring:.2}");
            // Disabled text is quieter than muted text but still meets the 3:1 floor.
            let off = s.disabled_text.contrast_ratio(s.disabled_fill);
            assert!(off >= 3.0, "{mode:?} disabled {off:.2}");
            assert!(off < p.text_muted.contrast_ratio(p.surface), "{mode:?}");
        }
    }

    #[test]
    fn surface_elevations_increase_depth_monotonically() {
        for p in [
            ThemePalette::dark(),
            ThemePalette::studio_graphite(),
            ThemePalette::midnight_graphite(),
            ThemePalette::warm_espresso(),
        ] {
            assert_ne!(p.surface_at_elevation(0), p.surface_at_elevation(1));
            assert_ne!(p.surface_at_elevation(1), p.surface_at_elevation(2));
        }
        let (top, bot) = ThemePalette::warm_espresso().neutral_stage();
        assert_eq!(top.r, top.g);
        assert_eq!(bot.r, bot.g);
    }

    #[test]
    fn workspace_themes_keep_muted_text_and_status_legible() {
        for mode in [
            ThemeMode::MidnightGraphite,
            ThemeMode::WarmEspresso,
            ThemeMode::WarmPaper,
        ] {
            let t = StudioTheme::new(mode);
            let p = t.palette;
            let x = t.extended();
            let checks = [
                ("text_muted/canvas", p.text_muted.contrast_ratio(p.canvas)),
                ("text_muted/surface", p.text_muted.contrast_ratio(p.surface)),
                ("accent/surface", p.accent.contrast_ratio(p.surface)),
                ("success/surface", p.success.contrast_ratio(p.surface)),
                ("danger/surface", p.danger.contrast_ratio(p.surface)),
                ("working/surface", x.working.contrast_ratio(p.surface)),
                ("on_accent/accent", x.on_accent.contrast_ratio(p.accent)),
            ];
            for (name, ratio) in checks {
                assert!(
                    ratio >= 4.5,
                    "{name} contrast {ratio:.2} < 4.5 for {mode:?}"
                );
            }
        }
    }
}
