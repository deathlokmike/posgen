# posgen

[Русская версия](README.ru.md)

A Rust CLI that turns album artwork and track lists into print-ready posters. Render one of four layouts or export a whole album collection in one command.

![Seeing in Stereo posters in four layouts: cream, cinema, black, and paper](examples/seeing-in-stereo-preview.jpg)

## Quick start

Open the [example album file](examples/album.toml), edit the metadata, and place your artwork next to it as `cover.png`. The `cover` field accepts PNG, JPEG, or WebP artwork and can point to an absolute path or a path relative to the TOML file. Set the album title, artist, year, genre, and tracks in playback order.

```sh
cargo run --release -- render examples/album.toml --size 30x40 --out posters
```

This exports all four layouts at 300 DPI. Each PNG filename includes the album title, frame size, and layout, for example `The Death of Peace of Mind - 30x40-paper.png`. Titles retain their capitalization, spaces, and Cyrillic characters. The CLI shortens long titles and replaces characters that are invalid in filenames.

To render a collection, put a `data.toml` file in each album directory and pass the parent directory:

```sh
cargo run --release -- render posters --out output
```

The CLI finds albums recursively and writes all PNGs directly into `output/`. Choose a different output directory if a filename already exists. Layouts render and compress in parallel, with fewer concurrent jobs for larger prints to limit memory use.

## Layouts

| Style | Design |
| --- | --- |
| `cream` | Warm background, oversized title, and a continuous track list separated by dots |
| `cinema` | Full-width artwork, a right-aligned artist credit above the title, and prominent track numbers |
| `black` | Dark background, wide margins, numbered tracks, and a palette sampled from the cover |
| `paper` | White background, large cover, tracks on the left, title and palette on the right, and release details at the bottom |

For track times in `cinema`, add a `durations` array with one entry per track in the same order, such as `"03:40"`.

The `paper` layout also accepts `label` and `release_date` (a TOML date such as `2022-02-25`). It can sum the track durations to display the total runtime. To supply the total directly, set `album_length = "53:08"`.

To preview a single layout at a lower resolution:

```sh
cargo run --release -- render examples/album.toml --style paper --size 40x60 --dpi 90 --out posters/preview
```

## Print sizes

Supported portrait frame sizes in centimeters are 21×30, 24×30, 25×35, 25×38, 30×40, 30×45, 35×50, 40×50, 40×60, 50×70, 60×80, and 80×120. Run `cargo run -- sizes` to list the accepted CLI values.

PNG dimensions are rounded to the nearest pixel and include print-density metadata for printing at 100% scale. If the selected dimensions exceed 150 megapixels, lower the DPI.

The bundled fonts support Cyrillic. See the [font licenses](assets/fonts/).
