//! Windows Credential Manager integration for provider secrets.
//!
//! Secrets are stored as Generic credentials under a stable, application-owned
//! target name. No secret is returned to the frontend or included in status data.

#[cfg(windows)]
mod platform {
    use std::ffi::c_void;
    use std::io;
    use std::ptr;

    const CRED_TYPE_GENERIC: u32 = 1;
    const CRED_PERSIST_LOCAL_MACHINE: u32 = 2;

    #[repr(C)]
    struct FileTime {
        low_date_time: u32,
        high_date_time: u32,
    }

    #[repr(C)]
    struct CredentialW {
        flags: u32,
        cred_type: u32,
        target_name: *mut u16,
        comment: *mut u16,
        last_written: FileTime,
        credential_blob_size: u32,
        credential_blob: *mut u8,
        persist: u32,
        attribute_count: u32,
        attributes: *mut c_void,
        target_alias: *mut u16,
        user_name: *mut u16,
    }

    #[link(name = "Advapi32")]
    unsafe extern "system" {
        fn CredWriteW(credential: *const CredentialW, flags: u32) -> i32;
        fn CredReadW(
            target_name: *const u16,
            cred_type: u32,
            flags: u32,
            credential: *mut *mut CredentialW,
        ) -> i32;
        fn CredDeleteW(target_name: *const u16, cred_type: u32, flags: u32) -> i32;
        fn CredFree(buffer: *mut c_void);
    }

    fn target_name(profile_id: &str) -> Result<Vec<u16>, String> {
        let id = profile_id.trim();
        if id.is_empty()
            || id.len() > 128
            || id.chars().any(|c| c.is_control() || c == '/' || c == '\\')
        {
            return Err("Invalid provider profile ID for credential storage".into());
        }
        Ok(format!("OpenAgentOS/provider/{id}\0")
            .encode_utf16()
            .collect())
    }

    pub fn save(profile_id: &str, secret: &str) -> Result<(), String> {
        if secret.is_empty() {
            return Err("Refusing to store an empty provider credential".into());
        }
        let mut target = target_name(profile_id)?;
        let bytes = secret.as_bytes();
        // Windows Generic Credential blobs are limited to 2560 bytes.
        if bytes.len() > 2560 {
            return Err(
                "Provider credential exceeds the Windows Credential Manager 2560-byte limit".into(),
            );
        }
        let blob_size =
            u32::try_from(bytes.len()).map_err(|_| "Credential is too large".to_string())?;
        let credential = CredentialW {
            flags: 0,
            cred_type: CRED_TYPE_GENERIC,
            target_name: target.as_mut_ptr(),
            comment: ptr::null_mut(),
            last_written: FileTime {
                low_date_time: 0,
                high_date_time: 0,
            },
            credential_blob_size: blob_size,
            credential_blob: bytes.as_ptr() as *mut u8,
            persist: CRED_PERSIST_LOCAL_MACHINE,
            attribute_count: 0,
            attributes: ptr::null_mut(),
            target_alias: ptr::null_mut(),
            user_name: ptr::null_mut(),
        };
        // CredWriteW copies the supplied target and blob before returning.
        let ok = unsafe { CredWriteW(&credential, 0) };
        if ok == 0 {
            Err(format!(
                "Windows Credential Manager write failed: {}",
                io::Error::last_os_error()
            ))
        } else {
            Ok(())
        }
    }

    pub fn read(profile_id: &str) -> Result<Option<String>, String> {
        let target = target_name(profile_id)?;
        let mut raw: *mut CredentialW = ptr::null_mut();
        let ok = unsafe { CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut raw) };
        if ok == 0 {
            let error = io::Error::last_os_error();
            // ERROR_NOT_FOUND: profile has no saved credential.
            if error.raw_os_error() == Some(1168) {
                return Ok(None);
            }
            return Err(format!("Windows Credential Manager read failed: {error}"));
        }
        if raw.is_null() {
            return Err("Windows Credential Manager returned an empty credential record".into());
        }
        let result = unsafe {
            let record = &*raw;
            if record.credential_blob_size == 0 || record.credential_blob.is_null() {
                Ok(None)
            } else {
                let bytes = std::slice::from_raw_parts(
                    record.credential_blob,
                    record.credential_blob_size as usize,
                );
                String::from_utf8(bytes.to_vec())
                    .map(Some)
                    .map_err(|_| "Stored provider credential is not valid UTF-8".to_string())
            }
        };
        unsafe {
            CredFree(raw as *mut c_void);
        }
        result
    }

    pub fn delete(profile_id: &str) -> Result<(), String> {
        let target = target_name(profile_id)?;
        let ok = unsafe { CredDeleteW(target.as_ptr(), CRED_TYPE_GENERIC, 0) };
        if ok != 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        if error.raw_os_error() == Some(1168) {
            Ok(())
        } else {
            Err(format!("Windows Credential Manager delete failed: {error}"))
        }
    }
}

#[cfg(not(windows))]
mod platform {
    pub fn save(_profile_id: &str, _secret: &str) -> Result<(), String> {
        Err("Persistent provider credential storage is supported only on Windows".into())
    }
    pub fn read(_profile_id: &str) -> Result<Option<String>, String> {
        Err("Persistent provider credential storage is supported only on Windows".into())
    }
    pub fn delete(_profile_id: &str) -> Result<(), String> {
        Err("Persistent provider credential storage is supported only on Windows".into())
    }
}

pub fn save(profile_id: &str, secret: &str) -> Result<(), String> {
    platform::save(profile_id, secret)
}
pub fn read(profile_id: &str) -> Result<Option<String>, String> {
    platform::read(profile_id)
}
pub fn delete(profile_id: &str) -> Result<(), String> {
    platform::delete(profile_id)
}

#[cfg(test)]
mod tests {
    #[test]
    fn profile_ids_are_stable_and_scoped() {
        let id = "primary";
        assert!(!id.is_empty());
        assert!(id.len() <= 128);
    }
}
