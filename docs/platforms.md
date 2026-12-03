# Native service support (development branch)

Windows uses SCM, Linux uses systemd, and macOS uses launchd.
Shawl registers a native service definition and exits; no extra persistent
supervisor is introduced. Native manager commands control the service.
All Unix backends require an absolute executable path. These implementations
are experimental until native integration and three-platform build tests pass.

## Linux (systemd)

User services (do not use sudo):

```sh
shawl add --name my-app --cwd /home/me/my-app -- /usr/bin/node dist/index.js
systemctl --user start my-app.service
systemctl --user enable my-app.service
systemctl --user status my-app.service
journalctl --user -u my-app.service
systemctl --user disable --now my-app.service
```

System services require root and an explicit existing non-root account:

```sh
sudo /usr/local/bin/shawl add --name my-app --system --service-user appuser --cwd /srv/my-app -- /usr/bin/node dist/index.js
sudo systemctl start my-app.service
sudo systemctl enable my-app.service
sudo systemctl status my-app.service
sudo journalctl -u my-app.service
sudo systemctl disable --now my-app.service
```

Use an active systemd 240 or newer manager with `Type=exec` support. Shawl runs
`systemctl` from `/usr/bin`, `/bin` or `/run/current-system/sw/bin` (NixOS) and
never searches `PATH`. User units are installed under
`$XDG_CONFIG_HOME/systemd/user` (default `~/.config/systemd/user`); system
units under `/etc/systemd/system`. Shawl refuses existing units, reloads
the manager, verifies the loaded fragment, service type and (for system services)
effective User property, and cleans up failed registration. Native administrator overrides
remain under the administrator's control.
It does not start or enable the unit. To remove, stop and disable it first,
remove only the generated file, and run `systemctl daemon-reload` (add
`--user` for user units). User services require administrator-configured
lingering if they must start at boot without a login.

## macOS (launchd)

Registration requires `launchctl bootstrap` and `plutil -extract` with the `raw`
format. User services use the current GUI login domain. Registration writes a
LaunchAgent plist, without bootstrapping the current session. The label is
`org.shawl.<name>`. Jobs in the standard directory load on subsequent login;
the generated job uses RunAtLoad, so bootstrap starts it immediately.

```sh
shawl add --name my-app --cwd /Users/me/my-app -- /opt/homebrew/bin/node dist/index.js
launchctl bootstrap "gui/$(id -u)" "$HOME/Library/LaunchAgents/org.shawl.my-app.plist"
launchctl print "gui/$(id -u)/org.shawl.my-app"
launchctl kickstart -k "gui/$(id -u)/org.shawl.my-app"
launchctl bootout "gui/$(id -u)/org.shawl.my-app"
```

System services require root and a non-root account. The first version
requires disabled captured logs for system jobs to avoid unsafe privileged
log paths. Configure application logging separately.

```sh
sudo /usr/local/bin/shawl add --system --service-user appuser --no-log --name my-app -- /usr/local/bin/my-app
sudo launchctl bootstrap system /Library/LaunchDaemons/org.shawl.my-app.plist
sudo launchctl print system/org.shawl.my-app
sudo launchctl bootout system/org.shawl.my-app
```

Bootout unloads a job; it may load again at login/boot if its plist remains.
To prevent automatic loading, unload and remove only the generated plist,
or explicitly disable the job with the native manager. To start again after
bootout, bootstrap its file. Kickstart -k restarts a loaded job.
Registration checks the domain, loaded label, and existing plist labels in
the standard directories for the selected domain. Well-formed plists without a
Label (such as macOS jetsam properties) are not jobs and are skipped. If an existing plist cannot
be inspected, registration fails rather than risking a duplicate label.
The generated plist is validated with plutil before atomic publication. Jobs
outside standard directories are not scanned; administrators must avoid collisions.
Both Unix backends stage new service definitions in a private directory on the
same filesystem, publish without replacing existing files or symlinks, and
remove staging files. Filesystems must support hard links.

## Supported options and native differences

| Option | Linux | macOS |
| --- | --- | --- |
| name, cwd, command, env | supported | supported |
| --system --service-user | root registration; non-root service | root registration; non-root service |
| --restart / --no-restart | Restart=always/no | KeepAlive=true/false |
| default restart | on-failure, systemd signal classification | KeepAlive SuccessfulExit=false |
| --restart-delay | RestartSec in ms | at least 1 ms; ThrottleInterval in seconds, rounds up; not exact delay |
| --stop-timeout | positive ms; SIGINT then kill | at least 1 ms, rounded up to seconds; SIGTERM then kill |
| --kill-process-tree | accepted with a note; native cgroup cleanup always | rejected; launchd default process-group cleanup is not full tree tracking |
| --no-log / --no-log-cmd | discard stdout/stderr | discard stdout/stderr |
| --log-dir | rejected; journal | existing user log directory; default ~/Library/Logs |
| custom filenames/rotation | rejected | rejected |

macOS logs are plain stdout/stderr files without Shawl rotation, so configure
retention externally. Restart behavior follows each manager's throttling,
signal handling and rate limits. Programs should stay in the foreground.
Other unsupported options: exit-code lists, dependencies, pass-start-args,
PATH append/prepend, priority and interactive mode. They are hidden from
Unix `--help` output but still parsed, so unsupported options fail
explicitly. No shell is implicitly invoked. Control characters are rejected.
The `shawl run` subcommand is Windows-only; use native commands elsewhere.

Environment values and arguments may be exposed by native managers even
though files are created with mode 0600. Never pass credentials through
--env or command arguments; use application-managed credentials instead.

## Validation

Run `cargo test --locked` on each target. On Linux and macOS, run
`cargo test --locked --bin shawl -- --ignored` to
check the actual generated definition with systemd-analyze or plutil and, on
macOS, detect an unloaded label collision.
These tests do not register or start services; they are not lifecycle tests.
Before release, separately exercise user/system registration, service
identity, exact argv/env/cwd, start and stop, normal/failing exit, restart,
descendant cleanup, duplicate names, permissions, and reboot/login
persistence in disposable native test environments.

### Native lifecycle smoke test

On a disposable Linux/systemd or macOS/launchd machine, build the binary
and run the smoke test as an ordinary non-root account:

```sh
cargo build --locked --bin shawl
bash tests/native-smoke.sh user "$(pwd)/target/debug/shawl"
sudo -v
bash tests/native-smoke.sh system "$(pwd)/target/debug/shawl"
```

User scope needs an active systemd user manager or macOS GUI domain.
On Linux, the invoking account must be able to read its user journal.
System scope needs non-interactive sudo and registers the service under the
invoking account, never root. The test creates a unique temporary service,
checks literal arguments (including empty arguments), special characters in
paths, environment, cwd, UID, service file permissions, duplicate rejection,
restart after forced failure, and a graceful native stop. On Linux it checks
journal output and child cleanup in both scopes, and failed-registration
cleanup in user scope. On macOS it checks output files in user scope.
It stops/unloads its test service
and removes the definition; if stopping fails, it preserves the definition
and fixture for diagnosis. It does not test reboot/login persistence,
logging retention or creation of process trees outside the manager's control.
Do not run on production machines. Hosted Linux/macOS CI runs the system scope
test. User scope is a native manual acceptance check.
