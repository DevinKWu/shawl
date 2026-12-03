//! Small shared helpers for native Unix service registration.
use crate::cli::CommonOpts;
use std::{
    ffi::CString,
    fs::{self, DirBuilder, OpenOptions},
    io::{self, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
    path::Path,
    ptr,
    sync::atomic::{AtomicU64, Ordering},
};
#[cfg(any(target_os = "macos", test))]
use std::{ffi::OsStr, os::unix::ffi::OsStrExt, path::PathBuf};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope<'a> {
    User,
    System(&'a str),
}

fn valid_user(name: &str) -> bool {
    let mut bytes = name.bytes();
    matches!(bytes.next(), Some(b) if b.is_ascii_alphabetic() || b == b'_')
        && bytes.all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

/// Run a reentrant passwd lookup and read the record while its strings,
/// which borrow the scratch buffer, are still valid.
fn with_passwd<T>(
    mut lookup: impl FnMut(&mut libc::passwd, &mut [u8], &mut *mut libc::passwd) -> libc::c_int,
    read: impl FnOnce(&libc::passwd) -> Result<T>,
) -> Result<Option<T>> {
    const MAX_BUFFER: usize = 1 << 20;
    // SAFETY: passwd is a plain C struct; all-zero (null pointers) is a valid value.
    let mut entry: libc::passwd = unsafe { std::mem::zeroed() };
    let mut buffer = vec![0u8; 1024];
    loop {
        let mut found = ptr::null_mut();
        let status = lookup(&mut entry, &mut buffer, &mut found);
        if status == libc::ERANGE && buffer.len() < MAX_BUFFER {
            buffer.resize(buffer.len() * 2, 0);
            continue;
        }
        // Some NSS backends report a missing account as an error instead of a null result.
        if matches!(status, libc::ENOENT | libc::ESRCH) {
            return Ok(None);
        }
        if status != 0 {
            return Err(io::Error::from_raw_os_error(status).into());
        }
        if found.is_null() {
            return Ok(None);
        }
        return read(&entry).map(Some);
    }
}

/// Resolve an account name to its UID without spawning external programs.
pub fn account_uid(name: &str) -> Result<Option<u32>> {
    let name = CString::new(name)?;
    with_passwd(
        // SAFETY: every pointer refers to live, writable memory for the duration of the call.
        |entry, buffer, found| unsafe {
            libc::getpwnam_r(name.as_ptr(), entry, buffer.as_mut_ptr().cast(), buffer.len(), found)
        },
        |entry| Ok(entry.pw_uid),
    )
}

/// Resolve the home directory recorded for a UID in the account database.
#[cfg(any(target_os = "macos", test))]
pub fn account_home(uid: u32) -> Result<Option<PathBuf>> {
    with_passwd(
        // SAFETY: every pointer refers to live, writable memory for the duration of the call.
        |entry, buffer, found| unsafe { libc::getpwuid_r(uid, entry, buffer.as_mut_ptr().cast(), buffer.len(), found) },
        |entry| {
            if entry.pw_dir.is_null() {
                return Err("The account has no home directory".into());
            }
            // SAFETY: a non-null pw_dir is a NUL-terminated string inside the live buffer.
            let directory = unsafe { std::ffi::CStr::from_ptr(entry.pw_dir) };
            Ok(PathBuf::from(OsStr::from_bytes(directory.to_bytes())))
        },
    )
}

pub fn current_uid() -> u32 {
    // SAFETY: geteuid has no preconditions and cannot fail.
    unsafe { libc::geteuid() }
}

pub fn scope(opts: &CommonOpts) -> Result<Scope<'_>> {
    scope_for(current_uid(), opts.system, opts.service_user.as_deref(), account_uid)
}

fn scope_for<'a>(
    uid: u32,
    system: bool,
    service_user: Option<&'a str>,
    resolve: impl FnOnce(&str) -> Result<Option<u32>>,
) -> Result<Scope<'a>> {
    match (system, service_user) {
        (false, None) if uid != 0 => Ok(Scope::User),
        (false, None) => {
            Err("Do not register user services as root; use --system --service-user ACCOUNT for system services".into())
        }
        (true, Some(user)) if uid == 0 => {
            if !valid_user(user) || !matches!(resolve(user)?, Some(service_uid) if service_uid != 0) {
                return Err("System services require an existing non-root account name".into());
            }
            Ok(Scope::System(user))
        }
        (true, Some(_)) => Err("System registration requires root".into()),
        _ => Err("--system and --service-user must be used together".into()),
    }
}

// Stage in a private directory on the same filesystem. Publishing by
// hard_link is atomic and never overwrites an existing destination, even
// when two registrations race or the destination is a symlink.
pub fn write_new_checked(path: &Path, contents: &str, validate: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let parent = path.parent().ok_or("Missing service directory")?;
    let name = path.file_name().ok_or("Missing service filename")?;
    let stage = parent.join(format!(
        ".shawl-stage-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    DirBuilder::new().mode(0o700).create(&stage)?;
    let staged_path = stage.join(name);
    let result = (|| -> Result<()> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&staged_path)?;
        file.write_all(contents.as_bytes())?;
        file.sync_all()?;
        drop(file);
        validate(&staged_path)?;
        fs::hard_link(&staged_path, path)?;
        Ok(())
    })();

    let cleanup = fs::remove_dir_all(&stage);
    match (result, cleanup) {
        (Ok(()), Ok(())) => Ok(()),
        (Ok(()), Err(error)) => {
            eprintln!("Service file published, but staging directory cleanup failed: {error}");
            Ok(())
        }
        (Err(error), Ok(())) => Err(error),
        (Err(error), Err(cleanup)) => {
            Err(format!("Service publication failed ({error}); staging cleanup failed ({cleanup})").into())
        }
    }
}

#[cfg(any(target_os = "linux", test))]
pub fn write_new(path: &Path, contents: &str) -> Result<()> {
    write_new_checked(path, contents, |_| Ok(()))
}

pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 100
        && name.as_bytes()[0].is_ascii_alphanumeric()
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

pub fn valid_env_key(key: &str) -> bool {
    let mut bytes = key.bytes();
    matches!(bytes.next(), Some(b) if b.is_ascii_alphabetic() || b == b'_')
        && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

pub fn check_executable(program: &str) -> Result<()> {
    let path = Path::new(program);
    if !path.is_absolute()
        || !path
            .metadata()
            .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
    {
        return Err("The service executable must be an existing executable file with an absolute path".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_user_names() {
        for name in ["app", "_service", "app-2", "john.smith"] {
            assert!(valid_user(name));
        }
        for name in ["", "-u", "0", ".hidden", "a\nUser=root", "a:b", "../root", "a/b"] {
            assert!(!valid_user(name));
        }
    }

    #[test]
    fn resolves_scope_from_uid_and_account() {
        fn unused(_: &str) -> Result<Option<u32>> {
            panic!("account lookup is not expected")
        }
        assert_eq!(scope_for(1000, false, None, unused).unwrap(), Scope::User);
        assert!(scope_for(0, false, None, unused).is_err());
        assert!(scope_for(1000, true, Some("app"), unused).is_err());
        assert!(scope_for(0, true, Some("../root"), unused).is_err());
        assert_eq!(
            scope_for(0, true, Some("app"), |_| Ok(Some(1001))).unwrap(),
            Scope::System("app")
        );
        assert!(scope_for(0, true, Some("toor"), |_| Ok(Some(0))).is_err());
        assert!(scope_for(0, true, Some("missing"), |_| Ok(None)).is_err());
    }

    #[test]
    fn looks_up_accounts_without_external_programs() {
        assert_eq!(account_uid("root").unwrap(), Some(0));
        assert_eq!(account_uid("shawl-no-such-account").unwrap(), None);
        assert!(account_uid("bad\0name").is_err());
        assert!(
            account_home(current_uid())
                .unwrap()
                .is_some_and(|home| home.is_absolute())
        );
    }

    #[test]
    fn refuses_to_overwrite_existing_files() {
        let dir = std::env::temp_dir().join(format!("shawl-write-new-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("service");
        write_new(&path, "original").unwrap();
        assert!(write_new(&path, "replacement").is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "original");
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o077, 0);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rejects_non_executable_files() {
        let dir = std::env::temp_dir().join(format!("shawl-executable-test-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("service");
        write_new(&path, "#!/bin/sh\n").unwrap();
        let program = path.to_str().unwrap();
        assert!(check_executable(program).is_err());
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        assert!(check_executable(program).is_ok());
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn validation_failure_never_publishes_file() {
        let dir = std::env::temp_dir().join(format!("shawl-stage-test-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("service");
        let result = write_new_checked(&path, "invalid", |staged| {
            assert_eq!(fs::read_to_string(staged)?, "invalid");
            assert!(!path.exists());
            Err("validation failed".into())
        });
        assert!(result.is_err());
        assert!(!path.exists());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
        fs::remove_dir(&dir).unwrap();
    }

    #[test]
    fn refuses_to_replace_symlink() {
        let dir = std::env::temp_dir().join(format!("shawl-symlink-test-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("service");
        let original = dir.join("original");
        fs::write(&original, "original").unwrap();
        std::os::unix::fs::symlink(&original, &path).unwrap();
        assert!(write_new(&path, "replacement").is_err());
        assert!(fs::symlink_metadata(&path).unwrap().is_symlink());
        assert_eq!(fs::read_to_string(&original).unwrap(), "original");
        fs::remove_dir_all(dir).unwrap();
    }
}
