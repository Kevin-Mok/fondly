#!/usr/bin/env bash
# Fondly performance budget check (plans/fondly.md, card S8).
#
# Runs the app with FONDLY_BENCH=1, reads the millisecond values it prints,
# and compares them with the plan's budget table. Each budget row is printed
# with its limit, measured value and PASS/FAIL. Any FAIL makes the script
# exit 1. Setup errors (missing paths file, binary or tool) exit 2.
#
# Folder paths are never stored in this file. They come from the git-ignored
# .local/paths.env in the main checkout (or from FONDLY_PATHS_ENV, used by the
# bench's own tests). PHOTOS is not needed; BIG, HEIC and MIXED are.
#
# The cold ("nothing cached") rows use a fresh temporary XDG_CACHE_HOME and
# drop the folder's files from the page cache with dd iflag=nocache. The real
# thumbnail cache is never cleared. The app and every temporary cache are
# removed on exit, including after Ctrl-C.
#
# The warm rows first run `fondly --cache FOLDER`, which fills the shared
# thumbnail cache and never writes inside the photo folder. The MIXED cold row
# is timed from app start until that fresh cache holds one x-large PNG for
# every non-empty photo and video directly in the folder, not until the app
# reports its visible tiles.
#
# FONDLY_BENCH=1 output is expected to be lines of "name milliseconds" for:
#   first frame
#   every visible tile has a preview
#   every visible tile is sharp
#   next/previous, preloaded and not preloaded
# followed by a bare "ready" line after scrolling to the end and waiting 10 s.
# Metric names are matched by words, so first_frame, visible_preview,
# next_preloaded and next_not_preloaded all work. The app's preview and sharp
# values are not used for MIXED.
#
# Each run's window is matched by _NET_WM_PID. _NET_WM_STATE is sampled every
# 0.1 s until the window appears, then about every 0.5 s, and the app is not
# stopped before the first sample arrives (at most 5 s), so a run that prints
# its first frame early is still checked. A hidden window, or none at all,
# makes the run invalid and exits 2. FONDLY_SKIP_WINDOW_CHECK=1 exists only for
# a fake app, skips the sampler and that wait, and prints a warning whenever it
# is set.

set -u -o pipefail

PROG=bench.sh
SCRIPT_DIR=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
REPO_ROOT=$(cd -- "$SCRIPT_DIR/.." && pwd)

usage() {
    cat <<'EOF'
Usage: scripts/bench.sh [--help] [FOLDER]

Checks Fondly against the performance budgets in plans/fondly.md.
FOLDER defaults to $BIG and is used for the warm launch and cached-grid rows.
The nothing-cached rows always use $BIG, $HEIC and $MIXED.

Before the warm rows it runs `fondly --cache FOLDER` to fill the shared
thumbnail cache. That writes only the thumbnail cache under $XDG_CACHE_HOME
(or ~/.cache), never the photo folder.

The run opens windows. Keep them visible: i3 hides a covered window and Rune
then draws nothing, which invalidates every timing. While each run is active
its window is matched by _NET_WM_PID. _NET_WM_STATE is sampled every 0.1 s
until the window appears, then about every 0.5 s, and the app is not stopped
until that first sample arrives (at most 5 s). A hidden window, or no window at
all, makes the run invalid (exit 2).

Environment:
  FONDLY_BIN           App binary. Default: target/release/fondly, else
                       target/debug/fondly.
  FONDLY_PATHS_ENV     Paths file. Default: <main checkout>/.local/paths.env.
  FONDLY_FRAME_MS      One-frame budget for preloaded next/previous.
                       Default: 16.7.
  FONDLY_BASELINE_PSS  Empty-window PSS in MB. Skips the baseline launch.
  FONDLY_SKIP_WINDOW_CHECK=1
                       Skip the window-visibility check and the wait for its
                       first sample. Only for a fake app: it invalidates real
                       timings, and a warning is printed whenever it is set.

Exit status: 0 all rows PASS, 1 any row FAIL, 2 setup error.
EOF
}

die() {
    printf '%s: %s\n' "$PROG" "$*" >&2
    exit 2
}

trim() {
    local s=$1
    s=${s#"${s%%[![:space:]]*}"}
    s=${s%"${s##*[![:space:]]}"}
    printf '%s' "$s"
}

declare -A M=()
APP_PID=
APP_LOG=
SAMPLER_PID=
WIN_SAMPLES=
WORK=
FAILS=0

metrics_reset() {
    M=()
}

# Map an output line's name to a canonical metric. Names are matched by
# words, not exact spelling, because S7 owns the exact spelling.
metric_key() {
    local n=$1 side
    n=${n,,}
    n=${n//_/ }
    n=${n//-/ }
    n=$(printf '%s' "$n" | tr -s '[:space:]' ' ')
    n=$(trim "$n")
    n=" $n "

    if [[ $n == *sharp* ]]; then
        echo sharp
        return 0
    fi
    if [[ $n == *preview* ]]; then
        echo preview
        return 0
    fi
    if [[ $n == *first* && ( $n == *frame* || $n == *present* ) ]]; then
        echo first_frame
        return 0
    fi
    if [[ $n == *tile* && ( $n == *drawn* || $n == *visible* ) ]]; then
        echo visible
        return 0
    fi
    if [[ $n == *next* || $n == *prev* ]]; then
        side=next
        if [[ $n == *prev* ]]; then
            side=prev
        fi
        if [[ $n == *not* || $n == *cold* || $n == *uncached* ||
            $n == *unloaded* || $n == *unpreload* ]]; then
            echo "${side}_cold"
            return 0
        fi
        if [[ $n == *preload* || $n == *cached* || $n == *warm* ]]; then
            echo "${side}_preloaded"
            return 0
        fi
    fi
    return 0
}

# Read the app's log and keep the latest value for every known metric.
metrics_parse() {
    M=()
    [[ -n ${APP_LOG:-} && -f $APP_LOG ]] || return 0
    local line name value key
    local -a parts
    while IFS= read -r line || [[ -n $line ]]; do
        line=${line%$'\r'}
        line=$(trim "$line")
        [[ -n $line ]] || continue
        if [[ $line == ready || $line == ready\ * ]]; then
            M[ready]=1
            continue
        fi
        read -r -a parts <<<"$line"
        (( ${#parts[@]} >= 2 )) || continue
        value=${parts[${#parts[@]}-1]}
        if [[ $value == ms ]]; then
            (( ${#parts[@]} >= 3 )) || continue
            value=${parts[${#parts[@]}-2]}
            line=${line% ms}
            line=$(trim "$line")
        fi
        [[ $value =~ ^[0-9]+([.][0-9]+)?$ ]] || continue
        name=${line%"$value"}
        name=$(trim "$name")
        key=$(metric_key "$name")
        if [[ -n $key ]]; then
            M[$key]=$value
        fi
    done <"$APP_LOG"
}

# --- Window visibility (card C0 step 6): a hidden window draws nothing. ------
# Find the app window by _NET_WM_PID, preferring xdotool, then xprop.
window_id_for_pid() {
    local pid=$1 w list wpid
    local -a wins=()
    if command -v xdotool >/dev/null 2>&1; then
        w=$(xdotool search --pid "$pid" 2>/dev/null | head -n 1)
        if [[ -n $w ]]; then
            printf '%s' "$w"
            return 0
        fi
        return 1
    fi
    list=$(xprop -root _NET_CLIENT_LIST 2>/dev/null) || return 1
    mapfile -t wins < <(grep -o '0x[0-9a-f]*' <<<"$list")
    for w in "${wins[@]}"; do
        wpid=$(xprop -id "$w" _NET_WM_PID 2>/dev/null |
            awk -F'= ' '/_NET_WM_PID/ { print $2; exit }')
        if [[ $wpid == "$pid" ]]; then
            printf '%s' "$w"
            return 0
        fi
    done
    return 1
}

# Echo hidden or visible for a window; fail when xprop cannot read it.
window_state() {
    local w=$1 out
    out=$(xprop -id "$w" _NET_WM_STATE 2>/dev/null) || return 1
    if [[ $out == *HIDDEN* ]]; then
        echo hidden
    else
        echo visible
    fi
}

# Sample every 0.1 s until the app's window appears, then about every 0.5 s
# until the app exits. Lines are missing, visible or hidden, so the caller can
# tell "never found" from "found and hidden".
window_sampler() {
    local pid=$1 out=$2 w='' state interval
    : >"$out"
    while kill -0 "$pid" 2>/dev/null; do
        if [[ -z $w ]]; then
            w=$(window_id_for_pid "$pid") || w=
        fi
        if [[ -z $w ]]; then
            printf 'missing\n' >>"$out"
            interval=0.1
        elif state=$(window_state "$w"); then
            printf '%s\n' "$state" >>"$out"
            interval=0.5
        else
            w=
            printf 'missing\n' >>"$out"
            interval=0.1
        fi
        sleep "$interval"
    done
}

# Exit 2 when the run's window was hidden at any sample or never appeared.
window_check() {
    local label=$1 line
    [[ -n ${FONDLY_SKIP_WINDOW_CHECK:-} ]] && return 0
    if [[ ! -s ${WIN_SAMPLES:-} ]]; then
        die "$label: no window samples were taken; the run is invalid"
    fi
    while IFS= read -r line; do
        if [[ $line == hidden ]]; then
            die "$label: _NET_WM_STATE_HIDDEN was sampled; a hidden window draws nothing, so the run is invalid"
        fi
    done <"$WIN_SAMPLES"
    grep -qx visible "$WIN_SAMPLES" ||
        die "$label: no window matching _NET_WM_PID appeared; the run is invalid"
}

app_kill() {
    local pid=${APP_PID:-} i
    if [[ -n ${SAMPLER_PID:-} ]]; then
        kill "$SAMPLER_PID" 2>/dev/null || true
        wait "$SAMPLER_PID" 2>/dev/null || true
        SAMPLER_PID=
    fi
    [[ -z $pid ]] && return 0
    kill -TERM -- "-$pid" 2>/dev/null || kill -TERM "$pid" 2>/dev/null || true
    for ((i = 0; i < 100; i++)); do
        kill -0 "$pid" 2>/dev/null || break
        sleep 0.05
    done
    kill -KILL -- "-$pid" 2>/dev/null || kill -KILL "$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null || true
    APP_PID=
}

# The sampler starts before the app draws its window, and a run can print its
# first frame before that. Wait for the first visible or hidden sample so the
# app is not stopped before its window was seen. This only delays the kill; the
# reported values all come from the app itself. A run with no window is not
# fixed here: window_check still exits 2 for it.
window_wait() {
    local i
    [[ -n ${FONDLY_SKIP_WINDOW_CHECK:-} ]] && return 0
    [[ -n ${WIN_SAMPLES:-} ]] || return 0
    for ((i = 0; i < 100; i++)); do
        if grep -qx -e visible -e hidden "$WIN_SAMPLES" 2>/dev/null; then
            return 0
        fi
        # Stop waiting for an app that has exited; window_check reports it.
        if [[ -z ${APP_PID:-} ]] || ! kill -0 "$APP_PID" 2>/dev/null; then
            return 0
        fi
        sleep 0.05
    done
}

# Kill the app, then invalidate the run if its window was ever hidden.
run_stop() {
    local label=$1
    window_wait
    app_kill
    window_check "$label"
}

# shellcheck disable=SC2329 # invoked by the EXIT/INT/TERM traps
cleanup() {
    local rc=$?
    trap - EXIT INT TERM HUP
    app_kill
    if [[ -n ${WORK:-} ]]; then
        rm -rf -- "$WORK"
    fi
    exit "$rc"
}

app_start() {
    local folder=$1 log=$2 cache=${3:-}
    app_kill
    APP_LOG=$log
    WIN_SAMPLES=${log%.log}.win
    : >"$log"
    : >"$WIN_SAMPLES"
    local -a vars=(FONDLY_BENCH=1)
    if [[ -n $cache ]]; then
        vars+=(XDG_CACHE_HOME="$cache")
    fi
    env "${vars[@]}" setsid "$BIN" "$folder" >"$log" 2>&1 &
    APP_PID=$!
    if [[ -z ${FONDLY_SKIP_WINDOW_CHECK:-} ]]; then
        window_sampler "$APP_PID" "$WIN_SAMPLES" &
        SAMPLER_PID=$!
    fi
    metrics_reset
}

# Wait until all named metrics appeared, the app exits, or time runs out.
wait_group() {
    local limit=$1 label=$2
    shift 2
    local start=$SECONDS key
    local -a missing=()
    while :; do
        metrics_parse
        missing=()
        for key in "$@"; do
            [[ -n ${M[$key]+x} ]] || missing+=("$key")
        done
        (( ${#missing[@]} == 0 )) && return 0
        if [[ -z ${APP_PID:-} ]] || ! kill -0 "$APP_PID" 2>/dev/null; then
            printf '%s: %s: app exited before printing: %s\n' "$PROG" "$label" "${missing[*]}" >&2
            return 1
        fi
        if (( SECONDS - start >= limit )); then
            printf '%s: %s: timed out after %ss waiting for: %s\n' \
                "$PROG" "$label" "$limit" "${missing[*]}" >&2
            return 1
        fi
        sleep 0.05
    done
}

median() {
    (( $# > 0 )) || return 1
    printf '%s\n' "$@" | sort -g | awk '
        { a[NR] = $1 }
        END {
            if (NR % 2) print a[(NR + 1) / 2]
            else printf "%.1f\n", (a[NR / 2] + a[NR / 2 + 1]) / 2
        }'
}

max_of() {
    (( $# > 0 )) || return 1
    printf '%s\n' "$@" | sort -g | tail -n 1
}

pss_mb() {
    local pid=$1 kb
    kb=$(awk '/^Pss:/{print $2; exit}' "/proc/$pid/smaps_rollup" 2>/dev/null) || return 1
    [[ $kb =~ ^[0-9]+$ ]] || return 1
    awk -v kb="$kb" 'BEGIN { printf "%.1f", kb / 1024 }'
}

# Per-process GPU framebuffer memory. `pmon -s m` reports MB directly.
gpu_mb() {
    local pid=$1 out mb pct total
    if out=$(nvidia-smi pmon -s m -c 1 2>/dev/null); then
        mb=$(awk -v pid="$pid" '$2 == pid && $3 ~ /[GC]/ { print $4; exit }' <<<"$out")
        if [[ $mb =~ ^[0-9]+$ ]]; then
            printf '%s' "$mb"
            return 0
        fi
        # No row in pmon means no GPU context was seen, not zero usage: return
        # nothing so the row reads n/a and FAILs instead of passing unmeasured.
        return 1
    fi
    if out=$(nvidia-smi pmon -c 1 2>/dev/null); then
        pct=$(awk -v pid="$pid" '$2 == pid && $3 ~ /[GC]/ { print $5; exit }' <<<"$out")
        [[ $pct =~ ^[0-9]+$ ]] || return 1
        total=$(nvidia-smi --query-gpu=memory.total --format=csv,noheader,nounits 2>/dev/null | head -n 1)
        [[ $total =~ ^[0-9]+$ ]] || return 1
        awk -v pct="$pct" -v total="$total" 'BEGIN { printf "%.0f", pct / 100 * total }'
        return 0
    fi
    return 1
}

cpu_ticks() {
    local pid=$1 stat rest
    stat=$(<"/proc/$pid/stat") || return 1
    # Remove "pid (command) " and keep the fields from state onwards.
    rest=${stat#*\) }
    [[ $rest != "$stat" ]] || return 1
    local -a fields=()
    read -r -a fields <<<"$rest"
    (( ${#fields[@]} >= 13 )) || return 1
    echo $((fields[11] + fields[12]))
}

cpu_percent() {
    local pid=$1 secs=$2 t0 t1
    t0=$(cpu_ticks "$pid") || return 1
    sleep "$secs"
    t1=$(cpu_ticks "$pid") || return 1
    awk -v a="$t0" -v b="$t1" -v hz="$CLK_TCK" -v s="$secs" \
        'BEGIN { printf "%.2f", (b - a) / hz / s * 100 }'
}

ms_text() {
    if [[ -n ${1:-} ]]; then
        printf '%s ms' "$1"
    else
        printf 'n/a'
    fi
}

unit_text() { # value unit
    if [[ -n ${1:-} ]]; then
        printf '%s%s' "$1" "$2"
    else
        printf 'n/a'
    fi
}

pass_if_le() {
    local measured=$1 limit=$2
    [[ $measured =~ ^[0-9]+([.][0-9]+)?$ ]] || {
        echo FAIL
        return
    }
    if awk -v m="$measured" -v l="$limit" 'BEGIN { exit (m <= l ? 0 : 1) }'; then
        echo PASS
    else
        echo FAIL
    fi
}

drop_page_cache() {
    local folder=$1 file failed=0
    while IFS= read -r -d '' file; do
        if ! dd if="$file" iflag=nocache count=0 status=none 2>/dev/null; then
            failed=$((failed + 1))
        fi
    done < <(find "$folder" -mindepth 1 -maxdepth 1 -type f -print0 2>/dev/null)
    (( failed == 0 ))
}

# Milliseconds from the epoch (GNU date).
now_ms() {
    date +%s%3N
}

# Card S1 media types, matched case-insensitively on the extension.
is_media() {
    local base=${1##*/} ext
    [[ $base != .* ]] || return 1
    [[ $base == *.* ]] || return 1
    ext=${base##*.}
    [[ -n $ext ]] || return 1
    case ${ext,,} in
        jpg | jpeg | png | webp | heic | heif | gif | bmp | mp4 | mov | mkv | webm | m4v)
            return 0
            ;;
    esac
    return 1
}

# Expected x-large thumbnails: non-empty, non-dotfile photos and videos
# directly in the folder, with the S1 extensions.
mixed_expected() {
    local folder=$1 file n=0
    while IFS= read -r -d '' file; do
        is_media "$file" || continue
        n=$((n + 1))
    done < <(find "$folder" -mindepth 1 -maxdepth 1 -type f -size +0c -print0 2>/dev/null)
    printf '%s' "$n"
}

# Made x-large PNGs. A cold run's cache starts empty, so any PNG that exists
# now was written by this run and is current for the file it came from.
xlarge_count() {
    local dir=$1
    [[ -d $dir ]] || {
        printf '0'
        return 0
    }
    find "$dir" -mindepth 1 -maxdepth 1 -type f -name '*.png' -size +0c -print 2>/dev/null |
        wc -l
}

# Globals filled by cold_run so the row code stays in the main flow.
COLD_PREVIEW=
COLD_SHARP=
COLD_NEXT_PRELOADED=
COLD_PREV_PRELOADED=
COLD_NEXT_COLD=
COLD_PREV_COLD=

cold_run() {
    local folder=$1 name=$2 label=$3 cache="$WORK/cache-$2"
    COLD_PREVIEW=
    COLD_SHARP=
    COLD_NEXT_PRELOADED=
    COLD_PREV_PRELOADED=
    COLD_NEXT_COLD=
    COLD_PREV_COLD=
    if ! drop_page_cache "$folder"; then
        die "$label: could not drop every file from the page cache; the cold measurement is invalid"
    fi
    mkdir -p "$cache"
    app_start "$folder" "$WORK/cold-$name.log" "$cache"
    wait_group 60 "$label" preview sharp || true
    wait_group 15 "$label next/previous" \
        next_preloaded prev_preloaded next_cold prev_cold || true
    metrics_parse
    COLD_PREVIEW=${M[preview]:-}
    COLD_SHARP=${M[sharp]:-}
    COLD_NEXT_PRELOADED=${M[next_preloaded]:-}
    COLD_PREV_PRELOADED=${M[prev_preloaded]:-}
    COLD_NEXT_COLD=${M[next_cold]:-}
    COLD_PREV_COLD=${M[prev_cold]:-}
    run_stop "$label"
    rm -rf -- "$cache"
}

# Warm rows assume the folder is cached. --cache fills the shared thumbnail
# cache only; it never writes inside the photo folder.
prewarm_cache() {
    local folder=$1
    echo "$PROG: pre-warming the shared thumbnail cache (photos are not written): \"$BIN\" --cache \"$folder\""
    if ! "$BIN" --cache "$folder"; then
        die "\"$BIN\" --cache \"$folder\" failed; the warm rows need a cached folder"
    fi
}

# Cold MIXED: time from app start until the temporary cache holds an x-large
# PNG for every non-empty photo and video directly in the folder. The app's
# own preview and sharp values only cover visible tiles, which would time 18
# photos and skip 43 videos.
MIXED_TOTAL=
MIXED_MADE=
MIXED_EXPECTED=
MIXED_NOTE=

cold_run_mixed() {
    local folder=$1 label=$2 cache="$WORK/cache-mixed"
    local start deadline timed_out=0
    MIXED_TOTAL=
    MIXED_NOTE=
    MIXED_EXPECTED=$(mixed_expected "$folder")
    if (( MIXED_EXPECTED == 0 )); then
        die "$label: no non-empty photos or videos directly in the folder"
    fi
    drop_page_cache "$folder" ||
        die "$label: could not drop every file from the page cache; the cold measurement is invalid"
    rm -rf -- "$cache"
    mkdir -p "$cache"
    start=$(now_ms)
    app_start "$folder" "$WORK/cold-mixed.log" "$cache"
    deadline=$((start + 60000))
    while :; do
        MIXED_MADE=$(xlarge_count "$cache/thumbnails/x-large")
        if (( MIXED_MADE >= MIXED_EXPECTED )); then
            MIXED_TOTAL=$(($(now_ms) - start))
            break
        fi
        if [[ -z ${APP_PID:-} ]] || ! kill -0 "$APP_PID" 2>/dev/null; then
            break
        fi
        if (( $(now_ms) >= deadline )); then
            timed_out=1
            break
        fi
        sleep 0.5
    done
    MIXED_MADE=$(xlarge_count "$cache/thumbnails/x-large")
    if (( timed_out )); then
        MIXED_NOTE="x-large $MIXED_MADE/$MIXED_EXPECTED, timed out after 60 s"
    elif [[ -z $MIXED_TOTAL ]]; then
        MIXED_NOTE="x-large $MIXED_MADE/$MIXED_EXPECTED, app exited before the cache was complete"
    fi
    run_stop "$label"
    rm -rf -- "$cache"
}

# Argument parsing.
FOLDER_ARG=
while (( $# > 0 )); do
    case $1 in
        -h | --help)
            usage
            exit 0
            ;;
        --)
            shift
            while (( $# > 0 )); do
                [[ -z $FOLDER_ARG ]] || die "only one folder argument is allowed"
                FOLDER_ARG=$1
                shift
            done
            ;;
        -*)
            die "unknown option: $1 (try --help)"
            ;;
        *)
            [[ -z $FOLDER_ARG ]] || die "only one folder argument is allowed"
            FOLDER_ARG=$1
            shift
            ;;
    esac
done

# The folder list lives in the main checkout, never in a worktree.
COMMON_DIR=$(git -C "$REPO_ROOT" rev-parse --path-format=absolute --git-common-dir 2>/dev/null) ||
    die "cannot locate the main checkout (git rev-parse failed in $REPO_ROOT)"
MAIN_ROOT=$(cd -- "$COMMON_DIR/.." && pwd) || die "cannot resolve the main checkout from $COMMON_DIR"
PATHS_ENV=${FONDLY_PATHS_ENV:-$MAIN_ROOT/.local/paths.env}
if [[ ! -f $PATHS_ENV ]]; then
    cat >&2 <<EOF
$PROG: folder list missing: $PATHS_ENV
Create that git-ignored file in the main checkout with shell assignments for:
  BIG   an image folder used by the cached-grid rows
  HEIC  a HEIC image folder used by the cold rows
  MIXED a folder with photos and videos
The real folder names are never stored in this script.
EOF
    exit 2
fi
# shellcheck disable=SC1090,SC1091
source "$PATHS_ENV"

for var in BIG HEIC MIXED; do
    if ! [[ -v $var ]]; then
        die "$PATHS_ENV does not set $var"
    fi
    value=${!var}
    if [[ -z $value ]]; then
        die "$PATHS_ENV sets an empty $var"
    fi
    if [[ ! -d $value ]]; then
        die "$var is not an accessible directory"
    fi
done
if [[ -z $FOLDER_ARG ]]; then
    FOLDER_ARG=$BIG
fi
[[ -d $FOLDER_ARG ]] || die "the folder argument is not an accessible directory"

# Binary.
if [[ -n ${FONDLY_BIN:-} ]]; then
    BIN=$FONDLY_BIN
elif [[ -x $REPO_ROOT/target/release/fondly ]]; then
    BIN=$REPO_ROOT/target/release/fondly
elif [[ -x $REPO_ROOT/target/debug/fondly ]]; then
    BIN=$REPO_ROOT/target/debug/fondly
else
    die "no Fondly binary found; build it or set FONDLY_BIN"
fi
[[ -x $BIN ]] || die "FONDLY_BIN is not executable: $BIN"

for tool in setsid dd mktemp awk git sleep nvidia-smi date find wc grep; do
    command -v "$tool" >/dev/null 2>&1 || die "required tool not found: $tool"
done
if [[ -z ${FONDLY_SKIP_WINDOW_CHECK:-} ]] &&
    ! command -v xdotool >/dev/null 2>&1 &&
    ! command -v xprop >/dev/null 2>&1; then
    die "required tool not found: xdotool or xprop (for the window-visibility check)"
fi
# now_ms needs GNU date; fail here rather than on an empty arithmetic value.
[[ $(now_ms) =~ ^[0-9]+$ ]] || die "date +%s%3N is not supported; GNU date is required for millisecond timings"
CLK_TCK=$(getconf CLK_TCK 2>/dev/null || echo 100)
[[ $CLK_TCK =~ ^[0-9]+$ ]] || CLK_TCK=100

FRAME_MS=${FONDLY_FRAME_MS:-16.7}
[[ $FRAME_MS =~ ^[0-9]+([.][0-9]+)?$ ]] || die "FONDLY_FRAME_MS must be a number"

WORK=$(mktemp -d "${TMPDIR:-/tmp}/fondly-bench.XXXXXX") || die "cannot create a temporary folder"
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM HUP

echo "$PROG: this check opens Fondly windows. Keep them visible; a hidden i3 window draws nothing."
echo "$PROG: cold rows use temporary caches and drop page-cache entries; the real cache is left alone."
if [[ -n ${FONDLY_SKIP_WINDOW_CHECK:-} ]]; then
    echo "$PROG: warning: FONDLY_SKIP_WINDOW_CHECK is set, so window visibility is not checked. Only a fake app may use this; real timings would be invalid."
fi

# --- Warm cache, then the launch row: median of five warm launches. -------
prewarm_cache "$FOLDER_ARG"
launch_values=()
launch_ok=1
for i in 1 2 3 4 5; do
    app_start "$FOLDER_ARG" "$WORK/launch-$i.log" ""
    if wait_group 30 "launch $i" first_frame; then
        metrics_parse
        launch_values+=("${M[first_frame]}")
    else
        launch_ok=0
    fi
    run_stop "launch $i"
done
if (( launch_ok && ${#launch_values[@]} == 5 )); then
    launch_median=$(median "${launch_values[@]}")
    launch_measured="$launch_median ms"
else
    launch_median=
    launch_measured="n/a"
fi

# --- Empty-window PSS baseline. --------------------------------------------
baseline_pss=${FONDLY_BASELINE_PSS:-}
if [[ -n $baseline_pss ]]; then
    [[ $baseline_pss =~ ^[0-9]+([.][0-9]+)?$ ]] || die "FONDLY_BASELINE_PSS must be a number"
else
    mkdir -p "$WORK/empty"
    app_start "$WORK/empty" "$WORK/baseline.log" ""
    if wait_group 30 "baseline" first_frame; then
        sleep 3
        baseline_pss=$(pss_mb "$APP_PID") || baseline_pss=
    else
        baseline_pss=
    fi
    run_stop "baseline"
fi

# --- One warm run: cached visible tiles, preloads, PSS, GPU, CPU at rest. --
WARM_PREVIEW=
WARM_NEXT_PRELOADED=
WARM_PREV_PRELOADED=
WARM_NEXT_COLD=
WARM_PREV_COLD=
WARM_VISIBLE=
WARM_PSS=
WARM_GPU=
WARM_CPU=
warm_first=

app_start "$FOLDER_ARG" "$WORK/warm.log" ""
if wait_group 30 "warm" first_frame; then
    metrics_parse
    warm_first=${M[first_frame]:-}
fi
wait_group 90 "warm" preview sharp || true
wait_group 30 "warm next/previous" next_preloaded prev_preloaded next_cold prev_cold || true
if wait_group 180 "warm ready" ready; then
    metrics_parse
    WARM_PSS=$(pss_mb "$APP_PID") || WARM_PSS=
    WARM_GPU=$(gpu_mb "$APP_PID") || WARM_GPU=
    WARM_CPU=$(cpu_percent "$APP_PID" 10) || WARM_CPU=
else
    WARM_PSS=
    WARM_GPU=
    WARM_CPU=
fi
metrics_parse
WARM_PREVIEW=${M[preview]:-}
WARM_NEXT_PRELOADED=${M[next_preloaded]:-}
WARM_PREV_PRELOADED=${M[prev_preloaded]:-}
WARM_NEXT_COLD=${M[next_cold]:-}
WARM_PREV_COLD=${M[prev_cold]:-}
WARM_VISIBLE=${M[visible]:-}
run_stop "warm"

# --- Cold runs: fresh cache, files dropped from the page cache. ------------
cold_run "$BIG" big "cold BIG"
BIG_COLD_PREVIEW=$COLD_PREVIEW
BIG_COLD_SHARP=$COLD_SHARP
BIG_COLD_NEXT_PRELOADED=$COLD_NEXT_PRELOADED
BIG_COLD_PREV_PRELOADED=$COLD_PREV_PRELOADED
BIG_COLD_NEXT_COLD=$COLD_NEXT_COLD
BIG_COLD_PREV_COLD=$COLD_PREV_COLD

cold_run "$HEIC" heic "cold HEIC"
HEIC_COLD_PREVIEW=$COLD_PREVIEW
HEIC_COLD_SHARP=$COLD_SHARP
HEIC_COLD_NEXT_PRELOADED=$COLD_NEXT_PRELOADED
HEIC_COLD_PREV_PRELOADED=$COLD_PREV_PRELOADED
HEIC_COLD_NEXT_COLD=$COLD_NEXT_COLD
HEIC_COLD_PREV_COLD=$COLD_PREV_COLD

cold_run_mixed "$MIXED" "cold MIXED"

# --- Derive each budget row. ------------------------------------------------
visible_measured=
if [[ -n $WARM_VISIBLE ]]; then
    visible_measured=$WARM_VISIBLE
    visible_note="$WARM_VISIBLE ms (reported)"
elif [[ -n $WARM_PREVIEW && -n $warm_first ]]; then
    visible_measured=$(awk -v p="$WARM_PREVIEW" -v f="$warm_first" 'BEGIN { printf "%.1f", p - f }')
    visible_note="$visible_measured ms (preview $WARM_PREVIEW - first frame $warm_first)"
else
    visible_note="n/a"
fi
(( $(awk -v v="${visible_measured:-0}" 'BEGIN { print (v < 0) ? 1 : 0 }') == 0 )) || visible_measured=

preloaded_values=()
for v in "$WARM_NEXT_PRELOADED" "$WARM_PREV_PRELOADED" \
    "$BIG_COLD_NEXT_PRELOADED" "$BIG_COLD_PREV_PRELOADED" \
    "$HEIC_COLD_NEXT_PRELOADED" "$HEIC_COLD_PREV_PRELOADED"; do
    [[ -n $v ]] && preloaded_values+=("$v")
done
if (( ${#preloaded_values[@]} > 0 )); then
    preloaded_max=$(max_of "${preloaded_values[@]}")
else
    preloaded_max=
fi

jpeg_cold_values=()
for v in "$WARM_NEXT_COLD" "$WARM_PREV_COLD" "$BIG_COLD_NEXT_COLD" "$BIG_COLD_PREV_COLD"; do
    [[ -n $v ]] && jpeg_cold_values+=("$v")
done
if (( ${#jpeg_cold_values[@]} > 0 )); then
    jpeg_cold_max=$(max_of "${jpeg_cold_values[@]}")
else
    jpeg_cold_max=
fi

heic_cold_values=()
for v in "$HEIC_COLD_NEXT_COLD" "$HEIC_COLD_PREV_COLD"; do
    [[ -n $v ]] && heic_cold_values+=("$v")
done
if (( ${#heic_cold_values[@]} > 0 )); then
    heic_cold_max=$(max_of "${heic_cold_values[@]}")
else
    heic_cold_max=
fi

if [[ -n $MIXED_TOTAL ]]; then
    mixed_measured="$MIXED_TOTAL ms (x-large $MIXED_MADE/$MIXED_EXPECTED)"
else
    mixed_measured="n/a ($MIXED_NOTE)"
fi

pss_limit=
if [[ -n $baseline_pss && -n $WARM_PSS ]]; then
    pss_limit=$(awk -v b="$baseline_pss" 'BEGIN { printf "%.1f", b + 40 }')
    pss_measured="$WARM_PSS MB (baseline $baseline_pss + 40)"
else
    pss_measured="n/a"
fi

# --- Print the budget table. ------------------------------------------------
ROW_MEASURE=()
ROW_LIMIT=()
ROW_VALUE=()
ROW_RESULT=()

add_row() {
    local measure=$1 limit=$2 value=$3 result=$4
    ROW_MEASURE+=("$measure")
    ROW_LIMIT+=("$limit")
    ROW_VALUE+=("$value")
    ROW_RESULT+=("$result")
    if [[ $result != PASS ]]; then
        FAILS=$((FAILS + 1))
    fi
}

add_row "Launch to first frame (warm, median of 5)" "200 ms" "$launch_measured" \
    "$(pass_if_le "$launch_median" 200)"
add_row "Visible tiles drawn (cached folder)" "300 ms after first frame" "$visible_note" \
    "$(pass_if_le "$visible_measured" 300)"
add_row "First visit BIG: every visible photo has a preview" "3000 ms" \
    "$(ms_text "$BIG_COLD_PREVIEW")" \
    "$(pass_if_le "$BIG_COLD_PREVIEW" 3000)"
add_row "First visit BIG: every visible photo is sharp" "6000 ms" \
    "$(ms_text "$BIG_COLD_SHARP")" \
    "$(pass_if_le "$BIG_COLD_SHARP" 6000)"
add_row "First visit HEIC: every visible photo has a preview" "6000 ms" \
    "$(ms_text "$HEIC_COLD_PREVIEW")" \
    "$(pass_if_le "$HEIC_COLD_PREVIEW" 6000)"
add_row "First visit HEIC: every visible photo is sharp" "12000 ms" \
    "$(ms_text "$HEIC_COLD_SHARP")" \
    "$(pass_if_le "$HEIC_COLD_SHARP" 12000)"
add_row "First visit MIXED: all photos and videos" "25000 ms" "$mixed_measured" \
    "$(pass_if_le "$MIXED_TOTAL" 25000)"
add_row "Next/previous, preloaded" "1 frame ($FRAME_MS ms)" \
    "$(ms_text "$preloaded_max")" \
    "$(pass_if_le "$preloaded_max" "$FRAME_MS")"
add_row "Next/previous, not preloaded (JPEG)" "200 ms" \
    "$(ms_text "$jpeg_cold_max")" \
    "$(pass_if_le "$jpeg_cold_max" 200)"
add_row "Next/previous, not preloaded (HEIC)" "600 ms" \
    "$(ms_text "$heic_cold_max")" \
    "$(pass_if_le "$heic_cold_max" 600)"
add_row "RAM in the grid, PSS 10 s after scrolling to the end" "empty window + 40 MB" \
    "$pss_measured" "$(pass_if_le "$WARM_PSS" "${pss_limit:-0}")"
add_row "GPU memory while the grid is at rest" "300 MB" \
    "$(unit_text "$WARM_GPU" " MB")" \
    "$(pass_if_le "$WARM_GPU" 300)"
add_row "CPU at rest over 10 s" "0.5%" \
    "$(unit_text "$WARM_CPU" "%")" \
    "$(pass_if_le "$WARM_CPU" 0.5)"

printf '\n%-56s %-24s %-46s %s\n' "Measure" "Limit" "Measured" "Result"
printf '%-56s %-24s %-46s %s\n' \
    "----------------------------------------------------------------------" \
    "------------------------" \
    "----------------------------------------------" \
    "------"
for i in "${!ROW_MEASURE[@]}"; do
    printf '%-56s %-24s %-46s %s\n' \
        "${ROW_MEASURE[$i]}" "${ROW_LIMIT[$i]}" "${ROW_VALUE[$i]}" "${ROW_RESULT[$i]}"
done

if (( FAILS > 0 )); then
    printf '\n%s: %d row(s) FAILED\n' "$PROG" "$FAILS"
    exit 1
fi
printf '\n%s: all rows PASS\n' "$PROG"
exit 0
