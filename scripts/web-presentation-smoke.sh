#!/usr/bin/env bash
set -euo pipefail

default_session="acacia-web-presentation-smoke"
default_viewport="960x448"
default_wait_ms="3500"
active_session=""

usage() {
  printf '%s\n' "usage:"
  printf '%s\n' "  scripts/web-presentation-smoke.sh self-test"
  printf '%s\n' "  scripts/web-presentation-smoke.sh analyze IMAGE [--json]"
  printf '%s\n' "  scripts/web-presentation-smoke.sh run URL [--headed] [--viewport WIDTHxHEIGHT] [--wait-ms MS] [--screenshot PATH] [--session NAME] [--leave-open] [--json]"
}

die() {
  printf 'error: %s\n' "$*" >&2
  exit 1
}

require_tool() {
  command -v "$1" >/dev/null 2>&1 || die "$1 is required"
}

json_escape() {
  local value=${1//\\/\\\\}
  value=${value//\"/\\\"}
  value=${value//$'\n'/\\n}
  printf '%s' "$value"
}

fraction_ge() {
  awk -v left="$1" -v right="$2" 'BEGIN { exit !(left >= right) }'
}

fraction_lt() {
  awk -v left="$1" -v right="$2" 'BEGIN { exit !(left < right) }'
}

parse_stats_value() {
  local stats=$1
  local key=$2
  awk -F= -v key="$key" '$1 == key { print $2 }' "$stats"
}

write_stats() {
  local image=$1
  local stats=$2
  require_tool magick
  require_tool od
  require_tool awk

  [[ -f "$image" ]] || die "image does not exist: $image"

  local dimensions
  dimensions=$(magick identify -quiet -format '%w %h' "$image") || die "failed to inspect image: $image"
  local width=${dimensions%% *}
  local height=${dimensions##* }
  [[ "$width" =~ ^[0-9]+$ ]] || die "invalid image width for $image: $width"
  [[ "$height" =~ ^[0-9]+$ ]] || die "invalid image height for $image: $height"
  (( width >= 64 && height >= 64 )) || die "presentation image is too small: ${width}x${height}"

  {
    printf 'width=%s\n' "$width"
    printf 'height=%s\n' "$height"
    magick "$image" -auto-orient -resize '160x90!' -depth 8 RGB:- \
      | od -An -tu1 -v \
      | awk '
          BEGIN {
            pending = 0
            pixels = 0
            near_black = 0
            dark = 0
            purple = 0
            sum = 0
            sumsq = 0
            min_lum = 999999
            max_lum = -1
          }
          {
            for (i = 1; i <= NF; i++) {
              values[pending++] = $i + 0
              if (pending == 3) {
                r = values[0]
                g = values[1]
                b = values[2]
                pending = 0
                pixels++
                lum = 0.2126 * r + 0.7152 * g + 0.0722 * b
                if (r < 8 && g < 8 && b < 8) {
                  near_black++
                }
                if (lum < 12.0) {
                  dark++
                }
                dominant = r > b ? r : b
                if (dominant >= 80 && r >= 45 && b >= 70 && g <= dominant * 0.62 && (r - b < 0 ? b - r : r - b) <= 120 && dominant - g >= 28) {
                  purple++
                }
                bucket = int(r / 16) "," int(g / 16) "," int(b / 16)
                bins[bucket] = 1
                sum += lum
                sumsq += lum * lum
                if (lum < min_lum) {
                  min_lum = lum
                }
                if (lum > max_lum) {
                  max_lum = lum
                }
              }
            }
          }
          END {
            if (pixels == 0) {
              exit 2
            }
            bin_count = 0
            for (bucket in bins) {
              bin_count++
            }
            mean = sum / pixels
            variance = (sumsq / pixels) - (mean * mean)
            if (variance < 0) {
              variance = 0
            }
            printf "pixels=%d\n", pixels
            printf "near_black_fraction=%.6f\n", near_black / pixels
            printf "dark_fraction=%.6f\n", dark / pixels
            printf "purple_fraction=%.6f\n", purple / pixels
            printf "color_bins=%d\n", bin_count
            printf "luminance_min=%.6f\n", min_lum
            printf "luminance_max=%.6f\n", max_lum
            printf "luminance_stdev=%.6f\n", sqrt(variance)
          }
        '
  } > "$stats"
}

classify_stats() {
  local stats=$1
  local near_black
  local dark
  local purple
  local bins
  local stdev
  near_black=$(parse_stats_value "$stats" near_black_fraction)
  dark=$(parse_stats_value "$stats" dark_fraction)
  purple=$(parse_stats_value "$stats" purple_fraction)
  bins=$(parse_stats_value "$stats" color_bins)
  stdev=$(parse_stats_value "$stats" luminance_stdev)

  if fraction_ge "$near_black" "0.90"; then
    printf '%s\n' "frame is mostly black"
    return 1
  fi
  if fraction_ge "$purple" "0.80"; then
    printf '%s\n' "frame is mostly purple clear color"
    return 1
  fi
  if (( bins < 24 )) && fraction_lt "$stdev" "6.0"; then
    printf '%s\n' "frame is too visually uniform"
    return 1
  fi
  if fraction_ge "$dark" "0.98" && (( bins < 96 )); then
    printf '%s\n' "frame has no meaningful non-dark content"
    return 1
  fi

  printf '%s\n' "presentation contains varied rendered content"
}

print_result() {
  local ok=$1
  local reason=$2
  local image=$3
  local stats=$4
  local as_json=$5
  local width
  local height
  local pixels
  local near_black
  local dark
  local purple
  local bins
  local min_lum
  local max_lum
  local stdev
  width=$(parse_stats_value "$stats" width)
  height=$(parse_stats_value "$stats" height)
  pixels=$(parse_stats_value "$stats" pixels)
  near_black=$(parse_stats_value "$stats" near_black_fraction)
  dark=$(parse_stats_value "$stats" dark_fraction)
  purple=$(parse_stats_value "$stats" purple_fraction)
  bins=$(parse_stats_value "$stats" color_bins)
  min_lum=$(parse_stats_value "$stats" luminance_min)
  max_lum=$(parse_stats_value "$stats" luminance_max)
  stdev=$(parse_stats_value "$stats" luminance_stdev)

  if [[ "$as_json" == "1" ]]; then
    printf '{\n'
    printf '  "ok": %s,\n' "$ok"
    printf '  "reason": "%s",\n' "$(json_escape "$reason")"
    printf '  "screenshot": "%s",\n' "$(json_escape "$image")"
    printf '  "stats": {\n'
    printf '    "width": %s,\n' "$width"
    printf '    "height": %s,\n' "$height"
    printf '    "pixels": %s,\n' "$pixels"
    printf '    "near_black_fraction": %s,\n' "$near_black"
    printf '    "dark_fraction": %s,\n' "$dark"
    printf '    "purple_fraction": %s,\n' "$purple"
    printf '    "color_bins": %s,\n' "$bins"
    printf '    "luminance_min": %s,\n' "$min_lum"
    printf '    "luminance_max": %s,\n' "$max_lum"
    printf '    "luminance_stdev": %s\n' "$stdev"
    printf '  }\n'
    printf '}\n'
  elif [[ "$ok" == "true" ]]; then
    printf 'presentation smoke passed: %sx%s, bins=%s, near_black=%.3f, purple=%.3f, stdev=%.2f, screenshot=%s\n' \
      "$width" "$height" "$bins" "$near_black" "$purple" "$stdev" "$image"
  else
    printf 'presentation smoke failed: %s, %sx%s, bins=%s, near_black=%.3f, purple=%.3f, stdev=%.2f, screenshot=%s\n' \
      "$reason" "$width" "$height" "$bins" "$near_black" "$purple" "$stdev" "$image"
  fi
}

analyze_image() {
  local image=$1
  local as_json=${2:-0}
  local stats
  stats=$(mktemp "${TMPDIR:-/tmp}/acacia-web-presentation-stats.XXXXXX")
  write_stats "$image" "$stats"
  local reason
  if reason=$(classify_stats "$stats"); then
    print_result true "$reason" "$image" "$stats" "$as_json"
    rm -f "$stats"
    return 0
  fi
  print_result false "$reason" "$image" "$stats" "$as_json"
  rm -f "$stats"
  return 1
}

run_agent_browser() {
  local session=$1
  shift
  agent-browser --session "$session" "$@"
}

close_session() {
  local session=$1
  run_agent_browser "$session" close >/dev/null 2>&1 || true
}

cleanup_active_session() {
  if [[ -n "${active_session:-}" ]]; then
    close_session "$active_session"
  fi
}

assert_page_state() {
  local session=$1
  local script='(() => {
    const errorText = document.querySelector("#acacia-error")?.textContent ?? "";
    if (errorText.trim()) {
      return `ERROR|${errorText.trim().replace(/\s+/g, " ").slice(0, 500)}`;
    }
    const canvas = document.querySelector("canvas");
    if (!canvas) {
      return "ERROR|page does not contain a canvas";
    }
    const rect = canvas.getBoundingClientRect();
    const values = [canvas.width, canvas.height, canvas.clientWidth, canvas.clientHeight, rect.width, rect.height];
    if (values.some((value) => !Number.isFinite(value) || value <= 1)) {
      return `ERROR|canvas has unusable size ${values.join(",")}`;
    }
    return `OK|${document.title}|${values.join("|")}`;
  })()'
  local output
  output=$(run_agent_browser "$session" eval "$script")
  output=${output//$'\r'/}
  output=${output//$'\n'/}
  output=${output#\"}
  output=${output%\"}
  output=${output//\\\"/\"}
  case "$output" in
    OK\|*) return 0 ;;
    ERROR\|*) die "${output#ERROR|}" ;;
    *) die "agent-browser eval returned unexpected page state: $output" ;;
  esac
}

run_browser_smoke() {
  local url=$1
  shift
  local viewport=$default_viewport
  local wait_ms=$default_wait_ms
  local screenshot="${TMPDIR:-/tmp}/acacia-web-presentation-$$.png"
  local session=$default_session
  local headed=0
  local leave_open=0
  local as_json=0

  while (($#)); do
    case "$1" in
      --viewport)
        shift
        (($#)) || die "--viewport requires WIDTHxHEIGHT"
        viewport=$1
        ;;
      --wait-ms)
        shift
        (($#)) || die "--wait-ms requires a value"
        wait_ms=$1
        ;;
      --screenshot)
        shift
        (($#)) || die "--screenshot requires a path"
        screenshot=$1
        ;;
      --session)
        shift
        (($#)) || die "--session requires a value"
        session=$1
        ;;
      --headed)
        headed=1
        ;;
      --leave-open)
        leave_open=1
        ;;
      --json)
        as_json=1
        ;;
      *)
        die "unknown run option: $1"
        ;;
    esac
    shift
  done

  [[ "$viewport" =~ ^[0-9]+x[0-9]+$ ]] || die "viewport must be WIDTHxHEIGHT"
  [[ "$wait_ms" =~ ^[0-9]+$ ]] || die "--wait-ms must be an integer"
  local width=${viewport%x*}
  local height=${viewport#*x}
  mkdir -p "$(dirname "$screenshot")"
  require_tool agent-browser
  require_tool magick

  close_session "$session"
  if [[ "$leave_open" != "1" ]]; then
    active_session=$session
    trap cleanup_active_session EXIT
  fi

  if [[ "$headed" == "1" ]]; then
    agent-browser --session "$session" --headed open "$url"
  else
    run_agent_browser "$session" open "$url"
  fi
  run_agent_browser "$session" set viewport "$width" "$height"
  run_agent_browser "$session" wait "$wait_ms"
  assert_page_state "$session"
  run_agent_browser "$session" screenshot "$screenshot"
  analyze_image "$screenshot" "$as_json"
}

self_test() {
  require_tool magick
  local temp_dir
  temp_dir=$(mktemp -d "${TMPDIR:-/tmp}/acacia-web-presentation-self-test.XXXXXX")
  local black="$temp_dir/black.png"
  local purple="$temp_dir/purple.png"
  local varied="$temp_dir/varied.png"

  magick -size 128x72 xc:black "$black"
  magick -size 128x72 "xc:#6e2caa" "$purple"
  magick -size 160x90 plasma:fractal "$varied"

  if analyze_image "$black" 0 >/dev/null 2>&1; then
    rm -rf "$temp_dir"
    die "self-test expected black frame to fail"
  fi
  if analyze_image "$purple" 0 >/dev/null 2>&1; then
    rm -rf "$temp_dir"
    die "self-test expected purple frame to fail"
  fi
  if ! analyze_image "$varied" 0 >/dev/null 2>&1; then
    rm -rf "$temp_dir"
    die "self-test expected varied frame to pass"
  fi

  rm -rf "$temp_dir"
  printf '%s\n' "web presentation smoke self-test passed"
}

main() {
  (($#)) || {
    usage
    exit 2
  }

  local command=$1
  shift
  case "$command" in
    analyze)
      (($#)) || die "analyze requires an image path"
      local image=$1
      shift
      local as_json=0
      while (($#)); do
        case "$1" in
          --json) as_json=1 ;;
          *) die "unknown analyze option: $1" ;;
        esac
        shift
      done
      analyze_image "$image" "$as_json"
      ;;
    run)
      (($#)) || die "run requires a URL"
      local url=$1
      shift
      run_browser_smoke "$url" "$@"
      ;;
    self-test)
      (($# == 0)) || die "self-test does not accept options"
      self_test
      ;;
    -h|--help|help)
      usage
      ;;
    *)
      usage
      exit 2
      ;;
  esac
}

main "$@"
