//! Keyword-valued properties.
use crate::{Length, viewport_px};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Display {
    None,
    #[default]
    Inline,
    Block,
    InlineBlock,
    Flex,
    Grid,
    Table,
    TableRow,
    TableCell,
    InlineFlex,
    InlineGrid,
    InlineTable,
    ListItem,
    FlowRoot,
    /// The element generates no box; its children take its place.
    Contents,
    TableRowGroup,
    TableHeaderGroup,
    TableFooterGroup,
    TableCaption,
    TableColumn,
    TableColumnGroup,
}

impl Display {
    /// Whether the outer display type is `inline`.
    pub fn is_inline_level(self) -> bool {
        matches!(
            self,
            Self::Inline
                | Self::InlineBlock
                | Self::InlineFlex
                | Self::InlineGrid
                | Self::InlineTable
        )
    }
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "none" => Some(Self::None),
            "inline" => Some(Self::Inline),
            "block" => Some(Self::Block),
            "inline-block" => Some(Self::InlineBlock),
            "flex" => Some(Self::Flex),
            "grid" => Some(Self::Grid),
            "table" => Some(Self::Table),
            "table-row" => Some(Self::TableRow),
            "table-cell" => Some(Self::TableCell),
            "inline-flex" => Some(Self::InlineFlex),
            "inline-grid" => Some(Self::InlineGrid),
            "inline-table" => Some(Self::InlineTable),
            "list-item" | "block list-item" => Some(Self::ListItem),
            "flow-root" | "block flow-root" => Some(Self::FlowRoot),
            "contents" => Some(Self::Contents),
            "table-row-group" => Some(Self::TableRowGroup),
            "table-header-group" => Some(Self::TableHeaderGroup),
            "table-footer-group" => Some(Self::TableFooterGroup),
            "table-caption" => Some(Self::TableCaption),
            "table-column" => Some(Self::TableColumn),
            "table-column-group" => Some(Self::TableColumnGroup),
            "block flow" => Some(Self::Block),
            "inline flow" => Some(Self::Inline),
            "inline flow-root" => Some(Self::InlineBlock),
            "block flex" => Some(Self::Flex),
            "inline flex" => Some(Self::InlineFlex),
            "block grid" => Some(Self::Grid),
            "inline grid" => Some(Self::InlineGrid),
            _ => None,
        }
    }

    pub fn is_block_level(&self) -> bool {
        matches!(
            self,
            Self::Block
                | Self::Flex
                | Self::Grid
                | Self::Table
                | Self::ListItem
                | Self::FlowRoot
                | Self::TableCaption
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Position {
    #[default]
    Static,
    Relative,
    Absolute,
    Fixed,
    Sticky,
}

impl Position {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "static" => Some(Self::Static),
            "relative" => Some(Self::Relative),
            "absolute" => Some(Self::Absolute),
            "fixed" => Some(Self::Fixed),
            "sticky" => Some(Self::Sticky),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BoxSizing {
    #[default]
    ContentBox,
    BorderBox,
}

impl BoxSizing {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "content-box" => Some(Self::ContentBox),
            "border-box" => Some(Self::BorderBox),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Overflow {
    #[default]
    Visible,
    Hidden,
    Clip,
    Scroll,
    Auto,
}

impl Overflow {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "visible" => Some(Self::Visible),
            "hidden" => Some(Self::Hidden),
            "clip" => Some(Self::Clip),
            "scroll" => Some(Self::Scroll),
            "auto" => Some(Self::Auto),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextAlign {
    #[default]
    Left,
    Right,
    Center,
    Justify,
}

impl TextAlign {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "left" | "start" => Some(Self::Left),
            "right" | "end" => Some(Self::Right),
            "center" => Some(Self::Center),
            "justify" => Some(Self::Justify),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ObjectFit {
    #[default]
    Fill,
    Contain,
    Cover,
    None,
    ScaleDown,
}

impl ObjectFit {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "fill" => Some(Self::Fill),
            "contain" => Some(Self::Contain),
            "cover" => Some(Self::Cover),
            "none" => Some(Self::None),
            "scale-down" => Some(Self::ScaleDown),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum VerticalAlign {
    #[default]
    Baseline,
    Top,
    Middle,
    Bottom,
    TextTop,
    TextBottom,
    Sub,
    Super,
    /// Raised by a length, or a percentage of the line height.
    Length(Length),
}

impl VerticalAlign {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "baseline" => Some(Self::Baseline),
            "top" => Some(Self::Top),
            "middle" => Some(Self::Middle),
            "bottom" => Some(Self::Bottom),
            "text-top" => Some(Self::TextTop),
            "text-bottom" => Some(Self::TextBottom),
            "sub" => Some(Self::Sub),
            "super" => Some(Self::Super),
            "auto" => None,
            other => Length::parse(other).map(viewport_px).map(Self::Length),
        }
    }
}

/// `width` keywords for a size that depends on the contents (CSS Sizing 3 §3.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContentSize {
    Min,
    Max,
    Fit,
}

impl ContentSize {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s.trim().to_ascii_lowercase().as_str() {
            "min-content" | "-webkit-min-content" | "-moz-min-content" => Self::Min,
            "max-content" | "-webkit-max-content" | "-moz-max-content" | "intrinsic" => Self::Max,
            "fit-content" | "-webkit-fit-content" | "-moz-fit-content" => Self::Fit,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FlexDirection {
    #[default]
    Row,
    RowReverse,
    Column,
    ColumnReverse,
}

impl FlexDirection {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "row" => Some(Self::Row),
            "row-reverse" => Some(Self::RowReverse),
            "column" => Some(Self::Column),
            "column-reverse" => Some(Self::ColumnReverse),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum JustifyContent {
    /// `flex-start` in a flex container and `stretch` in a grid.
    #[default]
    Normal,
    Stretch,
    FlexStart,
    FlexEnd,
    /// `start` and `end` follow the writing mode, whatever the `flex-direction`.
    Start,
    End,
    Left,
    Right,
    Center,
    SpaceBetween,
    SpaceAround,
    SpaceEvenly,
}

impl JustifyContent {
    /// The value in terms of the main axis of a flex container, or the inline axis of a grid.
    /// `reversed` is whether `flex-direction` reverses the axis, `inline` whether it is the
    /// inline axis, and `rtl` whether that runs from right to left.
    pub fn along(self, inline: bool, reversed: bool, rtl: bool) -> Self {
        let edge = |start: bool| {
            if start {
                Self::FlexStart
            } else {
                Self::FlexEnd
            }
        };
        match self {
            Self::Start => edge(!reversed),
            Self::End => edge(reversed),
            // They act as `start` across the inline axis (CSS Box Alignment 3 §4.4).
            Self::Left | Self::Right if !inline => edge(!reversed),
            Self::Left => edge(reversed == rtl),
            Self::Right => edge(reversed != rtl),
            other => other,
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Some(match alignment_keyword(s).as_str() {
            "normal" => Self::Normal,
            "stretch" => Self::Stretch,
            "flex-start" => Self::FlexStart,
            "flex-end" => Self::FlexEnd,
            "start" => Self::Start,
            "end" => Self::End,
            "left" => Self::Left,
            "right" => Self::Right,
            "center" => Self::Center,
            "space-between" => Self::SpaceBetween,
            "space-around" => Self::SpaceAround,
            "space-evenly" => Self::SpaceEvenly,
            _ => return None,
        })
    }
}

/// An alignment value without its overflow position: `safe` and `unsafe` are not told apart.
fn alignment_keyword(s: &str) -> String {
    let lower = s.trim().to_ascii_lowercase();
    lower
        .strip_prefix("safe ")
        .or_else(|| lower.strip_prefix("unsafe "))
        .map_or(lower.clone(), |rest| rest.trim().to_owned())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AlignItems {
    /// Like `stretch`, except for boxes with a natural size or an aspect ratio in a grid.
    #[default]
    Normal,
    Stretch,
    FlexStart,
    FlexEnd,
    Center,
    Baseline,
}

impl AlignItems {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match alignment_keyword(s).as_str() {
            "normal" => Self::Normal,
            "stretch" => Self::Stretch,
            "flex-start" | "start" | "self-start" | "flow-start" => Self::FlexStart,
            "flex-end" | "end" | "self-end" | "flow-end" => Self::FlexEnd,
            "center" => Self::Center,
            "baseline" | "first baseline" => Self::Baseline,
            // The fallback alignment (CSS Box Alignment 3 §4.2).
            "last baseline" => Self::FlexEnd,
            _ => return None,
        })
    }
    /// `justify-items` and `justify-self`, which also take `left` and `right`.
    pub fn parse_justify(s: &str) -> Option<Self> {
        let value = alignment_keyword(s);
        match value
            .strip_prefix("legacy")
            .map_or(value.as_str(), str::trim)
        {
            "left" => Some(Self::FlexStart),
            "right" => Some(Self::FlexEnd),
            "" => Some(Self::Normal),
            other => Self::parse(other),
        }
    }
    pub fn stretches(self) -> bool {
        matches!(self, Self::Normal | Self::Stretch)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Float {
    #[default]
    None,
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum WhiteSpace {
    #[default]
    Normal,
    NoWrap,
    Pre,
    PreWrap,
    PreLine,
    BreakSpaces,
}

impl WhiteSpace {
    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "normal" => Self::Normal,
            "nowrap" => Self::NoWrap,
            "pre" => Self::Pre,
            "pre-wrap" => Self::PreWrap,
            "pre-line" => Self::PreLine,
            "break-spaces" => Self::BreakSpaces,
            _ => return None,
        })
    }

    /// The same treatment of spaces, with or without line wrapping (`text-wrap-mode`).
    pub fn wrapping(self, wraps: bool) -> Self {
        match (self, wraps) {
            (Self::NoWrap, true) => Self::Normal,
            (Self::Pre, true) => Self::PreWrap,
            (Self::Normal, false) => Self::NoWrap,
            (Self::PreWrap | Self::BreakSpaces, false) => Self::Pre,
            _ => self,
        }
    }
}

/// `align-content` on a multi-line flex container. `normal` behaves as `stretch`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AlignContent {
    #[default]
    Normal,
    Stretch,
    FlexStart,
    FlexEnd,
    Center,
    SpaceBetween,
    SpaceAround,
    SpaceEvenly,
}

impl AlignContent {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match alignment_keyword(s).as_str() {
            "normal" => Self::Normal,
            "stretch" => Self::Stretch,
            "flex-start" | "start" | "flow-start" => Self::FlexStart,
            "flex-end" | "end" | "flow-end" => Self::FlexEnd,
            "center" => Self::Center,
            "space-between" => Self::SpaceBetween,
            "space-around" => Self::SpaceAround,
            "space-evenly" => Self::SpaceEvenly,
            _ => return None,
        })
    }
}

/// `flex-wrap: nowrap | [ wrap | wrap-reverse ] || balance` (CSS Flexbox 2 §5.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FlexWrapMode {
    /// Items may wrap onto several lines.
    pub wrap: bool,
    /// Lines stack from the cross-end edge (`wrap-reverse`).
    pub reverse: bool,
    /// Items are balanced across lines (`balance`).
    pub balance: bool,
}

impl FlexWrapMode {
    pub fn parse(s: &str) -> Option<Self> {
        let words: Vec<String> = s
            .split_ascii_whitespace()
            .map(|w| w.to_ascii_lowercase())
            .collect();
        if words == ["nowrap"] {
            return Some(Self::default());
        }
        let (mut wrap, mut reverse, mut balance) = (false, false, false);
        for word in &words {
            match word.as_str() {
                "wrap" if !wrap && !reverse => wrap = true,
                "wrap-reverse" if !wrap && !reverse => reverse = true,
                "balance" if !balance => balance = true,
                _ => return None,
            }
        }
        (!words.is_empty()).then_some(Self {
            wrap: true,
            reverse,
            balance,
        })
    }
}

/// `writing-mode` (CSS Writing Modes 4 §3.1), with the SVG 1.1 aliases.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WritingMode {
    #[default]
    HorizontalTb,
    VerticalRl,
    VerticalLr,
    SidewaysRl,
    SidewaysLr,
}

impl WritingMode {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s.trim().to_ascii_lowercase().as_str() {
            "horizontal-tb" | "lr" | "lr-tb" | "rl" | "rl-tb" => Self::HorizontalTb,
            "vertical-rl" | "tb" | "tb-rl" => Self::VerticalRl,
            "vertical-lr" => Self::VerticalLr,
            "sideways-rl" => Self::SidewaysRl,
            "sideways-lr" => Self::SidewaysLr,
            _ => return None,
        })
    }
    pub fn is_vertical(self) -> bool {
        self != Self::HorizontalTb
    }
    /// Whether the inline direction (with `direction: ltr`) runs bottom to top, as in
    /// `sideways-lr`.
    pub fn inline_bottom_to_top(self) -> bool {
        self == Self::SidewaysLr
    }
}
