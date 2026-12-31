#!/bin/sh
# Refuse to start a walk against a fixture whose certificates are about to expire.
#
# The fixture certificates were issued for two days, so both the CA and the leaf expired at
# 17:20:06Z on 31 December 2026. Every walk after that moment was refused for expiry while it
# believed it was testing something else, and nothing in the walk said so: a fixture that expires
# redefines the test on its own schedule. The negative result from 14:15Z the same day survives
# because it ran before that boundary.
#
# Run this first, every time, and put the printed dates in the evidence file next to the result.
# Usage: fixture-preflight.sh CA_CERT LEAF_CERT [DAYS]
set -u
ca=${1:-}
leaf=${2:-}
days=${3:-30}
if [ -z "$ca" ] || [ -z "$leaf" ]; then
    echo "usage: $0 CA_CERT LEAF_CERT [DAYS]" >&2
    exit 2
fi
now=$(date -u +%s)
bad=0
for cert in "$ca" "$leaf"; do
    if [ ! -r "$cert" ]; then
        echo "FAIL  $cert is not readable"
        bad=1
        continue
    fi
    start=$(openssl x509 -in "$cert" -noout -startdate 2>/dev/null | sed 's/^notBefore=//')
    end=$(openssl x509 -in "$cert" -noout -enddate 2>/dev/null | sed 's/^notAfter=//')
    if [ -z "$end" ]; then
        echo "FAIL  $cert is not a certificate this can read"
        bad=1
        continue
    fi
    end_s=$(date -u -d "$end" +%s 2>/dev/null || echo 0)
    left_days=$(( (end_s - now) / 86400 ))
    echo "$cert: valid $start to $end, $left_days days left"
    if [ "$end_s" -le "$now" ]; then
        echo "FAIL  $cert expired at $end, so a walk now would test expiry and call it something else"
        bad=1
    elif [ $(( end_s - now )) -lt $(( days * 86400 )) ]; then
        echo "FAIL  $cert expires within $days days, so renew it before a walk rather than during one"
        bad=1
    fi
done
if [ "$bad" -ne 0 ]; then
    echo "fixture red, do not start the walk"
    exit 1
fi
echo "fixture ok"
