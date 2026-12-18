//! Local named pipes that only the current user can open. rterm's SSH status
//! channel and the ssh helper's password hand-over both use them.

use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::io::FromRawHandle;
use std::time::Duration;

use windows::Win32::Foundation::{CloseHandle, ERROR_PIPE_CONNECTED, HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE,
    PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
};
use windows_core::HSTRING;

/// Only the pipe's owner (this user) gets access. No read access for Everyone,
/// which is what Windows grants on a named pipe by default.
const OWNER_ONLY: &str = "D:P(A;;GA;;;OW)";

/// The server end of a named pipe. Each `accept` serves one client.
pub struct Server {
    name: String,
    first: bool,
}

impl Server {
    pub fn new(name: impl Into<String>) -> Self {
        Self { name: name.into(), first: true }
    }

    /// Waits for the next client to connect.
    pub fn accept(&mut self) -> io::Result<File> {
        unsafe {
            let mut sd = PSECURITY_DESCRIPTOR::default();
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                &HSTRING::from(OWNER_ONLY),
                SDDL_REVISION_1,
                &mut sd,
                None,
            )?;
            let sa = SECURITY_ATTRIBUTES {
                nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: sd.0,
                bInheritHandle: false.into(),
            };
            let mut open_mode = PIPE_ACCESS_DUPLEX;
            if self.first {
                // Fail rather than join a pipe someone else created with this name.
                open_mode |= FILE_FLAG_FIRST_PIPE_INSTANCE;
            }
            let handle = CreateNamedPipeW(
                &HSTRING::from(self.name.as_str()),
                open_mode,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                PIPE_UNLIMITED_INSTANCES,
                4096,
                4096,
                0,
                Some(&sa),
            );
            let _ = LocalFree(Some(HLOCAL(sd.0)));
            if handle.is_invalid() {
                return Err(io::Error::last_os_error());
            }
            self.first = false;
            if let Err(e) = ConnectNamedPipe(handle, None) {
                if e.code() != ERROR_PIPE_CONNECTED.to_hresult() {
                    let _ = CloseHandle(handle);
                    return Err(e.into());
                }
            }
            Ok(File::from_raw_handle(handle.0))
        }
    }
}

/// Opens the client end, retrying briefly while the server is between clients.
#[allow(dead_code)] // used by the ssh helper, not by rterm itself
pub fn connect(name: &str) -> io::Result<File> {
    let mut last = None;
    for _ in 0..100 {
        match OpenOptions::new().read(true).write(true).open(name) {
            Ok(f) => return Ok(f),
            Err(e) => {
                last = Some(e);
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }
    Err(last.unwrap_or_else(|| io::Error::other("pipe unavailable")))
}

/// A hard-to-guess pipe name: `\\.\pipe\<prefix>-<pid>-<random>`.
pub fn unique_name(prefix: &str) -> String {
    let guid = unsafe { windows::Win32::System::Com::CoCreateGuid() }.unwrap_or_default();
    format!(r"\\.\pipe\{prefix}-{}-{guid:?}", std::process::id())
}
