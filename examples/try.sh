#!/usr/bin/env bash
# Aura preconf check: needs grpcurl (https://github.com/fullstorydev/grpcurl/releases) and python3.
# Usage: AURA_API_KEY=<key> ./aura-preconf-try.sh [region: ams|fra] [minutes, default 15]
set -euo pipefail
: "${AURA_API_KEY:?set AURA_API_KEY to your key}"
REGION=${1:-ams}; MIN=${2:-15}
EDGE=${AURA_EDGE:-64.130.32.177:7001}   # fra edge; ams 198.13.134.177:7001, New York 45.63.11.162:7001
command -v grpcurl >/dev/null || { echo "install grpcurl first"; exit 1; }
P=$(mktemp -d); trap 'rm -rf "$P"' EXIT
curl -fsSL -o "$P/edge.proto" https://raw.githubusercontent.com/Aura-Boost-io/aura-preconf-client/main/proto/aura/preconfs/edge/v1/edge.proto
g() { grpcurl -H "x-token: $AURA_API_KEY" -import-path "$P" -proto edge.proto "$@"; }
echo "== edge"; g -max-time 10 "$EDGE" aura.preconfs.edge.v1.Feed/GetVersion
echo "== coverage of feed=leader region=$REGION (our validators lead only some slots; silence between them is normal)"
g -max-time 10 -d "{\"feed\":\"leader\",\"region\":\"$REGION\"}" "$EDGE" aura.preconfs.edge.v1.Feed/GetCoverage
echo "== streaming feed=leader region=$REGION for $MIN min (every tx using the ComputeBudget program)"
REQ="{\"feed\":\"leader\",\"region\":\"$REGION\",\"include_slot_status\":true,\"transactions\":{\"all\":{\"account_include\":[\"ComputeBudget111111111111111111111111111111\"]}}}"
g -max-time $((MIN*60)) -d "$REQ" "$EDGE" aura.preconfs.edge.v1.Feed/Subscribe 2>&1 | python3 -u -c '
import sys, json, time
buf, dec, n = "", json.JSONDecoder(), 0
for line in sys.stdin:
    buf += line
    while buf.strip():
        try: m, i = dec.raw_decode(buf.lstrip())
        except ValueError: break
        buf = buf.lstrip()[i:]
        t = time.strftime("%H:%M:%S")
        if "transaction" in m: n += 1; print(t, "tx  slot", m["transaction"].get("slot"), "seq", m["transaction"].get("seq"), "total", n)
        elif "slotStart" in m: print(t, "slot", m["slotStart"].get("slot"), "start (our validator leads)")
        elif "slotEnd" in m: print(t, "slot", m["slotEnd"].get("slot"), "end,", m["slotEnd"].get("transactionCount", 0), "txs in slot")
        elif "ping" not in m: print(t, json.dumps(m)[:200])
    if buf and not buf.lstrip().startswith("{"): print(buf.strip()); buf = ""
print("done:", n, "transactions received")'
