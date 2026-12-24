use crate::{Block, Document, Inline, Kind, Span};

#[derive(Debug, Clone, Copy)]
pub enum Part<'a> {
    Block(&'a Block),
    Inline(&'a Inline),
}

impl Document {
    pub fn visit<'a>(&'a self, see: &mut dyn FnMut(Part<'a>)) {
        blocks(&self.blocks, see);
    }
}

fn blocks<'a>(list: &'a [Block], see: &mut dyn FnMut(Part<'a>)) {
    for block in list {
        see(Part::Block(block));
        match &block.kind {
            Kind::Paragraph(text) | Kind::Heading { text, .. } => inlines(text, see),
            Kind::Quote(body) => blocks(body, see),
            Kind::Callout { title, body, .. } => {
                inlines(title, see);
                blocks(body, see);
            }
            Kind::List { items, .. } => {
                for item in items {
                    blocks(&item.blocks, see);
                }
            }
            Kind::Table { head, rows, .. } => {
                for cell in head.iter().chain(rows.iter().flatten()) {
                    inlines(cell, see);
                }
            }
            Kind::Code { .. } | Kind::Rule => {}
        }
    }
}

fn inlines<'a>(list: &'a [Inline], see: &mut dyn FnMut(Part<'a>)) {
    for inline in list {
        see(Part::Inline(inline));
        if let Span::Emphasis(text)
        | Span::Strong(text)
        | Span::Strike(text)
        | Span::Highlight(text)
        | Span::Link { text, .. }
        | Span::Image { alt: text, .. } = &inline.span
        {
            inlines(text, see);
        }
    }
}
