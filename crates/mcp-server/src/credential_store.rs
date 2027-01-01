use std::{ffi::c_void, ptr};
use windows_sys::Win32::Security::Credentials::{
    CRED_TYPE_GENERIC, CREDENTIALW, CredFree, CredReadW,
};

pub const MCP_CREDENTIAL_TARGET: &str = "OpenAgentOS/MCP/HTTP";

pub fn read_mcp_token() -> Result<String, String> {
    let target: Vec<u16> = MCP_CREDENTIAL_TARGET
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let mut credential: *mut CREDENTIALW = ptr::null_mut();
    let success = unsafe { CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut credential) };
    if success == 0 {
        return Err(format!(
            "Credential Manager read failed: {}",
            std::io::Error::last_os_error()
        ));
    }
    if credential.is_null() {
        return Err("Credential Manager returned a null credential".into());
    }
    let result = unsafe {
        let item = &*credential;
        if item.CredentialBlob.is_null() || item.CredentialBlobSize == 0 {
            Err("Credential Manager returned an empty token".to_string())
        } else {
            let bytes =
                std::slice::from_raw_parts(item.CredentialBlob, item.CredentialBlobSize as usize);
            String::from_utf8(bytes.to_vec())
                .map_err(|_| "Credential is not valid UTF-8".to_string())
        }
    };
    unsafe { CredFree(credential as *const c_void) };
    result
}

pub fn create_mcp_token(token: &str) -> Result<(), String> {
    use windows_sys::Win32::Security::Credentials::{CRED_PERSIST_LOCAL_MACHINE, CredWriteW};
    if token.len() < 32 || !token.is_ascii() {
        return Err("Invalid MCP token".into());
    }
    let target: Vec<u16> = MCP_CREDENTIAL_TARGET
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let mut existing: *mut CREDENTIALW = ptr::null_mut();
    let found = unsafe { CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut existing) };
    if found != 0 {
        unsafe { CredFree(existing as *const c_void) };
        return Err("MCP credential already exists".into());
    }
    let error = std::io::Error::last_os_error();
    if error.raw_os_error() != Some(1168) {
        return Err(format!("Credential lookup failed: {error}"));
    }
    let mut bytes = token.as_bytes().to_vec();
    let mut credential = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: target.as_ptr() as *mut u16,
        CredentialBlobSize: bytes.len() as u32,
        CredentialBlob: bytes.as_mut_ptr(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        ..Default::default()
    };
    let result = unsafe { CredWriteW(&mut credential, 0) };
    bytes.fill(0);
    if result == 0 {
        return Err(format!(
            "Credential write failed: {}",
            std::io::Error::last_os_error()
        ));
    }
    Ok(())
}
