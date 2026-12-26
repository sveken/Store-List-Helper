use image::GrayImage;
use std::time::{Duration, Instant};
use windows::{
    Data::Pdf::{PdfDocument, PdfPageRenderOptions},
    Globalization::Language,
    Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap},
    Media::Ocr::OcrEngine,
    Storage::Streams::{DataReader, DataWriter, InMemoryRandomAccessStream},
    Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
    core::{Error, HRESULT, Interface, Result as WinResult, h},
};
use windows_future::{AsyncStatus, IAsyncInfo};
use windows_sys::Win32::Foundation::{ERROR_INVALID_DATA, ERROR_TIMEOUT};

// The Windows projection's get() alone can wait indefinitely. Bound each
// operation on the reader thread, including calls made for damaged PDFs.
fn complete<T: Interface>(operation: T) -> WinResult<T> {
    let state = operation.cast::<IAsyncInfo>()?;
    let start = Instant::now();
    while state.Status()? == AsyncStatus::Started {
        if start.elapsed() >= Duration::from_secs(30) {
            state.Cancel()?;
            return Err(Error::new(
                HRESULT::from_win32(ERROR_TIMEOUT),
                "Windows document processing timed out.",
            ));
        }
        std::thread::sleep(Duration::from_millis(6));
    }
    Ok(operation)
}

/// The file reader owns its own MTA on a background thread.
pub struct Runtime(std::marker::PhantomData<*mut ()>);

impl Runtime {
    pub fn init() -> Result<Self, String> {
        // The matching RoUninitialize runs on the same thread in Drop.
        unsafe { RoInitialize(RO_INIT_MULTITHREADED) }
            .map_err(|e| format!("Cannot start Windows document services. {e}"))?;
        Ok(Self(std::marker::PhantomData))
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        unsafe { RoUninitialize() };
    }
}

pub struct Pdf {
    doc: PdfDocument,
    _stream: InMemoryRandomAccessStream,
}

impl Pdf {
    pub fn open(bytes: &[u8]) -> WinResult<Self> {
        let stream = InMemoryRandomAccessStream::new()?;
        let writer = DataWriter::CreateDataWriter(&stream.GetOutputStreamAt(0)?)?;
        writer.WriteBytes(bytes)?;
        complete(writer.StoreAsync()?)?.get()?;
        writer.DetachStream()?;
        stream.Seek(0)?;
        let doc = complete(PdfDocument::LoadFromStreamAsync(&stream)?)?.get()?;
        Ok(Self {
            doc,
            _stream: stream,
        })
    }

    pub fn count(&self) -> WinResult<u32> {
        self.doc.PageCount()
    }

    pub fn render(&self, index: u32) -> Result<GrayImage, String> {
        let bytes = self
            .render_png(index)
            .map_err(|e| format!("Windows could not render page {}. {e}", index + 1))?;
        let image = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
            .map_err(|e| format!("Could not decode the PDF page. {e}"))?;
        Ok(image.into_luma8())
    }

    fn render_png(&self, index: u32) -> WinResult<Vec<u8>> {
        let page = self.doc.GetPage(index)?;
        let size = page.Size()?;
        let options = PdfPageRenderOptions::new()?;
        let scale = super::MAX_SIDE as f32 / size.Width.max(size.Height);
        if !scale.is_finite()
            || !size.Width.is_finite()
            || !size.Height.is_finite()
            || size.Width.min(size.Height) * scale < 200.
        {
            page.Close()?;
            return Err(Error::new(
                HRESULT::from_win32(ERROR_INVALID_DATA),
                "Invalid PDF page dimensions.",
            ));
        }
        options.SetDestinationWidth((size.Width * scale).round() as u32)?;
        options.SetDestinationHeight((size.Height * scale).round() as u32)?;
        let stream = InMemoryRandomAccessStream::new()?;
        let rendered = page
            .RenderWithOptionsToStreamAsync(&stream, &options)
            .and_then(complete)
            .and_then(|op| op.get());
        page.Close()?;
        rendered?;
        let len = u32::try_from(stream.Size()?)
            .ok()
            .filter(|&n| n > 0 && n <= 64 * 1024 * 1024)
            .ok_or_else(|| {
                Error::new(
                    HRESULT::from_win32(ERROR_INVALID_DATA),
                    "Invalid PDF page buffer.",
                )
            })?;
        let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
        let read = complete(reader.LoadAsync(len)?)?.get()?;
        if read != len {
            return Err(Error::new(
                HRESULT::from_win32(ERROR_INVALID_DATA),
                "Incomplete PDF page.",
            ));
        }
        let mut data = vec![0; read as usize];
        reader.ReadBytes(&mut data)?;
        Ok(data)
    }
}

pub struct PrintedText(OcrEngine);

#[derive(Debug)]
pub struct Word {
    pub text: String,
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
}

impl PrintedText {
    pub fn english() -> Result<Self, String> {
        let engine = Language::CreateLanguage(h!("en-US"))
            .and_then(|language| OcrEngine::TryCreateFromLanguage(&language))
            .or_else(|_| OcrEngine::TryCreateFromUserProfileLanguages())
            .map_err(|e| format!("Install English text recognition in Windows language settings, then try again. {e}"))?;
        Ok(Self(engine))
    }

    pub fn words(&self, pixels: &GrayImage) -> WinResult<Vec<Word>> {
        let writer = DataWriter::new()?;
        writer.WriteBytes(pixels.as_raw())?;
        let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
            &writer.DetachBuffer()?,
            BitmapPixelFormat::Gray8,
            pixels.width() as i32,
            pixels.height() as i32,
        )?;
        let result = self
            .0
            .RecognizeAsync(&bitmap)
            .and_then(complete)
            .and_then(|op| op.get());
        bitmap.Close()?;
        let mut words = Vec::new();
        for line in result?.Lines()? {
            for word in line.Words()? {
                let rect = word.BoundingRect()?;
                words.push(Word {
                    text: word.Text()?.to_string(),
                    left: rect.X,
                    top: rect.Y,
                    width: rect.Width,
                    height: rect.Height,
                });
            }
        }
        Ok(words)
    }
}
