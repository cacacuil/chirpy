#!/usr/bin/env bash
# Idle memory of one app, with every process it started, as the benchmarks
# page measures it (docs/_reference/benchmarks.md).
#
#   scripts/idle-memory.sh LABEL PATTERN [SAMPLES]
#
# PATTERN is matched against full command lines (pgrep -f); the matching
# processes and all their descendants are summed. Take SAMPLES readings (5 by
# default) a second apart and print each, then the median. macOS reads
# phys_footprint with `footprint`, Linux reads Pss from /proc/PID/smaps_rollup.
# Only counts are printed: nothing about the app's content is read.
set -euo pipefail

label=${1:?usage: idle-memory.sh LABEL PATTERN [SAMPLES]}
pattern=${2:?usage: idle-memory.sh LABEL PATTERN [SAMPLES]}
samples=${3:-5}

# The matching processes and every descendant, once each.
family() {
	local queue seen pid child
	queue=""
	for pid in $(pgrep -f -- "$pattern" || true); do
		# This script's own command line holds the pattern too.
		ps -o command= -p "$pid" 2>/dev/null | grep -q idle-memory.sh && continue
		queue="${queue:+$queue$'\n'}$pid"
	done
	seen=""
	while [ -n "$queue" ]; do
		pid=${queue%%$'\n'*}
		[ "$pid" = "$queue" ] && queue="" || queue=${queue#*$'\n'}
		case " $seen " in *" $pid "*) continue ;; esac
		seen="$seen $pid"
		for child in $(pgrep -P "$pid" || true); do
			queue="${queue:+$queue$'\n'}$child"
		done
	done
	echo "$seen"
}

# One process's memory in MB (decimal), or nothing if it is gone.
memory_of() {
	local pid=$1
	if [ "$(uname)" = Darwin ]; then
		footprint "$pid" 2>/dev/null | awk '
			/phys_footprint:/ && !/peak/ {
				n = $2; u = $3
				if (u == "KB") n /= 1000; else if (u == "GB") n *= 1000; else if (u == "B") n /= 1000000
				print n; exit
			}'
	else
		awk '/^Pss:/ { print $2 / 1000; exit }' "/proc/$pid/smaps_rollup" 2>/dev/null || true
	fi
}

readings=()
for _ in $(seq "$samples"); do
	pids=$(family)
	total=0
	count=0
	for pid in $pids; do
		value=$(memory_of "$pid")
		[ -n "$value" ] || continue
		total=$(awk -v a="$total" -v b="$value" 'BEGIN { print a + b }')
		count=$((count + 1))
	done
	if [ "$count" -eq 0 ]; then
		echo "no running process matches '$pattern'" >&2
		exit 1
	fi
	readings+=("$total")
	printf '%s: %.1f MB in %d processes\n' "$label" "$total" "$count"
	sleep 1
done

median=$(printf '%s\n' "${readings[@]}" | sort -n | awk '{ v[NR] = $1 } END { print (NR % 2) ? v[(NR + 1) / 2] : (v[NR / 2] + v[NR / 2 + 1]) / 2 }')
printf '%s: median %.1f MB of %d samples\n' "$label" "$median" "$samples"
