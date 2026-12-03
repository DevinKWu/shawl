//! Native launchd job registration. launchd, not Shawl, supervises the process.
use crate::{
    cli::CommonOpts,
    native::{self, Result, Scope},
};
use std::{
    collections::BTreeMap,
    ffi::OsStr,
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    process::Command,
};

fn xml(value: &str) -> Result<String> {
    // Reject control characters (including CR, which XML normalizes) and
    // invalid XML scalars instead of silently changing an argument.
    if value
        .chars()
        .any(|c| c.is_control() || c == '\u{fffe}' || c == '\u{ffff}')
    {
        return Err("Control characters or invalid XML characters are not supported in launchd values".into());
    }
    Ok(value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;"))
}

fn label(name: &str) -> Result<String> {
    if !native::valid_name(name) || name.ends_with(".plist") {
        return Err("Invalid service name (letters, digits, '.', '_' and '-' only; no .plist suffix)".into());
    }
    Ok(format!("org.shawl.{name}"))
}

// launchd only accepts whole seconds; zero would mean "no timeout" or
// "no throttling", which is not what the millisecond options ask for.
fn seconds(ms: u64, option: &str) -> Result<u64> {
    if ms == 0 {
        return Err(format!("{option} must be at least 1 ms on macOS (launchd uses whole seconds, rounded up)").into());
    }
    Ok(ms.div_ceil(1000))
}

fn render_plist(
    name: &str,
    cwd: Option<&str>,
    dependencies: &[String],
    opts: &CommonOpts,
    scope: Scope<'_>,
    log_dir: Option<&Path>,
) -> Result<String> {
    let label = label(name)?;
    if !dependencies.is_empty()
        || opts.pass.is_some()
        || !opts.restart_if.is_empty()
        || !opts.restart_if_not.is_empty()
        || opts.pass_start_args
        || !opts.path.is_empty()
        || !opts.path_prepend.is_empty()
        || opts.priority.is_some()
        || opts.interactive
        || opts.kill_process_tree
        || opts.log_as.is_some()
        || opts.log_cmd_as.is_some()
        || opts.log_rotate.is_some()
        || opts.log_retain.is_some()
    {
        return Err("This option is not supported by the initial launchd backend; see docs/platforms.md".into());
    }
    let program = opts.command.first().ok_or("Missing executable")?;
    native::check_executable(program)?;

    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n",
    );
    out.push_str(&format!("  <key>Label</key><string>{label}</string>\n"));
    out.push_str("  <key>ProgramArguments</key><array>\n");
    for arg in &opts.command {
        out.push_str(&format!("    <string>{}</string>\n", xml(arg)?));
    }
    out.push_str("  </array>\n");
    // Files in standard launchd directories load on login/boot. Registration
    // itself does not bootstrap the job into the current domain.
    out.push_str("  <key>RunAtLoad</key><true/>\n");
    out.push_str(if opts.restart {
        "  <key>KeepAlive</key><true/>\n"
    } else if opts.no_restart {
        "  <key>KeepAlive</key><false/>\n"
    } else {
        "  <key>KeepAlive</key><dict><key>SuccessfulExit</key><false/></dict>\n"
    });
    out.push_str(&format!(
        "  <key>ExitTimeOut</key><integer>{}</integer>\n",
        seconds(opts.stop_timeout.unwrap_or(3000), "--stop-timeout")?
    ));
    if let Some(delay) = opts.restart_delay {
        out.push_str(&format!(
            "  <key>ThrottleInterval</key><integer>{}</integer>\n",
            seconds(delay, "--restart-delay")?
        ));
    }
    if let Scope::System(user) = scope {
        out.push_str(&format!("  <key>UserName</key><string>{}</string>\n", xml(user)?));
    }
    if let Some(cwd) = cwd {
        if !Path::new(cwd).is_absolute() || !Path::new(cwd).is_dir() {
            return Err("Working directory must be an existing absolute directory".into());
        }
        out.push_str(&format!(
            "  <key>WorkingDirectory</key><string>{}</string>\n",
            xml(cwd)?
        ));
    }
    let mut env = BTreeMap::new();
    for (key, value) in &opts.env {
        if !native::valid_env_key(key) {
            return Err("Invalid environment variable name".into());
        }
        env.insert(key, value);
    }
    if !env.is_empty() {
        out.push_str("  <key>EnvironmentVariables</key><dict>\n");
        for (key, value) in env {
            out.push_str(&format!(
                "    <key>{}</key><string>{}</string>\n",
                xml(key)?,
                xml(value)?
            ));
        }
        out.push_str("  </dict>\n");
    }

    let (stdout, stderr) = if opts.no_log || opts.no_log_cmd {
        if opts.log_dir.is_some() {
            return Err("--log-dir cannot be combined with disabled logging on macOS".into());
        }
        (PathBuf::from("/dev/null"), PathBuf::from("/dev/null"))
    } else {
        if matches!(scope, Scope::System(_)) {
            return Err("System launchd jobs currently require --no-log or --no-log-cmd; configure application logging separately".into());
        }
        let dir = log_dir.ok_or("Missing user log directory")?;
        if !dir.is_absolute() || !dir.is_dir() {
            return Err("Log directory must be an existing absolute directory".into());
        }
        (
            dir.join(format!("{label}.stdout.log")),
            dir.join(format!("{label}.stderr.log")),
        )
    };
    for (key, path) in [("StandardOutPath", stdout), ("StandardErrorPath", stderr)] {
        let path = path.to_str().ok_or("Log path must be valid UTF-8")?;
        out.push_str(&format!("  <key>{key}</key><string>{}</string>\n", xml(path)?));
    }
    out.push_str("</dict>\n</plist>\n");
    Ok(out)
}

fn plutil_lint(path: &Path) -> Result<bool> {
    Ok(Command::new("/usr/bin/plutil")
        .arg("-lint")
        .arg("--")
        .arg(path)
        .output()?
        .status
        .success())
}

// A job may exist on disk without being loaded. Refuse label collisions
// in the standard directories for the selected launchd domain.
fn ensure_label_available(label: &str, directories: &[&Path]) -> Result<()> {
    for dir in directories {
        let entries = match fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            Err(error) => return Err(error.into()),
        };
        for entry in entries {
            let path = entry?.path();
            if path.extension().is_none_or(|ext| ext != "plist") || !path.is_file() {
                continue;
            }
            let output = Command::new("/usr/bin/plutil")
                .args(["-extract", "Label", "raw", "-o", "-", "--"])
                .arg(&path)
                .output()?;
            if !output.status.success() {
                // Not every plist in these directories is a launchd job; for example,
                // macOS keeps com.apple.jetsamproperties.*.plist in LaunchDaemons.
                // A well-formed plist without a string Label cannot claim our label.
                // Anything that is unreadable or malformed still blocks registration.
                if plutil_lint(&path)? {
                    continue;
                }
                return Err(format!("Unable to inspect existing launchd plist: {}", path.display()).into());
            }
            if String::from_utf8(output.stdout)?.trim_end_matches('\n') == label {
                return Err(format!("A launchd plist already uses this label: {}", path.display()).into());
            }
        }
    }
    Ok(())
}

fn account_home(uid: u32) -> Result<PathBuf> {
    let home = native::account_home(uid)?.ok_or("Unable to resolve the launchd account home directory")?;
    if !home.is_absolute() {
        return Err("The launchd account home directory must be absolute".into());
    }
    Ok(home)
}

fn launch_agent_home(uid: u32, home: Option<&OsStr>) -> Result<PathBuf> {
    let home = home
        .map(Path::new)
        .filter(|path| path.is_absolute())
        .ok_or("HOME must be set to an absolute path")?;
    let account_home = fs::canonicalize(account_home(uid)?)?;
    if fs::canonicalize(home).ok().as_ref() != Some(&account_home) {
        return Err("HOME does not match the launchd account home directory".into());
    }
    Ok(account_home)
}

pub fn add_service(name: &str, cwd: Option<&str>, dependencies: &[String], opts: &CommonOpts) -> Result<()> {
    let scope = native::scope(opts)?;
    let label = label(name)?;
    let (domain, dir, log_dir) = match scope {
        Scope::User => {
            let uid = native::current_uid();
            let home = launch_agent_home(uid, std::env::var_os("HOME").as_deref())?;
            let log_dir = opts
                .log_dir
                .as_ref()
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join("Library/Logs"));
            (format!("gui/{uid}"), home.join("Library/LaunchAgents"), Some(log_dir))
        }
        Scope::System(_) => ("system".to_string(), PathBuf::from("/Library/LaunchDaemons"), None),
    };
    let plist = render_plist(name, cwd, dependencies, opts, scope, log_dir.as_deref())?;
    let target = format!("{domain}/{label}");
    if !Command::new("/bin/launchctl")
        .args(["print", &domain])
        .output()?
        .status
        .success()
    {
        return Err("The launchd domain is unavailable; user registration requires a GUI login session".into());
    }
    if Command::new("/bin/launchctl")
        .args(["print", &target])
        .output()?
        .status
        .success()
    {
        return Err("A job with this label is already loaded".into());
    }

    match scope {
        Scope::User => ensure_label_available(
            &label,
            &[
                &dir,
                Path::new("/Library/LaunchAgents"),
                Path::new("/System/Library/LaunchAgents"),
            ],
        )?,
        Scope::System(_) => ensure_label_available(&label, &[&dir, Path::new("/System/Library/LaunchDaemons")])?,
    }
    fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{label}.plist"));
    native::write_new_checked(&path, &plist, |staged| {
        if !plutil_lint(staged)? {
            return Err("plutil validation failed; plist was not published".into());
        }
        Ok(())
    })?;
    println!(
        "Registered {} (loads at next login/boot). To load now, run launchctl bootstrap {domain} with this plist path.",
        path.display()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opts() -> CommonOpts {
        CommonOpts {
            command: vec!["/bin/sh".into(), "a b".into(), "a<&>\"'".into(), "".into()],
            ..Default::default()
        }
    }

    #[test]
    fn launch_agent_home_rejects_another_directory() {
        let uid = native::current_uid();
        let home = account_home(uid).unwrap();
        let expected = fs::canonicalize(&home).unwrap();
        assert_eq!(launch_agent_home(uid, Some(home.as_os_str())).unwrap(), expected);

        let other = if fs::canonicalize("/tmp").unwrap() == expected {
            Path::new("/")
        } else {
            Path::new("/tmp")
        };
        let error = launch_agent_home(uid, Some(other.as_os_str())).unwrap_err();
        assert_eq!(
            error.to_string(),
            "HOME does not match the launchd account home directory"
        );
    }

    #[test]
    fn preserves_arguments_and_escapes_xml() {
        let mut options = opts();
        options.env = vec![("KEY".into(), "first".into()), ("KEY".into(), "<last>&".into())];
        let plist = render_plist(
            "test",
            Some("/tmp"),
            &[],
            &options,
            Scope::User,
            Some(Path::new("/tmp")),
        )
        .unwrap();
        assert!(plist.contains("<string>a b</string>"));
        assert!(plist.contains("<string>a&lt;&amp;&gt;&quot;&apos;</string>"));
        assert!(plist.contains("<string></string>"));
        assert!(plist.contains("<key>KEY</key><string>&lt;last&gt;&amp;</string>"));
        assert!(!plist.contains("first"));
        assert!(plist.contains("<key>SuccessfulExit</key><false/>"));
    }

    #[test]
    fn system_jobs_require_non_root_scope_and_explicit_no_logging() {
        let mut options = opts();
        assert!(render_plist("test", None, &[], &options, Scope::System("app"), None).is_err());
        options.no_log = true;
        options.no_restart = true;
        options.stop_timeout = Some(1500);
        options.restart_delay = Some(500);
        let plist = render_plist("test", None, &[], &options, Scope::System("app"), None).unwrap();
        assert!(plist.contains("<key>UserName</key><string>app</string>"));
        assert!(plist.contains("<key>KeepAlive</key><false/>"));
        assert!(plist.contains("<key>ExitTimeOut</key><integer>2</integer>"));
        assert!(plist.contains("<key>ThrottleInterval</key><integer>1</integer>"));
        assert!(plist.contains("<key>StandardOutPath</key><string>/dev/null</string>"));

        options.restart_delay = Some(0);
        let error = render_plist("test", None, &[], &options, Scope::System("app"), None).unwrap_err();
        assert!(error.to_string().starts_with("--restart-delay must be at least 1 ms"));
        options.restart_delay = None;
        options.stop_timeout = Some(0);
        let error = render_plist("test", None, &[], &options, Scope::System("app"), None).unwrap_err();
        assert!(error.to_string().starts_with("--stop-timeout must be at least 1 ms"));
    }

    #[test]
    fn rejects_unsafe_or_unsupported_values() {
        let mut options = opts();
        for name in ["../evil", "-bad", "a/b", "foo.plist"] {
            assert!(render_plist(name, None, &[], &options, Scope::User, Some(Path::new("/tmp"))).is_err());
        }
        options.kill_process_tree = true;
        assert!(render_plist("test", None, &[], &options, Scope::User, Some(Path::new("/tmp"))).is_err());
        options.kill_process_tree = false;
        options.command.push("bad\rvalue".into());
        assert!(render_plist("test", None, &[], &options, Scope::User, Some(Path::new("/tmp"))).is_err());
    }
    #[test]
    #[ignore = "requires native macOS plutil"]
    fn generated_native_config() {
        let dir = std::env::temp_dir().join(format!("shawl-launchd-verify-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("org.shawl.test.plist");
        let mut options = opts();
        options.env.push(("TEST".into(), "<&>".into()));
        let plist = render_plist("test", Some("/tmp"), &[], &options, Scope::User, Some(&dir)).unwrap();
        native::write_new(&path, &plist).unwrap();
        let output = Command::new("/usr/bin/plutil")
            .arg("-lint")
            .arg("--")
            .arg(&path)
            .output();
        fs::remove_dir_all(&dir).unwrap();
        let output = output.expect("plutil must be available");
        assert!(
            output.status.success(),
            "plutil lint: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    #[test]
    #[ignore = "requires native macOS plutil"]
    fn rejects_unloaded_label_collision() {
        let dir = std::env::temp_dir().join(format!("shawl-label-verify-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("different-filename.plist");
        let mut options = opts();
        options.no_log = true;
        let plist = render_plist("test", None, &[], &options, Scope::User, None).unwrap();
        native::write_new(&path, &plist).unwrap();
        // A valid plist that is not a launchd job, like com.apple.jetsamproperties.*.plist.
        fs::write(
            dir.join("not-a-job.plist"),
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\"><dict><key>Other</key><integer>1</integer></dict></plist>\n",
        )
        .unwrap();
        let duplicate = ensure_label_available("org.shawl.test", &[&dir]);
        let distinct = ensure_label_available("org.shawl.other", &[&dir]);
        // A malformed plist still blocks registration because it cannot be inspected.
        fs::write(dir.join("malformed.plist"), "not a property list").unwrap();
        let malformed = ensure_label_available("org.shawl.other", &[&dir]);
        fs::remove_dir_all(&dir).unwrap();
        assert!(duplicate.is_err());
        assert!(distinct.is_ok(), "{distinct:?}");
        assert!(malformed.is_err());
    }
}
