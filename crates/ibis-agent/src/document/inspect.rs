// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) ibis inc.
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.
//! The document as the agent reads it: the blocks of its body in order (paragraphs and tables), each with its id, its
//! headers and footers the same way, and the paragraph styles it can be given. The ids are the document's: they stay
//! while it is open, and are what [`Op`](crate::document::Op)s name; a file is numbered as it is read, so the same
//! bytes give the same ids. An id once given is not given again while the file is open, even after its block is deleted.

use ibis_doc_model::Presentation;
use ibis_doc_model::flow::{Block, FlowDocument, FlowParagraph, FlowRun, FlowRunKind, FlowRunStyle, FlowStyles, PartKind, StyleKind};
use serde::Serialize;

use crate::shared::{Mark, TextFormat, hex, marks};

#[derive(Debug, Serialize)]
pub struct Inspection {
    pub name: String,
    /// Whether there are edits not saved yet.
    pub dirty: bool,
    /// The paragraph styles `set_style` and `insert_paragraphs` take, by name.
    pub styles: Vec<String>,
    pub blocks: Vec<BlockInfo>,
    /// Whether the document has tracked changes (変更履歴) not yet accepted or rejected: it is shown as it reads once
    /// they are accepted, and is not edited until the person accepts or rejects them.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub revisions: bool,
    /// The headers and footers with text in them. Their paragraphs and tables are changed in place by id, as the
    /// body's are.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub headers_footers: Vec<PartInfo>,
}

#[derive(Debug, Serialize)]
pub struct PartInfo {
    /// `header`, `footer`, `first_page_header`, `first_page_footer`, `even_page_header` or `even_page_footer`.
    pub part: &'static str,
    /// The section whose pages it is on, from 1 in the document's order; given when there is more than one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub section: Option<usize>,
    pub blocks: Vec<BlockInfo>,
}

#[derive(Debug, Serialize)]
pub struct BlockInfo {
    pub id: u32,
    /// `paragraph` or `table`.
    #[serde(rename = "type")]
    pub kind: &'static str,
    /// A paragraph's text (a line break in it, Shift+Enter's, as `\n`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// A paragraph's style, when it is not the normal one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    /// `bullet` or `numbered`, for a list item.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub list: Option<&'static str>,
    /// A list item's level, 0 to 8.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<u32>,
    /// A table's cells' paragraphs, by row.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cells: Option<Vec<Vec<Vec<String>>>>,
    /// Words formatted unlike the first words of their paragraph (of their cell, in a table).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub marks: Vec<Mark>,
}

pub fn inspect(model: &Presentation, name: &str, dirty: bool) -> Inspection {
    let Some(doc) = model.flow.as_deref() else {
        return Inspection { name: name.to_string(), dirty, styles: Vec::new(), blocks: Vec::new(), revisions: false, headers_footers: Vec::new() };
    };
    Inspection {
        name: name.to_string(),
        dirty,
        styles: super::ops::offered_styles(&doc.styles).into_iter().map(|s| s.name).collect(),
        blocks: doc.body.iter().map(|b| block_info(doc, b)).collect(),
        revisions: super::ops::has_revisions(doc),
        headers_footers: headers_footers(doc),
    }
}

/// Each section's own headers and footers that its pages show (not those it takes from the section before), the last
/// section's being the document's.
fn headers_footers(doc: &FlowDocument) -> Vec<PartInfo> {
    let earlier: Vec<_> = doc.body.iter().filter_map(|b| if let Block::Paragraph(p) = b { p.section.as_deref() } else { None }).collect();
    let sections = earlier.len() + 1;
    let numbered = |n: usize| (sections > 1).then_some(n);
    let mut out = Vec::new();
    // A first page's header shows only in a section that has one (異なる先頭ページ), the even pages' only in a document
    // that has them (奇数/偶数ページ別指定).
    let shown = |kind: PartKind, title_page: bool| match kind {
        PartKind::HeaderFirst | PartKind::FooterFirst => title_page,
        PartKind::HeaderEven | PartKind::FooterEven => doc.even_and_odd,
        PartKind::Header | PartKind::Footer => true,
    };
    for (n, setup) in earlier.iter().enumerate() {
        for kind in PartKind::ALL.into_iter().filter(|&k| shown(k, setup.title_page)) {
            if let Some(blocks) = &setup.parts[kind.index()] {
                out.extend(part_info(doc, kind, numbered(n + 1), blocks));
            }
        }
    }
    for (kind, blocks) in [
        (PartKind::Header, &doc.header),
        (PartKind::Footer, &doc.footer),
        (PartKind::HeaderFirst, &doc.header_first),
        (PartKind::FooterFirst, &doc.footer_first),
        (PartKind::HeaderEven, &doc.header_even),
        (PartKind::FooterEven, &doc.footer_even),
    ] {
        if shown(kind, doc.title_page) {
            out.extend(part_info(doc, kind, numbered(sections), blocks));
        }
    }
    out
}

fn part_info(doc: &FlowDocument, kind: PartKind, section: Option<usize>, blocks: &[Block]) -> Option<PartInfo> {
    if blocks.iter().all(|b| matches!(b, Block::Paragraph(p) if text(p).is_empty())) {
        return None;
    }
    let part = match kind {
        PartKind::Header => "header",
        PartKind::Footer => "footer",
        PartKind::HeaderFirst => "first_page_header",
        PartKind::FooterFirst => "first_page_footer",
        PartKind::HeaderEven => "even_page_header",
        PartKind::FooterEven => "even_page_footer",
    };
    Some(PartInfo { part, section, blocks: blocks.iter().map(|b| block_info(doc, b)).collect() })
}

fn block_info(doc: &FlowDocument, block: &Block) -> BlockInfo {
    match block {
        Block::Paragraph(p) => {
            let list = p.list.map(|l| if doc.styles.numbering.level(l.num_id, 0).is_some_and(|level| level.format == "bullet") { "bullet" } else { "numbered" });
            BlockInfo {
                id: p.id,
                kind: "paragraph",
                text: Some(text(p)),
                style: style_name(&doc.styles, p),
                list,
                level: p.list.map(|l| l.level),
                cells: None,
                marks: paragraph_marks(&[p], None),
            }
        }
        Block::Table(t) => BlockInfo {
            id: t.id,
            kind: "table",
            text: None,
            style: None,
            list: None,
            level: None,
            cells: Some(t.rows.iter().map(|row| row.cells.iter().map(|cell| paragraphs(&cell.blocks)).collect()).collect()),
            marks: t
                .rows
                .iter()
                .enumerate()
                .flat_map(|(r, row)| {
                    row.cells.iter().enumerate().flat_map(move |(c, cell)| {
                        let ps: Vec<&FlowParagraph> = cell.blocks.iter().filter_map(|b| if let Block::Paragraph(p) = b { Some(p) } else { None }).collect();
                        paragraph_marks(&ps, Some([r, c]))
                    })
                })
                .collect(),
        },
    }
}

/// The marks of `paragraphs` (a cell's are all of its own) against their first character, a tab or a picture too, whose
/// format `set_text` and `set_cell` give the new text.
fn paragraph_marks(paragraphs: &[&FlowParagraph], cell: Option<[usize; 2]>) -> Vec<Mark> {
    let base = paragraphs.iter().flat_map(|p| kept(p)).find(|r| !matches!(&r.kind, FlowRunKind::Text(t) if t.is_empty())).map(|r| r.style.clone());
    let Some(base) = base else { return Vec::new() };
    let pieces = paragraphs.iter().flat_map(|p| {
        let words = kept(p).map(|r| match &r.kind {
            FlowRunKind::Text(t) => Some((t.clone(), differences(&base, &r.style))),
            _ => None,
        });
        // A mark ends with its paragraph.
        words.chain(std::iter::once(None)).collect::<Vec<_>>()
    });
    marks(pieces, cell)
}

/// The paragraph's runs but those a tracked change deleted, as [`text`] counts them.
fn kept(p: &FlowParagraph) -> impl Iterator<Item = &FlowRun> {
    p.runs.iter().filter(|r| !r.revision.as_ref().is_some_and(|v| v.kind.is_delete()))
}

fn differences(base: &FlowRunStyle, run: &FlowRunStyle) -> TextFormat {
    TextFormat {
        bold: (run.bold != base.bold).then_some(run.bold),
        italic: (run.italic != base.italic).then_some(run.italic),
        underline: (run.underline != base.underline).then_some(run.underline),
        size: (run.size != base.size).then_some(f64::from(run.size) / 100.0),
        color: (run.color != base.color).then(|| hex(run.color)),
        // format_text's `font` sets a Japanese typeface for both scripts and a Latin one for Latin text.
        font: if run.east_asian_font != base.east_asian_font { run.east_asian_font.clone() } else { run.font.clone().filter(|_| run.font != base.font) },
    }
}

/// The text of the paragraphs of `blocks` (a table among them left out).
fn paragraphs(blocks: &[Block]) -> Vec<String> {
    blocks.iter().filter_map(|b| if let Block::Paragraph(p) = b { Some(text(p)) } else { None }).collect()
}

/// One character for each of the paragraph's positions, as the operations count them. Text a tracked change deleted is
/// left out (the document as it reads once the changes are accepted); such a document is not edited, so the positions
/// it would shift are never counted.
pub(super) fn text(p: &FlowParagraph) -> String {
    let text = if p.runs.iter().any(|r| r.revision.as_ref().is_some_and(|v| v.kind.is_delete())) {
        FlowParagraph { runs: kept(p).cloned().collect(), ..p.clone() }.text()
    } else {
        p.text()
    };
    text.replace('\u{b}', "\n")
}

fn style_name(styles: &FlowStyles, p: &FlowParagraph) -> Option<String> {
    let id = p.style.as_deref()?;
    if Some(id) == styles.default_paragraph.as_deref() {
        return None;
    }
    styles.styles.get(id).filter(|s| s.kind == StyleKind::Paragraph).map(|s| super::ops::shown(&s.name))
}
