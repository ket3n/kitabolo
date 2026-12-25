use crate::{
    index,
    library::split_pages,
    shelf::{No, ROOM},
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
/// Larger pages are drawings, which take too much memory to take apart.
const MOST_DRAWN: usize = 8 << 20;
/// A page that only holds a few spaces is empty.
const MOST_SPACES: usize = 40;
const LARGE_PICTURE: f32 = 0.3;
const FULL_PAGE: usize = 600;
const CAPTION: usize = 20;
const DEEPEST: usize = 6;
const PRIVATE: [&[u8]; 5] = [
    b"Metadata",
    b"PieceInfo",
    b"StructParent",
    b"StructParents",
    b"AF",
];
const TOO_LARGE: &str = "This book is too large";
const MOST_SHEETS: usize = 1000;
const UNREADABLE: &str = "This file could not be read. Try an EPUB or text file of the same book.";

#[derive(Debug, Serialize, Deserialize)]
pub struct Imported {
    pub title: String,
    pub author: String,
    pub language: String,
    pub pages: Vec<String>,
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
    let mut out = String::new();
    let mut rest = html;
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at].replace(['\n', '\r'], " "));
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
            out.push_str("\n\n");
        }
    }
    out.push_str(&rest.replace(['\n', '\r'], " "));
    html_escape::decode_html_entities(&out).into_owned()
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
        text.push_str(&html_text(&open(&file)?));
        text.push_str("\n\n");
    }
    Ok(Raw {
        title: named("title"),
        author: named("creator"),
        text,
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
            Leaves::Words(text) => Raw {
                title: String::new(),
                author: String::new(),
                text,
            },
            Leaves::Mixed(leaves) => return Ok(Opened::Scan(named_after(stem), leaves)),
        },
        "txt" => Raw {
            title: String::new(),
            author: String::new(),
            text: plain_text(bytes).context(UNREADABLE)?,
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

fn steps(content: &[u8]) -> Option<Vec<Operation>> {
    let small = content.len() < MOST_DRAWN;
    small
        .then(|| Content::decode(content).ok())?
        .map(|c| c.operations)
}

fn numbers(operands: &[Object]) -> Option<[f32; 6]> {
    let all: Vec<f32> = operands.iter().filter_map(|o| o.as_float().ok()).collect();
    all.try_into().ok()
}

/// How much of the page its pictures cover, or none when that cannot be known.
fn covered(pdf: &Document, page: ObjectId, content: &[u8]) -> Option<f32> {
    let shown = kind_of(pdf, &resources(pdf, page), b"XObject").unwrap_or_default();
    let area = inherited(pdf, page, b"MediaBox")?;
    let area: Vec<f32> = area
        .as_array()
        .ok()?
        .iter()
        .filter_map(|o| o.as_float().ok())
        .collect();
    let [left, low, right, high] = area[..] else {
        return None;
    };
    let page_size = ((right - left) * (high - low)).abs();
    let (mut size, mut before, mut pictures) = (1.0_f32, Vec::new(), 0.0);
    for step in steps(content)? {
        match step.operator.as_str() {
            "q" => before.push(size),
            "Q" => size = before.pop().unwrap_or(1.0),
            "cm" => {
                let [a, b, c, d, _, _] = numbers(&step.operands)?;
                size *= (a * d - b * c).abs();
            }
            "BI" => return None,
            "Do" => {
                let name = step.operands.first()?.as_name().ok()?;
                let Ok(object) = shown.get(name).and_then(|o| pdf.dereference(o)) else {
                    continue;
                };
                let stream = object.1.as_stream().ok()?;
                if is_image(stream) {
                    pictures += size;
                } else if kind_of(pdf, &stream.dict, b"Resources")
                    .is_none_or(|own| kind_of(pdf, &own, b"XObject").is_some())
                {
                    return None;
                }
            }
            _ => {}
        }
    }
    Some(pictures / page_size)
}

/// Whether a page without letters shows nothing, rather than words that are drawn or in an unknown font.
fn empty(content: &[u8], text: &str) -> bool {
    const PAINT: [&str; 12] = [
        "f", "F", "f*", "B", "B*", "b", "b*", "S", "s", "sh", "Do", "BI",
    ];
    let Some(steps) = steps(content) else {
        return false;
    };
    let painted = steps.iter().any(|s| PAINT.contains(&s.operator.as_str()));
    let hidden: usize = steps
        .iter()
        .filter(|s| ["Tj", "TJ", "'", "\""].contains(&s.operator.as_str()))
        .map(|s| format!("{:?}", s.operands).len())
        .sum();
    !painted && (hidden < MOST_SPACES || !text.trim().is_empty())
}

fn names_in(steps: &[Operation], out: &mut HashSet<Vec<u8>>) {
    let named = steps.iter().flat_map(|s| &s.operands);
    out.extend(named.filter_map(|o| o.as_name().ok()).map(<[u8]>::to_vec));
}

/// Keeps only the resources that the content uses, also inside the drawings it is made of.
fn trimmed(pdf: &mut Document, content: &[u8], all: &Dictionary, depth: usize) -> Dictionary {
    let mut used = HashSet::new();
    let Some(drawn) = steps(content) else {
        return all.clone();
    };
    names_in(&drawn, &mut used);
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
            if let Some(mut drawing) = drawing.filter(|_| depth > 0) {
                let inside = drawing
                    .decompressed_content()
                    .unwrap_or(drawing.content.clone());
                if let Some(own) = kind_of(pdf, &drawing.dict, b"Resources") {
                    let own = trimmed(pdf, &inside, &own, depth - 1);
                    drawing.dict.set("Resources", own);
                } else if let Some(steps) = steps(&inside) {
                    names_in(&steps, &mut used);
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
/// A page under a large picture counts as text only with many words, because a scan can carry a
/// typed caption or a notice.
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
        .map(|(text, &page)| {
            let content = pdf.get_page_content(page).unwrap_or_default();
            let letters = letters(text);
            let covered = covered(&pdf, page, &content).unwrap_or(1.0);
            let needed = if covered >= LARGE_PICTURE {
                FULL_PAGE
            } else if covered > 0.0 {
                CAPTION
            } else {
                1
            };
            let repeated = covered >= LARGE_PICTURE && times[text.trim()] > 1;
            if letters >= needed && !broken(text) && !repeated {
                Leaf::Words(text.clone())
            } else if letters == 0 && covered == 0.0 && empty(&content, text) {
                Leaf::Blank
            } else {
                Leaf::Picture
            }
        })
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
    let own = trimmed(&mut pdf, &content, &all, DEEPEST);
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

fn broken(text: &str) -> bool {
    text.chars().filter(|&c| c == '\u{fffd}').count() * 20 >= letters(text)
}

fn legible(text: &str) -> bool {
    letters(text) > 200 && !broken(text)
}

fn named_after(stem: &str) -> String {
    let name = stem.replace(['_', '-'], " ");
    name.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn bound(book: Raw) -> Result<Imported> {
    let mut pages = split_pages(&book.text, 450);
    ensure!(pages.len() <= ROOM as usize, TOO_LARGE);
    pages.retain(|p| p.chars().any(index::letter));
    Ok(Imported {
        title: book.title,
        author: book.author,
        language: language_of(&book.text).to_owned(),
        pages,
    })
}

/// The words of one sheet as one page, or none when there are none.
pub fn one_page(text: &str) -> Option<String> {
    let page = split_pages(text, usize::MAX).pop()?;
    page.chars().any(index::letter).then_some(page)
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
        text,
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
            anyhow!(e)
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
    let reply = job(&bytes).map_err(|e| e.to_string());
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
            0xB80..=0xBFF => "ta-IN",
            0xC00..=0xC7F => "te-IN",
            0xC80..=0xCFF => "kn-IN",
            _ => "en-IN",
        };
        *counts.entry(code).or_default() += 1;
    }
    let code = counts
        .into_iter()
        .max_by_key(|c| c.1)
        .map_or("en-IN", |c| c.0);
    let uses = |words: &[&str]| {
        text.split_whitespace()
            .take(50_000)
            .filter(|w| words.contains(&w.trim_end_matches(['।', '.', ','])))
            .count()
    };
    if code == "hi-IN" && uses(&["आहे", "आणि", "होते", "नाही"]) > uses(&["है", "और", "था", "नहीं"])
    {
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
}
