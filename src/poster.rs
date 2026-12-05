mod cinema;
mod paper;

use ab_glyph::{FontRef, VariableFont};
use anyhow::{Context, Result, ensure};
use image::{DynamicImage, Rgb, RgbImage, imageops};

use crate::{Album, Style, typography::Text};

const OSWALD: &[u8] = include_bytes!("../assets/fonts/Oswald.ttf");
const RUSSO: &[u8] = include_bytes!("../assets/fonts/RussoOne-Regular.ttf");
const YANONE: &[u8] = include_bytes!("../assets/fonts/YanoneKaffeesatz.ttf");
const PLEX: &[u8] = include_bytes!("../assets/fonts/IBMPlexMono-Regular.ttf");
const ARIMO: &[u8] = include_bytes!("../assets/fonts/Arimo.ttf");

pub struct Fonts {
    title: FontRef<'static>,
    text: FontRef<'static>,
    cinema: FontRef<'static>,
    condensed: FontRef<'static>,
    condensed_bold: FontRef<'static>,
    arimo: FontRef<'static>,
    arimo_bold: FontRef<'static>,
}

impl Fonts {
    pub fn load() -> Result<Self> {
        let mut title = FontRef::try_from_slice(OSWALD).context("Cannot load Oswald")?;
        title.set_variation(b"wght", 650.0);
        let text = FontRef::try_from_slice(PLEX).context("Cannot load IBM Plex Mono")?;
        let cinema = FontRef::try_from_slice(RUSSO).context("Cannot load Russo One")?;
        let mut condensed =
            FontRef::try_from_slice(YANONE).context("Cannot load Yanone Kaffeesatz")?;
        let mut condensed_bold = condensed.clone();
        condensed.set_variation(b"wght", 450.0);
        condensed_bold.set_variation(b"wght", 700.0);
        let arimo = FontRef::try_from_slice(ARIMO).context("Cannot load Arimo")?;
        let mut arimo_bold = arimo.clone();
        arimo_bold.set_variation(b"wght", 700.0);
        Ok(Self {
            title,
            text,
            cinema,
            condensed,
            condensed_bold,
            arimo,
            arimo_bold,
        })
    }
}

pub struct Artwork {
    cover: RgbImage,
    palette: Vec<Rgb<u8>>,
    paper_palette: Vec<Rgb<u8>>,
}

impl Artwork {
    pub fn new(cover: DynamicImage) -> Self {
        let cover = if cover.color().has_alpha() {
            let rgba = cover.into_rgba8();
            let mut flattened = RgbImage::from_pixel(rgba.width(), rgba.height(), Rgb([15; 3]));
            for (output, input) in flattened.pixels_mut().zip(rgba.pixels()) {
                let alpha = f32::from(input.0[3]) / 255.0;
                *output = mix(*output, Rgb([input.0[0], input.0[1], input.0[2]]), alpha);
            }
            flattened
        } else {
            cover.into_rgb8()
        };
        let samples = color_samples(&cover);
        let palette = distinct_palette(samples.iter().map(|&(color, _)| color));
        let substantial = samples
            .iter()
            .filter(|&&(_, count)| count >= 20)
            .map(|&(color, _)| color);
        let light = substantial
            .clone()
            .filter(|&color| saturation(color) >= 30)
            .max_by_key(|&color| luma(color));
        let accent = substantial.clone().max_by_key(|&color| saturation(color));
        let dark = substantial.min_by_key(|&color| luma(color));
        let paper_palette = distinct_palette(
            [light, accent, dark]
                .into_iter()
                .flatten()
                .chain(samples.iter().map(|&(color, _)| color)),
        );
        Self {
            cover,
            palette,
            paper_palette,
        }
    }
}

struct Layout {
    background: Rgb<u8>,
    ink: Rgb<u8>,
    secondary: Rgb<u8>,
    border: Rgb<u8>,
    margin: f32,
    cover_height: f32,
    title_size: f32,
    track_size: f32,
}

impl Layout {
    fn new(style: Style) -> Self {
        let (background, ink, margin, cover_height, title_size, track_size) = match style {
            Style::Cream => (
                Rgb([224, 219, 209]),
                Rgb([25, 22, 20]),
                79.0,
                0.59,
                122.0,
                30.0,
            ),
            Style::Black => (
                Rgb([16, 16, 16]),
                Rgb([247, 244, 240]),
                108.0,
                0.56,
                76.0,
                24.0,
            ),
            _ => unreachable!("a cream or black layout is required"),
        };
        Self {
            background,
            ink,
            secondary: mix(background, ink, 0.79),
            border: mix(background, ink, 0.26),
            margin,
            cover_height,
            title_size,
            track_size,
        }
    }
}

struct Block<'a> {
    text: Text<'a>,
    lines: Vec<String>,
    leading: f32,
}

impl Block<'_> {
    fn height(&self) -> f32 {
        self.leading * self.lines.len().saturating_sub(1) as f32 + self.text.leading()
    }

    fn draw(&self, image: &mut RgbImage, x: f32, mut y: f32, color: Rgb<u8>) {
        for line in &self.lines {
            self.text.draw(image, x, y, color, line);
            y += self.leading;
        }
    }
}

fn block<'a>(text: Text<'a>, value: &str, width: f32) -> Block<'a> {
    Block {
        text,
        lines: text.wrap(value, width),
        leading: text.leading(),
    }
}

fn draw_right(block: &Block<'_>, image: &mut RgbImage, right: f32, mut y: f32, ink: Rgb<u8>) {
    for line in &block.lines {
        block
            .text
            .draw(image, right - block.text.width(line), y, ink, line);
        y += block.leading;
    }
}

fn heading<'a>(mut text: Text<'a>, title: &str, width: f32) -> Result<Block<'a>> {
    let minimum = text.size * 0.42;
    while text.size >= minimum {
        let lines = text.wrap_heading(title, width);
        if lines.len() <= 2 {
            return Ok(Block {
                text,
                lines,
                leading: text.size * 0.83,
            });
        }
        text.size *= 0.94;
    }
    anyhow::bail!("The album title is too long to fit")
}

struct TrackList<'a> {
    text: Text<'a>,
    columns: Vec<Vec<String>>,
    column_stride: f32,
}

impl TrackList<'_> {
    fn fit<'a>(
        album: &Album,
        font: &'a FontRef<'static>,
        inline: bool,
        (size, minimum): (f32, f32),
        width: f32,
        height: f32,
    ) -> Option<TrackList<'a>> {
        let numbered: Vec<_> = album
            .tracks
            .iter()
            .enumerate()
            .map(|(i, track)| format!("{:02}  {track}", i + 1))
            .collect();
        let running = inline.then(|| album.tracks.join("  •  ").to_uppercase());
        let mut text = Text::new(font, size);
        while text.size >= minimum {
            if let Some(running) = &running {
                let lines = text.wrap(running, width);
                if text.leading() * lines.len() as f32 <= height {
                    return Some(TrackList {
                        text,
                        columns: vec![lines],
                        column_stride: width,
                    });
                }
            } else {
                let gap = width * 0.055;
                let columns = if numbered.len() <= 5 { 1 } else { 2 };
                let column_width = (width - gap * (columns - 1) as f32) / columns as f32;
                let lines: Vec<Vec<String>> = numbered
                    .chunks(numbered.len().div_ceil(columns))
                    .map(|tracks| {
                        tracks
                            .iter()
                            .flat_map(|track| text.wrap(track, column_width))
                            .collect()
                    })
                    .collect();
                let max_lines = lines.iter().map(Vec::len).max().unwrap_or_default();
                if text.leading() * max_lines as f32 <= height {
                    return Some(TrackList {
                        text,
                        columns: lines,
                        column_stride: column_width + gap,
                    });
                }
            }
            text.size *= 0.94;
        }
        None
    }

    fn draw(&self, image: &mut RgbImage, x: f32, y: f32, color: Rgb<u8>) {
        for (column, lines) in self.columns.iter().enumerate() {
            let x = x + self.column_stride * column as f32;
            for (row, line) in lines.iter().enumerate() {
                self.text
                    .draw(image, x, y + row as f32 * self.text.leading(), color, line);
            }
        }
    }
}

pub fn render(
    album: &Album,
    artwork: &Artwork,
    fonts: &Fonts,
    style: Style,
    width: u32,
    height: u32,
) -> Result<RgbImage> {
    match style {
        Style::Cinema => return cinema::render(album, artwork, fonts, width, height),
        Style::Paper => return paper::render(album, artwork, fonts, width, height),
        _ => {}
    }
    let layout = Layout::new(style);
    let scale = width as f32 / 1000.0;
    let h = height as f32 / scale;
    let margin = layout.margin * scale;
    let content_width = width as f32 - 2.0 * margin;
    let cream = matches!(style, Style::Cream);

    let heading = heading(
        Text::new(&fonts.title, layout.title_size * scale),
        &album.title.to_uppercase(),
        content_width,
    )?;
    let credit = Text::new(&fonts.title, 35.0 * scale);
    let credit = Block {
        text: credit,
        lines: credit.wrap(&album.artist.to_uppercase(), content_width),
        leading: credit.leading(),
    };
    ensure!(
        credit.lines.len() <= 3,
        "The artist name is too long to fit"
    );

    let footer = Text::new(&fonts.text, 25.0 * scale);
    let swatches = matches!(style, Style::Black) && !artwork.palette.is_empty();
    let swatch_stride = 30.0 * scale;
    let swatch_space = if swatches {
        swatch_stride * artwork.palette.len() as f32 + 16.0 * scale
    } else {
        0.0
    };
    let release = footer.wrap(
        &format!("{}  /  {}", album.genre.to_uppercase(), album.year),
        content_width - swatch_space,
    );
    ensure!(release.len() <= 3, "The genre is too long to fit");
    let footer = Block {
        text: footer,
        lines: release,
        leading: footer.leading(),
    };
    let footer_y = height as f32 - margin - footer.height();

    let ratio = artwork.cover.width() as f32 / artwork.cover.height() as f32;
    let max_h = (h * layout.cover_height).min(content_width / scale);
    let cover_w = (max_h * ratio).min(content_width / scale);
    let cover_h = cover_w / ratio;
    let cover_x = ((1000.0 - cover_w) * 0.5 * scale).round() as u32;
    let cover_y = margin.round() as u32;
    let mut cover_w = (cover_w * scale).round().max(1.0) as u32;
    cover_w = cover_w.min(width - cover_x);
    let initial_cover_h = (cover_h * scale).round().max(1.0) as u32;

    let cover_gap = if cream { 13.0 } else { 17.0 } * scale;
    let heading_gap = if cream { 0.0 } else { 4.0 } * scale;
    let track_gap = if cream { 14.0 } else { 29.0 } * scale;
    let title_and_credit = heading.height() + heading_gap + credit.height();
    let track_start = cover_y as f32 + cover_gap + title_and_credit + track_gap;
    let track_end = footer_y - 27.0 * scale;
    let min_track_size = if cream { 21.0 } else { 18.0 };
    let (cover_h, track_y, tracks) = [1.0, 0.96, 0.92, 0.88, 0.84, 0.80, 0.76]
        .into_iter()
        .find_map(|fraction| {
            let cover_h = (initial_cover_h as f32 * fraction).round().max(1.0) as u32;
            let track_y = track_start + cover_h as f32;
            TrackList::fit(
                album,
                &fonts.text,
                cream,
                (layout.track_size * scale, min_track_size * scale),
                content_width,
                track_end - track_y,
            )
            .map(|tracks| (cover_h, track_y, tracks))
        })
        .context("The track list is too long to fit at a readable size")?;
    cover_w = (cover_w as f32 * cover_h as f32 / initial_cover_h as f32)
        .round()
        .max(1.0) as u32;
    let cover_x = (width - cover_w) / 2;

    let mut image = RgbImage::from_pixel(width, height, layout.background);
    place_cover(
        &mut image,
        artwork,
        (cover_x, cover_y),
        (cover_w, cover_h),
        None,
    );

    let title_y = cover_y as f32 + cover_h as f32 + cover_gap;
    heading.draw(&mut image, margin, title_y, layout.ink);
    credit.draw(
        &mut image,
        margin,
        title_y + heading.height() + heading_gap,
        layout.secondary,
    );
    if !cream {
        rectangle(
            &mut image,
            margin,
            track_y - 12.0 * scale,
            content_width,
            scale.max(1.0),
            layout.border,
        );
    }
    tracks.draw(&mut image, margin, track_y, layout.ink);
    footer.draw(&mut image, margin, footer_y, layout.secondary);

    if swatches {
        let start = width as f32 - margin - swatch_space + 16.0 * scale;
        for (index, &color) in artwork.palette.iter().enumerate() {
            rectangle(
                &mut image,
                start + index as f32 * swatch_stride,
                footer_y + 2.0 * scale,
                23.0 * scale,
                23.0 * scale,
                layout.border,
            );
            rectangle(
                &mut image,
                start + (index as f32 * 30.0 + 1.0) * scale,
                footer_y + 3.0 * scale,
                21.0 * scale,
                21.0 * scale,
                color,
            );
        }
    }
    Ok(image)
}

fn place_cover(
    image: &mut RgbImage,
    artwork: &Artwork,
    (x, y): (u32, u32),
    (width, height): (u32, u32),
    bleed: Option<Rgb<u8>>,
) {
    let cover = &artwork.cover;
    let filter = imageops::FilterType::Lanczos3;
    let scaled = if bleed.is_some() {
        let ratio = width as f32 / height as f32;
        let w = ((cover.height() as f32 * ratio).round() as u32).clamp(1, cover.width());
        let h = ((cover.width() as f32 / ratio).round() as u32).clamp(1, cover.height());
        let crop = imageops::crop_imm(cover, (cover.width() - w) / 2, 0, w, h);
        imageops::resize(&*crop, width, height, filter)
    } else {
        imageops::resize(cover, width, height, filter)
    };
    imageops::replace(image, &scaled, x.into(), y.into());
    if let Some(background) = bleed {
        let fade = (height / 9).max(1);
        for row in y + height - fade..y + height {
            let t = (row - (y + height - fade) + 1) as f32 / fade as f32;
            let smooth = t * t * (3.0 - 2.0 * t);
            for col in x..x + width {
                let pixel = image.get_pixel_mut(col, row);
                *pixel = mix(*pixel, background, smooth);
            }
        }
    }
}

fn rectangle(image: &mut RgbImage, x: f32, y: f32, w: f32, h: f32, color: Rgb<u8>) {
    for row in y.round() as u32..((y + h).round() as u32).min(image.height()) {
        for col in x.round() as u32..((x + w).round() as u32).min(image.width()) {
            image.put_pixel(col, row, color);
        }
    }
}

fn color_samples(cover: &RgbImage) -> Vec<(Rgb<u8>, u32)> {
    const CHANNEL_BINS: usize = 8;
    let mut bins = [[0_u32; 4]; CHANNEL_BINS.pow(3)];
    for color in imageops::thumbnail(cover, 96, 96).pixels() {
        let [r, g, b] = color.0.map(|channel| usize::from(channel) / 32);
        let entry = &mut bins[(r * CHANNEL_BINS + g) * CHANNEL_BINS + b];
        entry[0] += 1;
        for (sum, channel) in entry[1..].iter_mut().zip(color.0) {
            *sum += u32::from(channel);
        }
    }
    bins.sort_by_key(|bin| std::cmp::Reverse(bin[0]));
    bins.into_iter()
        .take_while(|bin| bin[0] > 0)
        .map(|[count, red, green, blue]| {
            (
                Rgb([red, green, blue].map(|sum| (sum / count) as u8)),
                count,
            )
        })
        .collect()
}

fn distinct_palette(samples: impl Iterator<Item = Rgb<u8>>) -> Vec<Rgb<u8>> {
    let mut colors = Vec::new();
    for color in samples {
        if colors.len() == 5 {
            break;
        }
        if colors
            .iter()
            .all(|other| color_distance(color, *other) >= 45 * 45)
        {
            colors.push(color);
        }
    }
    colors.sort_by_key(|color| std::cmp::Reverse(luma(*color)));
    colors
}

fn color_distance(a: Rgb<u8>, b: Rgb<u8>) -> u32 {
    a.0.into_iter()
        .zip(b.0)
        .map(|(a, b)| u32::from(a.abs_diff(b)).pow(2))
        .sum()
}

fn luma(color: Rgb<u8>) -> u32 {
    let [r, g, b] = color.0.map(u32::from);
    2126 * r + 7152 * g + 722 * b
}

fn saturation(color: Rgb<u8>) -> u8 {
    color.0.into_iter().max().unwrap() - color.0.into_iter().min().unwrap()
}

fn mix(a: Rgb<u8>, b: Rgb<u8>, amount: f32) -> Rgb<u8> {
    Rgb(std::array::from_fn(|i| {
        (f32::from(a.0[i]) * (1.0 - amount) + f32::from(b.0[i]) * amount).round() as u8
    }))
}
