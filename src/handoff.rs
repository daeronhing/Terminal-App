//! Windows "default terminal" support.
//!
//! When a console program (cmd.exe, a .bat file, a console app) starts without
//! a window, Windows' console host hands it to the console named in
//! `HKCU\Console\%%Startup\DelegationConsole`. Windows Terminal's OpenConsole
//! then hands the session to the terminal named in `DelegationTerminal` by
//! calling `ITerminalHandoff3::EstablishPtyHandoff` on that COM class.
//!
//! rterm registers itself as that terminal: this module is a COM local server
//! for `CLSID_RTERM`. Each hand-off gives us the session's pipes, which become
//! a new tab. The session then behaves like a ConPTY: VT text in and out, and
//! resizes go through the signal pipe.
//!
//! The console side (OpenConsole) and the COM proxy for the interface both come
//! from Windows Terminal, so Windows Terminal must stay installed.

#![allow(non_snake_case)] // COM method names come from the IDL

use std::borrow::Cow;
use std::ffi::c_void;
use std::fs::File;
use std::io::{self, Write};
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Foundation::{
    CLASS_E_NOAGGREGATION, DUPLICATE_SAME_ACCESS, DuplicateHandle, E_FAIL, E_POINTER, HANDLE, S_OK,
};
use windows::Win32::System::Com::{
    CLSCTX_LOCAL_SERVER, COINIT_MULTITHREADED, CoInitializeEx, CoRegisterClassObject, IClassFactory,
    IClassFactory_Impl, REGCLS_MULTIPLEUSE,
};
use windows::Win32::System::Pipes::CreatePipe;
use windows::Win32::System::Threading::GetCurrentProcess;
use windows_core::{BOOL, GUID, HRESULT, IUnknown, IUnknown_Vtbl, Interface, Ref, implement, interface};

/// rterm's terminal class, written to `DelegationTerminal`.
pub const CLSID_RTERM: GUID = GUID::from_u128(0xbef23892_a807_4334_a69a_565dc6892960);
/// Windows Terminal's OpenConsole (release build), written to `DelegationConsole`.
const CLSID_WT_CONSOLE: GUID = GUID::from_u128(0x2eaca947_7f5f_4cfa_ba87_8f7fbeefbe69);
/// "Let Windows decide".
const CLSID_DEFAULT: GUID = GUID::zeroed();

/// From microsoft/terminal `src/host/proxy/ITerminalHandoff.idl`.
#[repr(C)]
pub struct TerminalStartupInfo {
    title: *const u16, // BSTR
    icon_path: *const u16,
    icon_index: i32,
    x: u32,
    y: u32,
    x_size: u32,
    y_size: u32,
    x_count_chars: u32,
    y_count_chars: u32,
    fill_attribute: u32,
    flags: u32,
    show_window: u16,
}

#[interface("6F23DA90-15C5-4203-9DB0-64E73F1B1B00")]
unsafe trait ITerminalHandoff3: IUnknown {
    unsafe fn EstablishPtyHandoff(
        &self,
        input: *mut HANDLE,
        output: *mut HANDLE,
        signal: HANDLE,
        reference: HANDLE,
        server: HANDLE,
        client: HANDLE,
        startup: *const TerminalStartupInfo,
    ) -> HRESULT;
}

/// A console session handed to rterm.
pub struct Session {
    /// We write keyboard input here.
    pub input: File,
    /// We read the program's VT output here; it ends when the program exits.
    pub output: File,
    signal: File,
    /// Keeps the console alive until we're set up; dropped after the first resize.
    reference: Option<OwnedHandle>,
    client: OwnedHandle,
    pub title: String,
}

impl Session {
    /// Splits the session into the part the pane keeps (input sender, resize)
    /// and the output pipe for the reader thread.
    pub fn connect(mut self, cols: u16, rows: u16) -> (Conn, File) {
        let (tx, rx) = channel::<Cow<'static, [u8]>>();
        let mut input = self.input;
        std::thread::Builder::new()
            .name("handoff-input".into())
            .spawn(move || {
                for bytes in rx {
                    if input.write_all(&bytes).is_err() {
                        break;
                    }
                }
            })
            .ok();
        let conn = Conn { tx, signal: self.signal, _client: self.client };
        conn.resize(cols, rows);
        // Like Windows Terminal: once sized, let the console exit with its last client.
        self.reference.take();
        (conn, self.output)
    }
}

/// The pane's handle on a handed-off session. Dropping it closes the session.
pub struct Conn {
    tx: Sender<Cow<'static, [u8]>>,
    signal: File,
    _client: OwnedHandle,
}

impl Conn {
    pub fn write(&self, bytes: Cow<'static, [u8]>) {
        let _ = self.tx.send(bytes);
    }

    /// Same packet `ResizePseudoConsole` sends: PTY_SIGNAL_RESIZE_WINDOW (8), columns, rows.
    pub fn resize(&self, cols: u16, rows: u16) {
        let mut packet = [0u8; 6];
        for (i, v) in [8u16, cols, rows].into_iter().enumerate() {
            packet[i * 2..i * 2 + 2].copy_from_slice(&v.to_le_bytes());
        }
        let _ = (&self.signal).write_all(&packet);
    }
}

struct Sink {
    tx: Mutex<Sender<Session>>,
}

/// Set by the app so a new session wakes the UI.
pub static UI: OnceLock<egui::Context> = OnceLock::new();

#[implement(ITerminalHandoff3)]
struct Handoff(&'static Sink);

impl ITerminalHandoff3_Impl for Handoff_Impl {
    unsafe fn EstablishPtyHandoff(
        &self,
        input: *mut HANDLE,
        output: *mut HANDLE,
        signal: HANDLE,
        reference: HANDLE,
        _server: HANDLE,
        client: HANDLE,
        startup: *const TerminalStartupInfo,
    ) -> HRESULT {
        if input.is_null() || output.is_null() {
            return E_POINTER;
        }
        match unsafe { establish(self.0, signal, reference, client, startup) } {
            Ok((ours_in, ours_out)) => {
                unsafe {
                    *input = ours_in;
                    *output = ours_out;
                }
                S_OK
            }
            Err(e) => e.code(),
        }
    }
}

/// Copies the handles we keep (COM closes the originals after the call), makes
/// the input/output pipes and queues the session for the UI. Returns the pipe
/// ends that go back to the console.
unsafe fn establish(
    sink: &Sink,
    signal: HANDLE,
    reference: HANDLE,
    client: HANDLE,
    startup: *const TerminalStartupInfo,
) -> windows_core::Result<(HANDLE, HANDLE)> {
    let dup = |h: HANDLE| -> windows_core::Result<OwnedHandle> {
        let mut out = HANDLE::default();
        unsafe {
            let me = GetCurrentProcess();
            DuplicateHandle(me, h, me, &mut out, 0, false, DUPLICATE_SAME_ACCESS)?;
            Ok(OwnedHandle::from_raw_handle(out.0))
        }
    };
    let signal = File::from(dup(signal)?);
    let reference = dup(reference)?;
    let client = dup(client)?;

    let (mut in_read, mut in_write) = (HANDLE::default(), HANDLE::default());
    let (mut out_read, mut out_write) = (HANDLE::default(), HANDLE::default());
    unsafe {
        CreatePipe(&mut in_read, &mut in_write, None, 0)?;
        CreatePipe(&mut out_read, &mut out_write, None, 0)?;
    }
    let title = unsafe { startup.as_ref() }
        .filter(|s| !s.title.is_null())
        .map(|s| unsafe { wide_to_string(s.title) })
        .unwrap_or_default();
    let session = Session {
        input: unsafe { File::from_raw_handle(in_write.0) },
        output: unsafe { File::from_raw_handle(out_read.0) },
        signal,
        reference: Some(reference),
        client,
        title,
    };
    let sent = sink.tx.lock().map(|tx| tx.send(session).is_ok()).unwrap_or(false);
    if !sent {
        // The UI is gone. Our ends were moved into the dropped session and closed.
        return Err(E_FAIL.into());
    }
    if let Some(ctx) = UI.get() {
        ctx.request_repaint();
    }
    // These two go to the console; COM takes ownership and closes our copies.
    Ok((in_read, out_write))
}

unsafe fn wide_to_string(p: *const u16) -> String {
    let mut len = 0;
    while unsafe { *p.add(len) } != 0 {
        len += 1;
    }
    String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(p, len) })
}

#[implement(IClassFactory)]
struct Factory(&'static Sink);

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(
        &self,
        outer: Ref<'_, IUnknown>,
        iid: *const GUID,
        object: *mut *mut c_void,
    ) -> windows_core::Result<()> {
        if object.is_null() {
            return Err(E_POINTER.into());
        }
        unsafe { *object = std::ptr::null_mut() };
        if outer.is_some() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let unknown: IUnknown = Handoff(self.0).into();
        unsafe { unknown.query(iid, object).ok() }
    }

    fn LockServer(&self, _lock: BOOL) -> windows_core::Result<()> {
        Ok(())
    }
}

/// Registers rterm's terminal class for this process, so hand-offs open as new
/// tabs here. Safe to call when rterm isn't the default: nothing will call it.
pub fn serve() -> Receiver<Session> {
    let (tx, rx) = channel();
    let sink: &'static Sink = Box::leak(Box::new(Sink { tx: Mutex::new(tx) }));
    std::thread::Builder::new()
        .name("handoff-com".into())
        .spawn(move || unsafe {
            if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
                return;
            }
            let factory: IClassFactory = Factory(sink).into();
            if CoRegisterClassObject(&CLSID_RTERM, &factory, CLSCTX_LOCAL_SERVER, REGCLS_MULTIPLEUSE).is_ok() {
                // COM calls arrive on its own threads; keep the class object alive.
                loop {
                    std::thread::park();
                }
            }
        })
        .ok();
    rx
}

// ---------- registry switch ----------

use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ};

const STARTUP: &str = r"Console\%%Startup";

fn guid_str(g: &GUID) -> String {
    format!("{{{g:?}}}")
}

fn class_key() -> String {
    format!(r"Software\Classes\CLSID\{}", guid_str(&CLSID_RTERM))
}

/// Windows Terminal's console component is installed (rterm needs it).
pub fn console_available() -> bool {
    RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(format!(r"SOFTWARE\Classes\PackagedCom\ClassIndex\{}", guid_str(&CLSID_WT_CONSOLE)))
        .is_ok()
}

/// rterm is the default terminal right now.
pub fn is_default() -> bool {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(STARTUP)
        .and_then(|k| k.get_value::<String, _>("DelegationTerminal"))
        .is_ok_and(|v| v.eq_ignore_ascii_case(&guid_str(&CLSID_RTERM)))
}

/// Makes rterm the default terminal (or hands the choice back to Windows).
pub fn set_default(on: bool) -> io::Result<()> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (startup, _) = hkcu.create_subkey(STARTUP)?;
    if on {
        if !console_available() {
            return Err(io::Error::other("Windows Terminal is needed: install it from the Microsoft Store"));
        }
        register_class()?;
        startup.set_value("DelegationConsole", &guid_str(&CLSID_WT_CONSOLE))?;
        startup.set_value("DelegationTerminal", &guid_str(&CLSID_RTERM))?;
    } else {
        if is_default() {
            startup.set_value("DelegationConsole", &guid_str(&CLSID_DEFAULT))?;
            startup.set_value("DelegationTerminal", &guid_str(&CLSID_DEFAULT))?;
        }
        let _ = hkcu.delete_subkey_all(class_key());
    }
    Ok(())
}

/// Points COM at this exe (`LocalServer32`; COM adds `-Embedding` when it starts us).
fn register_class() -> io::Result<()> {
    let exe = std::env::current_exe()?;
    let (class, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(class_key())?;
    class.set_value("", &"rterm terminal")?;
    let (server, _) = class.create_subkey("LocalServer32")?;
    server.set_value("", &format!("\"{}\"", exe.display()))?;
    Ok(())
}

/// If rterm is the default but its registered exe is gone (moved or reinstalled), repoint it here.
pub fn repair() {
    if !is_default() {
        return;
    }
    let path = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(format!(r"{}\LocalServer32", class_key()), KEY_READ)
        .and_then(|k| k.get_value::<String, _>(""))
        .map(|s| s.trim_matches('"').to_string());
    let missing = path.map(|p| !std::path::Path::new(&p).exists()).unwrap_or(true);
    if missing {
        let _ = register_class();
    }
}
