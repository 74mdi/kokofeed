//! Turns the HTML Mastodon sends into the model's rich text tree.
//!
//! The parser is small and forgiving on purpose. It never builds a DOM, it keeps no raw
//! markup, drops anything it does not know (scripts, styles, images, event handlers), and
//! only lets http and https links through. Whatever the input looks like, the output is a
//! tree of the model's own nodes.

use kokofeed_model::{Block, Inline, RichText, TextStyle};
use url::Url;

/// Longer posts are cut off. Real posts are far below this.
const MAX_INPUT_CHARS: usize = 200_000;
/// Deeper quotes are flattened into the level above.
const MAX_QUOTE_DEPTH: usize = 6;

#[derive(Debug, PartialEq, Eq)]
enum Token {
    Text(String),
    Open {
        name: String,
        attrs: Vec<(String, String)>,
    },
    Close(String),
}

/// Convert post HTML. `emojis` maps custom emoji shortcodes to image URLs.
pub fn html_to_rich_text(html: &str, emojis: &[(String, String)]) -> RichText {
    let capped: String = html.chars().take(MAX_INPUT_CHARS).collect();
    let mut b = Builder::new(emojis);
    for token in tokenize(&capped) {
        b.feed(token);
    }
    b.finish()
}

fn tokenize(input: &str) -> Vec<Token> {
    let chars: Vec<char> = input.chars().collect();
    let mut out = Vec::new();
    let mut text = String::new();
    let mut i = 0;
    while let Some(&c) = chars.get(i) {
        if c == '<' {
            if let Some((token, next)) = read_tag(&chars, i) {
                if !text.is_empty() {
                    out.push(Token::Text(decode_entities(&std::mem::take(&mut text))));
                }
                if let Some(t) = token {
                    out.push(t);
                }
                i = next;
                continue;
            }
        }
        text.push(c);
        i += 1;
    }
    if !text.is_empty() {
        out.push(Token::Text(decode_entities(&text)));
    }
    out
}

fn starts_with_at(chars: &[char], at: usize, pat: &str) -> bool {
    pat.chars()
        .enumerate()
        .all(|(k, p)| chars.get(at + k) == Some(&p))
}

/// Read one tag starting at `start`. `None` means the `<` is plain text. `Some((None, n))`
/// means skip to `n` and emit nothing (comments, an unterminated tag).
fn read_tag(chars: &[char], start: usize) -> Option<(Option<Token>, usize)> {
    if starts_with_at(chars, start, "<!--") {
        let mut j = start + 4;
        while j < chars.len() {
            if starts_with_at(chars, j, "-->") {
                return Some((None, j + 3));
            }
            j += 1;
        }
        return Some((None, chars.len()));
    }
    let mut j = start + 1;
    let closing = chars.get(j) == Some(&'/');
    if closing {
        j += 1;
    }
    let name_start = j;
    while chars.get(j).is_some_and(|c| c.is_ascii_alphanumeric()) {
        j += 1;
    }
    if j == name_start {
        return None;
    }
    let name: String = chars
        .get(name_start..j)
        .unwrap_or_default()
        .iter()
        .collect::<String>()
        .to_ascii_lowercase();
    let attr_start = j;
    let mut quote: Option<char> = None;
    while let Some(&c) = chars.get(j) {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == '>' => break,
            None => {}
        }
        j += 1;
    }
    if chars.get(j).is_none() {
        return Some((None, chars.len()));
    }
    let token = if closing {
        Token::Close(name)
    } else {
        let attrs = parse_attrs(chars.get(attr_start..j).unwrap_or_default());
        Token::Open { name, attrs }
    };
    Some((Some(token), j + 1))
}

fn parse_attrs(chars: &[char]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        while chars.get(i).is_some_and(|c| c.is_whitespace() || *c == '/') {
            i += 1;
        }
        let name_start = i;
        while chars
            .get(i)
            .is_some_and(|c| !c.is_whitespace() && !matches!(c, '=' | '/'))
        {
            i += 1;
        }
        if i == name_start {
            i += 1;
            continue;
        }
        let name: String = chars
            .get(name_start..i)
            .unwrap_or_default()
            .iter()
            .collect::<String>()
            .to_ascii_lowercase();
        while chars.get(i).is_some_and(|c| c.is_whitespace()) {
            i += 1;
        }
        let mut value = String::new();
        if chars.get(i) == Some(&'=') {
            i += 1;
            while chars.get(i).is_some_and(|c| c.is_whitespace()) {
                i += 1;
            }
            match chars.get(i) {
                Some(&q) if q == '"' || q == '\'' => {
                    i += 1;
                    while let Some(&c) = chars.get(i) {
                        i += 1;
                        if c == q {
                            break;
                        }
                        value.push(c);
                    }
                }
                _ => {
                    while let Some(&c) = chars.get(i) {
                        if c.is_whitespace() {
                            break;
                        }
                        value.push(c);
                        i += 1;
                    }
                }
            }
        }
        out.push((name, decode_entities(&value)));
    }
    out
}

fn decode_entities(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while let Some(&c) = chars.get(i) {
        if c == '&' {
            let end = (i + 1..chars.len().min(i + 12)).find(|&k| chars.get(k) == Some(&';'));
            if let Some(end) = end {
                let name: String = chars.get(i + 1..end).unwrap_or_default().iter().collect();
                if let Some(decoded) = entity(&name) {
                    out.push(decoded);
                    i = end + 1;
                    continue;
                }
            }
        }
        out.push(c);
        i += 1;
    }
    out
}

fn entity(name: &str) -> Option<char> {
    match name {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        "nbsp" => Some('\u{a0}'),
        _ => {
            let digits = name.strip_prefix('#')?;
            let code = match digits.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => digits.parse::<u32>().ok()?,
            };
            char::from_u32(code).filter(|c| *c != '\0')
        }
    }
}

/// Only http and https links are kept.
fn safe_url(raw: &str) -> Option<String> {
    let url = Url::parse(raw.trim()).ok()?;
    matches!(url.scheme(), "http" | "https").then(|| String::from(url))
}

#[derive(Clone, Copy)]
enum Span {
    Hidden,
    Ellipsis,
    Plain,
}

struct LinkCtx {
    href: Option<String>,
    mention: bool,
    hashtag: bool,
    text: String,
}

struct Builder<'a> {
    emojis: &'a [(String, String)],
    frames: Vec<Vec<Block>>,
    cur: Vec<Inline>,
    bold: u32,
    italic: u32,
    code: u32,
    spans: Vec<Span>,
    hidden: u32,
    link: Option<LinkCtx>,
    pre: Option<String>,
    list: Option<(bool, Vec<Vec<Inline>>)>,
    list_depth: u32,
    ignored_quotes: u32,
}

impl<'a> Builder<'a> {
    fn new(emojis: &'a [(String, String)]) -> Self {
        Builder {
            emojis,
            frames: vec![Vec::new()],
            cur: Vec::new(),
            bold: 0,
            italic: 0,
            code: 0,
            spans: Vec::new(),
            hidden: 0,
            link: None,
            pre: None,
            list: None,
            list_depth: 0,
            ignored_quotes: 0,
        }
    }

    fn style(&self) -> TextStyle {
        TextStyle {
            bold: self.bold > 0,
            italic: self.italic > 0,
            code: self.code > 0,
        }
    }

    fn feed(&mut self, token: Token) {
        match token {
            Token::Text(t) => self.text(&t),
            Token::Open { name, attrs } => self.open(&name, &attrs),
            Token::Close(name) => self.close(&name),
        }
    }

    fn text(&mut self, raw: &str) {
        if self.hidden > 0 {
            return;
        }
        if let Some(pre) = self.pre.as_mut() {
            pre.push_str(raw);
            return;
        }
        let cleaned: String = raw
            .chars()
            .map(|c| {
                if matches!(c, '\n' | '\r' | '\t') {
                    ' '
                } else {
                    c
                }
            })
            .collect();
        if cleaned.is_empty() {
            return;
        }
        if let Some(link) = self.link.as_mut() {
            link.text.push_str(&cleaned);
            return;
        }
        let style = self.style();
        if let Some(Inline::Text { text, style: s }) = self.cur.last_mut() {
            if *s == style {
                text.push_str(&cleaned);
                return;
            }
        }
        self.cur.push(Inline::Text {
            text: cleaned,
            style,
        });
    }

    fn line_break(&mut self) {
        if self.hidden > 0 {
            return;
        }
        if let Some(pre) = self.pre.as_mut() {
            pre.push('\n');
        } else if self.link.is_none() {
            self.cur.push(Inline::LineBreak);
        }
    }

    fn open(&mut self, name: &str, attrs: &[(String, String)]) {
        let attr = |k: &str| attrs.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        match name {
            "p" if self.list_depth == 0 => self.flush_paragraph(),
            "br" => self.line_break(),
            "strong" | "b" => self.bold += 1,
            "em" | "i" => self.italic += 1,
            "code" if self.pre.is_none() => self.code += 1,
            "pre" => {
                self.flush_paragraph();
                self.pre = Some(String::new());
            }
            "blockquote" => {
                self.flush_paragraph();
                if self.frames.len() <= MAX_QUOTE_DEPTH {
                    self.frames.push(Vec::new());
                } else {
                    self.ignored_quotes += 1;
                }
            }
            "ul" | "ol" => {
                if self.list_depth == 0 {
                    self.flush_paragraph();
                    self.list = Some((name == "ol", Vec::new()));
                }
                self.list_depth += 1;
            }
            "li" => self.flush_item(),
            "span" => {
                let class = attr("class").unwrap_or_default();
                let kind = if class.split_whitespace().any(|c| c == "invisible") {
                    self.hidden += 1;
                    Span::Hidden
                } else if class.split_whitespace().any(|c| c == "ellipsis") {
                    Span::Ellipsis
                } else {
                    Span::Plain
                };
                self.spans.push(kind);
            }
            "a" if self.link.is_none() => {
                let class = attr("class").unwrap_or_default();
                let has = |w: &str| class.split_whitespace().any(|c| c == w);
                self.link = Some(LinkCtx {
                    href: attr("href").and_then(safe_url),
                    mention: has("mention") && !has("hashtag"),
                    hashtag: has("hashtag"),
                    text: String::new(),
                });
            }
            "script" | "style" => self.hidden += 1,
            _ => {}
        }
    }

    fn close(&mut self, name: &str) {
        match name {
            "p" if self.list_depth == 0 => self.flush_paragraph(),
            "strong" | "b" => self.bold = self.bold.saturating_sub(1),
            "em" | "i" => self.italic = self.italic.saturating_sub(1),
            "code" => self.code = self.code.saturating_sub(1),
            "pre" => self.flush_pre(),
            "blockquote" => {
                self.flush_paragraph();
                if self.ignored_quotes > 0 {
                    self.ignored_quotes -= 1;
                } else {
                    self.pop_quote();
                }
            }
            "li" => self.flush_item(),
            "ul" | "ol" => {
                self.list_depth = self.list_depth.saturating_sub(1);
                if self.list_depth == 0 {
                    self.flush_item();
                    if let Some((ordered, items)) = self.list.take() {
                        if !items.is_empty() {
                            self.push_block(Block::List { ordered, items });
                        }
                    }
                }
            }
            "span" => match self.spans.pop() {
                Some(Span::Hidden) => self.hidden = self.hidden.saturating_sub(1),
                Some(Span::Ellipsis) => self.text("\u{2026}"),
                Some(Span::Plain) | None => {}
            },
            "script" | "style" => self.hidden = self.hidden.saturating_sub(1),
            "a" => self.close_link(),
            _ => {}
        }
    }

    fn close_link(&mut self) {
        let Some(link) = self.link.take() else {
            return;
        };
        let visible = link.text.trim().to_owned();
        let style = self.style();
        let tag = visible.trim_start_matches('#').to_owned();
        let inline = match link.href {
            Some(url) if link.hashtag && !tag.is_empty() => Inline::Hashtag { tag, target: url },
            Some(url) if link.mention && !visible.is_empty() => Inline::Mention {
                label: visible,
                target: url,
            },
            Some(url) => Inline::Link {
                text: if visible.is_empty() {
                    url.clone()
                } else {
                    visible
                },
                url,
            },
            None if visible.is_empty() => return,
            None => Inline::Text {
                text: visible,
                style,
            },
        };
        self.cur.push(inline);
    }

    fn flush_pre(&mut self) {
        if let Some(text) = self.pre.take() {
            let text = text.trim_end_matches('\n').to_owned();
            if !text.is_empty() {
                self.push_block(Block::Code { text });
            }
        }
    }

    fn flush_item(&mut self) {
        if self.list.is_none() {
            return;
        }
        let inlines = self.take_inlines();
        if let Some((_, items)) = self.list.as_mut() {
            if !inlines.is_empty() {
                items.push(inlines);
            }
        }
    }

    fn flush_paragraph(&mut self) {
        let inlines = self.take_inlines();
        if !inlines.is_empty() {
            self.push_block(Block::Paragraph { inlines });
        }
    }

    /// Take the pending inlines, trimmed of edge breaks and blank edge text, with emoji applied.
    fn take_inlines(&mut self) -> Vec<Inline> {
        let mut inlines = std::mem::take(&mut self.cur);
        while matches!(inlines.last(), Some(Inline::LineBreak)) {
            inlines.pop();
        }
        while matches!(inlines.first(), Some(Inline::LineBreak)) {
            inlines.remove(0);
        }
        if let Some(Inline::Text { text, .. }) = inlines.first_mut() {
            *text = text.trim_start().to_owned();
        }
        if let Some(Inline::Text { text, .. }) = inlines.last_mut() {
            *text = text.trim_end().to_owned();
        }
        inlines.retain(|i| !matches!(i, Inline::Text { text, .. } if text.is_empty()));
        self.emojify(inlines)
    }

    fn emojify(&self, inlines: Vec<Inline>) -> Vec<Inline> {
        if self.emojis.is_empty() {
            return inlines;
        }
        let mut out = Vec::with_capacity(inlines.len());
        for inline in inlines {
            match inline {
                Inline::Text { text, style } => self.split_emoji(&text, style, &mut out),
                other => out.push(other),
            }
        }
        out
    }

    fn split_emoji(&self, text: &str, style: TextStyle, out: &mut Vec<Inline>) {
        let chars: Vec<char> = text.chars().collect();
        let mut plain = String::new();
        let mut i = 0;
        while let Some(&c) = chars.get(i) {
            if c == ':' {
                let mut j = i + 1;
                while chars
                    .get(j)
                    .is_some_and(|c| c.is_ascii_alphanumeric() || *c == '_')
                {
                    j += 1;
                }
                if j > i + 1 && chars.get(j) == Some(&':') {
                    let code: String = chars.get(i + 1..j).unwrap_or_default().iter().collect();
                    let url = self
                        .emojis
                        .iter()
                        .find(|(s, _)| *s == code)
                        .and_then(|(_, u)| safe_url(u))
                        .filter(|u| u.starts_with("https://"));
                    if let Some(url) = url {
                        if !plain.is_empty() {
                            out.push(Inline::Text {
                                text: std::mem::take(&mut plain),
                                style,
                            });
                        }
                        out.push(Inline::Emoji {
                            shortcode: code,
                            url,
                        });
                        i = j + 1;
                        continue;
                    }
                }
            }
            plain.push(c);
            i += 1;
        }
        if !plain.is_empty() {
            out.push(Inline::Text { text: plain, style });
        }
    }

    fn push_block(&mut self, block: Block) {
        if let Some(top) = self.frames.last_mut() {
            top.push(block);
        }
    }

    fn pop_quote(&mut self) {
        if self.frames.len() > 1 {
            if let Some(blocks) = self.frames.pop() {
                if !blocks.is_empty() {
                    self.push_block(Block::Quote { blocks });
                }
            }
        }
    }

    fn finish(mut self) -> RichText {
        if let Some(link) = self.link.take() {
            let visible = link.text.trim().to_owned();
            if !visible.is_empty() {
                let style = self.style();
                self.cur.push(Inline::Text {
                    text: visible,
                    style,
                });
            }
        }
        self.flush_pre();
        self.flush_item();
        if let Some((ordered, items)) = self.list.take() {
            if !items.is_empty() {
                self.push_block(Block::List { ordered, items });
            }
        }
        self.flush_paragraph();
        while self.frames.len() > 1 {
            self.pop_quote();
        }
        RichText {
            blocks: self.frames.pop().unwrap_or_default(),
        }
    }
}
