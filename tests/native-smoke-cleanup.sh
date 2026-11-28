#!/usr/bin/env bash
# Simulate launchctl failures without registering a native service.
set -eo pipefail

smoke="$(cd "$(dirname "$0")" && pwd -P)/native-smoke.sh"
temp_dir=$(cd "${TMPDIR:-/tmp}" && pwd -P)
scratch=$(mktemp -d "$temp_dir/shawl-smoke-cleanup.XXXXXX")
scratch=$(cd "$scratch" && pwd -P)
[[ $scratch == "$temp_dir"/shawl-smoke-cleanup.* ]]
trap 'rm -rf -- "$scratch"' EXIT
fake_shawl="$scratch/shawl"
cat > "$fake_shawl" <<'SHAWL'
#!/usr/bin/env bash
set -eu
[[ $1 == add && $2 == --name ]]
printf '<plist><dict><key>RunAtLoad</key><true/></dict></plist>\n' > "$HOME/Library/LaunchAgents/org.shawl.$3.plist"
SHAWL
chmod +x "$fake_shawl"

function id() {
    case $1 in
        -u) echo 501 ;;
        -un) echo fixture ;;
        *) return 92 ;;
    esac
}
function uname() { echo Darwin; }
function stat() { [[ $1 == -f && $2 == %Lp ]] && echo 600; }
function /usr/bin/env() {
    [[ $1 == LC_ALL=C ]] || return 92
    shift
    "$@"
}
function /bin/launchctl() {
    case $1 in
        bootstrap)
            return 5 ;;
        bootout)
            return 5 ;;
        print)
            case $launchd_state in
                absent)
                    printf 'Bad request.\nCould not find service "%s" in domain for user gui: 501\n' "${2##*/}" >&2
                    return 113 ;;
                loaded)
                    printf '%s = { state = running }\n' "$2" ;;
                inaccessible)
                    echo 'Operation not permitted' >&2
                    return 1 ;;
            esac ;;
        *) return 92 ;;
    esac
}

shopt -s nullglob
run_case() {
    local state=$1 expected_exit=$2 kept=$3 status
    local case_dir="$scratch/$state"
    mkdir -p "$case_dir/home/Library/LaunchAgents" "$case_dir/work"
    set +e
    (
        set -e
        launchd_state=$state
        export HOME="$case_dir/home" TMPDIR="$case_dir/work"
        source "$smoke" user "$fake_shawl"
    ) > "$case_dir/output" 2>&1
    status=$?
    set -e
    local plists=("$case_dir/home/Library/LaunchAgents/"*.plist)
    local fixtures=("$case_dir/work/"shawl-smoke.*)
    if (( status != expected_exit || ${#plists[@]} != kept || ${#fixtures[@]} != kept )); then
        cat "$case_dir/output" >&2
        printf '%s: exit=%s plists=%s fixtures=%s\n' "$state" "$status" "${#plists[@]}" "${#fixtures[@]}" >&2
        return 1
    fi
    printf 'PASS: %s job after failed bootstrap (exit %s, retained %s)\n' "$state" "$status" "$kept"
}

run_case absent 5 0
run_case loaded 1 1
run_case inaccessible 1 1
