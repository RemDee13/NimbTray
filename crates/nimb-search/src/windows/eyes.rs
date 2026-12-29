//! What Windows brings along: it reads the text on pictures, and gives the pictures of a video to
//! the model. It does not say by itself what else is there.

use std::path::Path;

use nimb_core::search::{
    alike::{self, Pixels},
    looking::SIDE,
};
use windows::{
    Foundation::TimeSpan,
    Graphics::Imaging::{
        BitmapAlphaMode, BitmapDecoder, BitmapInterpolationMode, BitmapPixelFormat,
        BitmapTransform, ColorManagementMode, ExifOrientationMode,
    },
    Media::{
        Editing::{MediaClip, MediaComposition, VideoFramePrecision},
        Ocr::OcrEngine,
    },
    Storage::{FileAccessMode, StorageFile},
    core::{HSTRING, Result},
};

use crate::{
    look::{Eyes, Frame, Video, View},
    seen::Part,
};

/// Windows counts the time in these many parts of a second.
const PARTS: i64 = 10_000_000;

pub struct Windows {
    /// `None` if no language of the user has the part of Windows that reads.
    reads: Option<OcrEngine>,
}

impl Windows {
    pub fn new() -> Self {
        Self { reads: OcrEngine::TryCreateFromUserProfileLanguages().ok() }
    }

    pub fn can_read(&self) -> bool {
        self.reads.is_some()
    }

    fn view(&self, path: &Path, part: Part) -> Result<View> {
        let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path))?.join()?;
        let stream = file.OpenAsync(FileAccessMode::Read)?.join()?;
        let picture = BitmapDecoder::CreateAsync(&stream)?.join()?;
        let mut view = View::default();
        if let Some(reads) = self.reads.as_ref().filter(|_| part.has_words()) {
            view.lines = lines(&picture, reads)?;
        }
        if part.has_numbers() {
            view.pixels.push(pixels(&picture)?);
        }
        Ok(view)
    }
}

fn lines(picture: &BitmapDecoder, reads: &OcrEngine) -> Result<Vec<String>> {
    let (width, height) = (picture.PixelWidth()?, picture.PixelHeight()?);
    let transform = BitmapTransform::new()?;
    let most = OcrEngine::MaxImageDimension()?.max(1);
    let long = width.max(height);
    if long > most {
        // Both stay in proportion, and neither becomes nothing.
        let small = |side: u32| {
            let side = u64::from(side) * u64::from(most) / u64::from(long);
            u32::try_from(side).unwrap_or(most).max(1)
        };
        transform.SetScaledWidth(small(width))?;
        transform.SetScaledHeight(small(height))?;
        transform.SetInterpolationMode(BitmapInterpolationMode::Fant)?;
    }
    let bitmap = picture
        .GetSoftwareBitmapTransformedAsync(
            BitmapPixelFormat::Bgra8,
            BitmapAlphaMode::Premultiplied,
            &transform,
            ExifOrientationMode::RespectExifOrientation,
            ColorManagementMode::DoNotColorManage,
        )?
        .join()?;
    let read = reads.RecognizeAsync(&bitmap)?.join()?;
    read.Lines()?.into_iter().map(|line| Ok(line.Text()?.to_string_lossy())).collect()
}

/// The whole picture as the model wants it, without regard to its proportions.
fn pixels(picture: &BitmapDecoder) -> Result<Pixels> {
    let transform = BitmapTransform::new()?;
    transform.SetScaledWidth(alike::SIDE as u32)?;
    transform.SetScaledHeight(alike::SIDE as u32)?;
    transform.SetInterpolationMode(BitmapInterpolationMode::Fant)?;
    let points = picture
        .GetPixelDataTransformedAsync(
            BitmapPixelFormat::Rgba8,
            BitmapAlphaMode::Ignore,
            &transform,
            ExifOrientationMode::RespectExifOrientation,
            ColorManagementMode::ColorManageToSRgb,
        )?
        .join()?;
    Ok(Pixels(points.DetachPixelData()?.to_vec()))
}

impl Eyes for Windows {
    fn picture(&self, path: &Path, part: Part) -> Option<View> {
        self.view(path, part).ok()
    }

    fn video(&self, path: &Path) -> Option<Box<dyn Video>> {
        let film = Film::open(path).ok()?;
        // There can be sound only.
        film.frame(0)?;
        Some(Box::new(film))
    }
}

struct Film {
    pictures: MediaComposition,
    length: u32,
}

impl Film {
    fn open(path: &Path) -> Result<Self> {
        let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path))?.join()?;
        let clip = MediaClip::CreateFromFileAsync(&file)?.join()?;
        let pictures = MediaComposition::new()?;
        pictures.Clips()?.Append(&clip)?;
        let seconds = pictures.Duration()?.Duration.div_euclid(PARTS).saturating_add(1);
        Ok(Self { pictures, length: u32::try_from(seconds).unwrap_or(u32::MAX) })
    }

    fn still(&self, second: u32) -> Result<Still> {
        let time = TimeSpan { Duration: i64::from(second) * PARTS };
        // The width comes from the height.
        let side = alike::SIDE as i32;
        let precision = VideoFramePrecision::NearestFrame;
        let stream = self.pictures.GetThumbnailAsync(time, 0, side, precision)?.join()?;
        let picture = BitmapDecoder::CreateAsync(&stream)?.join()?;
        pixels(&picture).map(Still)
    }
}

impl Video for Film {
    fn length(&self) -> u32 {
        self.length
    }

    fn frame(&self, second: u32) -> Option<Box<dyn Frame>> {
        Some(Box::new(self.still(second).ok()?))
    }
}

struct Still(Pixels);

impl Frame for Still {
    fn signature(&self) -> Vec<u8> {
        self.0.light(SIDE)
    }

    fn view(&self, part: Part) -> View {
        let pixels = if part.has_numbers() { vec![self.0.clone()] } else { Vec::new() };
        View { pixels, ..View::default() }
    }
}
