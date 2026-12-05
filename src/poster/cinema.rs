use image::{Rgb, RgbImage, imageops};

use super::{
    Album, Artwork, Fonts, Text, block, draw_right, heading, luma, mix, place_cover, saturation,
};
use anyhow::{Context, Result, ensure};

pub(super) fn render(
    album: &Album,
    artwork: &Artwork,
    fonts: &Fonts,
    width: u32,
    height: u32,
) -> Result<RgbImage> {
    let unit = width as f32 / 1000.0;
    let margin = 46.0 * unit;
    let right = width as f32 - margin;
    let content = right - margin;
    let bottom = height as f32 - margin;
    let ink = Rgb([255, 248, 238]);
    let accent = artwork
        .palette
        .iter()
        .copied()
        .max_by_key(|color| saturation(*color))
        .unwrap_or(Rgb([50; 3]));
    let strength = (1_000_000.0 / luma(accent).max(1) as f32).min(0.80);
    let background = mix(Rgb([17, 14, 14]), accent, strength);

    let title_text = Text::new(&fonts.cinema, 86.0 * unit).condensed(0.75);
    let title = heading(title_text, &album.title.to_uppercase(), content)?;
    let credit = block(
        Text::new(&fonts.condensed, 34.0 * unit),
        &album.artist,
        content,
    );
    ensure!(
        credit.lines.len() <= 3,
        "The artist name is too long to fit"
    );

    let release_label = format!("{} • {}", album.genre.to_uppercase(), album.year);
    let release = block(
        Text::new(&fonts.cinema, 31.0 * unit).condensed(0.75),
        &release_label,
        content,
    );
    ensure!(release.lines.len() <= 2, "The genre is too long to fit");
    let length = album.display_length().map(|value| {
        block(
            Text::new(&fonts.cinema, 31.0 * unit).condensed(0.75),
            &format!("ALBUM LENGTH {value}"),
            content,
        )
    });
    let footer_height = length
        .as_ref()
        .map_or(0.0_f32, |block| block.height())
        .max(release.height());
    let footer_y = bottom - footer_height;
    let track_end = footer_y - 12.0 * unit;
    let cover_ratio = artwork.cover.height() as f32 / artwork.cover.width() as f32;
    let max_h = (width as f32 * cover_ratio).min(height as f32);
    let art_gap = 26.0 * unit;
    let caption_height = title.height() + credit.height();
    let track_gap = 2.0 * unit;

    let (cover_height, tracks) = [1.0, 0.97, 0.94, 0.91, 0.88, 0.85, 0.82, 0.76, 0.70]
        .into_iter()
        .find_map(|fraction| {
            let cover_height = (max_h * fraction).round().max(1.0);
            let tracks_top = cover_height + art_gap + caption_height + track_gap;
            Tracks::fit(album, fonts, unit, content, track_end - tracks_top)
                .map(|tracks| (cover_height, tracks))
        })
        .context("The track list is too long to fit at a readable size")?;
    let mut image = RgbImage::from_pixel(width, height, background);
    let full_cover_height = max_h.round().max(1.0) as u32;
    place_cover(
        &mut image,
        artwork,
        (0, 0),
        (width, full_cover_height),
        None,
    );
    let caption_y = cover_height + art_gap;
    soften_cover(&mut image, full_cover_height, caption_y, unit, background);
    draw_right(&credit, &mut image, right, caption_y, ink);
    draw_right(&title, &mut image, right, caption_y + credit.height(), ink);
    tracks.draw(
        &mut image,
        margin,
        caption_y + caption_height + track_gap,
        ink,
    );
    draw_right(&release, &mut image, right, footer_y, ink);
    if let Some(length) = &length {
        length.draw(&mut image, margin, footer_y, ink);
    }

    Ok(image)
}

fn soften_cover(
    image: &mut RgbImage,
    cover_bottom: u32,
    caption_top: f32,
    unit: f32,
    background: Rgb<u8>,
) {
    let start = (caption_top - 110.0 * unit).clamp(0.0, cover_bottom as f32 - 1.0) as u32;
    let width = image.width();
    let band_height = cover_bottom - start;
    let band = imageops::crop_imm(image, 0, start, width, band_height);
    // Blur at a fixed scale so the effect is consistent at preview and print sizes.
    let small = imageops::resize(
        &*band,
        width.min(256),
        ((band_height as f32 / width as f32) * width.min(256) as f32)
            .round()
            .max(1.0) as u32,
        imageops::FilterType::Triangle,
    );
    let blur = imageops::resize(
        &imageops::blur(&small, 2.3),
        width,
        band_height,
        imageops::FilterType::Triangle,
    );
    let blend_edge = cover_bottom < image.height();
    for y in start..cover_bottom {
        let glass = smoothstep((y - start) as f32 / (caption_top - start as f32).max(1.0));
        let edge = if blend_edge {
            smoothstep(1.0 - (cover_bottom - 1 - y) as f32 / (68.0 * unit).max(1.0))
        } else {
            0.0
        };
        let opacity = 1.0 - (1.0 - 0.72 * glass) * (1.0 - edge);
        let blur_amount = 1.0 - (1.0 - 0.68 * glass) * (1.0 - edge);
        for x in 0..width {
            let pixel = image.get_pixel_mut(x, y);
            let softened = mix(*pixel, *blur.get_pixel(x, y - start), blur_amount);
            *pixel = mix(softened, background, opacity);
        }
    }
}

fn smoothstep(value: f32) -> f32 {
    let value = value.clamp(0.0, 1.0);
    value * value * (3.0 - 2.0 * value)
}

struct Track<'a> {
    number: String,
    lines: Vec<String>,
    duration: Option<&'a str>,
}

struct Tracks<'a> {
    columns: Vec<Vec<Track<'a>>>,
    number: Text<'a>,
    body: Text<'a>,
    number_space: f32,
    column_width: f32,
    stride: f32,
    row_height: f32,
}

impl<'a> Tracks<'a> {
    fn fit(album: &'a Album, fonts: &'a Fonts, unit: f32, width: f32, height: f32) -> Option<Self> {
        let durations = album.durations.as_deref();
        let gap = 34.0 * unit;
        let columns = album.tracks.len().min(2);
        let column_width = (width - gap * (columns - 1) as f32) / columns as f32;
        let per_column = album.tracks.len().div_ceil(columns);
        let mut size = 26.0;
        while size >= 20.0 {
            let body = Text::new(&fonts.open_sans, (size + 1.0) * unit);
            let number = Text::new(&fonts.cinema, size * 1.6 * unit).condensed(0.67);
            let row_height = number.size * 0.93;
            let number_space = number.width(&format!("{}.", album.tracks.len())) + 5.0 * unit;
            let time_space = durations.map_or(0.0, |times| {
                times
                    .iter()
                    .map(|time| body.width(time))
                    .fold(0.0, f32::max)
                    + 12.0 * unit
            });
            let title_width = column_width - number_space - time_space;
            if title_width > body.size {
                let rows: Vec<_> = album
                    .tracks
                    .iter()
                    .enumerate()
                    .map(|(index, track)| Track {
                        number: format!("{}.", index + 1),
                        lines: body.wrap(track, title_width),
                        duration: durations.map(|times| times[index].as_str()),
                    })
                    .collect();
                let tallest = rows
                    .chunks(per_column)
                    .map(|column| column.iter().map(|track| track.lines.len()).sum::<usize>())
                    .max()
                    .unwrap_or_default() as f32;
                if row_height * tallest + body.size * 0.25 <= height {
                    let mut rows = rows.into_iter();
                    let columns = (0..columns)
                        .map(|_| rows.by_ref().take(per_column).collect())
                        .collect();
                    return Some(Self {
                        columns,
                        number,
                        body,
                        number_space,
                        column_width,
                        stride: column_width + gap,
                        row_height,
                    });
                }
            }
            size -= 1.0;
        }
        None
    }

    fn draw(&self, image: &mut RgbImage, left: f32, top: f32, ink: Rgb<u8>) {
        for (column, tracks) in self.columns.iter().enumerate() {
            let x = left + column as f32 * self.stride;
            let mut baseline = top + self.number.ascent();
            for track in tracks {
                self.number
                    .draw_on_baseline(image, x, baseline, ink, &track.number);
                if let Some(duration) = track.duration {
                    let time_x = x + self.column_width - self.body.width(duration);
                    self.body
                        .draw_on_baseline(image, time_x, baseline, ink, duration);
                }
                for line in &track.lines {
                    self.body
                        .draw_on_baseline(image, x + self.number_space, baseline, ink, line);
                    baseline += self.row_height;
                }
            }
        }
    }
}
