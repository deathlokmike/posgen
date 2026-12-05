use ab_glyph::{Font, FontRef, Glyph, PxScale, ScaleFont, point};
use image::{Rgb, RgbImage};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Copy)]
pub struct Text<'a> {
    pub font: &'a FontRef<'static>,
    pub size: f32,
    width_scale: f32,
}

impl<'a> Text<'a> {
    pub fn new(font: &'a FontRef<'static>, size: f32) -> Self {
        Self {
            font,
            size,
            width_scale: 1.0,
        }
    }

    pub fn condensed(mut self, width_scale: f32) -> Self {
        self.width_scale = width_scale;
        self
    }

    fn scale(self) -> PxScale {
        PxScale {
            x: self.size * self.width_scale,
            y: self.size,
        }
    }

    fn glyphs(self, text: &str) -> impl Iterator<Item = Glyph> {
        let font = self.font.as_scaled(self.scale());
        let mut pen = 0.0;
        let mut previous = None;
        text.chars().map(move |character| {
            let id = font.glyph_id(character);
            if let Some(previous) = previous {
                pen += font.kern(previous, id);
            }
            let glyph = id.with_scale_and_position(font.scale(), point(pen, 0.0));
            pen += font.h_advance(id);
            previous = Some(id);
            glyph
        })
    }

    pub fn width(self, text: &str) -> f32 {
        let font = self.font.as_scaled(self.scale());
        self.glyphs(text)
            .last()
            .map_or(0.0, |glyph| glyph.position.x + font.h_advance(glyph.id))
    }

    pub fn wrap(self, text: &str, width: f32) -> Vec<String> {
        let mut lines = Vec::new();
        let mut line = String::new();
        for word in text.split_whitespace() {
            if !line.is_empty() {
                let candidate = format!("{line} {word}");
                if self.width(&candidate) <= width {
                    line = candidate;
                    continue;
                }
                lines.push(std::mem::take(&mut line));
            }
            if self.width(word) <= width {
                line.push_str(word);
                continue;
            }

            for part in word.graphemes(true) {
                let mut candidate = line.clone();
                candidate.push_str(part);
                if !line.is_empty() && self.width(&candidate) > width {
                    lines.push(std::mem::take(&mut line));
                }
                line.push_str(part);
            }
        }
        if !line.is_empty() {
            lines.push(line);
        }
        lines
    }

    pub fn leading(self) -> f32 {
        self.size * 1.04
    }

    pub fn wrap_heading(self, text: &str, width: f32) -> Vec<String> {
        let lines = self.wrap(text, width);
        if lines.len() != 2 {
            return lines;
        }
        text.match_indices(' ')
            .filter_map(|(index, _)| {
                let first = &text[..index];
                let second = &text[index + 1..];
                let left = self.width(first);
                let right = self.width(second);
                (left <= width && right <= width).then_some(((left - right).abs(), first, second))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map_or(lines, |(_, first, second)| {
                vec![first.to_owned(), second.to_owned()]
            })
    }

    pub fn draw(self, image: &mut RgbImage, x: f32, y: f32, color: Rgb<u8>, text: &str) {
        self.draw_on_baseline(image, x, y + self.ascent(), color, text);
    }

    pub fn ascent(self) -> f32 {
        self.font.as_scaled(self.scale()).ascent()
    }

    pub fn draw_on_baseline(
        self,
        image: &mut RgbImage,
        x: f32,
        baseline: f32,
        color: Rgb<u8>,
        text: &str,
    ) {
        for mut glyph in self.glyphs(text) {
            glyph.position.x += x;
            glyph.position.y = baseline;
            let Some(outline) = self.font.outline_glyph(glyph) else {
                continue;
            };
            let bounds = outline.px_bounds();
            outline.draw(|dx, dy, coverage| {
                let x = (bounds.min.x as i32 + dx as i32) as u32;
                let y = (bounds.min.y as i32 + dy as i32) as u32;
                if let Some(pixel) = image.get_pixel_mut_checked(x, y) {
                    for (channel, ink) in pixel.0.iter_mut().zip(color.0) {
                        *channel = (f32::from(*channel) * (1.0 - coverage)
                            + f32::from(ink) * coverage)
                            .round() as u8;
                    }
                }
            });
        }
    }
}
