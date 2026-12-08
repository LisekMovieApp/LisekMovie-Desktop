//! Turns e-books into plain blocks of text for the native reader (M7):
//! EPUB (zip of XHTML), the server's cleaned HTML (FB2, HTML) and text.
//!
//! The desktop has no HTML engine (see `UI_PARITY.md` §4), so books are
//! shown as headings, paragraphs, quotes and pictures, without CSS. The
//! parser is lenient: it reads tags and entities and never fails on broken
//! markup.
//!
//! Positions are stored on the server the way the web reader does:
//! - EPUB: a CFI. The desktop writes `epubcfi(/6/N!/4)`, the start of the
//!   N-th spine item, which epub.js opens; it reads the spine step of any
//!   CFI (including the web's precise ones) and uses the saved fraction
//!   inside that chapter.
//! - HTML and text: `pos:0.12345`, the fraction of the whole text.

use std::collections::HashMap;
use std::io::{Cursor, Read};

/// Pictures larger than this are left out of a book.
const MAX_IMAGE_BYTES: u64 = 10 * 1024 * 1024;
/// All pictures of one book together.
const MAX_IMAGES_TOTAL: u64 = 150 * 1024 * 1024;
/// One XHTML file of an EPUB.
const MAX_SECTION_BYTES: u64 = 16 * 1024 * 1024;

/// One block of a section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    /// Level 1 to 6.
    Heading(u8, String),
    Paragraph(String),
    Quote(String),
    /// Kept as written (`<pre>`, plain text lines).
    Preformatted(String),
    /// A picture: the key in [`Document::images`].
    Image(String),
    Rule,
}

impl Block {
    fn chars(&self) -> usize {
        match self {
            Block::Heading(_, t)
            | Block::Paragraph(t)
            | Block::Quote(t)
            | Block::Preformatted(t) => t.chars().count(),
            Block::Image(_) => 200,
            Block::Rule => 1,
        }
    }
}

/// A chapter: one spine item of an EPUB, or the whole HTML or text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Section {
    pub title: Option<String>,
    pub blocks: Vec<Block>,
}

impl Section {
    pub fn chars(&self) -> usize {
        self.blocks.iter().map(Block::chars).sum()
    }
}

/// A table-of-contents entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TocEntry {
    pub label: String,
    pub section: usize,
    /// The block of the section it points at (0: its start).
    pub block: usize,
    pub depth: usize,
}

/// A book ready for the reader.
#[derive(Debug, Clone, Default)]
pub struct Document {
    pub title: Option<String>,
    pub sections: Vec<Section>,
    pub toc: Vec<TocEntry>,
    /// Pictures by key, as the file's bytes.
    pub images: HashMap<String, Vec<u8>>,
    /// EPUB: the spine position (counting every `itemref`) of each
    /// section, for CFIs. Empty for other books.
    pub spine: Vec<usize>,
    /// Characters before each section, for fractions.
    starts: Vec<usize>,
    total: usize,
}

impl Document {
    fn finish(mut self) -> Self {
        self.sections.retain(|s| !s.blocks.is_empty());
        let mut at = 0;
        self.starts = self
            .sections
            .iter()
            .map(|s| {
                let start = at;
                at += s.chars().max(1);
                start
            })
            .collect();
        self.total = at.max(1);
        if self.toc.is_empty() {
            self.toc = self
                .sections
                .iter()
                .enumerate()
                .flat_map(|(i, s)| {
                    s.blocks
                        .iter()
                        .enumerate()
                        .filter_map(move |(b, block)| match block {
                            Block::Heading(level, text) if *level <= 3 => Some(TocEntry {
                                label: shorten(text, 120),
                                section: i,
                                block: b,
                                depth: usize::from(level.saturating_sub(1)),
                            }),
                            _ => None,
                        })
                })
                .collect();
        }
        self
    }

    /// The CFI of the start of section `index` (EPUB only).
    pub fn section_locator(&self, index: usize) -> String {
        epub_locator(self.spine.get(index).copied().unwrap_or(index))
    }

    /// The section of an EPUB CFI: the last one at or before its spine step.
    pub fn section_of_cfi(&self, cfi: &str) -> Option<usize> {
        let step = epub_spine_index(cfi)?;
        if self.spine.is_empty() {
            return Some(step.min(self.sections.len().saturating_sub(1)));
        }
        Some(self.spine.iter().rposition(|s| *s <= step).unwrap_or(0))
    }

    /// Fraction of the whole book at `inside` (0..=1) of section `index`.
    pub fn fraction(&self, index: usize, inside: f32) -> f32 {
        let Some(start) = self.starts.get(index) else {
            return 1.0;
        };
        let len = self.sections[index].chars().max(1);
        ((*start as f32 + len as f32 * inside.clamp(0.0, 1.0)) / self.total as f32).clamp(0.0, 1.0)
    }

    /// The place in section `index` of a fraction of the whole book, when
    /// the fraction falls in (or at the edges of) that section.
    pub fn inside_of(&self, index: usize, fraction: f32) -> Option<f32> {
        let start = *self.starts.get(index)? as f32;
        let len = self.sections[index].chars().max(1) as f32;
        let inside = (fraction.clamp(0.0, 1.0) * self.total as f32 - start) / len;
        (-0.02..=1.02)
            .contains(&inside)
            .then(|| inside.clamp(0.0, 1.0))
    }

    /// The section and the place in it of a fraction of the whole book.
    pub fn locate(&self, fraction: f32) -> (usize, f32) {
        let at = (fraction.clamp(0.0, 1.0) * self.total as f32) as usize;
        let index = self
            .starts
            .iter()
            .rposition(|s| *s <= at)
            .unwrap_or(0)
            .min(self.sections.len().saturating_sub(1));
        let start = self.starts.get(index).copied().unwrap_or(0);
        let len = self.sections.get(index).map_or(1, |s| s.chars().max(1));
        (
            index,
            ((at - start.min(at)) as f32 / len as f32).clamp(0.0, 1.0),
        )
    }
}

/// Why a book could not be opened.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ReaderError {
    #[error("not an EPUB file")]
    NotEpub,
    #[error("the book has no readable chapters")]
    Empty,
}

// ---- locators ---------------------------------------------------------------

/// The CFI the desktop saves for the start of spine item `index`.
pub fn epub_locator(index: usize) -> String {
    format!("epubcfi(/6/{}!/4)", (index + 1) * 2)
}

/// The spine item of an EPUB CFI such as `epubcfi(/6/14[ch05]!/4/2/1:0)`.
pub fn epub_spine_index(cfi: &str) -> Option<usize> {
    let inner = cfi.strip_prefix("epubcfi(")?.strip_suffix(')')?;
    let mut steps = inner
        .split('!')
        .next()?
        .split('/')
        .filter(|s| !s.is_empty());
    if steps.next()? != "6" {
        return None;
    }
    let step = steps.next()?;
    let digits: String = step.chars().take_while(char::is_ascii_digit).collect();
    let n: usize = digits.parse().ok()?;
    (n >= 2 && n.is_multiple_of(2)).then(|| n / 2 - 1)
}

/// `pos:0.12345` for HTML and text.
pub fn pos_locator(fraction: f32) -> String {
    format!("pos:{:.5}", fraction.clamp(0.0, 1.0))
}

pub fn parse_pos(locator: &str) -> Option<f32> {
    locator
        .strip_prefix("pos:")?
        .parse::<f32>()
        .ok()
        .filter(|f| f.is_finite())
        .map(|f| f.clamp(0.0, 1.0))
}

/// `page:12` (1-based) for comics.
pub fn page_locator(page: usize) -> String {
    format!("page:{}", page + 1)
}

/// The 0-based page of a `page:N` locator.
pub fn parse_page(locator: &str) -> Option<usize> {
    locator
        .strip_prefix("page:")?
        .parse::<usize>()
        .ok()
        .map(|p| p.saturating_sub(1))
}

// ---- text and HTML ------------------------------------------------------------

/// A plain text book: paragraphs split on blank lines.
pub fn from_text(text: &str) -> Document {
    let text = text.replace("\r\n", "\n");
    let blocks = text
        .split("\n\n")
        .map(|p| p.trim_matches('\n'))
        .filter(|p| !p.trim().is_empty())
        .map(|p| {
            let lines: Vec<&str> = p.lines().collect();
            // Short lines (verse, lists) keep their breaks.
            if lines.len() > 1 && lines.iter().all(|l| l.chars().count() < 60) {
                Block::Preformatted(p.to_owned())
            } else {
                Block::Paragraph(collapse(p))
            }
        })
        .collect();
    Document {
        sections: vec![Section {
            title: None,
            blocks,
        }],
        ..Default::default()
    }
    .finish()
}

/// The server's cleaned HTML (FB2, HTML books): one section.
pub fn from_html(html: &str) -> Document {
    let mut images = Vec::new();
    let section = parse_section(html, &mut |src| {
        images.push(src.to_owned());
        None
    });
    Document {
        sections: vec![section],
        ..Default::default()
    }
    .finish()
}

// ---- EPUB -----------------------------------------------------------------------

/// Opens an EPUB: spine order, table of contents and pictures.
pub fn from_epub(bytes: &[u8]) -> Result<Document, ReaderError> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| ReaderError::NotEpub)?;
    let container =
        read_entry(&mut zip, "META-INF/container.xml", 1024 * 1024).ok_or(ReaderError::NotEpub)?;
    let opf_path = tags(&container)
        .find(|t| t.name == "rootfile")
        .and_then(|t| t.attr("full-path").map(str::to_owned))
        .ok_or(ReaderError::NotEpub)?;
    let opf = read_entry(&mut zip, &opf_path, 4 * 1024 * 1024).ok_or(ReaderError::NotEpub)?;
    let base = parent(&opf_path);

    let mut manifest: HashMap<String, (String, String, String)> = HashMap::new();
    // Every itemref counts for CFI steps, non-linear ones too.
    let mut spine: Vec<(String, bool)> = Vec::new();
    let mut ncx_id: Option<String> = None;
    let mut title: Option<String> = None;
    let mut in_title = false;
    for token in tokens(&opf) {
        match token {
            Token::Tag(tag) => {
                in_title = tag.name == "title" && !tag.closing && title.is_none();
                match tag.name.as_str() {
                    "item" => {
                        if let (Some(id), Some(href)) = (tag.attr("id"), tag.attr("href")) {
                            manifest.insert(
                                id.to_owned(),
                                (
                                    join(&base, href),
                                    tag.attr("media-type").unwrap_or_default().to_owned(),
                                    tag.attr("properties").unwrap_or_default().to_owned(),
                                ),
                            );
                        }
                    }
                    "itemref" => {
                        if let Some(id) = tag.attr("idref") {
                            spine.push((id.to_owned(), tag.attr("linear") != Some("no")));
                        }
                    }
                    "spine" if !tag.closing => ncx_id = tag.attr("toc").map(str::to_owned),
                    _ => {}
                }
            }
            Token::Text(text) if in_title => {
                let text = collapse(&text);
                if !text.is_empty() {
                    title = Some(text);
                }
                in_title = false;
            }
            Token::Text(_) => {}
        }
    }

    let mut image_budget = MAX_IMAGES_TOTAL;
    let mut images: HashMap<String, Vec<u8>> = HashMap::new();
    let mut sections = Vec::new();
    let mut paths = Vec::new();
    let mut positions = Vec::new();
    for (position, (id, linear)) in spine.iter().enumerate() {
        if !linear {
            continue;
        }
        let Some((path, media, _)) = manifest.get(id) else {
            continue;
        };
        if !(media.contains("html") || media.contains("xml") || media.is_empty()) {
            continue;
        }
        let Some(xhtml) = read_entry(&mut zip, path, MAX_SECTION_BYTES) else {
            continue;
        };
        let dir = parent(path);
        let mut wanted = Vec::new();
        let mut section = parse_section(&xhtml, &mut |src| {
            let key = join(&dir, src);
            wanted.push(key.clone());
            Some(key)
        });
        for key in wanted {
            if images.contains_key(&key) {
                continue;
            }
            if let Some(bytes) = read_bytes(&mut zip, &key, MAX_IMAGE_BYTES.min(image_budget)) {
                image_budget = image_budget.saturating_sub(bytes.len() as u64);
                images.insert(key, bytes);
            }
        }
        // Pictures that could not be read are dropped.
        section
            .blocks
            .retain(|b| !matches!(b, Block::Image(k) if !images.contains_key(k)));
        sections.push(section);
        paths.push(path.clone());
        positions.push(position);
    }

    // Table of contents: EPUB 3 nav, else the EPUB 2 NCX.
    let nav = manifest
        .values()
        .find(|(_, _, props)| props.split_whitespace().any(|p| p == "nav"))
        .map(|(p, ..)| p.clone());
    let ncx = ncx_id
        .and_then(|id| manifest.get(&id).map(|(p, ..)| p.clone()))
        .or_else(|| {
            manifest
                .values()
                .find(|(_, media, _)| media == "application/x-dtbncx+xml")
                .map(|(p, ..)| p.clone())
        });
    let raw_toc = match nav.and_then(|p| read_entry(&mut zip, &p, 4 * 1024 * 1024).map(|x| (p, x)))
    {
        Some((path, xhtml)) => nav_toc(&xhtml, &parent(&path)),
        None => match ncx.and_then(|p| read_entry(&mut zip, &p, 4 * 1024 * 1024).map(|x| (p, x))) {
            Some((path, xml)) => ncx_toc(&xml, &parent(&path)),
            None => Vec::new(),
        },
    };

    let mut document = Document {
        title,
        ..Default::default()
    };
    let mut toc = Vec::new();
    for (label, href, depth) in raw_toc {
        let target = href.split('#').next().unwrap_or_default();
        if let Some(index) = paths.iter().position(|p| p == target) {
            toc.push(TocEntry {
                label: shorten(&label, 120),
                section: index,
                block: 0,
                depth,
            });
        }
    }
    // Section titles from the table of contents.
    for entry in &toc {
        if let Some(section) = sections.get_mut(entry.section)
            && section.title.is_none()
        {
            section.title = Some(entry.label.clone());
        }
    }
    // `finish` drops empty sections: renumber the table of contents.
    let keep: Vec<usize> = (0..sections.len())
        .filter(|i| !sections[*i].blocks.is_empty())
        .collect();
    document.spine = keep.iter().map(|i| positions[*i]).collect();
    toc.retain_mut(|e| match keep.iter().position(|k| *k == e.section) {
        Some(new) => {
            e.section = new;
            true
        }
        None => false,
    });
    document.sections = sections;
    document.toc = toc;
    document.images = images;
    let document = document.finish();
    if document.sections.is_empty() {
        return Err(ReaderError::Empty);
    }
    Ok(document)
}

fn nav_toc(xhtml: &str, base: &str) -> Vec<(String, String, usize)> {
    let mut out = Vec::new();
    let mut in_toc = false;
    let mut nav_depth = 0usize;
    let mut depth = 0usize;
    let mut href: Option<String> = None;
    let mut label = String::new();
    for token in tokens(xhtml) {
        match token {
            Token::Tag(tag) => match tag.name.as_str() {
                "nav" if !tag.closing => {
                    nav_depth += 1;
                    let kind = tag.attr("type").unwrap_or_default();
                    if kind.split_whitespace().any(|k| k == "toc") || (!in_toc && out.is_empty()) {
                        in_toc = true;
                    }
                }
                "nav" => {
                    nav_depth = nav_depth.saturating_sub(1);
                    if in_toc && !out.is_empty() {
                        return out;
                    }
                }
                "ol" if in_toc => {
                    if tag.closing {
                        depth = depth.saturating_sub(1);
                    } else {
                        depth += 1;
                    }
                }
                "a" if in_toc && !tag.closing => {
                    href = tag.attr("href").map(|h| join(base, h));
                    label.clear();
                }
                "a" if in_toc => {
                    if let Some(h) = href.take() {
                        let text = collapse(&label);
                        if !text.is_empty() {
                            out.push((text, h, depth.saturating_sub(1)));
                        }
                    }
                }
                _ => {}
            },
            Token::Text(text) if href.is_some() => label.push_str(&text),
            Token::Text(_) => {}
        }
    }
    let _ = nav_depth;
    out
}

fn ncx_toc(xml: &str, base: &str) -> Vec<(String, String, usize)> {
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut in_text = false;
    let mut label = String::new();
    for token in tokens(xml) {
        match token {
            Token::Tag(tag) => match tag.name.as_str() {
                "navpoint" if !tag.closing => {
                    depth += 1;
                    label.clear();
                }
                "navpoint" => depth = depth.saturating_sub(1),
                "text" => in_text = !tag.closing,
                "content" => {
                    if let Some(src) = tag.attr("src") {
                        let text = collapse(&label);
                        if !text.is_empty() {
                            out.push((text, join(base, src), depth.saturating_sub(1)));
                        }
                        label.clear();
                    }
                }
                _ => {}
            },
            Token::Text(text) if in_text => label.push_str(&text),
            Token::Text(_) => {}
        }
    }
    out
}

fn read_entry(zip: &mut zip::ZipArchive<Cursor<&[u8]>>, path: &str, max: u64) -> Option<String> {
    let bytes = read_bytes(zip, path, max)?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn read_bytes(zip: &mut zip::ZipArchive<Cursor<&[u8]>>, path: &str, max: u64) -> Option<Vec<u8>> {
    let file = zip.by_name(path).ok()?;
    if file.size() > max {
        return None;
    }
    let mut out = Vec::with_capacity(file.size() as usize);
    file.take(max + 1).read_to_end(&mut out).ok()?;
    (out.len() as u64 <= max).then_some(out)
}

fn parent(path: &str) -> String {
    path.rsplit_once('/')
        .map(|(dir, _)| dir.to_owned())
        .unwrap_or_default()
}

/// Resolves `href` (relative, percent-encoded, maybe with a fragment)
/// against the directory `base` of the zip.
fn join(base: &str, href: &str) -> String {
    let (path, fragment) = match href.split_once('#') {
        Some((p, f)) => (p, Some(f)),
        None => (href, None),
    };
    let decoded = percent_decode(path);
    let mut parts: Vec<&str> = if decoded.starts_with('/') {
        Vec::new()
    } else {
        base.split('/').filter(|p| !p.is_empty()).collect()
    };
    for part in decoded.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            p => parts.push(p),
        }
    }
    let joined = parts.join("/");
    match fragment {
        Some(f) if !path.is_empty() => format!("{joined}#{f}"),
        _ => joined,
    }
}

fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(b) = u8::from_str_radix(&value[i + 1..i + 3], 16)
        {
            out.push(b);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

// ---- the lenient markup reader --------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
struct Tag {
    /// Lowercase local name (`dc:title` → `title`).
    name: String,
    attrs: Vec<(String, String)>,
    closing: bool,
    self_closing: bool,
}

impl Tag {
    /// An attribute by local name (`epub:type` → `type`).
    fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Tag(Tag),
    /// Text with entities decoded, whitespace as written.
    Text(String),
}

fn tags(markup: &str) -> impl Iterator<Item = Tag> + '_ {
    tokens(markup).filter_map(|t| match t {
        Token::Tag(tag) => Some(tag),
        Token::Text(_) => None,
    })
}

fn tokens(markup: &str) -> impl Iterator<Item = Token> + '_ {
    let mut rest = markup;
    std::iter::from_fn(move || {
        loop {
            if rest.is_empty() {
                return None;
            }
            if let Some(after) = rest.strip_prefix("<!--") {
                rest = after.find("-->").map_or("", |e| &after[e + 3..]);
                continue;
            }
            if let Some(after) = rest.strip_prefix("<![CDATA[") {
                let end = after.find("]]>").unwrap_or(after.len());
                let text = after[..end].to_owned();
                rest = after.get(end + 3..).unwrap_or("");
                return Some(Token::Text(text));
            }
            if rest.starts_with("<?") || rest.starts_with("<!") {
                rest = rest.find('>').map_or("", |e| &rest[e + 1..]);
                continue;
            }
            if rest.starts_with('<') {
                let end = tag_end(rest);
                let inner = &rest[1..end.saturating_sub(1).max(1)];
                rest = &rest[end..];
                if let Some(tag) = parse_tag(inner) {
                    return Some(Token::Tag(tag));
                }
                continue;
            }
            let end = rest.find('<').unwrap_or(rest.len());
            let text = decode_entities(&rest[..end]);
            rest = &rest[end..];
            return Some(Token::Text(text));
        }
    })
}

/// Index after the `>` closing the tag at the start of `s`, minding quotes.
fn tag_end(s: &str) -> usize {
    let mut quote: Option<char> = None;
    for (i, c) in s.char_indices().skip(1) {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (None, '"' | '\'') => quote = Some(c),
            (None, '>') => return i + 1,
            _ => {}
        }
    }
    s.len()
}

fn parse_tag(inner: &str) -> Option<Tag> {
    let mut s = inner.trim();
    let closing = s.starts_with('/');
    if closing {
        s = s[1..].trim_start();
    }
    let self_closing = s.ends_with('/');
    if self_closing {
        s = s[..s.len() - 1].trim_end();
    }
    let name_end = s.find(|c: char| c.is_whitespace()).unwrap_or(s.len());
    let name = local(&s[..name_end]);
    if name.is_empty() || !name.chars().next().is_some_and(char::is_alphabetic) {
        return None;
    }
    let mut attrs = Vec::new();
    let mut rest = &s[name_end..];
    loop {
        rest = rest.trim_start();
        if rest.is_empty() {
            break;
        }
        let key_end = rest
            .find(|c: char| c == '=' || c.is_whitespace())
            .unwrap_or(rest.len());
        let key = local(&rest[..key_end]);
        rest = rest[key_end..].trim_start();
        let value = if let Some(after) = rest.strip_prefix('=') {
            let after = after.trim_start();
            match after.chars().next() {
                Some(q @ ('"' | '\'')) => {
                    let body = &after[1..];
                    let end = body.find(q).unwrap_or(body.len());
                    rest = body.get(end + 1..).unwrap_or("");
                    decode_entities(&body[..end])
                }
                _ => {
                    let end = after
                        .find(|c: char| c.is_whitespace())
                        .unwrap_or(after.len());
                    rest = &after[end..];
                    decode_entities(&after[..end])
                }
            }
        } else {
            String::new()
        };
        if !key.is_empty() {
            attrs.push((key, value));
        }
        if key_end == 0 && !rest.is_empty() {
            // A stray character: skip it.
            rest = &rest[rest.chars().next().map_or(1, char::len_utf8)..];
        }
    }
    Some(Tag {
        name,
        attrs,
        closing,
        self_closing,
    })
}

fn local(name: &str) -> String {
    name.rsplit(':').next().unwrap_or(name).to_ascii_lowercase()
}

fn decode_entities(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('&') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let end = after.find(';').filter(|e| *e <= 10);
        let decoded = end.and_then(|e| entity(&after[..e]));
        match (end, decoded) {
            (Some(e), Some(c)) => {
                out.push(c);
                rest = &after[e + 1..];
            }
            _ => {
                out.push('&');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

fn entity(name: &str) -> Option<char> {
    if let Some(num) = name.strip_prefix('#') {
        let code = match num.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => num.parse().ok()?,
        };
        return char::from_u32(code);
    }
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => '\u{a0}',
        "shy" => '\u{ad}',
        "mdash" => '—',
        "ndash" => '–',
        "hellip" => '…',
        "laquo" => '«',
        "raquo" => '»',
        "bdquo" => '„',
        "ldquo" => '“',
        "rdquo" => '”',
        "lsquo" => '‘',
        "rsquo" => '’',
        "sbquo" => '‚',
        "copy" => '©',
        "reg" => '®',
        "deg" => '°',
        "middot" => '·',
        "bull" => '•',
        "times" => '×',
        "sect" => '§',
        _ => return None,
    })
}

/// Collapses runs of whitespace to one space and trims.
fn collapse(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for word in text.split(|c: char| c.is_whitespace() && c != '\u{a0}') {
        if word.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

fn shorten(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(max - 1).collect();
    out.push('…');
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Paragraph,
    Heading(u8),
    Quote,
    Pre,
}

/// Reads one (X)HTML document into blocks. `image` maps an `<img src>` to
/// a picture key, or `None` to leave the picture out.
fn parse_section(html: &str, image: &mut dyn FnMut(&str) -> Option<String>) -> Section {
    let mut blocks: Vec<Block> = Vec::new();
    let mut current = String::new();
    let mut kind = Kind::Paragraph;
    let mut skip = 0usize; // inside <head>, <script>, <style>
    let mut quote_depth = 0usize;
    let mut pre_depth = 0usize;
    let mut title: Option<String> = None;

    fn flush(blocks: &mut Vec<Block>, current: &mut String, kind: Kind) {
        let text = if kind == Kind::Pre {
            current.trim_matches('\n').to_owned()
        } else {
            collapse(current)
        };
        current.clear();
        if text.trim().is_empty() {
            return;
        }
        blocks.push(match kind {
            Kind::Heading(level) => Block::Heading(level, text),
            Kind::Quote => Block::Quote(text),
            Kind::Pre => Block::Preformatted(text),
            Kind::Paragraph => Block::Paragraph(text),
        });
    }

    let base_kind = |quote: usize, pre: usize| {
        if pre > 0 {
            Kind::Pre
        } else if quote > 0 {
            Kind::Quote
        } else {
            Kind::Paragraph
        }
    };

    for token in tokens(html) {
        match token {
            Token::Text(text) => {
                if skip == 0 {
                    current.push_str(&text);
                }
            }
            Token::Tag(tag) => {
                let name = tag.name.as_str();
                match name {
                    "head" | "script" | "style" | "svg" | "math" if !tag.self_closing => {
                        if tag.closing {
                            skip = skip.saturating_sub(1);
                        } else {
                            skip += 1;
                        }
                        continue;
                    }
                    _ if skip > 0 => continue,
                    _ => {}
                }
                match name {
                    "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                        flush(&mut blocks, &mut current, kind);
                        if tag.closing {
                            kind = base_kind(quote_depth, pre_depth);
                        } else {
                            kind = Kind::Heading(name.as_bytes()[1] - b'0');
                        }
                    }
                    "blockquote" => {
                        flush(&mut blocks, &mut current, kind);
                        if tag.closing {
                            quote_depth = quote_depth.saturating_sub(1);
                        } else if !tag.self_closing {
                            quote_depth += 1;
                        }
                        kind = base_kind(quote_depth, pre_depth);
                    }
                    "pre" => {
                        flush(&mut blocks, &mut current, kind);
                        if tag.closing {
                            pre_depth = pre_depth.saturating_sub(1);
                        } else if !tag.self_closing {
                            pre_depth += 1;
                        }
                        kind = base_kind(quote_depth, pre_depth);
                    }
                    "p" | "div" | "section" | "article" | "body" | "ul" | "ol" | "dl" | "dd"
                    | "dt" | "table" | "tr" | "header" | "footer" | "aside" | "figure"
                    | "figcaption" | "center" | "poem" | "stanza" => {
                        flush(&mut blocks, &mut current, kind);
                        if !matches!(kind, Kind::Heading(_)) {
                            kind = base_kind(quote_depth, pre_depth);
                        }
                    }
                    "li" => {
                        flush(&mut blocks, &mut current, kind);
                        if !tag.closing {
                            current.push_str("• ");
                        }
                    }
                    "td" | "th" if tag.closing => current.push_str("  "),
                    "br" => {
                        if kind == Kind::Pre || kind == Kind::Quote {
                            current.push('\n');
                        } else {
                            // A line break inside a paragraph (verse): its own line.
                            flush(&mut blocks, &mut current, kind);
                        }
                    }
                    "hr" => {
                        flush(&mut blocks, &mut current, kind);
                        blocks.push(Block::Rule);
                    }
                    "img" | "image" => {
                        let src = tag.attr("src").or_else(|| tag.attr("href"));
                        if let Some(key) = src.and_then(&mut *image) {
                            flush(&mut blocks, &mut current, kind);
                            blocks.push(Block::Image(key));
                        } else if let Some(alt) = tag.attr("alt").filter(|a| !a.trim().is_empty()) {
                            current.push_str(&format!(" [{}] ", alt.trim()));
                        }
                    }
                    "title" if !tag.closing && title.is_none() => {}
                    _ => {}
                }
            }
        }
    }
    flush(&mut blocks, &mut current, kind);
    if title.is_none() {
        title = blocks.iter().find_map(|b| match b {
            Block::Heading(_, t) => Some(shorten(t, 120)),
            _ => None,
        });
    }
    Section { title, blocks }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn epub(files: &[(&str, &str)]) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        {
            let mut zip = zip::ZipWriter::new(&mut out);
            let options = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored);
            for (name, body) in files {
                zip.start_file(*name, options).unwrap();
                zip.write_all(body.as_bytes()).unwrap();
            }
            zip.finish().unwrap();
        }
        out.into_inner()
    }

    const CONTAINER: &str = r#"<?xml version="1.0"?><container><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;

    #[test]
    fn html_blocks_and_entities() {
        let doc = from_html(
            "<h1>Rozdział&nbsp;1</h1><p>Ala  ma\n kota &amp; psa.</p><script>x()</script>\
             <blockquote><p>Cytat</p></blockquote><ul><li>jeden</li><li>dwa</li></ul><hr/>\
             <p>Wiersz<br/>drugi</p><pre>a\n  b</pre>",
        );
        let blocks = &doc.sections[0].blocks;
        assert_eq!(blocks[0], Block::Heading(1, "Rozdział\u{a0}1".into()));
        assert_eq!(blocks[1], Block::Paragraph("Ala ma kota & psa.".into()));
        assert_eq!(blocks[2], Block::Quote("Cytat".into()));
        assert_eq!(blocks[3], Block::Paragraph("• jeden".into()));
        assert_eq!(blocks[4], Block::Paragraph("• dwa".into()));
        assert_eq!(blocks[5], Block::Rule);
        assert_eq!(blocks[6], Block::Paragraph("Wiersz".into()));
        assert_eq!(blocks[7], Block::Paragraph("drugi".into()));
        assert_eq!(blocks[8], Block::Preformatted("a\n  b".into()));
        assert_eq!(doc.toc.len(), 1);
    }

    #[test]
    fn broken_markup_does_not_fail() {
        let doc = from_html("<p>a <b>b</p><p class=x>c &unknown; d < e</p><p");
        let texts: Vec<_> = doc.sections[0].blocks.iter().collect();
        assert_eq!(texts[0], &Block::Paragraph("a b".into()));
        assert!(matches!(texts[1], Block::Paragraph(t) if t.starts_with("c &unknown; d")));
    }

    #[test]
    fn epub3_spine_nav_and_images() {
        let opf = r#"<package><metadata><dc:title>Lalka</dc:title></metadata><manifest>
            <item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
            <item id="c1" href="text/ch%201.xhtml" media-type="application/xhtml+xml"/>
            <item id="c2" href="text/ch2.xhtml" media-type="application/xhtml+xml"/>
            <item id="img" href="img/a.png" media-type="image/png"/>
            </manifest><spine><itemref idref="c1"/><itemref idref="c2"/></spine></package>"#;
        let nav = r#"<html><body><nav epub:type="toc"><ol><li><a href="text/ch%201.xhtml">Pierwszy</a>
            <ol><li><a href="text/ch2.xhtml#x">Drugi</a></li></ol></li></ol></nav></body></html>"#;
        let bytes = epub(&[
            ("META-INF/container.xml", CONTAINER),
            ("OEBPS/content.opf", opf),
            ("OEBPS/nav.xhtml", nav),
            (
                "OEBPS/text/ch 1.xhtml",
                r#"<html><head><title>t</title></head><body><p>Raz</p><img src="../img/a.png"/></body></html>"#,
            ),
            (
                "OEBPS/text/ch2.xhtml",
                "<html><body><p>Dwa</p></body></html>",
            ),
            ("OEBPS/img/a.png", "PNG"),
        ]);
        let doc = from_epub(&bytes).unwrap();
        assert_eq!(doc.title.as_deref(), Some("Lalka"));
        assert_eq!(doc.sections.len(), 2);
        assert_eq!(doc.sections[0].blocks[0], Block::Paragraph("Raz".into()));
        assert_eq!(
            doc.sections[0].blocks[1],
            Block::Image("OEBPS/img/a.png".into())
        );
        assert_eq!(doc.images["OEBPS/img/a.png"], b"PNG");
        assert_eq!(doc.toc.len(), 2);
        assert_eq!((doc.toc[0].section, doc.toc[0].depth), (0, 0));
        assert_eq!((doc.toc[1].section, doc.toc[1].depth), (1, 1));
        assert_eq!(doc.sections[0].title.as_deref(), Some("Pierwszy"));
        assert_eq!(doc.spine, [0, 1]);
        assert_eq!(doc.section_locator(1), "epubcfi(/6/4!/4)");
        assert_eq!(doc.section_of_cfi("epubcfi(/6/4[c2]!/4/2:3)"), Some(1));
    }

    #[test]
    fn epub2_ncx() {
        let opf = r#"<package><manifest>
            <item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/>
            <item id="c1" href="c1.html" media-type="application/xhtml+xml"/>
            </manifest><spine toc="ncx"><itemref idref="c1"/></spine></package>"#;
        let ncx = r#"<ncx><navMap><navPoint id="a"><navLabel><text>Start</text></navLabel><content src="c1.html"/></navPoint></navMap></ncx>"#;
        let bytes = epub(&[
            ("META-INF/container.xml", CONTAINER),
            ("OEBPS/content.opf", opf),
            ("OEBPS/toc.ncx", ncx),
            ("OEBPS/c1.html", "<p>Tekst</p>"),
        ]);
        let doc = from_epub(&bytes).unwrap();
        assert_eq!(doc.toc[0].label, "Start");
    }

    #[test]
    fn not_an_epub() {
        assert_eq!(from_epub(b"nope").unwrap_err(), ReaderError::NotEpub);
    }

    #[test]
    fn locators() {
        assert_eq!(epub_locator(0), "epubcfi(/6/2!/4)");
        assert_eq!(epub_spine_index("epubcfi(/6/2!/4)"), Some(0));
        assert_eq!(epub_spine_index("epubcfi(/6/14[ch05]!/4/2/1:0)"), Some(6));
        assert_eq!(epub_spine_index("page:3"), None);
        assert_eq!(pos_locator(0.5), "pos:0.50000");
        assert_eq!(parse_pos("pos:0.25"), Some(0.25));
        assert_eq!(page_locator(0), "page:1");
        assert_eq!(parse_page("page:12"), Some(11));
    }

    #[test]
    fn fractions_round_trip() {
        let doc = from_text(&format!("{}\n\n{}", "a".repeat(100), "b".repeat(300)));
        assert_eq!(doc.sections.len(), 1);
        let html = from_html(&format!("<p>{}</p>", "x".repeat(10)));
        assert!((html.fraction(0, 0.5) - 0.5).abs() < 0.01);
        let (section, inside) = doc.locate(0.5);
        assert_eq!(section, 0);
        assert!((inside - 0.5).abs() < 0.01);
        assert_eq!(doc.inside_of(0, 1.0), Some(1.0));
    }

    #[test]
    fn join_paths() {
        assert_eq!(join("OEBPS/text", "../img/a b.png"), "OEBPS/img/a b.png");
        assert_eq!(join("", "a.xhtml#p1"), "a.xhtml#p1");
        assert_eq!(join("x", "%C5%82.html"), "x/ł.html");
    }
}
