//! `wega-css-queries` against Stylo: every media query list and `@container` prelude in
//! the corpus must serialize exactly as Stylo serializes it, both through
//! `MediaList::parse` / `ContainerCondition::parse` and through a parsed stylesheet.
use style::context::QuirksMode;
use style::media_queries::MediaList;
use style::parser::ParserContext;
use style::servo_arc::Arc as ServoArc;
use style::shared_lock::SharedRwLock;
use style::stylesheets::container_rule::ContainerCondition;
use style::stylesheets::{
    AllowImportRules, CssRule, CssRuleType, Origin, Stylesheet, StylesheetInDocument, UrlExtraData,
};
use style_traits::{ParsingMode, ToCss};
use wega_css_queries::{Specified, container_condition, media_query_list};

fn context(url: &UrlExtraData, rule: CssRuleType) -> ParserContext<'_> {
    ParserContext::new(
        Origin::Author,
        url,
        Some(rule),
        ParsingMode::DEFAULT,
        QuirksMode::NoQuirks,
        Default::default(),
        None,
        None,
        Default::default(),
    )
}

fn stylo_media(url: &UrlExtraData, text: &str) -> String {
    let mut context = context(url, CssRuleType::Media);
    MediaList::parse(&mut context, &mut cssparser::Parser::new(text)).to_css_string()
}

fn stylo_container(url: &UrlExtraData, text: &str) -> Option<String> {
    let context = context(url, CssRuleType::Container);
    let mut parser = cssparser::Parser::new(text);
    let conditions = parser
        .parse_entirely(|i| i.parse_comma_separated(|i| ContainerCondition::parse(&context, i)))
        .ok()?;
    let parts: Vec<String> = conditions.iter().map(|c| c.to_css_string()).collect();
    Some(parts.join(", "))
}

/// The prelude of the first rule of `@<rule> <text> {}` as Stylo serializes it.
fn stylo_sheet_prelude(url: &UrlExtraData, rule: &str, text: &str) -> Option<String> {
    let lock = SharedRwLock::new();
    let sheet = Stylesheet::from_str(
        &format!("@{rule} {text} {{}}"),
        url.clone(),
        Origin::Author,
        ServoArc::new(lock.wrap(MediaList::empty())),
        lock.clone(),
        None,
        None,
        QuirksMode::NoQuirks,
        AllowImportRules::Yes,
    );
    let guard = lock.read();
    let rules = sheet.contents(&guard).rules(&guard);
    match rules.first()? {
        CssRule::Media(media) => Some(media.media_queries.read_with(&guard).to_css_string()),
        CssRule::Container(container) => Some(container.conditions.to_css_string()),
        _ => None,
    }
}

/// Whether `text` can be a prelude on its own: no `{`, `}` or `;`, and closed blocks and
/// strings (otherwise the stylesheet parser reads the rule differently).
fn self_contained(text: &str) -> bool {
    let mut depth: i32 = 0;
    let mut quote = None;
    for c in text.chars() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '{' | '}' | ';' | '\\') => return false,
            (None, '(' | '[') => depth += 1,
            (None, ')' | ']') => depth -= 1,
            _ => {}
        }
        if depth < 0 {
            return false;
        }
    }
    depth == 0 && quote.is_none() && !text.contains("/*") && !text.contains("url(")
}

const MEDIA_NAMES: &[&str] = &[
    "width",
    "height",
    "device-width",
    "device-height",
    "aspect-ratio",
    "device-aspect-ratio",
    "resolution",
    "device-pixel-ratio",
    "-moz-device-pixel-ratio",
    "orientation",
    "pointer",
    "any-pointer",
    "hover",
    "any-hover",
    "scan",
    "prefers-color-scheme",
    "color",
    "grid",
    "prefers-reduced-motion",
    "inline-size",
    "WIDTH",
    "Aspect-Ratio",
];

const CONTAINER_NAMES: &[&str] = &[
    "width",
    "height",
    "inline-size",
    "block-size",
    "aspect-ratio",
    "orientation",
    "resolution",
    "hover",
    "Inline-Size",
];

const VALUES: &[&str] = &[
    "100px",
    "0",
    "-0",
    "10",
    "-5px",
    "+5px",
    "1.5EM",
    "2rem",
    "10vw",
    "1Q",
    "1e3px",
    "1e40px",
    "5cqw",
    "100%",
    "calc(10px + 2px)",
    "calc(1px + 1%)",
    "calc(2em * 3)",
    "min(10px, 5em)",
    "calc(1px / 0)",
    "calc(infinity * 1px)",
    "-webkit-calc(3px)",
    "attr(x)",
    "var(--x)",
    "2",
    "1.5",
    "-1",
    "1e40",
    "calc(1 + 1)",
    "16/9",
    "16 / 9",
    "0/0",
    "1.5/2",
    "-1/2",
    "1/-2",
    "calc(1)/2",
    "16/calc(9 * 2)",
    "16/",
    "16 / 9 / 2",
    "2dppx",
    "96DPI",
    "2X",
    "1dpcm",
    "-1dppx",
    "0dppx",
    "1e40x",
    "calc(1dppx + 1x)",
    "calc(96dpi)",
    "portrait",
    "LANDSCAPE",
    "none",
    "coarse",
    "fine",
    "hover",
    "progressive",
    "interlace",
    "light",
    "Dark",
    "foo",
    "\"str\"",
    "10px 20px",
    "10px !important",
];

fn feature_forms(names: &[&str], out: &mut Vec<String>) {
    for name in names {
        for form in [
            "({n})",
            "({n}:)",
            "(min-{n})",
            "(-webkit-{n})",
            "(-WEBKIT-MIN-{n})",
            "(min--moz-{n})",
        ] {
            out.push(form.replace("{n}", name));
        }
        for value in VALUES {
            for form in [
                "({n}: {v})",
                "({n}:{v})",
                "(min-{n}: {v})",
                "(MAX-{n}: {v})",
                "(-webkit-{n}: {v})",
                "(-webkit-max-{n}: {v})",
                "(min-{n} > {v})",
                "({n} > {v})",
                "({n}>={v})",
                "({n} < {v})",
                "({n} <= {v})",
                "({n} = {v})",
                "({n} > = {v})",
                "({n} >/**/= {v})",
                "({v} < {n})",
                "({v}>={n})",
                "({v} = {n})",
                "({v} < {n} <= {v})",
                "({v} > {n} > {v})",
                "({v} < {n} > {v})",
                "({v} = {n} = {v})",
                "({v} < min-{n})",
                "({v} < {n} < {v} < {v})",
            ] {
                out.push(form.replace("{n}", name).replace("{v}", value));
            }
        }
    }
}

const MEDIA_LISTS: &[&str] = &[
    "",
    "   ",
    "/* comment */",
    ",",
    ",,",
    " , ",
    "screen,",
    ", screen",
    "screen, print",
    "screen,print , tv",
    "screen; print",
    "screen { }",
    "(",
    "(width",
    "(width: 10px",
    "screen and",
    "screen and (",
    "@media",
    "{",
    "}",
    "[x]",
    "(width) and [x]",
    "url(x)",
    "\"str\"",
    "'unterminated",
    "(width: 'a)",
    "(width: url(x))",
    "(hover) and (hover) and (hover)",
    "(hover) or (hover) or (pointer)",
    "(hover) and (hover) or (pointer)",
    "(hover) or (hover) and (pointer)",
    "not not (hover)",
    "not (hover) and (pointer)",
    "not (hover) or (pointer)",
    "(not (hover))",
    "not ((hover) and (pointer))",
    "((hover))",
    "(((width)))",
    "((width) and (height))",
    "((width) or (height)) and (hover)",
    "(width)and(height)",
    "(width) and(height)",
    "(width) AND (height)",
    "(width) Or (height)",
    "not(hover)",
    "NOT (hover)",
    "only (hover)",
    "not screen and (hover) or (pointer)",
    "screen and not (hover)",
    "screen and (not (hover))",
    "screen and ((hover) or (pointer))",
    "screen and foo(bar)",
    "screen and (foo: bar)",
    "foo(bar)",
    "foo(bar) and (hover)",
    "(foo: bar) or (hover)",
    "style(--x: 1)",
    "-moz-pref(\"foo\")",
    "(--custom)",
    "(--custom: 1)",
    "(width: 10px) foo",
    "(width: 10px 20px)",
    "(width:10px)",
    "( width : 10px )",
    "/*a*/ screen /*b*/ and /*c*/ (hover) /*d*/",
    "screen and (/**/width/**/:/**/10px/**/)",
    "(width: 10px/**/)",
    "(-webkit-device-pixel-ratio: 2), (min-resolution: 192dpi)",
    "only screen and (-webkit-min-device-pixel-ratio: 1.5), only screen and (min-resolution: 144dpi)",
    "print and (orientation: landscape), screen and (max-width: 600px)",
    "screen and (min-width: 768px) and (max-width: 1023.98px)",
    "(prefers-color-scheme: dark)",
    "(400px <= width <= 700px)",
    "(width >= 600px) and (width < 900px)",
    "screen and (min-aspect-ratio: 16/9)",
    "(min-device-pixel-ratio: 2)",
    "(-webkit-transform-3d)",
    "(-webkit-min-width: 10px)",
    "(min-width: 10px) and (max-width: 5px), invalid stuff, tv",
    "\\73 creen",
    "scr\\65 en and (hover)",
    "\\31 23",
    "s\\(creen",
    "--foo",
    "-webkit-screen",
    "écran",
    "(width: calc(1px + sibling-index()))",
    "(width: calc(10px * progress(1, 0, 2)))",
];

const MEDIA_TYPES: &[&str] = &[
    "screen",
    "print",
    "all",
    "ALL",
    "Screen",
    "tv",
    "foo",
    "not",
    "only",
    "and",
    "or",
    "layer",
    "initial",
    "inherit",
    "default",
    "none",
    "123",
    "\"screen\"",
];

const MEDIA_PREFIXES: &[&str] = &[
    "",
    "only ",
    "not ",
    "ONLY ",
    "NoT ",
    "only not ",
    "not only ",
];

const MEDIA_SUFFIXES: &[&str] = &[
    "",
    " and (hover)",
    " AND (width: 1px) and (height: 2px)",
    " and (hover) or (width)",
    " (hover)",
    " and",
    " and not (hover)",
    " and ((hover) or (pointer))",
    " and foo(bar)",
    " and (foo)",
    " screen",
    ", print",
];

const CONTAINER_PREFIXES: &[&str] = &[
    "",
    "card ",
    "Card ",
    "none ",
    "NONE ",
    "not ",
    "and ",
    "or ",
    "initial ",
    "inherit ",
    "unset ",
    "revert ",
    "revert-layer ",
    "revert-rule ",
    "default ",
    "auto ",
    "a b ",
    "\\31 x ",
    "--x ",
    "x\\ y ",
    "\"str\" ",
];

const CONTAINER_BODIES: &[&str] = &[
    "",
    "(width > 10px)",
    "(inline-size)",
    "not (width)",
    "(width) and (height)",
    "(width) or (orientation: portrait)",
    "(width) and (height) or (block-size)",
    "((width) or (height))",
    "style(--x: 1)",
    "style(--x)",
    "style((--x: 1) and (--y))",
    "scroll-state(stuck: top)",
    "(min-width: 10px)",
    "(color)",
    "foo(bar)",
    "(foo: bar)",
    "(width: calc(10px))",
    "(aspect-ratio > 1/2)",
    "(orientation)",
    "(10px < width < 20em)",
    "(width: 10px",
    "(",
    "[x]",
    "(width) foo",
    "(width), (height)",
    "card (width), other (height)",
];

const CONTAINER_EXTRA: &[&str] = &[
    "",
    " ",
    ",",
    "a,",
    ",a",
    "a, b",
    "a,b",
    "a , (width)",
    "/* c */ a /* d */ (width) /* e */",
    "a (width) /* x */, b",
    "{",
    "a; b",
    "(width: calc(1px + sibling-index()))",
];

#[test]
fn media_queries_serialize_as_stylo_does() {
    crate::document::initialize_style_parsing();
    let url: UrlExtraData = url::Url::parse("about:blank").unwrap().into();

    let mut media: Vec<String> = MEDIA_LISTS.iter().map(|s| (*s).to_owned()).collect();
    feature_forms(MEDIA_NAMES, &mut media);
    for ty in MEDIA_TYPES {
        for prefix in MEDIA_PREFIXES {
            for suffix in MEDIA_SUFFIXES {
                media.push(format!("{prefix}{ty}{suffix}"));
            }
        }
    }
    let mut container: Vec<String> = CONTAINER_EXTRA.iter().map(|s| (*s).to_owned()).collect();
    feature_forms(CONTAINER_NAMES, &mut container);
    for prefix in CONTAINER_PREFIXES {
        for body in CONTAINER_BODIES {
            container.push(format!("{prefix}{body}"));
            container.push(format!("{prefix}{body}, x (height)"));
        }
    }

    let mut mismatches = Vec::new();
    let mut unported = Vec::new();
    for text in &media {
        let theirs = stylo_media(&url, text);
        match media_query_list(text) {
            Specified::Parsed(Some(ours)) if ours == theirs => {}
            Specified::Unported => unported.push(text.clone()),
            ours => mismatches.push(format!("@media {text:?}: ours {ours:?}, Stylo {theirs:?}")),
        }
        if self_contained(text) {
            let sheet = stylo_sheet_prelude(&url, "media", text);
            if sheet.as_deref() != Some(theirs.as_str()) {
                mismatches.push(format!(
                    "@media {text:?}: sheet {sheet:?}, Stylo {theirs:?}"
                ));
            }
        }
    }
    for text in &container {
        let theirs = stylo_container(&url, text);
        match container_condition(text) {
            Specified::Parsed(ours) if ours == theirs => {}
            Specified::Unported => unported.push(text.clone()),
            ours => mismatches.push(format!(
                "@container {text:?}: ours {ours:?}, Stylo {theirs:?}"
            )),
        }
        if self_contained(text) {
            let sheet = stylo_sheet_prelude(&url, "container", text);
            if sheet != theirs {
                mismatches.push(format!(
                    "@container {text:?}: sheet {sheet:?}, Stylo {theirs:?}"
                ));
            }
        }
    }
    // Only tree-counting functions and `progress()` (not ported by `wega-css-calc`) may
    // leave a list unported.
    unported.retain(|t| !t.contains("sibling-index(") && !t.contains("progress("));
    assert!(unported.is_empty(), "unexpectedly unported: {unported:#?}");
    assert!(
        mismatches.is_empty(),
        "{} of {} differ:\n{}",
        mismatches.len(),
        media.len() + container.len(),
        mismatches.join("\n")
    );
}
