use crate::{Error, Serial};

// Anser's server and desktop may be separate processes talking to the same USB device.
// Both claims are nonblocking and the OS releases them when the owning process exits.
#[cfg(unix)]
#[derive(Debug)]
pub(super) struct Claim(std::fs::File);

#[cfg(unix)]
impl Drop for Claim {
    fn drop(&mut self) {
        // A concurrent fork can inherit the open file description until exec.
        // Release the lock at playback completion even while that descriptor exists.
        let _ = self.0.unlock();
    }
}

#[cfg(unix)]
pub(super) fn acquire(serial: Serial) -> Result<Claim, Error> {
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
    Ok(Claim(file))
}

#[cfg(all(unix, test))]
mod tests {
    use super::*;

    #[test]
    fn completed_playback_releases_the_lock_while_a_child_still_has_the_descriptor() {
        let serial = crate::tests::test_serial();
        let owner = acquire(serial).unwrap();
        // A descriptor inherited between fork and exec references the same open file
        // description as a duplicate in this process.
        let _inherited = owner.0.try_clone().unwrap();
        assert_eq!(acquire(serial).unwrap_err(), Error::Busy);
        drop(owner);
        acquire(serial).unwrap();
    }
}

#[cfg(windows)]
pub(super) fn acquire(serial: Serial) -> Result<std::os::windows::io::OwnedHandle, Error> {
    use std::os::windows::io::{FromRawHandle, OwnedHandle};
    use windows_sys::Win32::Foundation::{
        ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, ERROR_SUCCESS, GetLastError, SetLastError,
    };
    use windows_sys::Win32::System::Threading::{
        CreateMutexExW, OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE,
    };

    // Object lifetime is the claim. Closing the last handle frees the name even if a
    // service or desktop process exits in the middle of an effect.
    let name: Vec<u16> = format!("Global\\AnserBlink1-{serial}\0")
        .encode_utf16()
        .collect();
    // SAFETY: name is a live NUL-terminated UTF-16 buffer. A null security descriptor
    // selects default security and the returned non-null handle is owned by this caller.
    // Request only the standard synchronization right. CreateMutexW requests all
    // rights when opening an existing mutex under a different account.
    let handle = unsafe {
        SetLastError(ERROR_SUCCESS);
        CreateMutexExW(
            std::ptr::null(),
            name.as_ptr(),
            0,
            SYNCHRONIZATION_SYNCHRONIZE,
        )
    };
    // SAFETY: read the thread's last-error value before any other Windows API call.
    let status = unsafe { GetLastError() };
    if handle.is_null() {
        if status == ERROR_ACCESS_DENIED {
            // A service's DACL may deny even synchronization. OpenMutexW cannot create
            // an object, so a missing name still reports an unavailable namespace.
            // SAFETY: name remains live and terminated. A non-null probe owns one handle.
            let probe = unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, 0, name.as_ptr()) };
            if !probe.is_null() {
                // SAFETY: this function owns the valid probe handle.
                drop(unsafe { OwnedHandle::from_raw_handle(probe) });
                return Err(Error::Busy);
            }
            // SAFETY: read the error immediately after the failed probe.
            if unsafe { GetLastError() } == ERROR_ACCESS_DENIED {
                return Err(Error::Busy);
            }
        }
        return Err(Error::Unavailable);
    }
    // SAFETY: CreateMutexExW transferred one valid handle, now owned exclusively by guard.
    let guard = unsafe { OwnedHandle::from_raw_handle(handle) };
    if status == ERROR_ALREADY_EXISTS {
        Err(Error::Busy)
    } else {
        Ok(guard)
    }
}
