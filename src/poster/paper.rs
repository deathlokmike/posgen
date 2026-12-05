use anyhow::{Context, Result, ensure};
use image::{Rgb, RgbImage};

use super::{Album, Artwork, Fonts, Text, block, draw_right, heading, place_cover, rectangle};

const WHITE: Rgb<u8> = Rgb([255; 3]);
const INK: Rgb<u8> = Rgb([13; 3]);
const MONTHS: [&str; 12] = [
    "JANUARY",
    "FEBRUARY",
    "MARCH",
    "APRIL",
    "MAY",
    "JUNE",
    "JULY",
    "AUGUST",
    "SEPTEMBER",
    "OCTOBER",
    "NOVEMBER",
    "DECEMBER",
];

pub(super) fn render(
    album: &Album,
    artwork: &Artwork,
    fonts: &Fonts,
    width: u32,
    height: u32,
) -> Result<RgbImage> {
    let unit = width as f32 / 1000.0;
    let margin = (50.0 * unit).round();
    let right = width as f32 - margin;
    let content = right - margin;
    let bottom = height as f32 - margin;
    let left_width = content * 0.46;
    let right_width = content * 0.51;

    let title = heading(
        Text::new(&fonts.arimo_bold, 72.0 * unit),
        &album.title.to_uppercase(),
        right_width,
    )?;
    let credit = block(
        Text::new(&fonts.arimo, 44.0 * unit),
        &album.artist.to_uppercase(),
        right_width,
    );
    ensure!(
        credit.lines.len() <= 3,
        "The artist name is too long to fit"
    );

    let footer_text = Text::new(&fonts.arimo_bold, 24.0 * unit);
    let label = album.label.as_ref().map_or_else(
        || album.genre.to_uppercase(),
        |label| format!("LABEL: {}", label.to_uppercase()),
    );
    let label = block(footer_text, &label, left_width);
    ensure!(
        label.lines.len() <= 3,
        "The label or genre is too long to fit"
    );
    let length = album
        .display_length()
        .map(|length| block(footer_text, &format!("ALBUM LENGTH: {length}"), left_width));
    let date = album.release_date.and_then(|value| value.date);
    let release = date.map_or_else(
        || album.year.to_string(),
        |date| {
            format!(
                "{} {}, {}",
                MONTHS[usize::from(date.month - 1)],
                date.day,
                date.year
            )
        },
    );
    let release_label = block(
        footer_text,
        if date.is_some() {
            "RELEASED ON"
        } else {
            "RELEASED"
        },
        right_width,
    );
    let release = block(footer_text, &release, right_width);
    let length_height = length.as_ref().map_or(0.0, |text| text.height());
    let footer_height =
        (label.height() + length_height).max(release_label.height() + release.height());
    let footer_y = bottom - footer_height;

    let palette_size = 52.0 * unit;
    let credit_offset = palette_size + 24.0 * unit;
    let title_offset = credit_offset + credit.height() + 5.0 * unit;
    let right_height = title_offset + title.height();

    let ratio = artwork.cover.width() as f32 / artwork.cover.height() as f32;
    let max_cover = (content / ratio).min(height as f32 * 0.62);
    let gap = 19.0 * unit;
    let panel_end = footer_y - 17.0 * unit;
    let (cover_height, tracks) = [1, 2]
        .into_iter()
        .find_map(|columns| {
            [1.0, 0.97, 0.94, 0.91, 0.88, 0.85, 0.82, 0.76, 0.70]
                .into_iter()
                .find_map(|fraction| {
                    let cover_height = (max_cover * fraction).round().max(1.0);
                    let available = panel_end - (margin + cover_height + gap);
                    (available >= right_height).then_some(())?;
                    Tracks::fit(album, fonts, columns, unit, left_width, available)
                        .map(|tracks| (cover_height, tracks))
                })
        })
        .context("The album information is too long to fit the paper layout at a readable size")?;

    let cover_width = (cover_height * ratio).round().clamp(1.0, content) as u32;
    let mut poster = RgbImage::from_pixel(width, height, WHITE);
    place_cover(
        &mut poster,
        artwork,
        ((width - cover_width) / 2, margin as u32),
        (cover_width, cover_height as u32),
        None,
    );
    let panel_y = margin + cover_height + gap;
    tracks.draw(&mut poster, margin, panel_y);
    draw_palette(&mut poster, artwork, right, panel_y, palette_size);
    draw_right(&credit, &mut poster, right, panel_y + credit_offset, INK);
    draw_right(&title, &mut poster, right, panel_y + title_offset, INK);

    label.draw(
        &mut poster,
        margin,
        bottom - label.height() - length_height,
        INK,
    );
    if let Some(length) = length {
        length.draw(&mut poster, margin, bottom - length_height, INK);
    }
    draw_right(
        &release_label,
        &mut poster,
        right,
        bottom - release.height() - release_label.height(),
        INK,
    );
    draw_right(&release, &mut poster, right, bottom - release.height(), INK);
    Ok(poster)
}

fn draw_palette(poster: &mut RgbImage, artwork: &Artwork, right: f32, y: f32, size: f32) {
    let colors = &artwork.paper_palette;
    // Keep the light, accent and darkest swatches when reducing a five-color palette to four.
    let colors = colors
        .iter()
        .enumerate()
        .filter(|&(index, _)| colors.len() != 5 || index != 3);
    for (index, (_, &color)) in colors.rev().enumerate() {
        let x = right - size - index as f32 * size * 1.45;
        rectangle(poster, x, y, size, size, color);
    }
}

struct Tracks<'a> {
    text: Text<'a>,
    row_height: f32,
    number_space: f32,
    column_stride: f32,
    per_column: usize,
    rows: Vec<(String, Vec<String>)>,
}

impl<'a> Tracks<'a> {
    fn fit(
        album: &Album,
        fonts: &'a Fonts,
        columns: usize,
        unit: f32,
        width: f32,
        height: f32,
    ) -> Option<Self> {
        let gap = 16.0 * unit;
        let column_width = (width - gap * (columns - 1) as f32) / columns as f32;
        let per_column = album.tracks.len().div_ceil(columns);
        let digits = album.tracks.len().to_string().len().max(2);
        for size in (17..=23).rev() {
            let text = Text::new(&fonts.arimo, size as f32 * unit);
            let number_space = text.width(&"0".repeat(digits)) + 9.0 * unit;
            let row_height = text.size * 1.34;
            let rows: Vec<_> = album
                .tracks
                .iter()
                .enumerate()
                .map(|(index, track)| {
                    (
                        format!("{:0digits$}", index + 1),
                        text.wrap(track, column_width - number_space),
                    )
                })
                .collect();
            let fits = rows.chunks(per_column).all(|column| {
                row_height * column.iter().map(|(_, lines)| lines.len()).sum::<usize>() as f32
                    <= height
            });
            if fits {
                return Some(Self {
                    text,
                    row_height,
                    number_space,
                    column_stride: column_width + gap,
                    per_column,
                    rows,
                });
            }
        }
        None
    }

    fn draw(&self, poster: &mut RgbImage, left: f32, top: f32) {
        for (index, column) in self.rows.chunks(self.per_column).enumerate() {
            let x = left + index as f32 * self.column_stride;
            let mut y = top;
            for (number, lines) in column {
                self.text.draw(poster, x, y, INK, number);
                for line in lines {
                    self.text.draw(poster, x + self.number_space, y, INK, line);
                    y += self.row_height;
                }
            }
        }
    }
}
