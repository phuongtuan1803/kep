#!/bin/bash
# Runs one test file as several isolated sessions at the same time: split.sh <parts> <test file>
cd "$(dirname "$0")/.."; N=$1; F=$2; mapfile -t T < <(grep -oP '^def \Ktest_\w+' "$F"); P=(); O=target/split-$(basename "$F" .py)
for ((i = 0; i < N; i++)); do
  S=(); for ((j = i; j < ${#T[@]}; j += N)); do S+=("${T[j]}"); done
  TAG_SUFFIX=-$i python3 "$F" "${S[@]}" > "$O-$i.txt" 2>&1 & P+=($!)
done
R=0; for ((i = 0; i < N; i++)); do wait "${P[i]}" || R=1; grep -aE '^(ok|FAIL|     )|passed|Error|  File|stopped' "$O-$i.txt" || { echo "part $i printed nothing"; R=1; }; done
exit $R
