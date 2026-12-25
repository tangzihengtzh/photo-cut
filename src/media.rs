use crate::geometry::{Point, Warp};
use anyhow::{Context, Result, ensure};
use image::{
    DynamicImage, ImageDecoder, ImageEncoder, ImageFormat, ImageReader, RgbaImage,
    codecs::{
        jpeg::JpegEncoder,
        png::{CompressionType, FilterType, PngEncoder},
    },
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{BufWriter, Cursor, ErrorKind, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

pub const EXTENSIONS: &[&str] = &[
    "jpg", "jpeg", "jfif", "png", "webp", "tif", "tiff", "bmp", "gif", "ico", "tga", "ppm", "pgm",
    "pbm", "pam", "qoi",
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Source {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub bytes: u64,
    pub crc32: String,
}

impl Source {
    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }
}

pub struct Frame {
    pub source: Source,
    pub pixels: RgbaImage,
}

fn read_file(path: &Path) -> Result<Vec<u8>> {
    ensure!(
        path.metadata()?.len() <= 512 * 1024 * 1024,
        "源文件超过 512 MB"
    );
    fs::read(path).context("无法读取原图")
}

fn decode(path: &Path, bytes: &[u8]) -> Result<DynamicImage> {
    let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    if reader.format().is_none() {
        reader.set_format(ImageFormat::from_path(path)?);
    }
    let mut decoder = reader.into_decoder().context("不支持的图像或文件已损坏")?;
    let (w, h) = decoder.dimensions();
    ensure!(
        w > 0 && h > 0 && w.max(h) <= 100_000 && u64::from(w) * u64::from(h) <= 120_000_000,
        "图片尺寸超出限制"
    );
    let orientation = decoder.orientation()?;
    let mut image = DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(orientation);
    Ok(image)
}

fn checksum(data: &[u8]) -> String {
    format!("{:08x}", crc32fast::hash(data))
}

impl Frame {
    pub fn read(path: &Path) -> Result<Self> {
        let bytes = read_file(path)?;
        let img = decode(path, &bytes)?;
        let source = Source {
            name: path.file_name().unwrap().to_string_lossy().into_owned(),
            width: img.width(),
            height: img.height(),
            bytes: bytes.len() as u64,
            crc32: checksum(&bytes),
        };
        Ok(Self {
            source,
            pixels: img.into_rgba8(),
        })
    }

    pub fn display(&self) -> Result<Vec<u8>> {
        let proxy;
        let pixels = if self.source.width.max(self.source.height) > 3600 {
            let ratio = 3600. / self.source.width.max(self.source.height) as f64;
            proxy = image::imageops::thumbnail(
                &self.pixels,
                (self.source.width as f64 * ratio).round().max(1.) as u32,
                (self.source.height as f64 * ratio).round().max(1.) as u32,
            );
            &proxy
        } else {
            &self.pixels
        };
        png(pixels)
    }

    pub fn preview(&self, points: &[Point]) -> Result<(Vec<u8>, (u32, u32))> {
        let warp = Warp::new(points, self.source.size())?;
        let preview = warp.render(&self.pixels, Some(1600))?;
        Ok((png(&preview)?, warp.size))
    }
}

pub fn verify_file(path: &Path, source: &Source) -> Result<()> {
    let bytes = read_file(path)?;
    ensure!(
        source.bytes == bytes.len() as u64 && source.crc32 == checksum(&bytes),
        "原图已变更，请重新导入"
    );
    Ok(())
}

pub fn thumbnail(path: &Path) -> Result<Vec<u8>> {
    let img = decode(path, &read_file(path)?)?;
    png(&img.thumbnail(360, 270).into_rgba8())
}

fn png(pixels: &RgbaImage) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    PngEncoder::new_with_quality(&mut bytes, CompressionType::Fast, FilterType::Sub).write_image(
        pixels,
        pixels.width(),
        pixels.height(),
        image::ExtendedColorType::Rgba8,
    )?;
    Ok(bytes)
}

#[derive(Debug, Deserialize)]
pub struct Export {
    pub format: String,
    pub quality: u8,
    pub number: Option<u32>,
}

pub fn export(frame: Frame, points: &[Point], folder: &Path, options: &Export) -> Result<PathBuf> {
    let (ext, format) = match options.format.as_str() {
        "jpg" => ("jpg", ImageFormat::Jpeg),
        "png" => ("png", ImageFormat::Png),
        "webp" => ("webp", ImageFormat::WebP),
        "tiff" => ("tiff", ImageFormat::Tiff),
        "bmp" => ("bmp", ImageFormat::Bmp),
        "gif" => ("gif", ImageFormat::Gif),
        "tga" => ("tga", ImageFormat::Tga),
        "qoi" => ("qoi", ImageFormat::Qoi),
        _ => anyhow::bail!("不支持的输出格式"),
    };
    let stem = if let Some(n) = options.number {
        n.to_string()
    } else {
        let name = Path::new(&frame.source.name)
            .file_stem()
            .context("文件名为空")?;
        format!("{}_cut", name.to_string_lossy())
    };
    let pixels = if points.is_empty() {
        frame.pixels
    } else {
        Warp::new(points, frame.source.size())?.render(&frame.pixels, None)?
    };
    let mut temp = NamedTempFile::new_in(folder).context("输出目录不可写")?;
    {
        let mut writer = BufWriter::new(&mut temp);
        if format == ImageFormat::Jpeg {
            let rgb = image::RgbImage::from_fn(pixels.width(), pixels.height(), |x, y| {
                let [r, g, b, a] = pixels.get_pixel(x, y).0;
                let blend = |c: u8| 255 - (((255 - c as u16) * a as u16 + 127) / 255) as u8;
                image::Rgb([blend(r), blend(g), blend(b)])
            });
            JpegEncoder::new_with_quality(&mut writer, options.quality.clamp(1, 100))
                .encode_image(&rgb)?;
        } else {
            DynamicImage::ImageRgba8(pixels).write_to(&mut writer, format)?;
        }
        writer.flush()?;
    }
    for i in 0..10_000 {
        let filename = if i == 0 {
            format!("{stem}.{ext}")
        } else {
            format!("{stem} ({i}).{ext}")
        };
        let path = folder.join(filename);
        match temp.persist_noclobber(&path) {
            Ok(_) => return Ok(path),
            Err(e) if e.error.kind() == ErrorKind::AlreadyExists => temp = e.file,
            Err(e) => return Err(e.error.into()),
        }
    }
    anyhow::bail!("同名文件过多")
}
