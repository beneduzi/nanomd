//! Shared colour and text-style types used by the editor UI, syntax highlighter
//! and Markdown preview.

/// A terminal colour. `Default` means "use the terminal's default colour".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Color {
    #[default]
    Default,
    /// One of the 16 ANSI colours (0..=15).
    Ansi(u8),
    /// An xterm 256-colour index.
    Indexed(u8),
    /// 24-bit true colour.
    Rgb(u8, u8, u8),
}

/// Text attributes. `Default` means no explicit colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Style {
    pub fg: Option<Color>,
    pub bg: Option<Color>,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub reverse: bool,
    pub dim: bool,
    pub strikethrough: bool,
}

impl Style {
    pub const fn new() -> Self {
        Self {
            fg: None,
            bg: None,
            bold: false,
            italic: false,
            underline: false,
            reverse: false,
            dim: false,
            strikethrough: false,
        }
    }

    pub const fn fg(mut self, color: Color) -> Self {
        self.fg = Some(color);
        self
    }

    pub const fn bg(mut self, color: Color) -> Self {
        self.bg = Some(color);
        self
    }

    pub const fn bold(mut self) -> Self {
        self.bold = true;
        self
    }

    pub const fn italic(mut self) -> Self {
        self.italic = true;
        self
    }

    pub const fn underline(mut self) -> Self {
        self.underline = true;
        self
    }

    pub const fn reverse(mut self) -> Self {
        self.reverse = true;
        self
    }

    pub const fn dim(mut self) -> Self {
        self.dim = true;
        self
    }

    pub const fn strikethrough(mut self) -> Self {
        self.strikethrough = true;
        self
    }

    /// Overlay `other` on top of this style: any colour/attribute explicitly
    /// set in `other` wins; boolean attributes are OR-ed.
    pub fn overlay(mut self, other: Style) -> Self {
        if other.fg.is_some() {
            self.fg = other.fg;
        }
        if other.bg.is_some() {
            self.bg = other.bg;
        }
        self.bold |= other.bold;
        self.italic |= other.italic;
        self.underline |= other.underline;
        self.reverse |= other.reverse;
        self.dim |= other.dim;
        self.strikethrough |= other.strikethrough;
        self
    }
}

/// The set of interface colours configurable through `set *color` in nanorc.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InterfaceColors {
    pub title: Style,
    pub number: Style,
    pub arrow: Style,
    pub stripe: Style,
    pub scroller: Style,
    pub selected: Style,
    pub spotlight: Style,
    pub mini: Option<Style>,
    pub prompt: Option<Style>,
    pub status: Style,
    pub error: Style,
    pub key: Style,
    pub function: Style,
}

impl Default for InterfaceColors {
    fn default() -> Self {
        // nano's built-in defaults: everything is reverse video unless boldtext.
        let reverse = Style::new().reverse();
        Self {
            title: reverse,
            number: reverse,
            arrow: reverse,
            stripe: Style::new().bg(Color::Ansi(3)),
            scroller: reverse,
            selected: reverse,
            spotlight: Style::new().bold().fg(Color::Ansi(0)).bg(Color::Ansi(11)),
            mini: None,
            prompt: None,
            status: reverse,
            error: Style::new().bold().fg(Color::Ansi(7)).bg(Color::Ansi(1)),
            key: reverse,
            function: Style::new(),
        }
    }
}

impl InterfaceColors {
    /// Apply `set boldtext`: bold replaces reverse video for the chrome.
    pub fn apply_boldtext(&mut self) {
        let bold = Style::new().bold();
        self.title = bold;
        self.status = bold;
        self.key = bold;
        self.function = bold;
        self.number = bold;
        self.arrow = bold;
        self.selected = bold;
        self.scroller = bold;
    }
}
