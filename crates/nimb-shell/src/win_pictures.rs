//! Pictures, frames of videos and icons, as Windows reads them.

use std::{path::Path, thread};

use slint::{Rgba8Pixel, SharedPixelBuffer};
use windows::{
    Foundation::TimeSpan,
    Graphics::Imaging::{
        BitmapAlphaMode, BitmapDecoder, BitmapInterpolationMode, BitmapPixelFormat,
        BitmapTransform, ColorManagementMode, ExifOrientationMode,
    },
    Media::Editing::{MediaClip, MediaComposition, VideoFramePrecision},
    Storage::{
        StorageFile,
        Streams::{DataWriter, InMemoryRandomAccessStream},
    },
    Win32::{
        Foundation::{E_FAIL, SIZE},
        Graphics::Gdi::{
            BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits,
            GetObjectW, HBITMAP, ReleaseDC,
        },
        System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
        UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_ICONONLY},
    },
    core::{HSTRING, Interface, Result},
};
use windows_future::IAsyncOperation;

use super::cut::{cut, multiply, to_cover, to_fit};

type Picture = SharedPixelBuffer<Rgba8Pixel>;

/// Windows counts the time in these many parts of a second.
const PARTS: f64 = 10_000_000.0;

/// The interface must not wait for an answer of Windows on its own thread, because the answer can
/// need that thread. So this work has another one.
fn aside<T: Send>(work: impl FnOnce() -> Option<T> + Send) -> Option<T> {
    thread::scope(|scope| {
        let thread = thread::Builder::new().name("pictures".into());
        thread.spawn_scoped(scope, work).ok()?.join().ok()?
    })
}

/// Decodes a picture so that it fits into a square with this side, with premultiplied pixels.
pub fn thumbnail(encoded: &[u8], side: u32) -> Option<Picture> {
    aside(|| {
        let picture = open(encoded).ok()?;
        let (points, size) = scaled(&picture, |own| to_fit(own, side)).ok()?;
        cut(&points, size, size, 0.0)
    })
}

/// Decodes a picture so that it fills `width` by `height` pixels, with round corners.
///
/// What does not fit is cut off on both sides alike. Safe to call on any thread.
pub fn cover(encoded: &[u8], size: (u32, u32), radius: f64) -> Option<Picture> {
    aside(|| fill(&open(encoded).ok()?, size, radius))
}

/// A picture of a video, as [`cover`] does it.
pub fn video_frame(path: &Path, second: f64, size: (u32, u32), radius: f64) -> Option<Picture> {
    aside(|| fill(&frame(path, second, size).ok()?, size, radius))
}

fn fill(picture: &BitmapDecoder, size: (u32, u32), radius: f64) -> Option<Picture> {
    let (points, own) = scaled(picture, |own| to_cover(own, size)).ok()?;
    cut(&points, own, size, radius)
}

fn open(encoded: &[u8]) -> Result<BitmapDecoder> {
    let stream = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::CreateDataWriter(&stream)?;
    writer.WriteBytes(encoded)?;
    writer.StoreAsync()?.cast::<IAsyncOperation<u32>>()?.join()?;
    // Otherwise the stream ends with the writer.
    writer.DetachStream()?;
    stream.Seek(0)?;
    BitmapDecoder::CreateAsync(&stream)?.join()
}

fn frame(path: &Path, second: f64, size: (u32, u32)) -> Result<BitmapDecoder> {
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path))?.join()?;
    let clip = MediaClip::CreateFromFileAsync(&file)?.join()?;
    let pictures = MediaComposition::new()?;
    pictures.Clips()?.Append(&clip)?;
    // There is nothing behind the end.
    let end = pictures.Duration()?.Duration.saturating_sub(1).max(0);
    let time = TimeSpan { Duration: ((second * PARTS) as i64).clamp(0, end) };
    // The width comes from the height. A frame that is a little larger than needed looks better
    // than one that is too small.
    let high = (f64::from(size.0.max(size.1)) * 1.8) as i32;
    let precision = VideoFramePrecision::NearestFrame;
    let stream = pictures.GetThumbnailAsync(time, 0, high, precision)?.join()?;
    BitmapDecoder::CreateAsync(&stream)?.join()
}

/// The pixels of the whole picture in the size that `wanted` makes of its own one, upright.
fn scaled(
    picture: &BitmapDecoder,
    wanted: impl FnOnce((u32, u32)) -> (u32, u32),
) -> Result<(Vec<u8>, (u32, u32))> {
    let own = (picture.OrientedPixelWidth()?, picture.OrientedPixelHeight()?);
    // Photos often lie on their side in the file and only say how they were taken.
    let lies = own != (picture.PixelWidth()?, picture.PixelHeight()?);
    let size = wanted(own);
    // The scale counts before the picture is turned.
    let (width, height) = if lies { (size.1, size.0) } else { size };
    let transform = BitmapTransform::new()?;
    transform.SetScaledWidth(width)?;
    transform.SetScaledHeight(height)?;
    transform.SetInterpolationMode(BitmapInterpolationMode::Fant)?;
    let points = picture
        .GetPixelDataTransformedAsync(
            BitmapPixelFormat::Rgba8,
            BitmapAlphaMode::Premultiplied,
            &transform,
            ExifOrientationMode::RespectExifOrientation,
            ColorManagementMode::ColorManageToSRgb,
        )?
        .join()?;
    Ok((points.DetachPixelData()?.to_vec(), size))
}

/// The icon that Windows shows for a program, a file or a folder, `side` pixels wide and
/// premultiplied.
///
/// It comes from the type of the file, so the contents are not read.
pub fn file_icon(path: &Path, side: u32) -> Option<Picture> {
    aside(|| {
        // SAFETY: the thread leaves COM below, after its last object is gone.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.ok().ok()?;
        let icon = icon(path, side);
        // SAFETY: belongs to the successful call above.
        unsafe { CoUninitialize() };
        icon.ok()
    })
}

fn icon(path: &Path, side: u32) -> Result<Picture> {
    let size = SIZE { cx: side as i32, cy: side as i32 };
    // SAFETY: COM is ready on this thread, and the text ends with a zero.
    let bitmap = unsafe {
        let item: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(path), None)?;
        item.GetImage(size, SIIGBF_ICONONLY)?
    };
    let picture = pixels(bitmap);
    // SAFETY: the bitmap belongs to this function, and nobody uses it any more.
    let _ = unsafe { DeleteObject(bitmap.into()) };
    picture.ok_or_else(|| E_FAIL.into())
}

fn pixels(bitmap: HBITMAP) -> Option<Picture> {
    let mut known = BITMAP::default();
    let room = size_of::<BITMAP>() as i32;
    // SAFETY: the structure has the size that is passed along.
    if unsafe { GetObjectW(bitmap.into(), room, Some((&raw mut known).cast())) } == 0 {
        return None;
    }
    let (width, height) = (u32::try_from(known.bmWidth).ok()?, known.bmHeight.unsigned_abs());
    let mut points = vec![0; width as usize * height as usize * 4];
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: known.bmWidth,
            // Negative, so that the upper row comes first.
            biHeight: -i32::try_from(height).ok()?,
            biPlanes: 1,
            biBitCount: 32,
            ..BITMAPINFOHEADER::default()
        },
        ..BITMAPINFO::default()
    };
    // SAFETY: there is room for all rows with four bytes per pixel, as the structure says, and the
    // context of the screen is given back.
    let rows = unsafe {
        let screen = GetDC(None);
        let to = Some(points.as_mut_ptr().cast());
        let rows = GetDIBits(screen, bitmap, 0, height, to, &raw mut info, DIB_RGB_COLORS);
        ReleaseDC(None, screen);
        rows
    };
    if rows == 0 {
        return None;
    }
    // Old icons know nothing about transparency.
    let is_solid = points.as_chunks::<4>().0.iter().all(|point| point[3] == 0);
    for point in points.as_chunks_mut::<4>().0 {
        point.swap(0, 2);
        if is_solid {
            point[3] = 255;
        }
    }
    multiply(&mut points);
    cut(&points, (width, height), (width, height), 0.0)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// Two by one pixels, red then half-transparent blue.
    const SAMPLE: &[u8] = b"\x89PNG\r\n\x1a\n\
          \0\0\0\rIHDR\0\0\0\x02\0\0\0\x01\x08\x06\0\0\0\xf4\"\x7f\x8a\
          \0\0\0\x14IDATx\x01\x01\x09\0\xf6\xff\0\xff\0\0\xff\0\0\xff\x80\x0fz\x03~Jnp\x0c\
          \0\0\0\0IEND\xaeB`\x82";

    /// 16 by 8 pixels in the file, red on the left and blue on the right. It says that it has to be
    /// turned to the right, so it is shown 8 by 16 pixels large with red above blue.
    const LYING: &[u8] = include_bytes!("../assets/lying.jpg");

    #[test]
    fn a_picture_becomes_premultiplied_pixels() {
        let picture = thumbnail(SAMPLE, 64).unwrap();
        assert_eq!((picture.width(), picture.height()), (2, 1));
        let pixels = picture.as_slice();
        assert_eq!((pixels[0].r, pixels[0].g, pixels[0].b, pixels[0].a), (255, 0, 0, 255));
        assert_eq!(pixels[1].a, 128);
        assert!(pixels[1].b <= 128, "not premultiplied: {:?}", pixels[1]);
    }

    #[test]
    fn a_picture_fills_its_place() {
        let picture = cover(SAMPLE, (40, 40), 10.0).unwrap();
        assert_eq!((picture.width(), picture.height()), (40, 40));
        let pixel = |x: usize, y: usize| picture.as_slice()[y * 40 + x];
        assert_eq!(pixel(0, 0).a, 0, "a round corner");
        // Two pixels are too few for more than a slope between them.
        assert!(pixel(1, 20).r > pixel(1, 20).b && pixel(38, 20).b > pixel(38, 20).r);
    }

    #[test]
    fn a_photo_stands_upright() {
        let picture = thumbnail(LYING, 64).unwrap();
        assert_eq!((picture.width(), picture.height()), (8, 16));
        let is_red = |place: usize| {
            let pixel = picture.as_slice()[place * 8 + 4];
            pixel.r > pixel.b
        };
        assert_eq!((is_red(2), is_red(13)), (true, false));
        let tile = cover(LYING, (24, 12), 0.0).unwrap();
        let point = |y: usize| tile.as_slice()[y * 24 + 12];
        assert!(point(0).r > point(0).b && point(11).b > point(11).r);
    }

    #[test]
    fn damaged_data_gives_no_picture() {
        assert!(thumbnail(b"not a picture", 64).is_none());
        assert!(thumbnail(&[], 64).is_none());
        assert!(cover(b"not a picture", (40, 40), 10.0).is_none());
        assert!(video_frame(Path::new("C:\\no\\such.mp4"), 1.0, (40, 40), 0.0).is_none());
    }

    #[test]
    fn folders_files_and_programs_have_icons() {
        let windows = std::env::var("WINDIR").unwrap();
        let notepad = format!("{windows}\\System32\\notepad.exe");
        for path in [windows.as_str(), notepad.as_str()] {
            let icon = file_icon(Path::new(path), 60).unwrap();
            assert_eq!((icon.width(), icon.height()), (60, 60), "{path}");
            let clear = icon.as_slice().iter().filter(|pixel| pixel.a == 0).count();
            assert!(clear > 100, "{path}: the icon has no shape");
            assert!(clear < 3500, "{path}: the icon is empty");
            // Premultiplied.
            let is_right = |pixel: &Rgba8Pixel| pixel.r.max(pixel.g).max(pixel.b) <= pixel.a;
            assert!(icon.as_slice().iter().all(is_right), "{path}");
        }
        assert!(file_icon(Path::new("C:\\no\\such\\file.txt"), 60).is_none());
    }
}
