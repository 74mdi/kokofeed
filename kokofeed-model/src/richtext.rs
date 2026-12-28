use serde::{Deserialize, Serialize};

/// Post or bio text as a typed tree. Raw HTML never reaches a UI: network crates
/// parse into this, and clients draw only these nodes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RichText {
    pub blocks: Vec<Block>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Block {
    Paragraph {
        inlines: Vec<Inline>,
    },
    Quote {
        blocks: Vec<Block>,
    },
    Code {
        text: String,
    },
    List {
        ordered: bool,
        items: Vec<Vec<Inline>>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Inline {
    Text {
        text: String,
        style: TextStyle,
    },
    LineBreak,
    Mention {
        label: String,
        target: String,
    },
    /// A hashtag carries the page that lists it, so a client can make it a link rather than a
    /// coloured word that does nothing.
    Hashtag {
        tag: String,
        target: String,
    },
    Link {
        text: String,
        url: String,
    },
    Emoji {
        shortcode: String,
        url: String,
    },
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextStyle {
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
}

impl Inline {
    pub fn plain(text: &str) -> Inline {
        Inline::Text {
            text: text.to_owned(),
            style: TextStyle::default(),
        }
    }
}

impl RichText {
    pub fn from_plain(text: &str) -> RichText {
        let blocks = text
            .split("\n\n")
            .filter(|p| !p.is_empty())
            .map(|p| Block::Paragraph {
                inlines: plain_lines(p),
            })
            .collect();
        RichText { blocks }
    }

    /// The text without any markup, paragraphs joined by a blank line.
    pub fn to_plain(&self) -> String {
        self.blocks
            .iter()
            .map(block_plain)
            .collect::<Vec<_>>()
            .join("\n\n")
    }
}

fn plain_lines(p: &str) -> Vec<Inline> {
    let mut out = Vec::new();
    for (i, line) in p.split('\n').enumerate() {
        if i > 0 {
            out.push(Inline::LineBreak);
        }
        if !line.is_empty() {
            out.push(Inline::plain(line));
        }
    }
    out
}

fn inline_plain(i: &Inline) -> String {
    match i {
        Inline::Text { text, .. } | Inline::Link { text, .. } => text.clone(),
        Inline::LineBreak => "\n".into(),
        Inline::Mention { label, .. } => label.clone(),
        Inline::Hashtag { tag, .. } => format!("#{tag}"),
        Inline::Emoji { shortcode, .. } => format!(":{shortcode}:"),
    }
}

fn block_plain(b: &Block) -> String {
    match b {
        Block::Paragraph { inlines } => inlines.iter().map(inline_plain).collect(),
        Block::Quote { blocks } => blocks
            .iter()
            .map(block_plain)
            .collect::<Vec<_>>()
            .join("\n\n"),
        Block::Code { text } => text.clone(),
        Block::List { items, .. } => items
            .iter()
            .map(|it| it.iter().map(inline_plain).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n"),
    }
}

/// The host a link really points to, shown next to every link so link text cannot hide it.
/// Returns `None` for anything that is not an http or https URL with a host.
pub fn link_domain(url: &str) -> Option<String> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let authority = rest.split(['/', '\\', '?', '#']).next()?;
    let host_port = authority.rsplit('@').next()?;
    let host = match host_port.strip_prefix('[') {
        Some(v6) => v6.split(']').next()?,
        None => host_port.split(':').next()?,
    };
    (!host.is_empty()).then(|| host.to_ascii_lowercase())
}
