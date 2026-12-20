#!/usr/bin/env sh
# Optional public benchmark inputs. See BENCHMARKS.md for licenses and scope.
set -eu
cd "$(dirname "$0")/.."
mkdir -p runs/data
cd runs/data
get() {
    if [ ! -e "$1" ]; then
        tmp=$(mktemp "./$1.XXXXXX")
        trap 'rm -f "$tmp"' EXIT
        curl --proto '=https' --proto-redir '=https' -fsSL --retry 2 --max-time 300 -o "$tmp" "$2"
        mv "$tmp" "$1"
        trap - EXIT
    fi
}
sm=https://huggingface.co/datasets/emmatliu/StateMemBench/resolve/0c96fed6c13644458e8b764d9136e9b19462fd9f/data
get set_a.jsonl "$sm/set_a.jsonl"
get set_b.jsonl "$sm/set_b.jsonl"
get longmemeval_s_cleaned.json https://huggingface.co/datasets/xiaowu0162/longmemeval-cleaned/resolve/98d7416c24c778c2fee6e6f3006e7a073259d48f/longmemeval_s_cleaned.json
get tasks.json https://raw.githubusercontent.com/sierra-research/tau2-bench/9daa383b5fe51615248e320759c86a9e100ba5fa/data/tau2/domains/banking_knowledge/tasks.json
echo "Use cargo run --release --example pilots -- runs/data 42 to verify and select."
