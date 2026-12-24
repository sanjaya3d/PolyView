//! File Explorer thumbnail handler. It asks Polyview.exe to draw the picture,
//! so a damaged model can crash that process but never Explorer.
#![cfg(windows)]
#![allow(non_snake_case)]

use std::ffi::c_void;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{
    CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_FAIL, E_POINTER, HMODULE, S_FALSE,
};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateDIBSection, DIB_RGB_COLORS, HBITMAP,
};
use windows::Win32::System::Com::{IClassFactory, IClassFactory_Impl};
use windows::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
    GetModuleFileNameW, GetModuleHandleExW,
};
use windows::Win32::UI::Shell::PropertiesSystem::{
    IInitializeWithFile, IInitializeWithFile_Impl,
};
use windows::Win32::UI::Shell::{
    IThumbnailProvider, IThumbnailProvider_Impl, WTS_ALPHATYPE, WTSAT_ARGB,
};
use windows_core::{BOOL, GUID, HRESULT, IUnknown, Interface, PCWSTR, Ref, implement};

/// Must match the installer script.
const CLSID: GUID = GUID::from_u128(0x7b1f4c2e_9a63_4d0e_8c35_2f6e1a9b4d71);
const MAX_FILE: u64 = 200 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(20);
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Live COM objects, so Windows knows when the DLL may be unloaded.
static OBJECTS: AtomicU32 = AtomicU32::new(0);
static COUNTER: AtomicU32 = AtomicU32::new(0);

struct Alive;
impl Alive {
    fn new() -> Self {
        OBJECTS.fetch_add(1, Ordering::SeqCst);
        Alive
    }
}
impl Drop for Alive {
    fn drop(&mut self) {
        OBJECTS.fetch_sub(1, Ordering::SeqCst);
    }
}

#[implement(IThumbnailProvider, IInitializeWithFile)]
struct Provider {
    path: Mutex<Option<PathBuf>>,
    _alive: Alive,
}

impl IInitializeWithFile_Impl for Provider_Impl {
    fn Initialize(&self, path: &PCWSTR, _mode: u32) -> windows_core::Result<()> {
        if path.is_null() {
            return Err(E_POINTER.into());
        }
        // SAFETY: Explorer passes a valid, zero terminated string.
        let wide = unsafe { path.as_wide() };
        *self.path.lock().map_err(|_| E_FAIL)? =
            Some(PathBuf::from(std::ffi::OsString::from_wide(wide)));
        Ok(())
    }
}

impl IThumbnailProvider_Impl for Provider_Impl {
    fn GetThumbnail(
        &self,
        size: u32,
        bitmap: *mut HBITMAP,
        alpha: *mut WTS_ALPHATYPE,
    ) -> windows_core::Result<()> {
        if bitmap.is_null() || alpha.is_null() {
            return Err(E_POINTER.into());
        }
        let path = self.path.lock().map_err(|_| E_FAIL)?.clone().ok_or(E_FAIL)?;
        let (width, height, pixels) = render(&path, size).ok_or(E_FAIL)?;

        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                // Negative height means the first row is the top one.
                biHeight: -(height as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        // SAFETY: the bitmap holds width * height * 4 bytes, the length of `pixels`,
        // and the out pointers were checked above.
        unsafe {
            let handle = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
            std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits.cast::<u8>(), pixels.len());
            *bitmap = handle;
            *alpha = WTSAT_ARGB;
        }
        Ok(())
    }
}

/// Polyview.exe sits next to this DLL.
fn viewer() -> Option<PathBuf> {
    let mut module = HMODULE::default();
    let mut buffer = [0u16; 32768];
    // SAFETY: the address belongs to this DLL and the buffer length is passed along.
    let length = unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            PCWSTR(viewer as *const () as *const u16),
            &mut module,
        )
        .ok()?;
        GetModuleFileNameW(Some(module), &mut buffer) as usize
    };
    let dll = PathBuf::from(std::ffi::OsString::from_wide(&buffer[..length]));
    Some(dll.parent()?.join("Polyview.exe"))
}

fn render(path: &Path, size: u32) -> Option<(u32, u32, Vec<u8>)> {
    if std::fs::metadata(path).ok()?.len() > MAX_FILE {
        return None;
    }
    let output = std::env::temp_dir().join(format!(
        "polyview-thumb-{}-{}.bin",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::SeqCst)
    ));
    let mut child = Command::new(viewer()?)
        .arg("--thumbnail")
        .arg(path)
        .arg(&output)
        .arg(size.to_string())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .ok()?;
    let started = Instant::now();
    let finished = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.success(),
            Ok(None) if started.elapsed() < TIMEOUT => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break false;
            }
        }
    };
    let data = finished.then(|| std::fs::read(&output).ok()).flatten();
    let _ = std::fs::remove_file(&output);
    let data = data?;

    if data.get(..4)? != b"PVTH" {
        return None;
    }
    let number = |at: usize| Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?));
    let (width, height) = (number(4)?, number(8)?);
    let length = (width as usize).checked_mul(height as usize)?.checked_mul(4)?;
    if width == 0 || height == 0 || width > 1024 || height > 1024 || data.len() != 12 + length {
        return None;
    }
    Some((width, height, data[12..].to_vec()))
}

#[implement(IClassFactory)]
struct Factory;

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(
        &self,
        outer: Ref<IUnknown>,
        iid: *const GUID,
        object: *mut *mut c_void,
    ) -> windows_core::Result<()> {
        if !outer.is_null() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let provider: IUnknown = Provider {
            path: Mutex::new(None),
            _alive: Alive::new(),
        }
        .into();
        // SAFETY: COM passes valid pointers to the interface id and result.
        unsafe { provider.query(iid, object).ok() }
    }

    fn LockServer(&self, lock: BOOL) -> windows_core::Result<()> {
        if lock.as_bool() {
            OBJECTS.fetch_add(1, Ordering::SeqCst);
        } else {
            OBJECTS.fetch_sub(1, Ordering::SeqCst);
        }
        Ok(())
    }
}

/// # Safety
/// Called by COM with valid pointers.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllGetClassObject(
    class: *const GUID,
    iid: *const GUID,
    object: *mut *mut c_void,
) -> HRESULT {
    if class.is_null() || iid.is_null() || object.is_null() {
        return E_POINTER;
    }
    // SAFETY: checked for null, and COM guarantees they are readable.
    unsafe {
        if *class != CLSID {
            return CLASS_E_CLASSNOTAVAILABLE;
        }
        let factory: IClassFactory = Factory.into();
        factory.query(iid, object)
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    if OBJECTS.load(Ordering::SeqCst) == 0 {
        windows_core::HRESULT(0)
    } else {
        S_FALSE
    }
}
