mod poster;
mod typography;

use std::{
    fs,
    io::BufWriter,
    path::{Path, PathBuf},
    sync::Mutex,
    thread,
};

use anyhow::{Context, Result, ensure};
use clap::{Parser, Subcommand, ValueEnum};
use image::{ImageReader, RgbImage};
use serde::Deserialize;
use unicode_segmentation::UnicodeSegmentation;

use poster::{Artwork, Fonts, render};

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Render posters for one album or a directory of albums.
    Render {
        /// Album TOML or directory containing data.toml files (searched recursively).
        album: PathBuf,
        /// Frame dimensions in centimeters.
        #[arg(long, value_enum, default_value = "30x40")]
        size: FrameSize,
        /// Poster layout. Use "all" to render the four layouts.
        #[arg(long, value_enum, default_value = "all")]
        style: Style,
        /// Print resolution in dots per inch.
        #[arg(long, default_value_t = 300, value_parser = clap::value_parser!(u32).range(30..=600))]
        dpi: u32,
        /// Directory for the rendered PNG files.
        #[arg(short, long, default_value = "posters")]
        out: PathBuf,
    },
    /// List supported frame dimensions in centimeters.
    Sizes,
}

#[derive(Clone, Copy, ValueEnum)]
enum FrameSize {
    #[value(name = "21x30")]
    Cm21x30,
    #[value(name = "24x30")]
    Cm24x30,
    #[value(name = "25x35")]
    Cm25x35,
    #[value(name = "25x38")]
    Cm25x38,
    #[value(name = "30x40")]
    Cm30x40,
    #[value(name = "30x45")]
    Cm30x45,
    #[value(name = "35x50")]
    Cm35x50,
    #[value(name = "40x50")]
    Cm40x50,
    #[value(name = "40x60")]
    Cm40x60,
    #[value(name = "50x70")]
    Cm50x70,
    #[value(name = "60x80")]
    Cm60x80,
    #[value(name = "80x120")]
    Cm80x120,
}

impl FrameSize {
    fn cm(self) -> (u32, u32) {
        match self {
            Self::Cm21x30 => (21, 30),
            Self::Cm24x30 => (24, 30),
            Self::Cm25x35 => (25, 35),
            Self::Cm25x38 => (25, 38),
            Self::Cm30x40 => (30, 40),
            Self::Cm30x45 => (30, 45),
            Self::Cm35x50 => (35, 50),
            Self::Cm40x50 => (40, 50),
            Self::Cm40x60 => (40, 60),
            Self::Cm50x70 => (50, 70),
            Self::Cm60x80 => (60, 80),
            Self::Cm80x120 => (80, 120),
        }
    }

    fn pixels(self, dpi: u32) -> (u32, u32) {
        let (w, h) = self.cm();
        let to_px = |cm| (f64::from(cm * dpi) / 2.54).round() as u32;
        (to_px(w), to_px(h))
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum Style {
    Cream,
    Cinema,
    Black,
    Paper,
    All,
}

impl Style {
    const LAYOUTS: [Self; 4] = [Self::Cream, Self::Cinema, Self::Black, Self::Paper];

    fn name(self) -> &'static str {
        match self {
            Self::Cream => "cream",
            Self::Cinema => "cinema",
            Self::Black => "black",
            Self::Paper => "paper",
            Self::All => "all",
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Album {
    cover: PathBuf,
    title: String,
    artist: String,
    year: u16,
    genre: String,
    tracks: Vec<String>,
    durations: Option<Vec<String>>,
    label: Option<String>,
    release_date: Option<toml::value::Datetime>,
    album_length: Option<String>,
}

impl Album {
    fn load(path: &Path) -> Result<Self> {
        let input = fs::read_to_string(path)
            .with_context(|| format!("Cannot read album file {}", path.display()))?;
        let mut album: Self = toml::from_str(&input)
            .with_context(|| format!("Invalid album TOML in {}", path.display()))?;

        for (name, value) in [
            ("title", &mut album.title),
            ("artist", &mut album.artist),
            ("genre", &mut album.genre),
        ] {
            normalize(name, value)?;
        }
        if let Some(label) = &mut album.label {
            normalize("label", label)?;
        }
        if let Some(date) = album.release_date {
            ensure!(
                date.date.is_some() && date.time.is_none(),
                "release_date must be a TOML date, for example 2022-02-25"
            );
        }
        if let Some(length) = &album.album_length {
            ensure!(
                duration_seconds(length).is_some(),
                "album_length must use minutes:seconds (for example 53:08)"
            );
        }
        ensure!((1..=9999).contains(&album.year), "year must be in 1..9999");
        ensure!(!album.tracks.is_empty(), "At least one track is required");
        for (index, track) in album.tracks.iter_mut().enumerate() {
            normalize(&format!("tracks[{}]", index + 1), track)?;
        }
        if let Some(durations) = &album.durations {
            ensure!(
                durations.len() == album.tracks.len(),
                "durations must contain one entry per track"
            );
            for (index, duration) in durations.iter().enumerate() {
                ensure!(
                    duration_seconds(duration).is_some(),
                    "durations[{}] must use minutes:seconds (for example 03:40)",
                    index + 1
                );
            }
        }
        ensure!(
            !album.cover.as_os_str().is_empty(),
            "cover must be a file path"
        );
        let parent = path.parent().unwrap_or_else(|| Path::new(""));
        album.cover = parent.join(&album.cover);
        Ok(album)
    }

    fn display_length(&self) -> Option<String> {
        if let Some(length) = &self.album_length {
            return Some(length.clone());
        }
        let seconds: u64 = self
            .durations
            .as_ref()?
            .iter()
            .filter_map(|duration| duration_seconds(duration).map(u64::from))
            .sum();
        Some(format!("{}:{:02}", seconds / 60, seconds % 60))
    }
}

fn duration_seconds(value: &str) -> Option<u32> {
    let (minutes, seconds) = value.split_once(':')?;
    if minutes.is_empty()
        || minutes.len() > 3
        || !minutes.bytes().all(|digit| digit.is_ascii_digit())
        || seconds.len() != 2
        || !seconds.bytes().all(|digit| digit.is_ascii_digit())
    {
        return None;
    }
    let seconds: u32 = seconds.parse().ok()?;
    (seconds < 60).then_some(minutes.parse::<u32>().ok()? * 60 + seconds)
}

fn normalize(name: &str, value: &mut String) -> Result<()> {
    *value = value.split_whitespace().collect::<Vec<_>>().join(" ");
    ensure!(!value.is_empty(), "{name} must not be empty");
    ensure!(
        !value.chars().any(char::is_control),
        "{name} contains a control character"
    );
    Ok(())
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Command::Sizes => {
            for size in FrameSize::value_variants() {
                println!("{} cm", size.to_possible_value().unwrap().get_name());
            }
            Ok(())
        }
        Command::Render {
            album,
            size,
            style,
            dpi,
            out,
        } => render_input(&album, size, style, dpi, &out),
    }
}

fn render_input(input: &Path, size: FrameSize, style: Style, dpi: u32, out: &Path) -> Result<()> {
    let publish_lock = &Mutex::new(());
    if !input.is_dir() {
        return render_album(input, size, style, dpi, out, publish_lock);
    }
    let mut albums = Vec::new();
    collect_albums(input, &mut albums)?;
    ensure!(
        !albums.is_empty(),
        "No data.toml files found in {}",
        input.display()
    );
    albums.sort();
    let workers = thread::available_parallelism()
        .map_or(1, |cores| cores.get())
        .min(albums.len());
    let mut failures = 0;
    for batch in albums.chunks(workers) {
        let completed = thread::scope(|scope| {
            batch
                .iter()
                .map(|path| {
                    scope.spawn(move || {
                        let result = render_album(path, size, style, dpi, out, publish_lock);
                        (path, result)
                    })
                })
                .collect::<Vec<_>>()
                .into_iter()
                .map(|handle| handle.join())
                .collect::<Vec<_>>()
        });
        for result in completed {
            let (path, result) = result.map_err(|_| anyhow::anyhow!("An album worker panicked"))?;
            if let Err(error) = result {
                eprintln!("{}: {error:#}", path.display());
                failures += 1;
            }
        }
    }
    ensure!(
        failures == 0,
        "{failures} of {} albums failed",
        albums.len()
    );
    Ok(())
}

fn collect_albums(directory: &Path, albums: &mut Vec<PathBuf>) -> Result<()> {
    for entry in fs::read_dir(directory)
        .with_context(|| format!("Cannot read directory {}", directory.display()))?
    {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_dir() {
            collect_albums(&entry.path(), albums)?;
        } else if kind.is_file() && entry.file_name() == "data.toml" {
            albums.push(entry.path());
        }
    }
    Ok(())
}

fn render_album(
    path: &Path,
    size: FrameSize,
    style: Style,
    dpi: u32,
    out: &Path,
    publish_lock: &Mutex<()>,
) -> Result<()> {
    let (width, height) = size.pixels(dpi);
    let pixels = u64::from(width) * u64::from(height);
    ensure!(
        pixels <= 150_000_000,
        "The requested size at {dpi} DPI exceeds 150 megapixels. Choose a lower --dpi"
    );

    let album = Album::load(path)?;
    let mut decoder = ImageReader::open(&album.cover)
        .and_then(ImageReader::with_guessed_format)
        .with_context(|| format!("Cannot open cover {}", album.cover.display()))?
        .into_decoder()
        .with_context(|| format!("Cannot decode cover {}", album.cover.display()))?;
    let orientation = image::ImageDecoder::orientation(&mut decoder)?;
    let mut cover = image::DynamicImage::from_decoder(decoder)?;
    cover.apply_orientation(orientation);
    let artwork = Artwork::new(cover);
    let fonts = Fonts::load()?;
    let layouts = match style {
        Style::All => &Style::LAYOUTS[..],
        _ => std::slice::from_ref(&style),
    };
    let (cm_w, cm_h) = size.cm();
    let title = filename_title(&album.title);
    let files: Vec<_> = layouts
        .iter()
        .map(|layout| out.join(format!("{title} - {cm_w}x{cm_h}-{}.png", layout.name())))
        .collect();

    fs::create_dir_all(out).with_context(|| format!("Cannot create {}", out.display()))?;

    let stage = |layout: Style| -> Result<tempfile::NamedTempFile> {
        let image = render(&album, &artwork, &fonts, layout, width, height)
            .with_context(|| format!("Cannot render the {} layout", layout.name()))?;
        let mut file = tempfile::NamedTempFile::new_in(out)?;
        save_png(&image, dpi, file.as_file_mut())
            .with_context(|| format!("Cannot encode the {} layout as PNG", layout.name()))?;
        Ok(file)
    };

    // Limit concurrent RGB canvases while still allowing oversized prints to render alone.
    const CONCURRENT_PIXELS: u64 = 80_000_000;
    let memory_limit = (CONCURRENT_PIXELS / pixels).max(1) as usize;
    let workers = thread::available_parallelism()
        .map_or(1, |cores| cores.get())
        .min(memory_limit);

    // Stage the whole job before publishing any file. Preserve layout order in the result.
    let mut staged = Vec::with_capacity(layouts.len());
    for batch in layouts.chunks(workers) {
        if let [layout] = batch {
            staged.push(stage(*layout)?);
            continue;
        }
        let completed = thread::scope(|scope| {
            let handles: Vec<_> = batch
                .iter()
                .copied()
                .map(|layout| (layout, scope.spawn(move || stage(layout))))
                .collect();
            handles
                .into_iter()
                .map(|(layout, handle)| {
                    handle.join().map_err(|_| {
                        anyhow::anyhow!("Worker for the {} layout panicked", layout.name())
                    })?
                })
                .collect::<Vec<_>>()
        });
        for file in completed {
            staged.push(file?);
        }
    }
    // Keep the layouts from concurrent albums from interleaving during replacement.
    let _publish = publish_lock
        .lock()
        .map_err(|_| anyhow::anyhow!("Cannot publish PNG files after an album worker panicked"))?;
    for destination in &files {
        ensure!(
            !destination.is_dir(),
            "{} is a directory",
            destination.display()
        );
    }
    for (file, destination) in staged.into_iter().zip(files) {
        file.persist(&destination)
            .with_context(|| format!("Cannot save {}", destination.display()))?;
        println!("{} — {width}×{height} px, {dpi} DPI", destination.display());
    }
    Ok(())
}

fn filename_title(title: &str) -> String {
    const MAX_TITLE_BYTES: usize = 180;
    let cleaned = title.replace(['<', '>', ':', '"', '/', '\\', '|', '?', '*'], "-");
    let cleaned = cleaned.trim_matches([' ', '.', '-']);
    let end = cleaned
        .grapheme_indices(true)
        .map(|(index, grapheme)| index + grapheme.len())
        .take_while(|&end| end <= MAX_TITLE_BYTES)
        .last()
        .unwrap_or(0);
    let title = cleaned[..end].trim_end_matches([' ', '.', '-']);
    if title.is_empty() {
        "album".to_owned()
    } else {
        title.to_owned()
    }
}

fn save_png(image: &RgbImage, dpi: u32, file: &mut fs::File) -> Result<()> {
    let pixels_per_meter = (f64::from(dpi) / 0.0254).round() as u32;
    let mut encoder = png::Encoder::new(BufWriter::new(file), image.width(), image.height());
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
    encoder.set_pixel_dims(Some(png::PixelDimensions {
        xppu: pixels_per_meter,
        yppu: pixels_per_meter,
        unit: png::Unit::Meter,
    }));
    let mut writer = encoder.write_header()?;
    writer.write_image_data(image.as_raw())?;
    writer.finish()?;
    Ok(())
}
