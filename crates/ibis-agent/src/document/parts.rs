// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) ibis inc.
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.
//! The headers and footers a document's pages show: those the agent reads and edits.

use std::collections::BTreeSet;

use ibis_doc_model::flow::{Block, FlowDocument, PartKind, SectionSetup};

pub(super) struct ShownPart<'a> {
    pub kind: PartKind,
    /// The section that holds it, from 0 in the document's order (the last being the document's own fields).
    pub section: usize,
    pub sections: usize,
    pub blocks: &'a [Block],
}

impl ShownPart<'_> {
    pub fn name(&self) -> &'static str {
        match self.kind {
            PartKind::Header => "header",
            PartKind::Footer => "footer",
            PartKind::HeaderFirst => "first_page_header",
            PartKind::FooterFirst => "first_page_footer",
            PartKind::HeaderEven => "even_page_header",
            PartKind::FooterEven => "even_page_footer",
        }
    }
}

/// Each header and footer some page shows, once, by the section that holds it, in the document's order. A section
/// shows a first page's only with 異なる先頭ページ, and the even pages' only when the document has them
/// (奇数/偶数ページ別指定); one it takes from the section before (前と同じ) is that section's, which is shown then
/// even where that section itself does not show it.
pub(super) fn shown_parts(doc: &FlowDocument) -> Vec<ShownPart<'_>> {
    let earlier: Vec<&SectionSetup> =
        doc.body.iter().filter_map(|b| if let Block::Paragraph(p) = b { p.section.as_deref() } else { None }).collect();
    let sections = earlier.len() + 1;
    let own = |section: usize, kind: PartKind| -> Option<&[Block]> {
        match earlier.get(section) {
            Some(setup) => setup.parts[kind.index()].as_deref(),
            None => (!doc.linked[kind.index()]).then(|| last_section_part(doc, kind)),
        }
    };
    let mut held = BTreeSet::new();
    for section in 0..sections {
        let title_page = earlier.get(section).map_or(doc.title_page, |s| s.title_page);
        for kind in PartKind::ALL {
            let shown = match kind {
                PartKind::HeaderFirst | PartKind::FooterFirst => title_page,
                PartKind::HeaderEven | PartKind::FooterEven => doc.even_and_odd,
                PartKind::Header | PartKind::Footer => true,
            };
            if shown && let Some(holder) = (0..=section).rev().find(|&s| own(s, kind).is_some()) {
                held.insert((holder, kind.index()));
            }
        }
    }
    held.into_iter()
        .map(|(section, k)| {
            let kind = PartKind::ALL[k];
            ShownPart { kind, section, sections, blocks: own(section, kind).expect("held") }
        })
        .collect()
}

fn last_section_part(doc: &FlowDocument, kind: PartKind) -> &[Block] {
    match kind {
        PartKind::Header => &doc.header,
        PartKind::Footer => &doc.footer,
        PartKind::HeaderFirst => &doc.header_first,
        PartKind::FooterFirst => &doc.footer_first,
        PartKind::HeaderEven => &doc.header_even,
        PartKind::FooterEven => &doc.footer_even,
    }
}
