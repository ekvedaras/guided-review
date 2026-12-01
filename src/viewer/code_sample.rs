//! The few lines each code theme's card in Settings shows itself with.

use super::Capture;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SampleKind {
    Context,
    Added,
    Removed,
}

#[derive(Debug, Clone, Copy)]
pub struct SampleLine {
    pub kind: SampleKind,
    /// The text in order, each piece with what it is, so a theme can colour it.
    pub pieces: &'static [(&'static str, Capture)],
}

pub fn code_sample() -> &'static [SampleLine] {
    const LINES: &[SampleLine] = &[
        SampleLine {
            kind: SampleKind::Context,
            pieces: &[("// Price with tax", Capture::Comment)],
        },
        SampleLine {
            kind: SampleKind::Context,
            pieces: &[
                ("fn ", Capture::Keyword),
                ("price", Capture::Function),
                ("(", Capture::PunctuationBracket),
                ("cart", Capture::VariableParameter),
                (": &", Capture::Punctuation),
                ("Cart", Capture::Type),
                (") {", Capture::PunctuationBracket),
            ],
        },
        SampleLine {
            kind: SampleKind::Removed,
            pieces: &[
                ("    let ", Capture::Keyword),
                ("label", Capture::Variable),
                (" = ", Capture::Operator),
                ("\"cart\"", Capture::String),
                (";", Capture::PunctuationDelimiter),
            ],
        },
        SampleLine {
            kind: SampleKind::Added,
            pieces: &[
                ("    let ", Capture::Keyword),
                ("label", Capture::Variable),
                (" = ", Capture::Operator),
                ("\"order\"", Capture::String),
                (";", Capture::PunctuationDelimiter),
            ],
        },
    ];
    LINES
}
