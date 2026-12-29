# The Android signing key

Every Android build from 0.1.8 on is signed with one key. Android refuses to install an update
signed with a different one over an existing install, so the identity of this certificate is part of
the app's contract with the people who have it.

## The certificate

Read from the published `kokofeed-v0.1.11-android.apk` (sha256
`d6145b01f689cc4862d2b7093f5ed54d61481887173cb5dd80dbde470cfeabe5`), out of the APK Signing Block:

- subject: `C = MA, O = Kokofeed, CN = Kokofeed`, self-issued
- valid from 2026-12-29T06:11:29Z to 2054-05-16T06:11:29Z
- SHA-256 fingerprint:
  `59:65:4B:00:0C:F6:42:93:97:4C:05:72:2B:3A:21:2C:80:BB:94:33:B9:87:71:7D:65:1C:12:2B:0C:BF:92:18`
  (without the colons, `59654b000cf64293974c05722b3a212c80bb9433b987717d651c122b0cbf9218`)

The APK is signed with APK Signature Scheme v2: the signing block carries the v2 pair
`0x7109871a`, no v3 pair, and no `META-INF` certificate, so a verifier that only knows v1 sees
nothing. The binary manifest carries no `debuggable` and no `testOnly` attribute.

## Where the key lives

The keystore file is on the build host at `/data/home/kf/kokofeed-android.keystore`, alias
`kokofeed`. The same bytes are in the repository secrets, which is how CI signs:

- `KOKOFEED_KEYSTORE_BASE64` the keystore itself
- `KOKOFEED_KEYSTORE_PASSWORD`
- `KOKOFEED_KEY_ALIAS`
- `KOKOFEED_KEY_PASSWORD`
- `KOKOFEED_CERT_SHA256` the fingerprint above, without colons

Those two copies are the whole of it, and they are not a backup. They survive each other: losing the
host file leaves the secrets, and losing the secrets leaves the host file. They do not survive the
loss of the repository or the account, because the secrets live in it, and they are not a copy
anyone can retrieve on demand, because GitHub never shows a secret's value again once it is set.
Where a third copy lives, if anywhere, is the owner's decision.

If both are lost, no future build can update an existing install: everyone has to uninstall first,
and the uninstall takes the app's local data with it.

## What stops a wrong key from shipping

The android job in `.github/workflows/release.yml` refuses to upload unless all of these hold:

- the keystore secret is not empty, so a run without it stops rather than building an unsigned APK
- `apksigner verify --print-certs` reports a certificate SHA-256 digest equal to
  `KOKOFEED_CERT_SHA256`, so a build that fell back to the debug key fails the job
- `aapt2 dump badging` reports a `versionName` equal to the tag, so an APK cannot be attached to a
  release whose version it does not carry

A build from source without the environment variables stays unsigned, which is what a build from
source should be.

## Rebuilding the keystore from the secret

This works only if you hold the base64 string itself, from wherever it was first made. The secret in
the repository cannot be read back, so a lost host file with no other copy is a lost key.

```sh
printf '%s' "$KOKOFEED_KEYSTORE_BASE64" | base64 -d > kokofeed-android.keystore
keytool -list -keystore kokofeed-android.keystore \
  -storepass "$KOKOFEED_KEYSTORE_PASSWORD" -alias "$KOKOFEED_KEY_ALIAS"
```

The second command is the check that matters: it prints the certificate's fingerprint, and it fails
loudly if the password or the alias is wrong. A wrong password or alias at that moment is not
recoverable from the base64 alone; the keystore decrypts with the password it was made with, and
nothing else. The fingerprint it prints must be the one at the top of this file.

## If the key is ever replaced

It can be, deliberately. The cost is that every existing install must be uninstalled and loses its
data, so it is a decision for the person who owns the app, not a side effect of a workflow change.
When it happens, this file gets the new fingerprint, `KOKOFEED_CERT_SHA256` gets the new digest, and
the release notes say plainly that the key changed and what it costs.
