use std::sync::{mpsc as std_mpsc, Arc};

use gpui::RenderImage;

const THUMB_W: u32 = 240;
const THUMB_H: u32 = 135;

#[derive(Clone)]
pub struct CaptureSourceItem {
    pub id: String,
    pub title: String,
    pub is_screen: bool,
    pub thumb: Option<Arc<RenderImage>>,
}

/// Spawns a background thread to enumerate open windows + primary screen and capture
/// lightweight `240x135` thumbnails without blocking the GPUI UI thread.
pub fn spawn_capture_sources_scan(tx: std_mpsc::Sender<Vec<CaptureSourceItem>>) {
    std::thread::spawn(move || {
        let items = collect_capture_sources();
        let _ = tx.send(items);
    });
}

#[cfg(not(windows))]
fn collect_capture_sources() -> Vec<CaptureSourceItem> {
    vec![CaptureSourceItem {
        id: "desktop".to_string(),
        title: "Full Screen".to_string(),
        is_screen: true,
        thumb: None,
    }]
}

#[cfg(windows)]
fn collect_capture_sources() -> Vec<CaptureSourceItem> {
    use windows_sys::Win32::{
        Foundation::{BOOL, HWND, LPARAM, RECT},
        UI::WindowsAndMessaging::{
            EnumWindows, GetSystemMetrics, GetWindowRect, GetWindowTextLengthW, GetWindowTextW,
            IsIconic, IsWindowVisible, SM_CXSCREEN, SM_CYSCREEN,
        },
    };

    let mut items = Vec::new();

    // 1. Primary screen thumbnail
    let screen_w = unsafe { GetSystemMetrics(SM_CXSCREEN) };
    let screen_h = unsafe { GetSystemMetrics(SM_CYSCREEN) };
    let screen_thumb = if screen_w > 0 && screen_h > 0 {
        capture_region_thumb(0, 0, screen_w, screen_h)
    } else {
        None
    };
    items.push(CaptureSourceItem {
        id: "desktop".to_string(),
        title: format!("Screen 1 ({screen_w}x{screen_h})"),
        is_screen: true,
        thumb: screen_thumb,
    });

    // 2. Visible top-level windows with thumbnails
    struct WinEntry {
        hwnd: HWND,
        title: String,
        rect: RECT,
    }

    unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
            return 1;
        }
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return 1;
        }
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        if GetWindowRect(hwnd, &mut rect) == 0 {
            return 1;
        }
        let w = rect.right - rect.left;
        let h = rect.bottom - rect.top;
        if w < 160 || h < 100 {
            return 1;
        }
        let mut buf = vec![0u16; (len as usize) + 1];
        let copied = GetWindowTextW(hwnd, buf.as_mut_ptr(), len + 1);
        if copied <= 0 {
            return 1;
        }
        let title = String::from_utf16_lossy(&buf[..copied as usize])
            .trim()
            .to_string();
        if title.is_empty()
            || title == "Program Manager"
            || title == "Windows Input Experience"
            || title == "Microsoft Text Input Application"
            || title == "Settings"
        {
            return 1;
        }
        let out = &mut *(lparam as *mut Vec<WinEntry>);
        if !out.iter().any(|e| e.title == title) {
            out.push(WinEntry { hwnd, title, rect });
        }
        1
    }

    let mut entries: Vec<WinEntry> = Vec::new();
    unsafe {
        EnumWindows(Some(enum_cb), &mut entries as *mut Vec<WinEntry> as LPARAM);
    }
    entries.truncate(18);

    for entry in entries {
        let thumb = capture_window_thumb(entry.hwnd, entry.rect, screen_w, screen_h);
        items.push(CaptureSourceItem {
            id: format!("window:{}", entry.title),
            title: entry.title,
            is_screen: false,
            thumb,
        });
    }

    items
}

#[cfg(windows)]
fn bgra_to_render_image(mut bgra: Vec<u8>, w: u32, h: u32) -> Option<Arc<RenderImage>> {
    // GPUI RenderImage expects BGRA (same layout as Win32 BI_RGB 32-bit top-down DIB),
    // with opaque alpha = 255.
    let mut non_black = 0usize;
    for px in bgra.as_chunks_mut::<4>().0 {
        if px[0] > 2 || px[1] > 2 || px[2] > 2 {
            non_black += 1;
        }
        px[3] = 255;
    }
    if non_black == 0 {
        return None;
    }
    let rgba = image::RgbaImage::from_raw(w, h, bgra)?;
    let frame = image::Frame::new(rgba);
    Some(Arc::new(RenderImage::new(vec![frame])))
}

#[cfg(windows)]
fn capture_region_thumb(x: i32, y: i32, src_w: i32, src_h: i32) -> Option<Arc<RenderImage>> {
    use windows_sys::Win32::Graphics::Gdi::{
        CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC,
        SelectObject, SetStretchBltMode, StretchBlt, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
        DIB_RGB_COLORS, HALFTONE, SRCCOPY,
    };

    if src_w < 16 || src_h < 16 {
        return None;
    }

    unsafe {
        let screen_dc = GetDC(std::ptr::null_mut());
        if screen_dc.is_null() {
            return None;
        }
        let mem_dc = CreateCompatibleDC(screen_dc);
        if mem_dc.is_null() {
            ReleaseDC(std::ptr::null_mut(), screen_dc);
            return None;
        }

        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: THUMB_W as i32,
                biHeight: -(THUMB_H as i32), // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [std::mem::zeroed(); 1],
        };

        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let dib = CreateDIBSection(screen_dc, &bmi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        if dib.is_null() || bits.is_null() {
            DeleteDC(mem_dc);
            ReleaseDC(std::ptr::null_mut(), screen_dc);
            return None;
        }

        let old_obj = SelectObject(mem_dc, dib);
        SetStretchBltMode(mem_dc, HALFTONE);
        let ok = StretchBlt(
            mem_dc,
            0,
            0,
            THUMB_W as i32,
            THUMB_H as i32,
            screen_dc,
            x,
            y,
            src_w,
            src_h,
            SRCCOPY,
        );

        let result = if ok != 0 {
            let len = (THUMB_W * THUMB_H * 4) as usize;
            let mut bgra = vec![0u8; len];
            std::ptr::copy_nonoverlapping(bits as *const u8, bgra.as_mut_ptr(), len);
            bgra_to_render_image(bgra, THUMB_W, THUMB_H)
        } else {
            None
        };

        SelectObject(mem_dc, old_obj);
        DeleteObject(dib);
        DeleteDC(mem_dc);
        ReleaseDC(std::ptr::null_mut(), screen_dc);
        result
    }
}

#[cfg(windows)]
fn capture_window_thumb(
    hwnd: windows_sys::Win32::Foundation::HWND,
    rect: windows_sys::Win32::Foundation::RECT,
    screen_w: i32,
    screen_h: i32,
) -> Option<Arc<RenderImage>> {
    use windows_sys::Win32::{
        Graphics::Gdi::{
            CreateCompatibleBitmap, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject,
            GetDC, ReleaseDC, SelectObject, SetStretchBltMode, StretchBlt, BITMAPINFO,
            BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HALFTONE, SRCCOPY,
        },
        Storage::Xps::PrintWindow,
    };
    const PW_RENDERFULLCONTENT: u32 = 0x0000_0002;

    let src_w = (rect.right - rect.left).max(1);
    let src_h = (rect.bottom - rect.top).max(1);

    // Try PrintWindow(PW_RENDERFULLCONTENT) first so even covered windows show real previews.
    let printed = unsafe {
        let win_dc = GetDC(hwnd);
        if !win_dc.is_null() {
            let full_dc = CreateCompatibleDC(win_dc);
            let full_bmp = CreateCompatibleBitmap(win_dc, src_w, src_h);
            let thumb_dc = CreateCompatibleDC(win_dc);
            let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: THUMB_W as i32,
                    biHeight: -(THUMB_H as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    biSizeImage: 0,
                    biXPelsPerMeter: 0,
                    biYPelsPerMeter: 0,
                    biClrUsed: 0,
                    biClrImportant: 0,
                },
                bmiColors: [std::mem::zeroed(); 1],
            };
            let dib =
                CreateDIBSection(win_dc, &bmi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);

            let res = if !full_dc.is_null()
                && !full_bmp.is_null()
                && !thumb_dc.is_null()
                && !dib.is_null()
                && !bits.is_null()
            {
                let old_full = SelectObject(full_dc, full_bmp);
                let ok = PrintWindow(hwnd, full_dc, PW_RENDERFULLCONTENT);
                let img = if ok != 0 {
                    let old_thumb = SelectObject(thumb_dc, dib);
                    SetStretchBltMode(thumb_dc, HALFTONE);
                    let stretched = StretchBlt(
                        thumb_dc,
                        0,
                        0,
                        THUMB_W as i32,
                        THUMB_H as i32,
                        full_dc,
                        0,
                        0,
                        src_w,
                        src_h,
                        SRCCOPY,
                    );
                    SelectObject(thumb_dc, old_thumb);
                    if stretched != 0 {
                        let len = (THUMB_W * THUMB_H * 4) as usize;
                        let mut bgra = vec![0u8; len];
                        std::ptr::copy_nonoverlapping(bits as *const u8, bgra.as_mut_ptr(), len);
                        bgra_to_render_image(bgra, THUMB_W, THUMB_H)
                    } else {
                        None
                    }
                } else {
                    None
                };
                SelectObject(full_dc, old_full);
                img
            } else {
                None
            };

            if !dib.is_null() {
                DeleteObject(dib);
            }
            if !thumb_dc.is_null() {
                DeleteDC(thumb_dc);
            }
            if !full_bmp.is_null() {
                DeleteObject(full_bmp);
            }
            if !full_dc.is_null() {
                DeleteDC(full_dc);
            }
            ReleaseDC(hwnd, win_dc);
            res
        } else {
            None
        }
    };

    if printed.is_some() {
        return printed;
    }

    // Fallback: capture the window's on-screen region directly from the DWM desktop.
    let x1 = rect.left.clamp(0, screen_w);
    let y1 = rect.top.clamp(0, screen_h);
    let x2 = rect.right.clamp(0, screen_w);
    let y2 = rect.bottom.clamp(0, screen_h);
    capture_region_thumb(x1, y1, x2 - x1, y2 - y1)
}
