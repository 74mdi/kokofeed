#!/usr/bin/env python3
"""Check every OAuth client metadata file against the atproto rules.

With no argument it checks the files in site/oauth. With a base URL it
fetches them from the live site and also requires status 200, no redirects
and a JSON content type.
"""
import json
import sys
import urllib.error
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OAUTH_DIR = ROOT / "site" / "oauth"


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *a, **k):
        return None


def problems(doc, url):
    out = []
    if doc.get("client_id") != url:
        out.append(f"client_id {doc.get('client_id')!r} does not equal its own URL")
    if "atproto" not in doc.get("scope", "").split():
        out.append("scope must include atproto")
    if doc.get("dpop_bound_access_tokens") is not True:
        out.append("dpop_bound_access_tokens must be true")
    if doc.get("token_endpoint_auth_method") != "none":
        out.append("public client must use token_endpoint_auth_method none")
    if "authorization_code" not in doc.get("grant_types", []):
        out.append("grant_types must include authorization_code")
    if not doc.get("redirect_uris"):
        out.append("redirect_uris is empty")
    origin = "/".join(url.split("/")[:3])
    for uri in doc.get("redirect_uris", []):
        if doc.get("application_type") == "web" and not uri.startswith(origin + "/"):
            out.append(f"web redirect {uri} must stay on {origin}")
    return out


def main():
    base = sys.argv[1].rstrip("/") if len(sys.argv) > 1 else None
    files = sorted(OAUTH_DIR.glob("client-metadata-*.json"))
    if not files:
        sys.exit("no metadata files found")
    bad = 0
    for f in files:
        local = json.loads(f.read_text())
        url = local["client_id"]
        if base:
            url = f"{base}/oauth/{f.name}"
            opener = urllib.request.build_opener(NoRedirect)
            req = urllib.request.Request(url, headers={"User-Agent": "kokofeed-check/0.0.1 (+https://github.com/74mdi/kokofeed)"})
            try:
                with opener.open(req, timeout=20) as r:
                    ctype = r.headers.get("content-type", "")
                    body = r.read()
                    status = r.status
            except urllib.error.HTTPError as e:
                print(f"FAIL {url}: HTTP {e.code}")
                bad += 1
                continue
            if status != 200 or "application/json" not in ctype:
                print(f"FAIL {url}: status {status}, type {ctype}")
                bad += 1
                continue
            doc = json.loads(body)
        else:
            doc = local
        errs = problems(doc, url)
        for e in errs:
            print(f"FAIL {f.name}: {e}")
        bad += bool(errs)
        if not errs:
            print(f"ok {url}")
    sys.exit(1 if bad else 0)


main()
