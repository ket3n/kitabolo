use crate::{
    library::{HEADING, front_matter, is_heading, split_own},
    shelf::{No, ROOM},
    told::{self, Refused},
};
use anyhow::{Context, Result, anyhow, bail, ensure};
use axum::body::Bytes;
use base64::{Engine, prelude::BASE64_STANDARD};
use pdf_extract::{
    Dictionary, Document, Object, ObjectId, PlainTextOutput, Stream,
    content::{Content, Operation},
    output_doc_page,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    collections::{HashMap, HashSet},
    io::{Cursor, Read, Write},
    panic::{AssertUnwindSafe, catch_unwind},
    process::{Command, Stdio},
};

const MOST_TEXT: u64 = 40 << 20;
const MOST_REPLY: u64 = 160 << 20;
const MEMORY: u64 = 1 << 30;
const SECONDS: u64 = 20;
const LONGEST_WORD: usize = 100;
/// Larger pages are drawings, which take too much memory to take apart.
const MOST_DRAWN: usize = 8 << 20;
/// Everyday words that only one of the two languages uses.
const MARATHI: &[&str] = &[
    "आहे",
    "आहेत",
    "आणि",
    "नाही",
    "नाहीत",
    "म्हणून",
    "म्हणाला",
    "म्हणाली",
    "मला",
    "तुला",
    "काय",
    "पण",
    "मग",
    "मी",
    "त्या",
    "त्याने",
    "तिने",
    "त्यांनी",
    "झाला",
    "झाली",
    "झाले",
    "गेला",
    "गेली",
    "केला",
    "आपण",
    "होतं",
];
const HINDI: &[&str] = &[
    "है",
    "हैं",
    "और",
    "था",
    "थी",
    "थे",
    "नहीं",
    "में",
    "से",
    "को",
    "का",
    "की",
    "के",
    "ने",
    "वह",
    "यह",
    "कि",
    "पर",
    "मैं",
    "हम",
    "क्या",
    "लेकिन",
    "फिर",
    "हुआ",
    "गया",
];
/// A page that only holds a few spaces is empty.
const MOST_SPACES: usize = 40;
const MOST_SHAPES: usize = 150;
const MOST_STEPS: usize = 1_000_000;
const FORM_STEPS: usize = 5000;
/// The size of a page that does not say how large it is.
const LETTER_PAPER: f32 = 612.0 * 792.0;
const LARGE_PICTURE: f32 = 0.3;
const FULL_PAGE: usize = 600;
const CAPTION: usize = 20;
const MOST_DRAWINGS: usize = 300;
const DEEPEST: usize = 12;
const PRIVATE: [&[u8]; 5] = [
    b"Metadata",
    b"PieceInfo",
    b"StructParent",
    b"StructParents",
    b"AF",
];
const TOO_LARGE: &str = "This book is too large";
const MOST_SHEETS: usize = 1000;
const LONGEST_NOTICE_LINE: usize = 600;
const LONGEST_NOTICE: usize = 8_000;
/// No notice reaches over the lines that begin or end another one.
const MARKS: [&str; 2] = ["*** start of", "*** end of"];
const MOST_NOTICES: usize = 200;
const BOM: char = '\u{feff}';
const LONGEST_HEADING_RUN: usize = 12;
const LONGEST_LICENCE: usize = 60_000;
const UNREADABLE: &str = "This file could not be read. Try an EPUB or text file of the same book.";

const LONGEST_HEADING: usize = 120;

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Imported {
    pub title: String,
    pub author: String,
    pub language: String,
    pub pages: Vec<String>,
    /// The page and the line of each heading, if the file says which lines are headings.
    #[serde(default)]
    pub headings: Vec<(u32, u32)>,
}

#[derive(Debug)]
struct Raw {
    title: String,
    author: String,
    text: String,
}

fn plain_text(bytes: &[u8]) -> Result<String> {
    let wide = |make: fn([u8; 2]) -> u16| {
        String::from_utf16(
            &bytes[2..]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|b| make([b[0], b[1]]))
                .collect::<Vec<_>>(),
        )
    };
    Ok(match bytes {
        [0xFF, 0xFE, ..] => wide(u16::from_le_bytes)?,
        [0xFE, 0xFF, ..] => wide(u16::from_be_bytes)?,
        _ => match std::str::from_utf8(bytes) {
            Ok(text) => text.trim_start_matches('\u{feff}').to_owned(),
            Err(_) => bytes.iter().map(|&b| b as char).collect(),
        },
    })
}

pub fn html_text(html: &str) -> String {
    text_of_html(html, false)
}

/// The text of a page. With `marks`, `HEADING` stands before each line of a heading.
fn text_of_html(html: &str, marks: bool) -> String {
    let words = |raw: &str| {
        let plain = raw.replace(['\n', '\r'], " ");
        let plain = html_escape::decode_html_entities(&plain);
        if marks {
            plain.replace(HEADING, "")
        } else {
            plain.into_owned()
        }
    };
    let mut out = String::new();
    let mut rest = html;
    let mut in_heading = false;
    while let Some(at) = rest.find('<') {
        out.push_str(&words(&rest[..at]));
        rest = &rest[at..];
        if let Some(comment) = rest.strip_prefix("<!--") {
            rest = comment.split_once("-->").map_or("", |c| c.1);
            continue;
        }
        let Some(end) = rest.find('>') else {
            return out;
        };
        let tag = rest[1..end].to_ascii_lowercase();
        rest = &rest[end + 1..];
        let name = tag
            .trim_start_matches('/')
            .split(|c: char| !c.is_ascii_alphanumeric())
            .next()
            .unwrap_or_default();
        if ["head", "style", "script"].contains(&name)
            && !tag.starts_with('/')
            && !tag.ends_with('/')
        {
            let close = format!("</{name}");
            let from = rest
                .as_bytes()
                .windows(close.len())
                .position(|w| w.eq_ignore_ascii_case(close.as_bytes()))
                .unwrap_or(rest.len());
            rest = &rest[from..];
        } else if ["h1", "h2", "h3", "h4"].contains(&name) || in_heading && name == "br" {
            in_heading = !tag.starts_with('/');
            out.push_str("\n\n");
            if in_heading && marks {
                out.push(HEADING);
            }
        } else if [
            "p",
            "div",
            "br",
            "li",
            "h1",
            "h2",
            "h3",
            "h4",
            "h5",
            "h6",
            "tr",
            "blockquote",
            "section",
        ]
        .contains(&name)
        {
            in_heading = false;
            out.push_str("\n\n");
        }
    }
    out.push_str(&words(rest));
    out
}

fn epub(bytes: &[u8]) -> Result<Raw> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).context("This EPUB file is damaged")?;
    let mut left = MOST_TEXT;
    let mut open = |name: &str| -> Result<String> {
        let mut raw = Vec::new();
        let size = zip.by_name(name)?.take(left + 1).read_to_end(&mut raw)? as u64;
        ensure!(size <= left, TOO_LARGE);
        left -= size;
        plain_text(&raw)
    };
    let relaxed = || roxmltree::ParsingOptions {
        allow_dtd: true,
        ..Default::default()
    };
    let container = open("META-INF/container.xml").context("This EPUB file is damaged")?;
    let container = roxmltree::Document::parse_with_options(&container, relaxed())?;
    let package = container
        .descendants()
        .find_map(|n| n.attribute("full-path"))
        .context("This EPUB has no contents")?;
    let folder = package
        .rsplit_once('/')
        .map_or(String::new(), |f| format!("{}/", f.0));
    let source = open(package)?;
    let package = roxmltree::Document::parse_with_options(&source, relaxed())?;
    let named = |tag: &str| {
        package
            .descendants()
            .find(|n| n.tag_name().name() == tag)
            .and_then(|n| n.text())
            .unwrap_or_default()
            .trim()
            .to_owned()
    };
    let files: HashMap<&str, &str> = package
        .descendants()
        .filter(|n| n.tag_name().name() == "item")
        .filter_map(|n| Some((n.attribute("id")?, n.attribute("href")?)))
        .collect();
    let mut text = String::new();
    for part in package
        .descendants()
        .filter(|n| n.tag_name().name() == "itemref")
    {
        let Some(file) = part.attribute("idref").and_then(|id| files.get(id)) else {
            continue;
        };
        let file = format!("{folder}{file}").replace("%20", " ");
        text.push_str(&text_of_html(&open(&file)?, true));
        text.push_str("\n\n");
    }
    Ok(Raw {
        title: named("title"),
        author: named("creator"),
        text: without_notice(&text),
    })
}

pub fn read(name: &str, bytes: &[u8]) -> Result<Opened> {
    let (stem, kind) = name.rsplit_once('.').unwrap_or((name, ""));
    let mut book = match kind.to_lowercase().as_str() {
        "epub" => epub(bytes).map_err(|e| {
            if e.to_string() == TOO_LARGE {
                e
            } else {
                anyhow!("This EPUB file is damaged")
            }
        })?,
        "pdf" => match leaves(bytes)? {
            Leaves::Words(text) => {
                ensure!(signs(&text) > 0, UNREADABLE);
                return Ok(Opened::Book(bound(Raw {
                    title: named_after(stem),
                    author: String::new(),
                    text: text.replace(HEADING, ""),
                })?));
            }
            Leaves::Mixed(leaves) => return Ok(Opened::Scan(named_after(stem), leaves)),
        },
        "txt" => Raw {
            title: String::new(),
            author: String::new(),
            text: without_notice(&plain_text(bytes).context(UNREADABLE)?).replace(HEADING, ""),
        },
        _ => bail!("Use an EPUB, PDF or text file, or a photo of a page"),
    };
    ensure!(legible(&book.text), UNREADABLE);
    if book.title.is_empty() {
        book.title = named_after(stem);
    }
    Ok(Opened::Book(bound(book)?))
}

/// One page of a PDF before Sarvam has seen it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Leaf {
    Words(String),
    Picture,
    Blank,
}

enum Leaves {
    Words(String),
    Mixed(Vec<Leaf>),
}

fn open_pdf(bytes: &[u8]) -> Result<Document> {
    let mut pdf = Document::load_mem(bytes).context(UNREADABLE)?;
    if pdf.is_encrypted() {
        pdf.decrypt("").context(UNREADABLE)?;
    }
    ensure!(!pdf.get_pages().is_empty(), UNREADABLE);
    Ok(pdf)
}

fn text_of(pdf: &Document, number: u32) -> String {
    let mut text = String::new();
    let read = AssertUnwindSafe(|| {
        let mut out = PlainTextOutput::new(&mut text);
        output_doc_page(pdf, &mut out, number).is_ok()
    });
    if catch_unwind(read).unwrap_or(false) {
        text
    } else {
        String::new()
    }
}

/// The value of a page, or of the group of pages it belongs to.
fn inherited(pdf: &Document, page: ObjectId, key: &[u8]) -> Option<Object> {
    let mut at = page;
    for _ in 0..100 {
        let node = pdf.get_dictionary(at).ok()?;
        if let Ok(value) = node.get(key) {
            return Some(pdf.dereference(value).ok()?.1.clone());
        }
        at = node.get(b"Parent").ok()?.as_reference().ok()?;
    }
    None
}

fn resources(pdf: &Document, page: ObjectId) -> Dictionary {
    let found = inherited(pdf, page, b"Resources");
    found
        .and_then(|r| r.as_dict().ok().cloned())
        .unwrap_or_default()
}

/// One kind of resource, such as all pictures or all fonts, by name.
fn kind_of(pdf: &Document, resources: &Dictionary, kind: &[u8]) -> Option<Dictionary> {
    let named = resources.get(kind).ok()?;
    Some(pdf.dereference(named).ok()?.1.as_dict().ok()?.clone())
}

fn is_image(stream: &Stream) -> bool {
    let kind = stream.dict.get(b"Subtype").and_then(Object::as_name);
    kind.is_ok_and(|k| k == b"Image")
}

/// The steps that draw a page, or none if it is too large or could be followed only in part.
fn steps(content: &[u8]) -> Option<Vec<Operation>> {
    if content.len() >= MOST_DRAWN {
        return None;
    }
    let steps = Content::decode(content).ok()?.operations;
    let whole = [&b"Do"[..], b"Tj", b"TJ"].iter().all(|step| {
        steps.iter().any(|s| s.operator.as_bytes() == *step)
            || !content
                .split(|c| c.is_ascii_whitespace() || b")]>".contains(c))
                .any(|word| word == *step)
    });
    whole.then_some(steps)
}

fn numbers(operands: &[Object]) -> Option<[f32; 6]> {
    let all: Vec<f32> = operands.iter().filter_map(|o| o.as_float().ok()).collect();
    all.try_into().ok()
}

/// What a page draws besides the words that could be taken from it.
#[derive(Default)]
struct Drawn {
    /// The area of its pictures.
    pictures: f32,
    /// Lines and curves, which can be the outlines of letters.
    shapes: usize,
    /// Bytes of text, also in fonts that do not say which letters they show.
    text: usize,
    painted: bool,
    unknown: bool,
    steps: usize,
    deep: usize,
}

fn watch(pdf: &Document, content: &[u8], all: &Dictionary, scale: f32, seen: &mut Drawn) {
    let Some(steps) = steps(content) else {
        seen.unknown = true;
        return;
    };
    let shown = kind_of(pdf, all, b"XObject").unwrap_or_default();
    let (mut size, mut before) = (scale, Vec::new());
    for step in steps {
        seen.steps += 1;
        if seen.steps > MOST_STEPS {
            seen.unknown = true;
            return;
        }
        match step.operator.as_str() {
            "q" => before.push(size),
            "Q" => size = before.pop().unwrap_or(scale),
            "cm" => size *= stretch(&step.operands).unwrap_or(1.0),
            "m" | "c" | "v" | "y" => seen.shapes += 1,
            "f" | "F" | "f*" | "B" | "B*" | "b" | "b*" | "S" | "s" | "sh" => seen.painted = true,
            "scn" | "SCN" => {
                seen.unknown |= step.operands.last().is_some_and(|o| o.as_name().is_ok());
            }
            "Tj" | "'" | "\"" | "TJ" => {
                seen.text += step.operands.iter().map(text_bytes).sum::<usize>();
            }
            "BI" => seen.pictures += size,
            "Do" => {
                let name = step.operands.first().and_then(|o| o.as_name().ok());
                let object = name.and_then(|n| pdf.dereference(shown.get(n).ok()?).ok());
                let Some(stream) = object.and_then(|o| o.1.as_stream().ok()) else {
                    continue;
                };
                if is_image(stream) {
                    seen.pictures += size;
                    continue;
                }
                let inside = stream.decompressed_content();
                let inside = inside.unwrap_or_else(|_| stream.content.clone());
                let own = kind_of(pdf, &stream.dict, b"Resources");
                let matrix = stream.dict.get(b"Matrix").and_then(Object::as_array);
                let matrix = matrix.ok().and_then(|m| stretch(m)).unwrap_or(1.0);
                if seen.deep == DEEPEST {
                    seen.unknown = true;
                    return;
                }
                seen.steps += FORM_STEPS;
                seen.deep += 1;
                watch(
                    pdf,
                    &inside,
                    own.as_ref().unwrap_or(all),
                    size * matrix,
                    seen,
                );
                seen.deep -= 1;
            }
            _ => {}
        }
    }
}

/// How many times larger a matrix makes an area.
fn stretch(matrix: &[Object]) -> Option<f32> {
    let [a, b, c, d, _, _] = numbers(matrix)?;
    Some((a * d - b * c).abs())
}

fn text_bytes(shown: &Object) -> usize {
    match shown {
        Object::String(text, _) => text.len(),
        Object::Array(all) => all.iter().map(text_bytes).sum(),
        _ => 0,
    }
}

/// The area that is seen of a page.
fn page_size(pdf: &Document, page: ObjectId) -> f32 {
    let sides = |key| {
        let area = inherited(pdf, page, key)?;
        let area = area.as_array().ok()?.iter();
        let [left, low, right, high] =
            area.filter_map(|o| o.as_float().ok()).collect::<Vec<_>>()[..]
        else {
            return None;
        };
        Some(((right - left) * (high - low)).abs())
    };
    let found = sides(b"CropBox").or_else(|| sides(b"MediaBox"));
    found.filter(|&size| size > 0.0).unwrap_or(LETTER_PAPER)
}

/// Takes the words of a page if they are all of it. A page under a large picture needs many words,
/// because a scan can carry a typed caption or a notice.
fn leaf(pdf: &Document, page: ObjectId, text: &str, repeated: bool) -> Leaf {
    let content = pdf.get_page_content(page).unwrap_or_default();
    let mut seen = Drawn::default();
    watch(pdf, &content, &resources(pdf, page), 1.0, &mut seen);
    let large = seen.pictures >= LARGE_PICTURE * page_size(pdf, page);
    let needed = if large || seen.unknown || seen.shapes > MOST_SHAPES {
        FULL_PAGE
    } else if seen.pictures > 0.0 {
        CAPTION
    } else {
        1
    };
    let marks = text.chars().filter(|c| !c.is_whitespace()).count();
    let missed = seen.text > MOST_SPACES && marks * 4 < seen.text;
    if missed || broken(text) || large && repeated {
        Leaf::Picture
    } else if signs(text) >= needed {
        Leaf::Words(text.to_owned())
    } else if signs(text) > 0 || seen.pictures > 0.0 || seen.painted || seen.unknown {
        Leaf::Picture
    } else {
        Leaf::Blank
    }
}

/// Every name in the content, which holds all resources it uses and at worst a few it does not.
fn names_in(content: &[u8]) -> HashSet<Vec<u8>> {
    let after_slash = content.split(|&c| c == b'/').skip(1);
    after_slash
        .map(|rest| {
            let ends = |c: &u8| c.is_ascii_whitespace() || b"\0()<>[]{}%".contains(c);
            let name = &rest[..rest.iter().position(ends).unwrap_or(rest.len())];
            unescaped(name)
        })
        .collect()
}

/// Names can write any letter as # and two hex digits.
fn unescaped(name: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(name.len());
    let mut at = 0;
    while at < name.len() {
        let hex = (name[at] == b'#')
            .then(|| name.get(at + 1..at + 3))
            .flatten();
        let code = hex.and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok());
        out.push(code.unwrap_or(name[at]));
        at += if code.is_some() { 3 } else { 1 };
    }
    out
}

/// Keeps only the resources that the content uses, also inside the drawings it is made of.
fn trimmed(
    pdf: &mut Document,
    content: &[u8],
    all: &Dictionary,
    left_to_open: &mut usize,
    deep: usize,
) -> Dictionary {
    let mut used = names_in(content);
    let mut out = Dictionary::new();
    let mut drawings = Vec::new();
    for kind in [&b"XObject"[..], b"Pattern"] {
        let mut left = kind_of(pdf, all, kind).unwrap_or_default();
        let mut kept = Dictionary::new();
        while let Some(name) = left
            .iter()
            .map(|(n, _)| n.clone())
            .find(|n| used.contains(n))
        {
            let Some(object) = left.remove(&name) else {
                break;
            };
            let stream = pdf
                .dereference(&object)
                .ok()
                .and_then(|o| o.1.as_stream().ok().cloned());
            let drawing = stream.filter(|s| !is_image(s));
            if let Some(mut drawing) = drawing.filter(|_| *left_to_open > 0 && deep < DEEPEST) {
                *left_to_open -= 1;
                let inside = drawing
                    .decompressed_content()
                    .unwrap_or(drawing.content.clone());
                if let Some(own) = kind_of(pdf, &drawing.dict, b"Resources") {
                    let own = trimmed(pdf, &inside, &own, left_to_open, deep + 1);
                    drawing.dict.set("Resources", own);
                } else {
                    used.extend(names_in(&inside));
                }
                for key in PRIVATE {
                    drawing.dict.remove(key);
                }
                drawings.push(pdf.add_object(drawing));
                kept.set(name, *drawings.last().unwrap());
            } else {
                kept.set(name, object);
            }
        }
        if !kept.is_empty() {
            out.set(kind, kept);
        }
    }
    for kind in [&b"Font"[..], b"ExtGState", b"ColorSpace", b"Shading"] {
        let own = kind_of(pdf, all, kind).unwrap_or_default();
        let own = own.iter().filter(|(name, _)| used.contains(*name));
        let own = Dictionary::from_iter(own.map(|(n, o)| (n.clone(), o.clone())));
        if !own.is_empty() {
            out.set(kind, own);
        }
    }
    if let Ok(sets) = all.get(b"ProcSet") {
        out.set("ProcSet", sets.clone());
    }
    out
}

/// Looks at every page by itself, so a page that is only a picture is never lost among pages of text.
fn leaves(bytes: &[u8]) -> Result<Leaves> {
    let pdf = open_pdf(bytes)?;
    let pages = pdf.get_pages();
    let texts: Vec<String> = pages.keys().map(|&n| text_of(&pdf, n)).collect();
    let mut times: HashMap<&str, usize> = HashMap::new();
    for text in &texts {
        *times.entry(text.trim()).or_default() += 1;
    }
    let leaves: Vec<Leaf> = texts
        .iter()
        .zip(pages.values())
        .map(|(text, &page)| leaf(&pdf, page, text, times[text.trim()] > 1))
        .collect();
    let pictures = leaves.iter().filter(|l| **l == Leaf::Picture).count();
    if pictures == 0 || leaves.len() > MOST_SHEETS && pictures * 20 < leaves.len() {
        return Ok(Leaves::Words(texts.join("\n\n")));
    }
    ensure!(leaves.len() <= MOST_SHEETS, TOO_LARGE);
    Ok(Leaves::Mixed(leaves))
}

/// Makes a PDF of one page that holds nothing of the other pages.
pub fn sheet(bytes: &[u8], number: u32) -> Result<String> {
    let mut pdf = open_pdf(bytes)?;
    let page = *pdf.get_pages().get(&number).context(UNREADABLE)?;
    let content = pdf.get_page_content(page)?;
    let mut alone = Dictionary::from_iter([("Type", Object::from("Page"))]);
    for key in [
        &b"MediaBox"[..],
        b"CropBox",
        b"Rotate",
        b"UserUnit",
        b"Group",
    ] {
        if let Some(value) = inherited(&pdf, page, key) {
            alone.set(key, value);
        }
    }
    if let Ok(content) = pdf.get_dictionary(page)?.get(b"Contents") {
        alone.set("Contents", content.clone());
    }
    let all = resources(&pdf, page);
    let own = trimmed(&mut pdf, &content, &all, &mut { MOST_DRAWINGS }, 0);
    alone.set("Resources", own);
    let root = pdf.new_object_id();
    alone.set("Parent", root);
    let page = pdf.add_object(alone);
    let kids = vec![Object::Reference(page)];
    let tree = Dictionary::from_iter([
        ("Type", Object::from("Pages")),
        ("Kids", kids.into()),
        ("Count", 1.into()),
    ]);
    pdf.objects.insert(root, tree.into());
    let catalog = pdf.add_object(Dictionary::from_iter([
        ("Type", Object::from("Catalog")),
        ("Pages", root.into()),
    ]));
    pdf.trailer = Dictionary::from_iter([("Root", catalog.into())]);
    pdf.prune_objects();
    let mut out = Vec::new();
    pdf.save_to(&mut out)?;
    Ok(BASE64_STANDARD.encode(out))
}

fn letters(text: &str) -> usize {
    text.chars().filter(|c| c.is_alphabetic()).count()
}

/// Letters and digits.
fn signs(text: &str) -> usize {
    text.chars().filter(|c| c.is_alphanumeric()).count()
}

fn broken(text: &str) -> bool {
    let unknown = text.chars().filter(|&c| c == '\u{fffd}').count();
    unknown > 0 && unknown * 20 >= signs(text)
}

fn legible(text: &str) -> bool {
    letters(text) > 200 && !broken(text)
}

fn named_after(stem: &str) -> String {
    let name = stem.replace(['_', '-'], " ");
    name.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Pages are cut by words, so text without spaces would become one endless page.
fn with_short_words(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut long = 0;
    for c in text.chars() {
        long = if c.is_whitespace() { 0 } else { long + 1 };
        if long > LONGEST_WORD {
            out.push(' ');
            long = 1;
        }
        out.push(c);
    }
    out
}

/// The book without the notices that Project Gutenberg puts around it. Each is cut from its own first line
/// to its own last one, because a reader's words may stand before, after or between them.
fn without_notice(text: &str) -> String {
    let low = text.to_ascii_lowercase();
    let line_end = |at: usize| {
        let line = &text[at..at + text[at..].floor_char_boundary(LONGEST_NOTICE_LINE)];
        let end = 3 + line.get(3..)?.find("***")? + 3;
        line[..end]
            .contains("PROJECT GUTENBERG")
            .then_some(at + end)
    };
    let headers = text.match_indices("*** START OF").take(MOST_NOTICES);
    let licences = text.match_indices("*** END OF").take(MOST_NOTICES);
    let headers = headers.filter_map(|(at, _)| Some(header_before(&low, at)?..line_end(at)?));
    let licences = licences.filter_map(|(at, _)| Some(at..licence_after(&low, line_end(at)?)?));
    let mut cuts: Vec<std::ops::Range<usize>> = headers.chain(licences).collect();
    cuts.sort_by_key(|cut| cut.start);
    let (mut own, mut from) = (String::new(), 0);
    for cut in cuts {
        if cut.start >= from {
            own.push_str(&text[from..cut.start]);
            own.push_str("\n\n");
        }
        from = from.max(cut.end);
    }
    own.push_str(&text[from..]);
    if signs(&own) > 0 {
        own
    } else {
        text.to_owned()
    }
}

/// Where the header begins that ends at this place.
fn header_before(low: &str, end: usize) -> Option<usize> {
    let from = low.ceil_char_boundary(end.saturating_sub(LONGEST_NOTICE));
    let marks = MARKS.iter().filter_map(|mark| low[from..end].rfind(mark));
    let from = marks.max().map_or(from, |at| {
        let line = &low[from + at..end];
        from + at + line.find('\n').unwrap_or(line.len())
    });
    let terms = from + last_words(&low[from..end], "for the use of anyone anywhere")?;
    let mut at = from;
    let mut begin = None;
    for line in low[from..terms].split_inclusive('\n') {
        let words =
            line.trim_start_matches(|c: char| c.is_whitespace() || c == HEADING || c == BOM);
        if words.starts_with("the project gutenberg") || words.starts_with("project gutenberg") {
            begin = Some(at);
        }
        at += line.len();
    }
    begin
}

/// Where the licence ends that begins at this place.
fn licence_after(low: &str, from: usize) -> Option<usize> {
    let to = from + low[from..].floor_char_boundary(LONGEST_LICENCE);
    let marks = MARKS.iter().filter_map(|mark| low[from..to].find(mark));
    let to = marks.min().map_or(to, |at| from + at);
    let closing = "newsletter to hear about new ebooks";
    let first = closing.split(' ').next()?;
    let found = low[from..to].match_indices(first);
    let end = found.filter_map(|(at, _)| after_words(&low[from + at..to], closing).map(|n| at + n));
    let end = from + end.min()?;
    Some(end + usize::from(low[end..].starts_with('.')))
}

fn last_words(text: &str, words: &str) -> Option<usize> {
    let first = words.split(' ').next()?;
    let mut found = text.rmatch_indices(first).map(|(at, _)| at);
    found.find(|&at| after_words(&text[at..], words).is_some())
}

/// The length of these words at the start of the text, however its lines are broken.
fn after_words(text: &str, words: &str) -> Option<usize> {
    let mut rest = text;
    for word in words.split(' ') {
        rest = rest.trim_start().strip_prefix(word)?;
    }
    Some(text.len() - rest.len())
}

/// Takes the marks off the pages and says where the headings stand.
fn headings_of(pages: &mut Vec<String>) -> Vec<(u32, u32)> {
    let mut sheets: Vec<Vec<(String, bool)>> = Vec::new();
    let mut waiting = Vec::new();
    for page in pages.iter() {
        let mut lines = std::mem::take(&mut waiting);
        for line in page.lines() {
            let words = line.replace(HEADING, "").trim().to_owned();
            let is_name = words.chars().count() < LONGEST_HEADING && signs(&words) > 0;
            if !words.is_empty() {
                lines.push((words, line.starts_with(HEADING) && is_name));
            }
        }
        // A heading at the foot of a page goes over to the words that follow it.
        let foot = lines.iter().rposition(|l| !l.1).map_or(0, |n| n + 1);
        let foot = foot.max(lines.len().saturating_sub(LONGEST_HEADING_RUN));
        waiting = lines.split_off(foot);
        if lines.iter().any(|l| signs(&l.0) > 0) {
            sheets.push(lines);
        }
    }
    match sheets.last_mut() {
        Some(last) => last.append(&mut waiting),
        None if !waiting.is_empty() => sheets.push(waiting),
        None => {}
    }
    let text = |lines: &[(String, bool)]| {
        let lines: Vec<&str> = lines.iter().map(|l| l.0.as_str()).collect();
        lines.join("\n")
    };
    *pages = sheets.iter().map(|lines| text(lines)).collect();
    let letters = |named: bool| {
        let lines = sheets.iter().flatten().filter(|l| l.1 == named);
        lines.map(|l| l.0.len()).sum::<usize>()
    };
    let numbered = sheets.iter().zip(&*pages).filter(|(_, p)| !front_matter(p));
    let numbered = numbered.flat_map(|(lines, _)| lines);
    let unmarked = numbered.filter(|l| !l.1 && is_heading(&l.0)).count();
    let found: Vec<(u32, u32)> = sheets
        .iter()
        .enumerate()
        .flat_map(|(n, lines)| {
            let named = lines.iter().enumerate().filter(|(_, l)| l.1);
            named.map(move |(at, _)| (n as u32, at as u32))
        })
        .collect();
    // Some files mark everything as a heading, and some only the title but not the chapters.
    if letters(true) > letters(false) || unmarked >= found.len() {
        return Vec::new();
    }
    found
}

fn bound(book: Raw) -> Result<Imported> {
    let mut pages = split_own(&with_short_words(&book.text), 450);
    ensure!(pages.len() <= ROOM as usize, TOO_LARGE);
    let headings = if book.text.contains(HEADING) {
        headings_of(&mut pages)
    } else {
        pages.retain(|p| signs(p) > 0);
        Vec::new()
    };
    Ok(Imported {
        title: book.title,
        author: book.author,
        language: language_of(&book.text).to_owned(),
        pages,
        headings,
    })
}

/// The words of one sheet as one page, or none when there are none.
pub fn one_page(text: &str) -> Option<String> {
    let page = split_own(text, usize::MAX).pop()?;
    (signs(&page) > 0).then_some(page)
}

/// Whether a file that was added long ago is worth reading again.
pub fn reads_better_now(name: &str) -> bool {
    let kind = name.rsplit_once('.').map(|n| n.1.to_lowercase());
    kind.is_some_and(|k| ["epub", "txt"].contains(&k.as_str()))
}

/// What kind of picture this is, if it is one that Sarvam can read.
pub fn photo(name: &str) -> Option<&'static str> {
    match name.rsplit_once('.')?.1.to_lowercase().as_str() {
        "jpg" | "jpeg" => Some("image/jpeg"),
        "png" => Some("image/png"),
        _ => None,
    }
}

pub fn from_picture(name: &str, text: String) -> Result<Imported> {
    ensure!(letters(&text) > 20, "No words were found in this picture.");
    bound(Raw {
        title: named_after(name.rsplit_once('.').map_or(name, |n| n.0)),
        author: String::new(),
        text: text.replace(HEADING, ""),
    })
}

#[cfg(unix)]
fn limited(command: &mut Command) -> &mut Command {
    use std::os::unix::process::CommandExt;
    let limits = || {
        for (what, most) in [
            (libc::RLIMIT_AS, MEMORY),
            (libc::RLIMIT_CPU, SECONDS),
            (libc::RLIMIT_CORE, 0),
        ] {
            let limit = libc::rlimit {
                rlim_cur: most as _,
                rlim_max: most as _,
            };
            let failed = unsafe { libc::setrlimit(what, &limit) } != 0;
            if failed && cfg!(target_os = "linux") {
                return Err(std::io::Error::last_os_error());
            }
        }
        Ok(())
    };
    unsafe { command.pre_exec(limits) }
}

#[cfg(not(unix))]
fn limited(command: &mut Command) -> &mut Command {
    command
}

/// Reads the file in a separate, limited process, because a hostile file can exhaust the stack or memory.
fn apart<T: DeserializeOwned>(
    job: &str,
    name: &str,
    bytes: impl AsRef<[u8]> + Send + 'static,
) -> Result<T> {
    let program = if cfg!(target_os = "linux") {
        "/proc/self/exe".into()
    } else {
        std::env::current_exe()?
    };
    let mut command = Command::new(program);
    command
        .args([job, name])
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = limited(&mut command).spawn()?;
    let mut input = child.stdin.take().context("no input")?;
    let feed = std::thread::spawn(move || input.write_all(bytes.as_ref()));
    let mut reply = Vec::new();
    let got = child
        .stdout
        .take()
        .context("no output")?
        .take(MOST_REPLY)
        .read_to_end(&mut reply);
    let status = child.wait();
    feed.join().ok();
    got?;
    ensure!(status?.success(), UNREADABLE);
    let reply: Result<T, String> = serde_json::from_slice(&reply).context(UNREADABLE)?;
    reply.map_err(|e| {
        if e == TOO_LARGE {
            No::Long.into()
        } else {
            Refused(e).into()
        }
    })
}

#[derive(Debug, Serialize, Deserialize)]
pub enum Opened {
    Book(Imported),
    Scan(String, Vec<Leaf>),
}

pub fn open_apart(name: &str, bytes: Bytes) -> Result<Opened> {
    apart("read", name, bytes)
}

pub fn sheet_apart(number: u32, bytes: Vec<u8>) -> Result<Vec<u8>> {
    let sheet: String = apart("sheet", &number.to_string(), bytes)?;
    Ok(BASE64_STANDARD.decode(sheet)?)
}

pub fn answer_apart<T: Serialize>(job: impl Fn(&[u8]) -> Result<T>) -> Result<()> {
    let mut bytes = Vec::new();
    std::io::stdin().read_to_end(&mut bytes)?;
    let reply = job(&bytes).map_err(|e| told::plain(&e).unwrap_or(UNREADABLE));
    Ok(serde_json::to_writer(std::io::stdout().lock(), &reply)?)
}

pub fn language_of(text: &str) -> &'static str {
    let mut counts: HashMap<&'static str, usize> = HashMap::new();
    for c in text.chars().filter(|c| c.is_alphabetic()).take(200_000) {
        let code = match c as u32 {
            0x900..=0x97F => "hi-IN",
            0x980..=0x9FF => "bn-IN",
            0xA00..=0xA7F => "pa-IN",
            0xA80..=0xAFF => "gu-IN",
            0xB00..=0xB7F => "or-IN",
            0xB80..=0xBFF => "ta-IN",
            0xC00..=0xC7F => "te-IN",
            0xC80..=0xCFF => "kn-IN",
            0xD00..=0xD7F => "ml-IN",
            _ => "en-IN",
        };
        *counts.entry(code).or_default() += 1;
    }
    let code = counts
        .into_iter()
        .max_by_key(|c| c.1)
        .map_or("en-IN", |c| c.0);
    let uses = |words: &[&str]| {
        text.split(|c: char| {
            c.is_whitespace() || c.is_ascii_punctuation() || "।“”‘’…–—".contains(c)
        })
        .take(50_000)
        .filter(|w| words.contains(w))
        .count()
    };
    if code == "hi-IN" && uses(MARATHI) > uses(HINDI) {
        "mr-IN"
    } else {
        code
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn reads_chapters_in_reading_order() {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let long = "यह एक लंबी कहानी है। ".repeat(20);
        for (name, body) in [
            ("META-INF/container.xml", "<container><rootfiles><rootfile full-path=\"in/book.opf\"/></rootfiles></container>".to_owned()),
            ("in/book.opf", "<package xmlns:dc=\"d\"><dc:title>ईदगाह</dc:title><dc:creator>प्रेमचंद</dc:creator><manifest><item id=\"a\" href=\"a.html\"/><item id=\"b\" href=\"b.html\"/></manifest><spine><itemref idref=\"b\"/><itemref idref=\"a\"/></spine></package>".to_owned()),
            ("in/a.html", format!("<p>second &amp; last {long}</p>")),
            ("in/b.html", "<html><head><title>no</title></head><body><h1>first</h1></body></html>".to_owned()),
        ] {
            zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(body.as_bytes()).unwrap();
        }
        let opened = read("x.epub", &zip.finish().unwrap().into_inner());
        let Ok(Opened::Book(book)) = opened else {
            panic!("not a book")
        };
        assert_eq!(
            (book.title.as_str(), book.author.as_str()),
            ("ईदगाह", "प्रेमचंद")
        );
        let text = book.pages.concat();
        assert!(text.find("first").unwrap() < text.find("second & last").unwrap());
        assert!(!text.contains("no"));
        assert_eq!(book.language, "hi-IN");
    }

    /// Makes a PDF where each page shows the words and the picture it is given.
    fn pdf(pages: &[(&str, Option<u8>)]) -> Vec<u8> {
        let mut pdf = Document::with_version("1.5");
        let root = pdf.new_object_id();
        let font = pdf.add_object(Dictionary::from_iter([
            ("Type", Object::from("Font")),
            ("Subtype", "Type1".into()),
            ("BaseFont", "Courier".into()),
            ("Encoding", "WinAnsiEncoding".into()),
        ]));
        let mut all = Dictionary::new();
        for ink in pages.iter().filter_map(|p| p.1) {
            let kind = Dictionary::from_iter([
                ("Type", Object::from("XObject")),
                ("Subtype", "Image".into()),
                ("Width", 1.into()),
                ("Height", 1.into()),
                ("ColorSpace", "DeviceGray".into()),
                ("BitsPerComponent", 8.into()),
            ]);
            let picture = pdf.add_object(Stream::new(kind, vec![ink; 1]));
            all.set(format!("Im{ink}"), picture);
        }
        let fonts = Dictionary::from_iter([("F1", font.into())]);
        let shared = pdf.add_object(Dictionary::from_iter([
            ("Font", Object::from(fonts)),
            ("XObject", all.into()),
        ]));
        let kids: Vec<Object> = pages
            .iter()
            .map(|(words, ink)| {
                let shown = ink.map_or(String::new(), |ink| {
                    format!("q 190 0 0 190 0 0 cm /Im{ink} Do Q ")
                });
                let content = format!("{shown}BT /F1 9 Tf 10 100 Td ({words}) Tj ET");
                let content = pdf.add_object(Stream::new(Dictionary::new(), content.into_bytes()));
                let page = Dictionary::from_iter([
                    ("Type", Object::from("Page")),
                    ("Parent", root.into()),
                    ("Contents", content.into()),
                ]);
                pdf.add_object(page).into()
            })
            .collect();
        let size: Vec<Object> = [0, 0, 200, 200].map(Object::from).to_vec();
        let tree = Dictionary::from_iter([
            ("Type", Object::from("Pages")),
            ("Count", (kids.len() as i64).into()),
            ("Kids", kids.into()),
            ("MediaBox", size.into()),
            ("Resources", shared.into()),
        ]);
        pdf.objects.insert(root, tree.into());
        let catalog = pdf.add_object(Dictionary::from_iter([
            ("Type", Object::from("Catalog")),
            ("Pages", root.into()),
        ]));
        pdf.trailer.set("Root", catalog);
        let mut out = Vec::new();
        pdf.save_to(&mut out).unwrap();
        out
    }

    #[test]
    fn a_picture_among_pages_of_text_is_not_lost() {
        let line = "The lamp was lit and the boat went on. ";
        let (story, full) = (line.repeat(8), line.repeat(24));
        let kinds = |pages: &[(&str, Option<u8>)]| match read("my_book.pdf", &pdf(pages)) {
            Ok(Opened::Scan(title, leaves)) => {
                assert_eq!(title, "my book");
                let letter = |leaf: &Leaf| match leaf {
                    Leaf::Words(_) => 'w',
                    Leaf::Picture => 'p',
                    Leaf::Blank => 'b',
                };
                leaves.iter().map(letter).collect()
            }
            Ok(Opened::Book(_)) => "book".to_owned(),
            Err(error) => error.to_string(),
        };
        let caption = "CHAPTER SEVEN The Lighthouse at Dawn";
        assert_eq!(kinds(&[("", Some(1)), (&story, None), ("", None)]), "pwb");
        assert_eq!(
            kinds(&[(&story, None), (caption, Some(1)), ("Hi", None)]),
            "wpw"
        );
        assert_eq!(kinds(&[(&full, Some(1)), (&story, Some(2))]), "wp");
        assert_eq!(kinds(&[("1947 2500", None), ("", Some(1))]), "wp");
        assert_eq!(kinds(&[(&full, Some(1)), (&full, Some(2))]), "pp");
        assert_eq!(kinds(&[(&story, None), (&story, None)]), "book");
        let mut long = vec![("", Some(1)); MOST_SHEETS];
        long.push((&story, None));
        assert_eq!(kinds(&long), TOO_LARGE);
        assert!(read("a.pdf", b"%PDF-1.5 broken").is_err());
    }

    #[test]
    fn one_sheet_holds_nothing_of_the_other_pages() {
        let whole = pdf(&[("first", Some(1)), ("second", Some(2)), ("third", Some(3))]);
        let alone = BASE64_STANDARD.decode(sheet(&whole, 2).unwrap()).unwrap();
        let alone = Document::load_mem(&alone).unwrap();
        assert_eq!(alone.get_pages().len(), 1);
        assert!(text_of(&alone, 1).contains("second"));
        let inks: Vec<&[u8]> = alone
            .objects
            .values()
            .filter_map(|o| o.as_stream().ok())
            .filter(|s| s.dict.has(b"Width"))
            .map(|s| s.content.as_slice())
            .collect();
        assert_eq!(inks, [[2]]);
        assert!(sheet(&whole, 4).is_err());
    }

    #[test]
    fn reads_a_million_empty_styles_quickly() {
        let page = format!(
            "<STYLE>x</Style>{}<p>end</p>",
            "<style></style>".repeat(1_000_000)
        );
        let clock = std::time::Instant::now();
        assert_eq!(html_text(&page).trim(), "end");
        assert!(clock.elapsed().as_secs() < 10);
    }

    #[test]
    fn text_without_spaces_is_still_cut_into_pages() {
        let book = Raw {
            title: "x".into(),
            author: String::new(),
            text: "क".repeat(200_000),
        };
        let pages = bound(book).unwrap().pages;
        assert!(pages.len() > 3 && pages.iter().all(|p| p.chars().count() < 60_000));
        assert_eq!(with_short_words("एक दो\nतीन"), "एक दो\nतीन");
    }

    #[test]
    fn refuses_files_without_text() {
        assert!(read("a.txt", b"short").is_err());
        assert!(read("a.exe", &[b'a'; 900]).is_err());
        assert!(read("a.epub", &[b'a'; 900]).is_err());
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file(
            "META-INF/container.xml",
            zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated),
        )
        .unwrap();
        for _ in 0..=MOST_TEXT >> 20 {
            zip.write_all(&vec![b' '; 1 << 20]).unwrap();
        }
        let mut bomb = Cursor::new(zip.finish().unwrap().into_inner());
        assert_eq!(
            epub(bomb.get_mut()).unwrap_err().root_cause().to_string(),
            TOO_LARGE
        );
    }

    #[test]
    fn tells_marathi_from_hindi() {
        for marathi in [
            "तो घरी गेला. मग त्याने दार उघडले!",
            "“मला भूक लागली,” ती म्हणाली.",
            "राजा म्हणाला, काय झाले?",
        ] {
            assert_eq!(language_of(marathi), "mr-IN", "{marathi}");
        }
        for hindi in [
            "वह घर गया। फिर उसने दरवाज़ा खोला!",
            "“मुझे भूख लगी है,” उसने कहा।",
            "राम ही जाएगा।",
            "हे राम! सीता कहाँ गई?",
            "तुमने ही तो बुलाया था, अब क्या हुआ?",
        ] {
            assert_eq!(language_of(hindi), "hi-IN", "{hindi}");
        }
    }

    #[test]
    fn knows_books_in_malayalam_and_odia() {
        assert_eq!(language_of("ഒരിടത്ത് ഒരു രാജാവ് ഉണ്ടായിരുന്നു."), "ml-IN");
        assert_eq!(language_of("ଗୋଟିଏ ଗାଁରେ ଜଣେ ରାଜା ଥିଲେ।"), "or-IN");
    }

    #[test]
    fn finds_every_name_a_drawing_uses() {
        let names = names_in(b"/F1 12 Tf [(a)] TJ /Im#201 Do/G gs<</MCID 0>>BDC /Last");
        for name in [&b"F1"[..], b"Im 1", b"G", b"MCID", b"Last"] {
            assert!(names.contains(name));
        }
        assert!(!names.contains(&b"F2"[..]));
    }

    #[test]
    fn keeps_headings_and_leaves_the_notice_out() {
        let tale = "The wolf came to the house at night. ".repeat(20);
        let html = format!(
            "<html><head><title>x</title></head><body><section class=\"pgheader\"><h2>The Project Gutenberg eBook of Beasts</h2><p>This ebook is for the use of anyone anywhere.</p><div id=\"pg-start-separator\"><span>*** START OF THE PROJECT GUTENBERG EBOOK BEASTS ***</span></div></section>\n<h1>BEASTS</h1>\n<p>By Saki</p><h2><a id=\"a\"></a>PART ONE<br/>\nTHE SHE-<i>WOLF</i></h2>\n<p>{tale}</p>\n<h2><img src=\"x.png\"/></h2><p>{tale}<br/>second</p><h3>LAURA</h3><p>{tale}</p>\n<div><span>*** END OF THE PROJECT GUTENBERG EBOOK BEASTS ***</span></div><h2>THE FULL PROJECT GUTENBERG LICENSE</h2><p>To protect the mission, subscribe to our email newsletter to hear about new eBooks.</p></body></html>"
        );
        let book = |text: String| {
            bound(Raw {
                title: "Beasts".into(),
                author: String::new(),
                text,
            })
            .unwrap()
        };
        let made = book(without_notice(&text_of_html(&html, true)));
        let lines: Vec<Vec<&str>> = made.pages.iter().map(|p| p.lines().collect()).collect();
        let heads = made.headings.iter();
        let heads: Vec<&str> = heads.map(|h| lines[h.0 as usize][h.1 as usize]).collect();
        assert_eq!(heads, ["BEASTS", "PART ONE", "THE SHE-WOLF", "LAURA"]);
        let all = made.pages.concat();
        assert!(!all.contains("Gutenberg") && !all.contains("GUTENBERG"));
        assert!(!all.contains("LICENSE") && !all.contains(HEADING));
        assert!(!html_text(&html).contains(HEADING));

        let own = "*** START OF my diary ***\n\nIt rained.\n\n*** END OF my diary ***";
        assert_eq!(without_notice(own), own);
        let every = "<h2>One line.</h2><h2>Another line.</h2><p>Third.</p>";
        assert!(book(text_of_html(every, true)).headings.is_empty());
        let open = "<h2>Never closed<p>First words.</p><p>More words.</p><p>And more.</p>";
        assert_eq!(book(text_of_html(open, true)).headings, [(0, 0)]);
    }

    #[test]
    fn a_book_that_quotes_the_notice_keeps_its_words() {
        let tale = "The wolf came to the house at night. ".repeat(20);
        let start = "*** START OF THE PROJECT GUTENBERG EBOOK X ***";
        let end = "*** END OF THE PROJECT GUTENBERG EBOOK X ***";
        for quoted in [
            start.to_owned(),
            end.to_owned(),
            format!("{start}\n\nquoted\n\n{end}"),
            "*** END OF BOOK ***\n\nPROJECT GUTENBERG".to_owned(),
        ] {
            let text = format!(
                "I study the Project Gutenberg eBook of Emma. {tale}\n\n{quoted}\n\nPROJECT GUTENBERG is old. {tale}"
            );
            assert_eq!(without_notice(&text), text);
            let kept = split_own(&text, 450).concat();
            assert!(kept.contains("I study") && kept.contains("is old"));
        }
    }

    #[test]
    fn only_the_notice_itself_is_cut() {
        let header = "The Project Gutenberg eBook of Emma\n\nThis ebook is for the use of\nanyone anywhere at no cost.\n\nTitle: Emma\n\n*** START OF THE PROJECT GUTENBERG EBOOK EMMA ***";
        let licence = "*** END OF THE PROJECT GUTENBERG EBOOK EMMA ***\n\nTHE FULL PROJECT GUTENBERG LICENSE\n\nsubscribe to our email newsletter to hear\nabout new eBooks.";
        let words = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
        let cut = |text: String| words(&without_notice(&text));
        let (tale, hindi) = (
            "The wolf came. ".repeat(20),
            "रात को दीया जला। ".repeat(9_000),
        );
        let whole = format!("My note.\n\n{header}\n\n{tale}\n\n{licence}\n\nMy story. {tale}");
        assert_eq!(
            cut(whole),
            words(&format!("My note. {tale} My story. {tale}"))
        );
        for gap in ["", "a", "ab"] {
            let long = format!("{header}\n\n{tale}\n\n{licence}\n\n{gap}{hindi}");
            assert_eq!(cut(long), words(&format!("{tale} {gap}{hindi}")));
        }
        let one = format!("{header}\n\n{tale}\n\n{licence}\n\n");
        assert_eq!(cut(one.repeat(2)), words(&tale.repeat(2)));
        let open = format!("{tale}\n\n*** END OF THE PROJECT GUTENBERG EBOOK EMMA ***\n\n{hindi}");
        assert_eq!(cut(open.clone()), words(&open));

        let (start, end) = (
            "*** START OF THE PROJECT GUTENBERG EBOOK EMMA ***",
            "*** END OF THE PROJECT GUTENBERG EBOOK EMMA ***",
        );
        let bare = format!("{header}\n\n{tale}\n\n{end}\n\nMy story. {tale}\n\n{one}");
        assert_eq!(
            cut(bare),
            words(&format!("{tale} {end} My story. {tale} {tale}"))
        );
        let quoted = format!("{header}\n\n{tale}\n\n{end}\n\nMore. {tale}\n\n{licence}");
        assert_eq!(cut(quoted), words(&format!("{tale} {end} More. {tale}")));
        let twice = format!("{header}\n\nFirst. {tale}\n\n{start}\n\n{tale}\n\n{licence}");
        assert_eq!(cut(twice), words(&format!("First. {tale} {start} {tale}")));

        let parts = [header, licence, start, end];
        for n in 0..256 {
            let mut text = "own0 ".repeat(20);
            for (k, part) in [n % 4, n / 4 % 4, n / 16 % 4, n / 64]
                .into_iter()
                .enumerate()
            {
                text += &format!(
                    "\n\n{}\n\n{}",
                    parts[part],
                    format!("own{} ", k + 1).repeat(20)
                );
            }
            let own = |text: &str| {
                let words = text.split_whitespace().filter(|w| w.starts_with("own"));
                words.map(str::to_owned).collect::<Vec<_>>()
            };
            assert_eq!(own(&without_notice(&text)), own(&text), "{n}");
        }
    }

    #[test]
    fn a_strange_letter_makes_no_heading() {
        let tale = "The wolf came to the house at night. ".repeat(20);
        let text = format!("{HEADING}Not a name\n\n{tale}");
        let Opened::Book(plain) = read("a.txt", text.as_bytes()).unwrap() else {
            panic!("a book")
        };
        assert!(plain.headings.is_empty());
        let html = format!("<p>&#xE000;Not a name</p><p>{HEADING}Nor this</p><p>{tale}</p>");
        assert!(!text_of_html(&html, true).contains(HEADING));
    }

    #[test]
    fn headings_that_do_not_help_are_left_to_the_words() {
        let tale = "The wolf came to the house at night. ".repeat(20);
        let headings = |html: String| {
            let raw = Raw {
                title: "T".into(),
                author: String::new(),
                text: text_of_html(&html, true),
            };
            bound(raw).unwrap().headings
        };
        let numbered =
            format!("<h1>T</h1><p>CHAPTER I</p><p>{tale}</p><p>CHAPTER II</p><p>{tale}</p>");
        assert!(headings(numbered).is_empty());
        let short = format!("<h1>T</h1><h2>Wolf</h2><p>{tale}</p><h2>Laura</h2><p>{tale}</p>");
        assert_eq!(headings(short).len(), 3);
        let full = "word ".repeat(449);
        let foot = format!("<p>{full}</p><h2>Wolf<br/>Moon</h2><p>{tale}</p><p>{tale}</p>");
        assert_eq!(headings(foot), [(1, 0), (1, 1)]);
    }

    #[test]
    fn only_files_that_cost_nothing_are_read_again() {
        assert!(reads_better_now("a.EPUB") && reads_better_now("a.txt"));
        assert!(!reads_better_now("a.jpg") && !reads_better_now("a.pdf"));
    }
}
