use super::*;

// ------------------------------------------------- CSS token fuzzing ----

/// Token soup for the CSS parsers: unbalanced brackets, odd units, huge and
/// non-finite numbers, `!important` in every position, unterminated strings
/// and comments, escapes, non-ASCII.
const CSS_TOKENS: &[&str] = &[
    "{",
    "}",
    "(",
    ")",
    "[",
    "]",
    ";",
    ":",
    ",",
    "!",
    "!important",
    "! important",
    "!IMPORTANT",
    "/",
    "*",
    "+",
    ">",
    "~",
    "|",
    "#",
    ".",
    "&",
    "%",
    "@media",
    "@media screen and (min-width: 1px)",
    "@font-face",
    "@import",
    "@supports",
    "@layer",
    "@keyframes",
    "@",
    "url(",
    "url(\"a\")",
    "url(x",
    "\"",
    "'",
    "\"unterminated",
    "'é",
    "/*",
    "*/",
    "<!--",
    "-->",
    "\\",
    "\\66 oo",
    "\\0",
    "\\fffffff",
    "-",
    "--x",
    "--",
    "var(--x)",
    "var(",
    "calc(",
    "calc(1px + )",
    "min(",
    "max(1px,",
    "clamp(",
    "-webkit-calc(",
    "calc(1px / 0)",
    "calc(1px * 2px)",
    "calc(100%-1px)",
    "calc(((((1px)))))",
    "min(100% - 2rem, 1200px)",
    "clamp(1rem, 2.5vw, 2rem)",
    "calc(var(--x) * -1)",
    "1vw",
    "100dvh",
    "1e39vmax",
    "rgb(",
    "rgba(1,2,3,4,5)",
    "hsl(",
    "#fff",
    "#é1",
    "#한글",
    "#12345678",
    "#",
    "repeat(",
    "repeat(0,",
    "repeat(99999999, 1px)",
    "repeat(auto-fill,",
    "repeat(auto-fit, minmax(1px, 1fr))",
    "repeat(auto-fill, 0px)",
    "fit-content(",
    "fit-content(1px)",
    "[a]",
    "[a-start b]",
    "grid-area: a",
    "minmax(",
    "span",
    "fr",
    "1fr",
    "0",
    "-0",
    "1",
    "-1",
    "0.5",
    ".5e",
    "1e",
    "1e39",
    "-1e39",
    "1e-999",
    "3.4e38",
    "99999999999999999999",
    "NaN",
    "inf",
    "1px",
    "-1px",
    "1em",
    "1qq",
    "1\\px",
    "1%",
    "1e39%",
    "100vw",
    "1dppx",
    "+-1",
    "1.2.3",
    "a",
    "div",
    "*",
    "*|*",
    "|a",
    "a|",
    "::before",
    "::after",
    ":before",
    "::-webkit-",
    "::-webkit-scrollbar-thumb",
    "::placeholder",
    ":is(a,",
    ":where(",
    ":where(:is(",
    ":checked",
    ":lang(",
    ":lang(en",
    ":lang(\"\")",
    ":dir(",
    ":dir(rtl)",
    ":target",
    ":popover-open",
    ":placeholder-shown",
    ":indeterminate",
    ":disabled",
    ":enabled",
    ":focus-visible",
    ":focus-within",
    ":hover",
    ":not(",
    ":not(a)",
    ":nth-child(2n+1)",
    ":nth-child(",
    ":is(",
    ":has(",
    "[a=",
    "[a=\"b\"]",
    "[a~",
    "a > > b",
    "display",
    "width",
    "margin",
    "padding",
    "flex",
    "grid-template-columns",
    "grid-template-areas",
    "grid-row",
    "background",
    "border-radius",
    "box-shadow",
    "transform",
    "rotate(",
    "matrix(1,2,3,4,5,6)",
    "translate(1e39px)",
    "scale(",
    "linear-gradient(",
    "radial-gradient(red,",
    "inset",
    "solid",
    "none",
    "auto",
    "inherit",
    "\"a b\" \"c\"",
    "\"\"",
    "\".\"",
    "안녕",
    "😀",
    "\u{0}",
    "\u{feff}",
    "\u{fffd}",
    " ",
    "  ",
    "\n",
    "\t",
];

/// Property names whose values go through a dedicated parser — the token
/// soup is aimed at them half the time.
const CSS_DEDICATED: &[&str] = &[
    "background",
    "background-position",
    "border-radius",
    "box-shadow",
    "text-shadow",
    "transform",
    "flex",
    "margin",
    "padding",
    "grid-template-columns",
    "grid-template-rows",
    "grid-template-areas",
    "grid-template",
    "grid-column",
    "grid-row",
    "font-size",
    "width",
    "color",
    "background-color",
    "line-height",
    "border",
    "font",
    "gap",
    // Follow-up F2: Chrome `-webkit-` aliases.
    "-webkit-transform",
    "-webkit-box-shadow",
    "-webkit-flex",
    // Follow-up F1: logical properties.
    "inline-size",
    "margin-inline",
    "padding-block",
    "inset-inline",
    "border-inline",
    "border-block-color",
    // Step 1b value parsers.
    "border-top",
    "border-width",
    "border-style",
    "border-color",
    "font-family",
    "background-size",
    "clip",
    "clip-path",
    "inset",
    "transition",
    "animation",
    "all",
    // Step 1c: custom properties and `var()` (cycles, doubling chains,
    // shorthands and functions around a reference).
    "--a",
    "--b",
    "padding",
]; // (padding twice: weights var() inside a shorthand)

/// Pieces of `@media` preludes: real features, values, range operators,
/// `calc`, logic words, and the token soup's breakage.
const MEDIA_TOKENS: &[&str] = &[
    "screen",
    "print",
    "all",
    "not",
    "only",
    "and",
    "or",
    ",",
    "(",
    ")",
    "(min-width: 768px)",
    "(max-width:1e39px)",
    "(width >= 1px)",
    "(1px < width <= 2e9px)",
    "(width<calc(48rem - .02px))",
    "(width < calc(1px + ))",
    "calc(",
    "(prefers-color-scheme: dark)",
    "(hover)",
    "(orientation: portrait)",
    "(aspect-ratio: 0/0)",
    "(min-aspect-ratio: 16/9)",
    "(-webkit-min-device-pixel-ratio: 2)",
    "(min-resolution: 1e39dpi)",
    "(color)",
    "(frobnicate)",
    "(--custom)",
    "(min-width: -1px)",
    "(height: 0)",
    "(width: 50vmin)",
    "<",
    "<=",
    ">",
    "=",
    "1px",
    "1e39px",
    "NaN",
    "width",
    ":",
    "{",
    "}",
    ";",
    "\"",
    "/*",
    "\\",
    "안녕",
];

/// An `@media` prelude: a few media tokens, sometimes very deep `(((…`.
fn media_prelude(rng: &mut Rng) -> String {
    let mut out = String::new();
    if rng.chance(5) {
        let depth = rng.range(30, 400);
        out.push_str(&"(".repeat(depth));
        out.push_str("min-width: 1px");
        out.push_str(&")".repeat(rng.range(0, depth + 1)));
        return out;
    }
    for _ in 0..rng.range(0, 7) {
        out.push_str(rng.pick_str(MEDIA_TOKENS));
        if rng.chance(70) {
            out.push(' ');
        }
    }
    out
}

/// `@layer` preludes: names, dotted names, lists, anonymous, and the
/// invalid forms (space-separated, dangling dots, digits, CSS-wide words).
const LAYER_PRELUDES: &[&str] = &[
    "",
    "a",
    "b",
    "base",
    "a.b",
    "a.b.c",
    "a, b",
    "reset, base, a.b",
    "b, a",
    "a b",
    "a.",
    ".a",
    "a..b",
    "1x",
    "inherit",
    "a,",
    "(a)",
    "안녕",
    "{",
];

/// Pieces of `@supports` conditions: declarations (known, unknown,
/// unrendered, fallback values, custom), `selector()`, logic words, odd
/// functions, and breakage.
const SUPPORTS_TOKENS: &[&str] = &[
    "(display: grid)",
    "(display:flexbox)",
    "(position: sticky)",
    "(--x: 0)",
    "(width: 100vw)",
    "(color: var(--x))",
    "(-webkit-mask-image: none)",
    "(frobnicate: 1)",
    "(colour)",
    "selector(:is(a, :foo))",
    "selector(div > p)",
    "selector(",
    "font-tech(color-COLRv1)",
    "not",
    "and",
    "or",
    "(",
    ")",
    ":",
    "{",
    "}",
    ";",
    "\"",
    "안녕",
];

/// A `@supports` prelude: a few condition tokens, sometimes very deep `(((…`.
fn supports_prelude(rng: &mut Rng) -> String {
    if rng.chance(5) {
        let depth = rng.range(30, 400);
        return format!(
            "{}display: grid{}",
            "(".repeat(depth),
            ")".repeat(rng.range(0, depth + 1))
        );
    }
    let mut out = String::new();
    for _ in 0..rng.range(0, 6) {
        out.push_str(rng.pick_str(SUPPORTS_TOKENS));
        if rng.chance(70) {
            out.push(' ');
        }
    }
    out
}

/// A layer prelude; now and then a dotted name past the nesting cap.
fn layer_prelude(rng: &mut Rng) -> String {
    if rng.chance(3) {
        return vec!["a"; rng.range(30, 200)].join(".");
    }
    rng.pick_str(LAYER_PRELUDES).to_string()
}

/// The opening of one grouping block: `@media`, `@layer` or `@supports`.
fn group_open(rng: &mut Rng) -> String {
    match rng.below(10) {
        0..=4 => format!("@media {}{{", media_prelude(rng)),
        5..=7 => format!("@layer {}{{", layer_prelude(rng)),
        _ => format!("@supports {}{{", supports_prelude(rng)),
    }
}

fn token_soup(rng: &mut Rng, len: usize) -> String {
    let mut out = String::new();
    for _ in 0..len {
        out.push_str(rng.pick_str(CSS_TOKENS));
        if rng.chance(50) {
            out.push(' ');
        }
    }
    out
}

/// A CSS input: pure soup, or rule-shaped text with soup values (so the
/// dedicated value parsers actually see the garbage). Returns the
/// stylesheet text and, separately, the declaration bodies (what a
/// `style=""` attribute would hold).
/// `val_rng`: round 4 step 5's value syntax, a separate stream that only
/// adds declarations, so the main stream's sheets stay as they were.
pub(super) fn css_input(
    rng: &mut Rng,
    val_rng: &mut Rng,
    color_rng: &mut Rng,
    content_rng: &mut Rng,
    paint_rng: &mut Rng,
) -> (String, String) {
    if rng.chance(30) {
        let len = rng.range(0, 60);
        let soup = token_soup(rng, len);
        return (soup.clone(), soup);
    }
    const SELECTORS: &[&str] = &[
        "*",
        "div",
        ".a",
        "p span",
        "div > a",
        "td",
        "ul li",
        "input",
        "button",
        ":is(.a, :frob) p",
        ":where(#x, div) a",
        "a::before, .a",
        "::-webkit-scrollbar-thumb:hover, div",
        ":is(:is(:is(:where(a))))",
        ":is(:is(a b) c) d",
        "a::-moz-selection, .a",
        ":has(a), p",
        "p::before::marker",
        ":is(",
        "input:checked ~ div",
        ":focus-within > a, button:disabled",
        "select:enabled option:checked",
        "fieldset:disabled input:focus-visible",
    ];
    let mut sheet = String::new();
    let mut bodies = String::new();
    // `@media`/`@layer` blocks around the rules: usually 1–3 deep,
    // sometimes past the parser's nesting cap; not always closed. Layer
    // statements (`@layer a, b;`) now and then, inside or outside.
    let media_depth = match rng.below(10) {
        0..=5 => 0,
        6..=8 => rng.range(1, 4),
        _ => rng.range(30, 200),
    };
    if rng.chance(10) {
        sheet.push_str(&format!("@layer {};", layer_prelude(rng)));
    }
    for _ in 0..media_depth {
        sheet.push_str(&group_open(rng));
    }
    if rng.chance(10) {
        sheet.push_str(&format!("@layer {};", layer_prelude(rng)));
    }
    for _ in 0..rng.range(1, 5) {
        if rng.chance(25) {
            let selector_len = rng.range(1, 4);
            sheet.push_str(&token_soup(rng, selector_len));
        } else {
            sheet.push_str(rng.pick_str(SELECTORS));
        }
        sheet.push('{');
        let mut body = String::new();
        for _ in 0..rng.range(1, 5) {
            let property = *rng.pick(CSS_DEDICATED);
            body.push_str(property);
            body.push(':');
            body.push_str(&soup_value(rng, property));
            if rng.chance(85) {
                body.push(';');
            }
        }
        if val_rng.chance(30) {
            body.push_str(&soup_layout_value(val_rng));
        }
        if paint_rng.chance(30) {
            body.push_str(&soup_paint_value(paint_rng));
        }
        if color_rng.chance(30) {
            let property =
                *color_rng.pick(&["color", "background", "border-color", "outline-color"]);
            body.push_str(&format!("{property}:{};", soup_color(color_rng, true)));
        }
        sheet.push_str(&body);
        bodies.push_str(&body);
        if rng.chance(90) {
            sheet.push('}');
        }
    }
    for _ in 0..media_depth {
        if rng.chance(90) {
            sheet.push('}');
        }
    }
    // Round 4 5c-1: `::before`/`::after` rules with `content` (their own
    // cascade), from a separate stream.
    if content_rng.chance(40) {
        for _ in 0..content_rng.range(1, 4) {
            sheet.push_str(&soup_generated_rule(content_rng));
        }
    }
    // Step 1c review: `var()` nesting far past `css::MAX_VAR_NESTING` —
    // nested blocks in a fallback, nested fallbacks, nested functions, and
    // a long custom-property chain on one node (each a recursion if
    // unbounded; an overflow aborts).
    if rng.chance(6) {
        let depth = rng.range(20, 5000);
        let deep = match rng.below(4) {
            0 => format!(
                "p{{width:var(--x,{}1px{})}}",
                "(".repeat(depth),
                ")".repeat(depth)
            ),
            1 => format!(
                "p{{width:{}1px{}}}",
                "var(--x,".repeat(depth),
                ")".repeat(depth)
            ),
            2 => format!(
                "p{{color:{}red{}}}",
                "light-dark(".repeat(depth),
                ",blue)".repeat(depth)
            ),
            _ => {
                let mut chain = String::from(":root{");
                for i in 0..depth.min(3000) {
                    chain.push_str(&format!("--c{i}:var(--c{});", i + 1));
                }
                chain.push_str("} p{width:var(--c0)}");
                chain
            }
        };
        sheet.push_str(&deep);
    }
    (sheet, bodies)
}

/// Round 4 5c-2… paint-side values for the soup (their own stream):
/// `outline` (5c-2), gradients and background layers (5c-3), positions
/// (5c-4), with odd numbers swapped in.
fn soup_paint_value(rng: &mut Rng) -> String {
    let template = *rng.pick(&[
        "outline:1px solid #0000",
        "outline:thin dotted",
        "outline:0 none",
        "outline:auto",
        "outline:1px 1px",
        "outline:hidden",
        "outline:1px solid CanvasText",
        "outline:max(1px,.1rem) dashed currentcolor",
        // 5c-3: gradients and layers.
        "background:linear-gradient(1deg,red 1%,blue 1px)",
        "background:linear-gradient(to top right,red,blue),green",
        "background:radial-gradient(circle 1px at left 1px,red,blue 1%)",
        "background:radial-gradient(1px 1% at 1% 1px,red 1px 1px,1%,blue)",
        "background:red,url(a.png)",
        "background-image:none,linear-gradient(1turn,red,blue),url(b.png)",
        "background:linear-gradient(1rad,#fff 0,rgba(1,1,1,.1) 1%,#000 1e1px)",
        "background:currentColor",
        // 5c-4: positions.
        "background-position:top 1% right 1px",
        "background-position:right 1px center,left top",
        "background:url(a.png) right 1px bottom 1% / 1px 1px",
        "background-position:center 1px top",
        "object-position:1% 1px",
        "transform-origin:top left 1px",
        "-webkit-transform-origin:center center",
        "perspective-origin:left 1% top",
    ]);
    const ODD: &[&str] = &["1e39", "-1", "0", "1e-39", "2147483648", "auto", "/"];
    let mut out = String::new();
    for ch in template.chars() {
        if ch == '1' && rng.chance(40) {
            out.push_str(rng.pick_str(ODD));
        } else {
            out.push(ch);
        }
    }
    if rng.chance(10) {
        out.push_str(" !important");
    }
    out.push(';');
    out
}

/// A `::before`/`::after` rule for the soup (5c-1, its own stream):
/// `content` lists, alternative text, `attr()`, counters, quotes, hostile
/// strings, `display: none`, `!important`, stateful pseudo-classes.
fn soup_generated_rule(rng: &mut Rng) -> String {
    let selector = *rng.pick(&[
        "p::before",
        ".a::after",
        "a:before",
        "span::after, div",
        "*::before",
        "button:hover::before",
        "::before",
        "li::marker",
    ]);
    let content = *rng.pick(&[
        "\"x\"",
        "\"\\f8ff\" / \"alt\"",
        "\"\\e93f\" / \"\"",
        "attr(href) \" \" attr(title)",
        "counter(li) \".\"",
        "counters(x, \".\", lower-alpha)",
        "open-quote \"q\" close-quote close-quote",
        "url(a.png) / \"img\"",
        "none",
        "normal",
        "\"a\" /",
        "attr()",
        "\"unterminated",
        "inherit",
    ]);
    let extra = *rng.pick(&[
        "",
        "display: none;",
        "display: block;",
        "content: \"later\" !important;",
    ]);
    let long = if rng.chance(5) {
        "x".repeat(70_000)
    } else {
        String::new()
    };
    format!("{selector} {{ content: {content}{long}; {extra} }}")
}

/// Round 4 step 5b colour syntax (from its own stream): modern and legacy
/// `rgb()`/`hsl()` with odd numbers, units and `none`, system colours.
/// `odd`: swap numbers for odd ones (the layout generator's bounded pool
/// passes false so its cases stay bounded).
pub(super) fn soup_color(rng: &mut Rng, odd: bool) -> String {
    let template = *rng.pick(&[
        "rgb(1 2 3)",
        "rgb(1 2 3 / 1%)",
        "rgba(1, 2, 3, .1)",
        "rgb(1%, 1%, 1%)",
        "rgb(1, 1%, 1)",
        "rgb(none 1 none / none)",
        "hsl(1 1% 1%)",
        "hsla(1, 1%, 1%, .1)",
        "hsl(1turn 1 1 / 1)",
        "hsl(1rad, 1%, 1%)",
        "hsl(none none none)",
        "CanvasText",
        "highlight",
        "ButtonFace",
        "GRAYTEXT",
        "oklch(1% 1 1)",
        "color-mix(in srgb, red 1%, blue)",
    ]);
    const ODD: &[&str] = &[
        "1e39",
        "-1",
        "0",
        "-0",
        "1e-39",
        "2147483648",
        "none",
        "1deg",
        "/",
    ];
    let mut out = String::new();
    for ch in template.chars() {
        if odd && ch == '1' && rng.chance(40) {
            out.push_str(rng.pick_str(ODD));
        } else {
            out.push(ch);
        }
    }
    out
}

/// Round 4 step 5a's syntax for the soup (`val_rng` only): near-valid
/// values with a number or a token sometimes swapped for an odd one.
fn soup_layout_value(rng: &mut Rng) -> String {
    let template = *rng.pick(&[
        "gap:1px 2px",
        "grid-gap:1px 2%",
        "grid-row-gap:1px",
        "overflow:hidden auto",
        "overflow:clip visible",
        "grid-area:1/2/-1/-1",
        "grid-area:1/1/span 1/span 1",
        "grid-row:1/-1",
        "grid-column:a 1/span 1",
        "grid-area:a/b",
        "grid-column:span 0",
        "aspect-ratio:1/1",
        "aspect-ratio:auto 1",
        "flex-flow:row wrap",
        "flex-flow:column wrap-reverse",
        "grid-template-rows:subgrid",
    ]);
    const ODD: &[&str] = &[
        "1e39",
        "-1",
        "0",
        "-0",
        "2147483648",
        "1e-39",
        "/",
        "span",
        "auto",
    ];
    let mut out = String::new();
    for ch in template.chars() {
        if ch == '1' && rng.chance(40) {
            out.push_str(rng.pick_str(ODD));
        } else {
            out.push(ch);
        }
    }
    if rng.chance(10) {
        out.push_str(" !important");
    }
    out.push(';');
    out
}

/// Mostly a near-valid value for `property` with its numbers swapped for
/// odd ones (huge, negative, non-finite, strange units) and a stray token
/// sometimes spliced in; otherwise plain soup.
fn soup_value(rng: &mut Rng, property: &str) -> String {
    if rng.chance(30) {
        let len = rng.range(0, 8);
        return token_soup(rng, len);
    }
    if property != "--a" && property != "--b" && rng.chance(15) {
        return rng
            .pick(&[
                "var(--a)",
                "1px var(--b, 2px)",
                "rgb(var(--a))",
                "calc(var(--a) + 1px)",
                "var(--b, var(--a, red))",
                "var(--nope)",
                "var(--a",
            ])
            .to_string();
    }
    let template = match property {
        "margin-inline" | "padding-block" | "inset-inline" => *rng.pick(&[
            "1px 2px",
            "auto",
            "0",
            "1px 2px 3px",
            "-1e39px auto",
            "50% 1em",
        ]),
        "border-inline" => *rng.pick(&["1px solid red", "0", "thick dashed", "1e39px solid"]),
        "border-block-color" => *rng.pick(&["red blue", "red", "red blue green"]),
        "inline-size" => *rng.pick(&["10px", "-1px", "1e39px", "50%", "auto"]),
        "background" => *rng.pick(&[
            "red url(a.png) 1px 2px no-repeat",
            "url(s.png) -1px -1px / 1px 1px no-repeat",
            "none",
            "linear-gradient(90deg, red 1%, blue)",
            "#fff",
        ]),
        "background-position" => *rng.pick(&["1px 2px", "left 1px top", "center 50%"]),
        "border-radius" => *rng.pick(&["1px", "1px 2px 3px 4px / 5px", "50%"]),
        "box-shadow" | "text-shadow" => *rng.pick(&[
            "1px 2px 3px red",
            "inset 0 0 1px 2px #000",
            "1px 1px",
            "0 1px red, inset 0 1px blue",
            "red 0 0 1px",
        ]),
        "transform" | "-webkit-transform" => *rng.pick(&[
            "rotate(1deg) translate(1px, 2px)",
            "scale(2) matrix(1,0,0,1,1,1)",
            "translateX(1%)",
            // Follow-up F2.
            "none",
            "translate(-50%, -50%)",
            "translate3d(1e39px, 0, 1px) translateZ(0)",
            "matrix(1e39, 0, 0, -1e39, 1e39, 0)",
            "matrix(0, 0, 0, 0, 0, 0) scale3d(150%, -1, 0)",
            "rotateZ(1turn) TRANSLATEY(-1e39%)",
        ]),
        "color" | "background-color" => *rng.pick(&[
            "tan",
            "RebeccaPurple",
            "#f008",
            "#11223380",
            "#12345",
            "currentcolor",
            "transparent",
        ]),
        "flex" => *rng.pick(&["1 1 0%", "2 3", "1px", "none", "1 1 0", "auto 1", "1"]),
        "grid-template-columns" | "grid-template-rows" => *rng.pick(&[
            "1fr 2fr",
            "repeat(3, 1px) minmax(1px, 1fr)",
            "1px auto 1%",
            "repeat(2, 1fr 1px)",
            "minmax(0,1fr) min-content",
            "minmax(1px,59.25rem) max-content minmax(min-content, auto)",
        ]),
        "grid-template" => *rng.pick(&[
            "min-content 1fr min-content / 12.25rem minmax(0,1fr)",
            "auto / 1px minmax(0,1fr)",
            "\"a b\" 1px 'c d' / 1fr 1fr",
            "none",
            "1fr / ",
        ]),
        "grid-template-areas" => *rng.pick(&["\"a b\" \"c d\"", "\"a\" \"a b\"", "\". .\""]),
        "grid-column" | "grid-row" => *rng.pick(&["1 / span 2", "-1 / 1", "a / b", "span 1"]),
        "font" => *rng.pick(&["bold 1px/2 serif", "1px a", "italic 1em b"]),
        "border" | "border-top" => *rng.pick(&[
            "1px solid red",
            "1px",
            "thick dashed",
            "none",
            "0",
            "medium currentcolor inset",
            "red 1px solid",
            "light-dark(red, blue) 1px solid",
        ]),
        "border-width" => *rng.pick(&["1px 2px", "thin medium thick 1px", "0"]),
        "border-style" => *rng.pick(&["solid none", "hidden", "dotted dashed solid double"]),
        "border-color" => *rng.pick(&["red blue", "currentcolor", "#123 #456 #789 #abc"]),
        "font-family" => *rng.pick(&[
            "\"Helvetica Neue\", Arial, sans-serif",
            "Menlo, monospace",
            "a b c",
        ]),
        "background-size" => {
            *rng.pick(&["224px 242px", "cover", "auto 50%", "contain, 1px", "1em"])
        }
        "clip" => *rng.pick(&["rect(0 0 0 0)", "rect(1px, auto, 1px, auto)", "auto"]),
        "clip-path" => *rng.pick(&["inset(50%)", "inset(0 1px round 1px)", "none"]),
        "inset" => *rng.pick(&["0", "1px auto 1px", "1% 1px 1px 1px"]),
        "transition" | "animation" => *rng.pick(&[
            "opacity .2s ease, transform 1s",
            "spin 1s linear infinite",
            "none",
        ]),
        "all" => *rng.pick(&["unset", "inherit", "initial", "revert"]),
        "--a" => *rng.pick(&[
            "1px",
            "var(--b) var(--b)",
            "255,0,0",
            "var(--a)",
            "",
            "inherit",
        ]),
        "--b" => *rng.pick(&["var(--a, 1px)", "1px 2px", "var(--b)", "solid red"]),
        _ => *rng.pick(&[
            "1px",
            "1px 2px 3px 4px",
            "1%",
            "1em",
            "1",
            "red",
            "calc(1% - 1px)",
            "min(1px, 2%) max(1vw, 1px)",
        ]),
    };
    const NUMBERS: &[&str] = &[
        "0",
        "-1",
        "1e39",
        "-1e39",
        "3e38",
        "1e-39",
        "99999999999",
        "0.0000001",
        "1e9",
        "-0",
        "2147483648",
    ];
    const UNITS: &[&str] = &["px", "%", "em", "fr", "deg", "qq", "", "e", "vw", "rem"];
    let mut out = String::new();
    let mut chars = template.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '1' && rng.chance(50) {
            out.push_str(rng.pick_str(NUMBERS));
            // Swallow the template's own unit sometimes and put a strange one.
            if rng.chance(30) {
                while chars
                    .peek()
                    .is_some_and(|c| c.is_ascii_alphabetic() || *c == '%')
                {
                    chars.next();
                }
                out.push_str(rng.pick_str(UNITS));
            }
        } else {
            out.push(ch);
        }
        if ch == ' ' && rng.chance(5) {
            out.push_str(rng.pick_str(CSS_TOKENS));
            out.push(' ');
        }
    }
    if rng.chance(10) {
        out.push_str(" !important");
    }
    out
}

/// A small fixed page whose elements every soup stylesheet can match, so
/// whatever survives parsing also goes through cascade + layout + paint.
pub(super) const SOUP_PAGE: &str = "<!DOCTYPE html><html><body><div class=\"a\"><p>text 안녕</p><span>x</span>\
     <div style=\"display:grid\"><a href=\"#\">l</a><div>g</div></div><table><tr><td>c</td></tr></table>\
     <ul><li>i</li></ul><input type=\"text\"><button>b</button><img alt=\"i\">\
     <input type=\"checkbox\" checked><fieldset disabled><input></fieldset>\
     <select><optgroup><option>o</option></optgroup><option>p</option></select></div></body></html>";

/// One soup input through every parser entry point, then (if anything
/// survived) cascade + layout + paint + rasterization on [`SOUP_PAGE`]. Ok = how many
/// declarations survived parsing, so the long run can show the soup
/// actually reaches the value parsers.
fn css_soup_case(seed: u64) -> Result<usize, Failure> {
    let mut rng = Rng::new(seed ^ 0xC55_F022);
    let mut val_rng = Rng::new(seed ^ 0x0005_50FA);
    let mut color_rng = Rng::new(seed ^ 0x00C0_50FA);
    let mut content_rng = Rng::new(seed ^ 0x00C0_4E47);
    let mut paint_rng = Rng::new(seed ^ 0x0050_C4A1);
    let (source, bodies) = css_input(
        &mut rng,
        &mut val_rng,
        &mut color_rng,
        &mut content_rng,
        &mut paint_rng,
    );
    let short_len = rng.range(0, 12);
    let prelude = media_prelude(&mut rng);
    let condition = supports_prelude(&mut rng);
    let outcome = quietly(|| {
        // `@supports` on its own (the public `CSS.supports()` entry).
        if let Some(parsed) = css::supports::SupportsCondition::parse(&condition) {
            let _ = css::supports::evaluate(&parsed);
        }
        // `@media` on its own: a soup query list at odd viewports, and a
        // soup `media` attribute wrapping the soup sheet.
        let list = css::media::MediaQueryList::parse(&prelude);
        for (w, h) in [(0.0, 0.0), (800.0, 600.0), (f32::MAX, 1.0), (1.0, f32::MAX)] {
            let _ = css::media::evaluate(&list, &css::media::MediaContext::new(w, h));
        }
        let scoped = css::media::scope_sheet(&source, Some(&prelude));
        let _ = css::parse(&scoped).expect("css::parse recovers");
        let sheet = css::parse(&source).expect("css::parse recovers");
        let _ = css::parse_with_report(&source);
        let inline = css::parse_inline_style(&bodies);
        let _ = css::parse_inline_style(&source);
        let _ = css::parse_selector(&source);
        // Short prefixes too: `parse_selector` mostly sees short inputs.
        let short: String = source.chars().take(short_len).collect();
        let _ = css::parse_selector(&short);
        let survived = sheet
            .rules
            .iter()
            .map(|r| r.declarations.len())
            .sum::<usize>()
            + inline.len();
        let mut same = true;
        if !sheet.rules.is_empty() {
            let document = html::parse(SOUP_PAGE).expect("html5ever never fails");
            same = index_matches_flat(&document, &sheet, &source);
            let view = view::build_document_view(
                &document,
                &[sheet],
                800,
                600,
                None,
                &HashMap::new(),
                style::InteractionState::default(),
            )
            .expect("a parsed document always has a root");
            // And the pixels: soup transforms / shadows / radii reach
            // tiny-skia the way the window and agent screenshots do.
            let _ = mb_render::render::rasterize(&view.commands, 400, 300);
        }
        (survived, same)
    });
    match outcome {
        Ok((survived, true)) => Ok(survived),
        Ok((_, false)) => Err(index_mismatch(&source)),
        Err(payload) => Err(Failure {
            kind: Kind::Panic,
            detail: format!("{} — css: {source:?}", panic_message(payload.as_ref())),
        }),
    }
}

struct SoupReport {
    failures: Vec<(u64, Failure)>,
    survived_declarations: usize,
}

fn run_css_soup(first: u64, count: u64) -> SoupReport {
    install_quiet_panic_hook();
    let mut report = SoupReport {
        failures: Vec::new(),
        survived_declarations: 0,
    };
    let mut seen = std::collections::BTreeSet::new();
    for seed in first..first + count {
        match css_soup_case(seed) {
            Ok(n) => report.survived_declarations += n,
            Err(failure) => {
                if seen.insert(signature(&failure)) {
                    report.failures.push((seed, failure));
                    if report.failures.len() >= 10 {
                        break;
                    }
                }
            }
        }
    }
    report
}

pub(super) fn fail_css(failures: &[(u64, Failure)], count: u64) {
    if failures.is_empty() {
        return;
    }
    for (seed, failure) in failures {
        eprintln!("=== css seed {seed}: {}", failure.detail);
    }
    panic!(
        "css token fuzzer: {} panic site(s) in {count} inputs",
        failures.len()
    );
}

#[test]
fn css_token_fuzz_never_panics() {
    let report = run_css_soup(1, 500);
    fail_css(&report.failures, 500);
    // The soup must reach the value parsers, not just bounce off selectors.
    assert!(
        report.survived_declarations > 100,
        "only {} declarations survived 500 inputs",
        report.survived_declarations
    );
}

#[test]
#[ignore = "long run: MB_FUZZ_CASES=100000 cargo test --release -p mb-render --test fuzz_layout -- --ignored --nocapture"]
fn css_token_fuzz_long_run() {
    let first = env_u64("MB_FUZZ_SEED", 1);
    let count = env_u64("MB_FUZZ_CASES", 10_000);
    let started = Instant::now();
    let report = run_css_soup(first, count);
    eprintln!(
        "[fuzz] css: {count} inputs, {:.1}s, {} declarations survived parsing, {} panic site(s)",
        started.elapsed().as_secs_f64(),
        report.survived_declarations,
        report.failures.len()
    );
    fail_css(&report.failures, count);
}
