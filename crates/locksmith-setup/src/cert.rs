//! Trust of the sparse package's signing certificate (`LocalMachine\TrustedPeople`).

use std::path::Path;

use windows_sys::Win32::Security::Cryptography::{
    CERT_CLOSE_STORE_FORCE_FLAG, CERT_FIND_EXISTING, CERT_STORE_ADD_REPLACE_EXISTING, CERT_STORE_OPEN_EXISTING_FLAG,
    CERT_STORE_PROV_SYSTEM_W, CERT_STORE_READONLY_FLAG, CERT_SYSTEM_STORE_CURRENT_USER,
    CERT_SYSTEM_STORE_LOCAL_MACHINE, CertAddEncodedCertificateToStore, CertCloseStore, CertDeleteCertificateFromStore,
    CertFindCertificateInStore, CertFreeCertificateContext, CertOpenStore, PKCS_7_ASN_ENCODING, X509_ASN_ENCODING,
};

const ENCODING: u32 = X509_ASN_ENCODING | PKCS_7_ASN_ENCODING;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// DER bytes of a `.cer` file.
fn read_cer(file: &Path) -> std::io::Result<Vec<u8>> {
    std::fs::read(file)
}

fn open_store(machine: bool, read_only: bool) -> std::io::Result<*mut core::ffi::c_void> {
    let name = wide("TrustedPeople");
    let mut loc = if machine { CERT_SYSTEM_STORE_LOCAL_MACHINE } else { CERT_SYSTEM_STORE_CURRENT_USER };
    if read_only {
        // Without administrator rights a read-write open of the machine store is refused.
        loc |= CERT_STORE_READONLY_FLAG | CERT_STORE_OPEN_EXISTING_FLAG;
    }
    // SAFETY: NUL-terminated store name.
    let h = unsafe { CertOpenStore(CERT_STORE_PROV_SYSTEM_W, 0, 0, loc, name.as_ptr().cast()) };
    if h.is_null() { Err(std::io::Error::last_os_error()) } else { Ok(h) }
}

/// Whether the certificate in `file` is present in `LocalMachine\TrustedPeople`.
pub fn is_machine_trusted(file: &Path) -> bool {
    let Ok(der) = read_cer(file) else { return false };
    let Ok(store) = open_store(true, true) else { return false };
    let found = find(store, &der);
    // SAFETY: store opened above.
    unsafe { CertCloseStore(store, CERT_CLOSE_STORE_FORCE_FLAG) };
    found
}

fn find(store: *mut core::ffi::c_void, der: &[u8]) -> bool {
    use windows_sys::Win32::Security::Cryptography::{CERT_CONTEXT, CertCreateCertificateContext};
    // SAFETY: `der` is a valid encoded certificate.
    let probe: *const CERT_CONTEXT = unsafe { CertCreateCertificateContext(ENCODING, der.as_ptr(), der.len() as u32) };
    if probe.is_null() {
        return false;
    }
    // SAFETY: valid store and probe context; CERT_FIND_EXISTING compares by certificate content.
    let hit =
        unsafe { CertFindCertificateInStore(store, ENCODING, 0, CERT_FIND_EXISTING, probe.cast(), std::ptr::null()) };
    let found = !hit.is_null();
    // SAFETY: contexts returned by the calls above.
    unsafe {
        if found {
            CertFreeCertificateContext(hit);
        }
        CertFreeCertificateContext(probe);
    }
    found
}

/// Every release is signed with a fresh certificate named `CN=FileLocksmithRS`; trust given to an earlier
/// one must not outlive an upgrade.
fn remove_stale_same_subject(store: *mut core::ffi::c_void) {
    use windows_sys::Win32::Security::Cryptography::CERT_FIND_SUBJECT_STR_W;
    let subject = wide("CN=FileLocksmithRS");
    loop {
        // SAFETY: valid store; the subject string is NUL-terminated and outlives the call.
        let hit = unsafe {
            CertFindCertificateInStore(
                store,
                ENCODING,
                0,
                CERT_FIND_SUBJECT_STR_W,
                subject.as_ptr().cast(),
                std::ptr::null(),
            )
        };
        if hit.is_null() {
            return;
        }
        // SAFETY: deletes and frees the context returned above; stop if deletion fails to avoid spinning.
        if unsafe { CertDeleteCertificateFromStore(hit) } == 0 {
            return;
        }
    }
}

/// Runs elevated (`__machine-cert add|remove <file>`).
pub fn machine_trust(action: &str, file: &Path) -> std::io::Result<()> {
    let der = read_cer(file)?;
    let store = open_store(true, false)?;
    let result = match action {
        "add" => {
            remove_stale_same_subject(store);
            // SAFETY: valid store and DER bytes.
            let ok = unsafe {
                CertAddEncodedCertificateToStore(
                    store,
                    ENCODING,
                    der.as_ptr(),
                    der.len() as u32,
                    CERT_STORE_ADD_REPLACE_EXISTING,
                    std::ptr::null_mut(),
                )
            };
            if ok != 0 { Ok(()) } else { Err(std::io::Error::last_os_error()) }
        }
        "remove" => {
            use windows_sys::Win32::Security::Cryptography::CertCreateCertificateContext;
            // SAFETY: `der` is a valid encoded certificate.
            let probe = unsafe { CertCreateCertificateContext(ENCODING, der.as_ptr(), der.len() as u32) };
            if probe.is_null() {
                Err(std::io::Error::last_os_error())
            } else {
                // SAFETY: valid store and probe.
                let hit = unsafe {
                    CertFindCertificateInStore(store, ENCODING, 0, CERT_FIND_EXISTING, probe.cast(), std::ptr::null())
                };
                // SAFETY: the probe context is ours to free.
                unsafe { CertFreeCertificateContext(probe) };
                if hit.is_null() {
                    Ok(()) // nothing to remove
                } else {
                    // SAFETY: deletes and frees the found context.
                    let ok = unsafe { CertDeleteCertificateFromStore(hit) };
                    if ok != 0 { Ok(()) } else { Err(std::io::Error::last_os_error()) }
                }
            }
        }
        _ => Err(std::io::Error::other("unknown action")),
    };
    // SAFETY: store opened above.
    unsafe { CertCloseStore(store, CERT_CLOSE_STORE_FORCE_FLAG) };
    result
}
