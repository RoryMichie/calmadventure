//! Builds the book in `docs/book` into one text file and one web page, each
//! of which needs no other file. `cargo run --example book`, which writes to
//! `target/book`, or `-- <folder>` for somewhere else.
//!
//! `contents.txt` has the name of each part, in order. The first is the title
//! page, and each of the others is a chapter. In a chapter:
//!
//!   ** Title     the chapter, and then each section. These are numbered here
//!   *** Title    a part of a section, which has no number
//!   * text       an item of a list, or `1. text` if it is numbered
//!   `code`       code within a line
//!   ```          before and after an example. What follows the first says
//!                what it is, so that `tests/guide.rs` can check it. In one
//!                that is only ```cas games/blackjack.cas, that file is put
//!
//! Any other line is a paragraph.

use std::fmt::Write;
use std::path::{Path, PathBuf};

const NAME: &str = "How to Use CalmAdventure";

/// This is only true of the text file.
const FORMAT: &str = "Headings are preceded by two asterisks, and multiline code examples are enclosed by three grave accents. Smaller headings have three asterisks, and code within a line has one grave accent on each side. No further formatting is included.";

const STYLE: &str = "body { max-width: 45em; margin: 2em auto; padding: 0 1em; font: 1.1em/1.6 Georgia, serif; color: #222; background: #fff }
code, pre { font-family: Consolas, Menlo, monospace; font-size: 0.9em }
pre { padding: 0.8em 1em; overflow-x: auto; background: #f3f3f3 }
@media (prefers-color-scheme: dark) { body { color: #ddd; background: #1b1b1b } pre { background: #2a2a2a } a { color: #9cf } }";

enum Line<'a> {
    /// How deep: 1 for a chapter, 2 for a section, 3 for a part of one.
    Heading(usize, String),
    Item(&'a str),
    Numbered(&'a str),
    Paragraph(&'a str),
    Code(String),
    Blank,
}

fn read(folder: &Path, name: &str) -> Result<String, String> {
    std::fs::read_to_string(folder.join(name)).map(|text| text.replace("\r\n", "\n")).map_err(|e| format!("{name}: {e}"))
}

/// The lines of a chapter, with its headings numbered.
fn lines<'a>(text: &'a str, chapter: usize, file: &str) -> Result<Vec<Line<'a>>, String> {
    let mut found = Vec::new();
    let mut section = 0;
    let mut rest = text.lines();
    while let Some(line) = rest.next() {
        found.push(if let Some(kind) = line.strip_prefix("```") {
            let mut code = Vec::new();
            loop {
                match rest.next() {
                    Some("```") => break Line::Code(match kind.strip_prefix("cas ").filter(|name| name.contains('.')) {
                        Some(name) => read(Path::new(env!("CARGO_MANIFEST_DIR")), name)?.trim_end().into(),
                        None => code.join("\n"),
                    }),
                    Some(line) => code.push(line),
                    None => return Err(format!("{file}: an example has no end")),
                }
            }
        } else if let Some(title) = line.strip_prefix("*** ") {
            Line::Heading(3, title.into())
        } else if let Some(title) = line.strip_prefix("** ") {
            section += 1;
            match section {
                1 => Line::Heading(1, format!("{chapter}. {title}")),
                _ => Line::Heading(2, format!("{chapter}.{}. {title}", section - 1)),
            }
        } else if let Some(item) = line.strip_prefix("* ") {
            Line::Item(item)
        } else if let Some((_, item)) = line.split_once(". ").filter(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())) {
            Line::Numbered(item)
        } else if line.trim().is_empty() {
            Line::Blank
        } else {
            Line::Paragraph(line)
        });
    }
    match found.first() {
        Some(Line::Heading(1, _)) => Ok(found),
        _ => Err(format!("{file}: a chapter begins with ** and its title")),
    }
}

fn plain(lines: &[Line]) -> String {
    let mut out = String::new();
    let mut number = 0;
    for line in lines {
        number = if let Line::Numbered(_) = line { number + 1 } else { 0 };
        let _ = match line {
            Line::Heading(depth, title) => writeln!(out, "{} {title}", "*".repeat((*depth).max(2))),
            Line::Item(text) => writeln!(out, "* {text}"),
            Line::Numbered(text) => writeln!(out, "{number}. {text}"),
            Line::Paragraph(text) => writeln!(out, "{text}"),
            Line::Code(code) => writeln!(out, "```\n{code}\n```"),
            Line::Blank => writeln!(out),
        };
    }
    out
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Text with its code and its links marked.
fn inline(text: &str) -> String {
    let parts: Vec<&str> = text.split('`').collect();
    // One without a partner is only a character
    if parts.len() % 2 == 0 {
        return escape(text);
    }
    let mut out = String::new();
    for (index, part) in parts.iter().enumerate() {
        if index % 2 == 1 {
            out += &format!("<code>{}</code>", escape(part));
            continue;
        }
        for word in part.split_inclusive(' ') {
            let link = word.trim_end();
            out += &match link.starts_with("https://") {
                true => format!("<a href=\"{0}\">{0}</a>{1}", escape(link), &word[link.len()..]),
                false => escape(word),
            };
        }
    }
    out
}

/// A chapter as HTML, and its part of the contents.
fn html(lines: &[Line], contents: &mut String) -> String {
    let mut out = String::new();
    let mut list = "";
    let mut sections = String::new();
    for line in lines {
        let wanted = match line {
            Line::Item(_) => "ul",
            Line::Numbered(_) => "ol",
            _ => "",
        };
        if wanted != list {
            for (tag, slash) in [(list, "/"), (wanted, "")].into_iter().filter(|(tag, _)| !tag.is_empty()) {
                let _ = writeln!(out, "<{slash}{tag}>");
            }
            list = wanted;
        }
        let _ = match line {
            Line::Heading(3, title) => writeln!(out, "<h4>{}</h4>", inline(title)),
            Line::Heading(depth, title) => {
                let number = title.split(' ').next().unwrap_or("").trim_end_matches('.');
                let entry = format!("<li><a href=\"#s{number}\">{}</a>", inline(title));
                if *depth == 1 { *contents += &entry } else { sections += &format!("{entry}</li>\n") }
                writeln!(out, "<h{0} id=\"s{number}\">{1}</h{0}>", depth + 1, inline(title))
            }
            Line::Item(text) | Line::Numbered(text) => writeln!(out, "<li>{}</li>", inline(text)),
            Line::Paragraph(text) => writeln!(out, "<p>{}</p>", inline(text)),
            Line::Code(code) => writeln!(out, "<pre><code>{}</code></pre>", escape(code)),
            Line::Blank => Ok(()),
        };
    }
    if !list.is_empty() {
        let _ = writeln!(out, "</{list}>");
    }
    if !sections.is_empty() {
        *contents += &format!("\n<ul>\n{sections}</ul>\n");
    }
    *contents += "</li>\n";
    out
}

/// The whole book, as text and as a web page.
fn build(folder: &Path) -> Result<(String, String), String> {
    let read = |name: &str| read(folder, name);
    let names = read("contents.txt")?;
    let mut names = names.lines().map(str::trim).filter(|name| !name.is_empty());
    let front = read(names.next().ok_or("contents.txt has nothing in it")?)?;
    let front = front.trim_end();
    let (title, rest) = front.split_once('\n').unwrap_or((front, ""));

    let mut text = format!("{front}\n\n{FORMAT}\n");
    let (mut contents, mut chapters) = (String::new(), String::new());
    for (index, name) in names.enumerate() {
        let source = read(name)?;
        let lines = lines(source.trim_end(), index + 1, name)?;
        text += &format!("\n{}", plain(&lines));
        chapters += &html(&lines, &mut contents);
    }
    let credits: String = rest.lines().filter(|line| !line.is_empty()).map(|line| format!("<p>{}</p>\n", inline(line))).collect();
    let title = escape(title);
    let page = format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>{title}</title>\n<style>\n{STYLE}\n</style>\n</head>\n<body>\n<header>\n<h1>{title}</h1>\n{credits}</header>\n<nav>\n<h2>Contents</h2>\n<ul>\n{contents}</ul>\n</nav>\n<main>\n{chapters}</main>\n</body>\n</html>\n"
    );
    Ok((text, page))
}

fn main() -> Result<(), String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = std::env::args().nth(1).map_or(root.join("target/book"), PathBuf::from);
    let (text, page) = build(&root.join("docs/book"))?;
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    for (kind, whole) in [("txt", text), ("html", page)] {
        let file = out.join(format!("{NAME}.{kind}"));
        std::fs::write(&file, whole).map_err(|e| format!("{}: {e}", file.display()))?;
        println!("Wrote {}", file.display());
    }
    Ok(())
}
