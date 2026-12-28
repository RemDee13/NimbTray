//! The text on pictures, as Windows reads it. It does not say what else is there, and a video needs
//! more than this.

use std::path::Path;

use windows::{
    Graphics::Imaging::{
        BitmapAlphaMode, BitmapDecoder, BitmapInterpolationMode, BitmapPixelFormat,
        BitmapTransform, ColorManagementMode, ExifOrientationMode,
    },
    Media::Ocr::OcrEngine,
    Storage::{FileAccessMode, StorageFile},
    core::{HSTRING, Result},
};

use crate::look::{Eyes, Video, View};

pub struct Reader(OcrEngine);

impl Reader {
    /// `None` if no language of the user has the part of Windows that reads.
    pub fn new() -> Option<Self> {
        OcrEngine::TryCreateFromUserProfileLanguages().ok().map(Self)
    }

    fn lines(&self, path: &Path) -> Result<Vec<String>> {
        let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path))?.join()?;
        let stream = file.OpenAsync(FileAccessMode::Read)?.join()?;
        let picture = BitmapDecoder::CreateAsync(&stream)?.join()?;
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
        let read = self.0.RecognizeAsync(&bitmap)?.join()?;
        read.Lines()?.into_iter().map(|line| Ok(line.Text()?.to_string_lossy())).collect()
    }
}

impl Eyes for Reader {
    fn picture(&self, path: &Path) -> Option<View> {
        let lines = self.lines(path).ok()?;
        Some(View { things: Vec::new(), lines })
    }

    fn video(&self, _path: &Path) -> Option<Box<dyn Video>> {
        None
    }
}
