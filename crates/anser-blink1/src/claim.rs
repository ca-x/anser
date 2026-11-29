use crate::{Error, Serial};

// Anser's server and desktop may be separate processes talking to the same USB device.
// Both claims are nonblocking and the OS releases them when the owning process exits.
#[cfg(unix)]
pub(super) fn acquire(serial: Serial) -> Result<std::fs::File, Error> {
    use std::fs::{File, OpenOptions, Permissions, TryLockError};
    use std::io::{self, ErrorKind};
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
    use std::path::Path;

    // A fixed host directory lets services and desktop sessions with different users and
    // TMPDIRs cooperate. Keep the empty inode after unlock so a new opener locks the same file.
    let path = Path::new("/tmp").join(format!("anser-blink1-{serial}.lock"));
    let open = || -> io::Result<File> {
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o444)
            .open(&path)
        {
            Ok(file) => {
                file.set_permissions(Permissions::from_mode(0o444))?;
                Ok(file)
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
                .open(&path),
            Err(e) => Err(e),
        }
    };
    let file = open().map_err(|_| Error::Unavailable)?;
    let metadata = file.metadata().map_err(|_| Error::Unavailable)?;
    if !metadata.is_file() || metadata.nlink() != 1 || metadata.len() != 0 {
        return Err(Error::Unavailable);
    }
    file.try_lock().map_err(|e| match e {
        TryLockError::WouldBlock => Error::Busy,
        TryLockError::Error(_) => Error::Unavailable,
    })?;
    Ok(file)
}

#[cfg(windows)]
pub(super) fn acquire(serial: Serial) -> Result<std::os::windows::io::OwnedHandle, Error> {
    use std::os::windows::io::{FromRawHandle, OwnedHandle};
    use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
    use windows_sys::Win32::System::Threading::CreateMutexW;

    // Object lifetime is the claim. Closing the last handle frees the name even if a
    // service or desktop process exits in the middle of an effect.
    let name: Vec<u16> = format!("Global\\AnserBlink1-{serial}\0")
        .encode_utf16()
        .collect();
    // SAFETY: name is a live NUL-terminated UTF-16 buffer. A null security descriptor
    // selects default security and the returned non-null handle is owned by this caller.
    let handle = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
    if handle.is_null() {
        return Err(Error::Unavailable);
    }
    // SAFETY: Read the thread's last-error value before any other Windows API call.
    let existing = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    // SAFETY: CreateMutexW transferred one valid handle, now owned exclusively by guard.
    let guard = unsafe { OwnedHandle::from_raw_handle(handle) };
    if existing {
        Err(Error::Busy)
    } else {
        Ok(guard)
    }
}
