use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use mako_render::{Color, rgb};
use mako_world::ItemStack;

pub use crate::font::Format;
use serde_json::Value;

const MAX_DEPTH: usize = 32;
const MAX_SPANS: usize = 256;
const WHITE: u32 = 0xffffff;

const NAMED: [(&str, char, u32); 16] = [
    ("black", '0', 0x000000),
    ("dark_blue", '1', 0x0000aa),
    ("dark_green", '2', 0x00aa00),
    ("dark_aqua", '3', 0x00aaaa),
    ("dark_red", '4', 0xaa0000),
    ("dark_purple", '5', 0xaa00aa),
    ("gold", '6', 0xffaa00),
    ("gray", '7', 0xaaaaaa),
    ("dark_gray", '8', 0x555555),
    ("blue", '9', 0x5555ff),
    ("green", 'a', 0x55ff55),
    ("aqua", 'b', 0x55ffff),
    ("red", 'c', 0xff5555),
    ("light_purple", 'd', 0xff55ff),
    ("yellow", 'e', 0xffff55),
    ("white", 'f', 0xffffff),
];

#[derive(Debug, Clone, PartialEq)]
pub struct Span {
    pub text: String,
    pub color: Color,
    pub format: Format,
}

#[derive(Debug, Default)]
pub struct Translations {
    map: HashMap<String, String>,
}

impl Translations {
    pub fn parse(lang: &str) -> Self {
        let mut translations = Self::default();
        translations.extend(lang);
        translations
    }

    pub fn extend(&mut self, lang: &str) {
        self.map.extend(
            lang.lines()
                .filter(|l| !l.starts_with('#'))
                .filter_map(|l| l.split_once('='))
                .map(|(k, v)| (k.trim().to_string(), v.to_string())),
        );
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.map.get(key).map(String::as_str)
    }

    pub fn needs_unicode_font(&self) -> bool {
        let (mut wide, mut total) = (0usize, 0usize);
        for value in self.map.values() {
            for c in value.chars() {
                total += 1;
                wide += usize::from(u32::from(c) >= 256);
            }
        }
        total > 0 && wide as f32 / total as f32 > 0.1
    }

    fn format(&self, key: &str, args: &[Vec<Styled>], style: &Style, out: &mut Vec<Styled>) {
        let Some(pattern) = self.map.get(key) else {
            push_legacy(key, style, out);
            for arg in args {
                push_legacy(" ", style, out);
                append_argument(arg, out);
            }
            return;
        };
        let mut text = String::new();
        let mut next = 0;
        let mut chars = pattern.chars().peekable();
        while let Some(c) = chars.next() {
            if c != '%' {
                text.push(c);
                continue;
            }
            let mut digits = String::new();
            while let Some(d) = chars.peek().filter(|d| d.is_ascii_digit()) {
                digits.push(*d);
                chars.next();
            }
            if !digits.is_empty() && chars.peek() == Some(&'$') {
                chars.next();
            }
            match chars.next() {
                Some('s') | Some('d') => {
                    let index = digits
                        .parse::<usize>()
                        .ok()
                        .and_then(|i| i.checked_sub(1))
                        .unwrap_or_else(|| {
                            next += 1;
                            next - 1
                        });
                    if let Some(arg) = args.get(index) {
                        push_legacy(&text, style, out);
                        text.clear();
                        append_argument(arg, out);
                    }
                }
                Some('%') => text.push('%'),
                Some(other) => {
                    text.push('%');
                    text.push(other);
                }
                None => text.push('%'),
            }
        }
        push_legacy(&text, style, out);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Click {
    OpenUrl(String),
    RunCommand(String),
    SuggestCommand(String),
    Screenshot(crate::screenshot_actions::Action, PathBuf),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Hover {
    Text(Vec<Span>),
    Item(ItemStack),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Styled {
    pub span: Span,
    pub click: Option<Arc<Click>>,
    pub hover: Option<Arc<Hover>>,
}

#[derive(Clone)]
struct Style {
    color: Color,
    format: Format,
    click: Option<Arc<Click>>,
    hover: Option<Arc<Hover>>,
}

pub fn parse(json: &str, lang: &Translations) -> Vec<Span> {
    parse_styled(json, lang)
        .into_iter()
        .map(|styled| styled.span)
        .collect()
}

pub fn parse_styled(json: &str, lang: &Translations) -> Vec<Styled> {
    let value = serde_json::from_str::<Value>(json).unwrap_or(Value::String(json.to_string()));
    let mut spans = Vec::new();
    let base = Style {
        color: rgb(WHITE),
        format: Format::default(),
        click: None,
        hover: None,
    };
    walk(&value, &base, lang, 0, &mut spans);
    spans.retain(|s| !s.span.text.is_empty());
    spans
}

pub fn legacy(text: &str, base: Color) -> Vec<Span> {
    let style = Style {
        color: base,
        format: Format::default(),
        click: None,
        hover: None,
    };
    let mut out = Vec::new();
    push_legacy(text, &style, &mut out);
    out.into_iter().map(|styled| styled.span).collect()
}

pub fn legacy_from(text: &str, start: (Color, Format), reset: Color) -> Vec<Span> {
    let style = Style {
        color: reset,
        format: Format::default(),
        click: None,
        hover: None,
    };
    let mut out = Vec::new();
    push_legacy_from(text, start, &style, &mut out);
    out.into_iter().map(|styled| styled.span).collect()
}

pub fn plain(spans: &[Span]) -> String {
    spans.iter().map(|s| s.text.as_str()).collect()
}

pub fn sign_text(spans: &[Span], max_chars: usize) -> String {
    let white = rgb(WHITE);
    let mut out = String::new();
    let mut used = 0;
    let (mut color, mut bold) = ('r', false);
    for span in spans {
        let code = NAMED
            .iter()
            .find(|(_, _, value)| span.color != white && rgb(*value) == span.color)
            .map_or('r', |(_, code, _)| *code);
        if code != color || (bold && !span.format.bold) {
            out.push('§');
            out.push(code);
            (color, bold) = (code, false);
        }
        if span.format.bold && !bold {
            out.push_str("§l");
            bold = true;
        }
        for c in span.text.chars().filter(|c| *c != '§') {
            if used >= max_chars {
                return out;
            }
            out.push(c);
            used += 1;
        }
    }
    out
}

pub fn linkify(pieces: &[Styled]) -> Vec<Styled> {
    let mut out = Vec::new();
    for piece in pieces {
        if piece.click.is_some() {
            out.push(piece.clone());
            continue;
        }
        let text = &piece.span.text;
        let mut cursor = 0;
        while cursor < text.len() {
            let Some(start) = next_url_start(text, cursor) else {
                push_plain(&text[cursor..], piece, &mut out);
                break;
            };
            if start > cursor {
                push_plain(&text[cursor..start], piece, &mut out);
            }
            let scheme = scheme_len(&text[start..]).unwrap_or(0);
            let run_end = consume_url(text, start);
            let end = trim_url_end(text, start, run_end);
            if end <= start + scheme {
                push_plain(&text[start..run_end], piece, &mut out);
                cursor = run_end;
                continue;
            }
            let url = &text[start..end];
            out.push(Styled {
                span: Span {
                    text: url.to_string(),
                    color: piece.span.color,
                    format: piece.span.format,
                },
                click: Some(Arc::new(Click::OpenUrl(url.to_string()))),
                hover: piece.hover.clone(),
            });
            cursor = end;
        }
    }
    out
}

fn push_plain(text: &str, piece: &Styled, out: &mut Vec<Styled>) {
    if text.is_empty() {
        return;
    }
    match out.last_mut() {
        Some(last)
            if last.click.is_none()
                && last.span.color == piece.span.color
                && last.span.format == piece.span.format
                && last.hover == piece.hover =>
        {
            last.span.text.push_str(text);
        }
        _ => out.push(Styled {
            span: Span {
                text: text.to_string(),
                color: piece.span.color,
                format: piece.span.format,
            },
            click: None,
            hover: piece.hover.clone(),
        }),
    }
}

fn scheme_len(rest: &str) -> Option<usize> {
    if rest
        .get(..7)
        .is_some_and(|s| s.eq_ignore_ascii_case("http://"))
    {
        return Some(7);
    }
    if rest
        .get(..8)
        .is_some_and(|s| s.eq_ignore_ascii_case("https://"))
    {
        return Some(8);
    }
    None
}

fn next_url_start(text: &str, from: usize) -> Option<usize> {
    text.char_indices()
        .skip_while(|&(i, _)| i < from)
        .find(|&(i, c)| (c == 'h' || c == 'H') && scheme_len(&text[i..]).is_some())
        .map(|(i, _)| i)
}

fn is_url_char(c: char) -> bool {
    c.is_ascii_alphanumeric()
        || matches!(
            c,
            '-' | '.'
                | '_'
                | '~'
                | ':'
                | '/'
                | '?'
                | '#'
                | '['
                | ']'
                | '@'
                | '!'
                | '$'
                | '&'
                | '\''
                | '('
                | ')'
                | '*'
                | '+'
                | ','
                | ';'
                | '='
                | '%'
        )
}

fn consume_url(text: &str, start: usize) -> usize {
    let mut end = start;
    for (i, c) in text[start..].char_indices() {
        if !is_url_char(c) {
            break;
        }
        end = start + i + c.len_utf8();
    }
    end
}

fn trim_url_end(text: &str, start: usize, mut end: usize) -> usize {
    while end > start {
        match text[start..end].chars().next_back() {
            Some(c)
                if matches!(
                    c,
                    '.' | ',' | ';' | ':' | '!' | '?' | '\'' | '"' | ')' | ']'
                ) =>
            {
                end -= c.len_utf8();
            }
            _ => break,
        }
    }
    end
}

fn click_event(map: &serde_json::Map<String, Value>) -> Option<Arc<Click>> {
    let event = map.get("clickEvent")?.as_object()?;
    let value = event.get("value")?.as_str()?.to_owned();
    match event.get("action")?.as_str()? {
        "open_url" => Some(Arc::new(Click::OpenUrl(value))),
        "run_command" => Some(Arc::new(Click::RunCommand(value))),
        "suggest_command" => Some(Arc::new(Click::SuggestCommand(value))),
        _ => None,
    }
}

fn hover_event(
    map: &serde_json::Map<String, Value>,
    lang: &Translations,
    depth: usize,
) -> Option<Arc<Hover>> {
    let event = map.get("hoverEvent")?.as_object()?;
    let value = event.get("value")?;
    match event.get("action")?.as_str()? {
        "show_item" => {
            return crate::chat_item::decode(value).map(|stack| Arc::new(Hover::Item(stack)));
        }
        "show_text" => {}
        _ => return None,
    }
    let mut inner = Vec::new();
    let base = Style {
        color: rgb(WHITE),
        format: Format::default(),
        click: None,
        hover: None,
    };
    walk(value, &base, lang, depth + 1, &mut inner);
    let spans: Vec<Span> = inner.into_iter().map(|styled| styled.span).collect();
    (!spans.is_empty()).then(|| Arc::new(Hover::Text(spans)))
}

fn walk(
    value: &Value,
    inherited: &Style,
    lang: &Translations,
    depth: usize,
    out: &mut Vec<Styled>,
) {
    if depth > MAX_DEPTH || out.len() >= MAX_SPANS {
        return;
    }
    match value {
        Value::String(text) => push_legacy(text, inherited, out),
        Value::Array(items) => {
            for item in items {
                walk(item, inherited, lang, depth + 1, out);
            }
        }
        Value::Object(map) => {
            let style = Style {
                color: map
                    .get("color")
                    .and_then(Value::as_str)
                    .and_then(named)
                    .unwrap_or(inherited.color),
                format: Format {
                    italic: flag(map, "italic", inherited.format.italic),
                    bold: flag(map, "bold", inherited.format.bold),
                    underline: flag(map, "underlined", inherited.format.underline),
                    strike: flag(map, "strikethrough", inherited.format.strike),
                    obfuscated: flag(map, "obfuscated", inherited.format.obfuscated),
                },
                click: click_event(map).or_else(|| inherited.click.clone()),
                hover: hover_event(map, lang, depth).or_else(|| inherited.hover.clone()),
            };
            if let Some(text) = map.get("text").and_then(Value::as_str) {
                push_legacy(text, &style, out);
            } else if let Some(key) = map.get("translate").and_then(Value::as_str) {
                let args: Vec<Vec<Styled>> = map
                    .get("with")
                    .and_then(Value::as_array)
                    .map(|with| {
                        with.iter()
                            .map(|arg| {
                                let mut inner = Vec::new();
                                walk(arg, &style, lang, depth + 1, &mut inner);
                                inner
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                lang.format(key, &args, &style, out);
            }
            if let Some(extra) = map.get("extra").and_then(Value::as_array) {
                for item in extra {
                    walk(item, &style, lang, depth + 1, out);
                }
            }
        }
        Value::Number(n) => push_legacy(&n.to_string(), inherited, out),
        Value::Bool(b) => push_legacy(&b.to_string(), inherited, out),
        Value::Null => {}
    }
}

fn named(name: &str) -> Option<Color> {
    NAMED
        .iter()
        .find(|(n, _, _)| *n == name)
        .map(|(_, _, c)| rgb(*c))
}

fn flag(map: &serde_json::Map<String, Value>, key: &str, inherited: bool) -> bool {
    map.get(key).and_then(Value::as_bool).unwrap_or(inherited)
}

pub fn apply_code(
    code: char,
    (color, format): (Color, Format),
    base: (Color, Format),
) -> (Color, Format) {
    let code = code.to_ascii_lowercase();
    if let Some((_, _, hex)) = NAMED.iter().find(|(_, k, _)| *k == code) {
        return (rgb(*hex), Format::default());
    }
    let with = |apply: fn(&mut Format)| {
        let mut format = format;
        apply(&mut format);
        (color, format)
    };
    match code {
        'k' => with(|f| f.obfuscated = true),
        'l' => with(|f| f.bold = true),
        'm' => with(|f| f.strike = true),
        'n' => with(|f| f.underline = true),
        'o' => with(|f| f.italic = true),
        'r' => base,
        _ => (color, format),
    }
}

fn push_legacy(text: &str, base: &Style, out: &mut Vec<Styled>) {
    push_legacy_from(text, (base.color, base.format), base, out);
}

fn push_legacy_from(text: &str, start: (Color, Format), base: &Style, out: &mut Vec<Styled>) {
    let base_state = (base.color, base.format);
    let mut state = start;
    let mut current = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '§' {
            current.push(c);
            continue;
        }
        let Some(code) = chars.next() else { break };
        let next = apply_code(code, state, base_state);
        if next != state {
            flush(&mut current, state, base, out);
            state = next;
        }
    }
    flush(&mut current, state, base, out);
}

fn append_argument(arg: &[Styled], out: &mut Vec<Styled>) {
    for piece in arg {
        if let Some(last) = out.last_mut()
            && last.span.color == piece.span.color
            && last.span.format == piece.span.format
            && last.click == piece.click
            && last.hover == piece.hover
        {
            last.span.text.push_str(&piece.span.text);
        } else if out.len() < MAX_SPANS {
            out.push(piece.clone());
        }
    }
}

fn flush(
    current: &mut String,
    (color, format): (Color, Format),
    style: &Style,
    out: &mut Vec<Styled>,
) {
    if current.is_empty() || out.len() >= MAX_SPANS {
        current.clear();
        return;
    }
    match out.last_mut() {
        Some(last)
            if last.span.color == color
                && last.span.format == format
                && last.click == style.click
                && last.hover == style.hover =>
        {
            last.span.text.push_str(current);
        }
        _ => out.push(Styled {
            span: Span {
                text: std::mem::take(current),
                color,
                format,
            },
            click: style.click.clone(),
            hover: style.hover.clone(),
        }),
    }
    current.clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lang() -> Translations {
        Translations::parse(
            "# comment\nchat.type.text=<%s> %s\nmultiplayer.player.joined=%s joined the game\nswap=%2$s then %1$s\n",
        )
    }

    #[test]
    fn sign_text_keeps_colours_and_bold_as_legacy_codes() {
        let plain = parse("\"Hi\"", &lang());
        assert_eq!(sign_text(&plain, 64), "Hi");
        let json = r#"{"text":"","extra":[{"text":"Play","color":"red","bold":true},{"text":" now"},{"text":"!","color":"white"}]}"#;
        assert_eq!(sign_text(&parse(json, &lang()), 64), "§c§lPlay§r now!");
        assert_eq!(sign_text(&parse(json, &lang()), 3), "§c§lPla");
        let legacy = parse("\"§aGo\"", &lang());
        assert_eq!(sign_text(&legacy, 64), "§aGo");
    }

    #[test]
    fn build_height_warning_formats_the_server_limit() {
        let lang = Translations::parse("build.tooHigh=Height limit for building is %s");
        let spans = parse(
            r#"{"translate":"build.tooHigh","with":["256"],"color":"red"}"#,
            &lang,
        );
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].text, "Height limit for building is 256");
        assert_eq!(spans[0].color, rgb(0xff5555));
    }

    #[test]
    fn italic_comes_from_json_and_legacy_codes() {
        let spans = parse(
            r#"{"text":"a ","italic":true,"extra":[{"text":"b"},{"text":"c","italic":false}]}"#,
            &lang(),
        );
        let flags: Vec<bool> = spans.iter().map(|s| s.format.italic).collect();
        assert_eq!(flags, [true, false]);
        let spans = legacy("x§oy§cz§oq§rw", rgb(WHITE));
        let flags: Vec<bool> = spans.iter().map(|s| s.format.italic).collect();
        assert_eq!(flags, [false, true, false, true, false]);
    }

    #[test]
    fn style_codes_set_flags_and_colors_reset_them() {
        let spans = legacy("§lb§nu§mm§kk§cc§rr", rgb(WHITE));
        let flags: Vec<[bool; 4]> = spans
            .iter()
            .map(|s| {
                let f = s.format;
                [f.bold, f.underline, f.strike, f.obfuscated]
            })
            .collect();
        assert_eq!(
            flags,
            [
                [true, false, false, false],
                [true, true, false, false],
                [true, true, true, false],
                [true, true, true, true],
                [false; 4],
                [false; 4],
            ]
        );
        assert_eq!(spans[4].color, rgb(0xff5555));
        assert_eq!(spans[5].color, rgb(WHITE));
    }

    #[test]
    fn style_flags_come_from_json_and_inherit() {
        let spans = parse(
            r#"{"text":"a","bold":true,"underlined":true,"extra":[{"text":"b","obfuscated":true},{"text":"c","bold":false,"strikethrough":true}]}"#,
            &lang(),
        );
        assert!(spans[0].format.bold && spans[0].format.underline);
        assert!(spans[1].format.bold && spans[1].format.obfuscated);
        assert!(!spans[2].format.bold && spans[2].format.underline && spans[2].format.strike);
    }

    #[test]
    fn plain_and_extra_text() {
        let spans = parse(
            r#"{"text":"Hi ","extra":[{"text":"there","color":"red"}]}"#,
            &lang(),
        );
        assert_eq!(plain(&spans), "Hi there");
        assert_eq!(spans[1].color, rgb(0xff5555));
    }

    #[test]
    fn translations_fill_arguments() {
        let l = lang();
        let spans = parse(
            r#"{"translate":"chat.type.text","with":["Jan",{"text":"gg"}]}"#,
            &l,
        );
        assert_eq!(plain(&spans), "<Jan> gg");
        let spans = parse(
            r#"{"translate":"multiplayer.player.joined","with":["Bot"],"color":"yellow"}"#,
            &l,
        );
        assert_eq!(plain(&spans), "Bot joined the game");
        assert_eq!(spans[0].color, rgb(0xffff55));
        assert_eq!(
            plain(&parse(r#"{"translate":"swap","with":["a","b"]}"#, &l)),
            "b then a"
        );
        assert_eq!(
            plain(&parse(r#"{"translate":"unknown.key","with":["x"]}"#, &l)),
            "unknown.key x"
        );
    }

    #[test]
    fn legacy_codes_split_colors() {
        let spans = parse(r#""§aGreen §cRed §rWhite""#, &lang());
        assert_eq!(spans.len(), 3);
        assert_eq!(spans[0].text, "Green ");
        assert_eq!(spans[1].color, rgb(0xff5555));
        assert_eq!(spans[2].color, rgb(WHITE));
    }

    #[test]
    fn hostile_input_is_bounded() {
        let deep = "[".repeat(10_000) + &"]".repeat(10_000);
        assert!(parse(&deep, &lang()).len() <= MAX_SPANS);
        let not_json = parse("plain § text", &lang());
        assert_eq!(plain(&not_json), "plain text");
    }

    #[test]
    fn events_are_kept_and_inherited() {
        let spans = parse_styled(
            r#"{"text":"Click ","clickEvent":{"action":"open_url","value":"https://example.com"},"hoverEvent":{"action":"show_text","value":{"text":"Open","color":"green"}},"extra":[{"text":"me"},{"text":"cmd","clickEvent":{"action":"run_command","value":"/home"}},"plain"]}"#,
            &lang(),
        );
        assert_eq!(spans.len(), 3);
        assert_eq!(spans[0].span.text, "Click me");
        assert_eq!(
            spans[0].click.as_deref(),
            Some(&Click::OpenUrl("https://example.com".into()))
        );
        let Some(Hover::Text(hover)) = spans[0].hover.as_deref() else {
            panic!("missing text hover");
        };
        assert_eq!(plain(hover), "Open");
        assert_eq!(
            spans[1].click.as_deref(),
            Some(&Click::RunCommand("/home".into()))
        );
        assert_eq!(spans[2].span.text, "plain");
        assert_eq!(
            spans[2].click.as_deref(),
            Some(&Click::OpenUrl("https://example.com".into()))
        );
        let suggest = parse_styled(
            r#"{"text":"s","clickEvent":{"action":"suggest_command","value":"/msg "}}"#,
            &lang(),
        );
        assert_eq!(
            suggest[0].click.as_deref(),
            Some(&Click::SuggestCommand("/msg ".into()))
        );
        let other = parse_styled(
            r#"{"text":"s","clickEvent":{"action":"change_page","value":"2"},"hoverEvent":{"action":"show_item","value":"x"}}"#,
            &lang(),
        );
        assert!(other[0].click.is_none() && other[0].hover.is_none());
    }

    #[test]
    fn show_item_uses_the_vanilla_payload_and_inventory_tooltip() -> anyhow::Result<()> {
        let fixture: Value =
            serde_json::from_str(include_str!("../tests/fixtures/chat-show-item.json"))?;
        let lang = Translations::parse(
            "chat.type.text=<%s> %s\ntile.cloth.red.name=Red Wool\n\
             enchantment.damage.all=Sharpness\nenchantment.level.3=III\n\
             enchantment.durability=Unbreaking\nenchantment.level.2=II\n\
             item.enchantedBook.name=Enchanted Book",
        );
        for name in ["enchanted", "variant", "book"] {
            let sample = &fixture[name];
            let json = serde_json::json!({
                "translate": "chat.type.text",
                "with": ["Harbor", sample["component"]]
            });
            let spans = parse_styled(&json.to_string(), &lang);
            assert_eq!(spans[0].span.text, "<Harbor> ");
            assert!(spans[0].hover.is_none());
            let Some(Hover::Item(stack)) = spans[1].hover.as_deref() else {
                panic!("missing item hover for {name}");
            };
            assert!(spans[1..].iter().all(|span| span.hover == spans[1].hover));
            let slot = sample["slot"]
                .as_str()
                .ok_or_else(|| anyhow::anyhow!("missing slot"))?;
            let wire: Vec<_> = (0..slot.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&slot[i..i + 2], 16))
                .collect::<Result<_, _>>()?;
            let vanilla = mako_protocol::slot::read_slot(&mut wire.as_slice())?;
            let vanilla = vanilla.ok_or_else(|| anyhow::anyhow!("empty oracle slot"))?;
            assert_eq!(
                (stack.item, stack.count, stack.damage),
                (vanilla.item, vanilla.count, vanilla.damage)
            );
            assert_eq!(stack.enchantments, vanilla.enchantments);
            assert_eq!(stack.tag_hash, vanilla.tag_hash);
            let expected: Vec<String> = serde_json::from_value(sample["tooltip"].clone())?;
            let actual: Vec<_> = crate::tooltip::lines(stack, &lang)
                .into_iter()
                .map(|line| line.text)
                .collect();
            assert_eq!(
                actual,
                expected
                    .iter()
                    .map(|line| crate::tooltip::strip_codes(line))
                    .collect::<Vec<_>>()
            );
        }
        Ok(())
    }

    #[test]
    fn invalid_item_hover_keeps_chat_and_click_usable() {
        let oversized = format!(
            r#"{{id:"minecraft:stone",tag:{{extra:"{}"}}}}"#,
            "x".repeat(16 * 1024)
        );
        let deep = format!(
            "{{id:1,tag:{{value:{}}}}}",
            "{child:".repeat(24) + "1" + &"}".repeat(24)
        );
        for payload in [
            "{id:".to_owned(),
            r#"{id:"minecraft:unknown"}"#.into(),
            r#"{id:35,tag:{display:{Lore:[0:"text",1:3]}}}"#.into(),
            "{id:35} trailing".into(),
            oversized,
            deep,
        ] {
            let json = serde_json::json!({
                "text": "inspect",
                "clickEvent": { "action": "suggest_command", "value": "/msg " },
                "hoverEvent": { "action": "show_item", "value": {"text": payload} }
            });
            let spans = parse_styled(&json.to_string(), &lang());
            assert_eq!(spans[0].span.text, "inspect");
            assert_eq!(
                spans[0].click.as_deref(),
                Some(&Click::SuggestCommand("/msg ".into()))
            );
            assert!(spans[0].hover.is_none());
        }
    }

    #[test]
    fn legacy_text_keeps_colors() {
        let spans = legacy("§c[R] §fAnn", rgb(WHITE));
        assert_eq!(plain(&spans), "[R] Ann");
        assert_eq!(spans[0].color, rgb(0xff5555));
        assert_eq!(spans[1].color, rgb(WHITE));
        assert!(legacy("", rgb(WHITE)).is_empty());
    }

    #[test]
    fn translation_keys_can_be_read() {
        assert_eq!(lang().get("swap"), Some("%2$s then %1$s"));
        assert_eq!(lang().get("nope"), None);
    }

    fn styled(text: &str) -> Vec<Styled> {
        parse_styled(
            &format!("{{\"text\":\"{text}\"}}"),
            &Translations::default(),
        )
    }

    fn joined(pieces: &[Styled]) -> String {
        pieces.iter().map(|p| p.span.text.as_str()).collect()
    }

    #[test]
    fn linkify_makes_plain_urls_clickable() {
        let pieces = linkify(&styled("go to https://example.com now"));
        assert_eq!(joined(&pieces), "go to https://example.com now");
        let url = pieces.iter().find(|p| p.click.is_some()).unwrap();
        assert_eq!(url.span.text, "https://example.com");
        assert_eq!(
            url.click.as_deref(),
            Some(&Click::OpenUrl("https://example.com".into()))
        );
        assert!(pieces.iter().filter(|p| p.click.is_none()).count() >= 1);
    }

    #[test]
    fn linkify_trims_sentence_punctuation_and_keeps_case() {
        let pieces = linkify(&styled("see HTTP://Example.com/path."));
        let url = pieces.iter().find(|p| p.click.is_some()).unwrap();
        assert_eq!(url.span.text, "HTTP://Example.com/path");
        assert_eq!(
            url.click.as_deref(),
            Some(&Click::OpenUrl("HTTP://Example.com/path".into()))
        );
        assert!(pieces.last().unwrap().span.text.ends_with('.'));
    }

    #[test]
    fn linkify_leaves_existing_clicks_and_non_urls_alone() {
        let pieces = parse_styled(
            r#"{"text":"cmd ","clickEvent":{"action":"run_command","value":"/x"},"extra":[{"text":"https://a.com"}]}"#,
            &Translations::default(),
        );
        let linked = linkify(&pieces);
        assert_eq!(
            linked[0].click.as_deref(),
            Some(&Click::RunCommand("/x".into()))
        );
        let no_url = linkify(&styled("ftp://example.com and http://"));
        assert!(no_url.iter().all(|p| p.click.is_none()));
        assert_eq!(joined(&no_url), "ftp://example.com and http://");
    }
}
