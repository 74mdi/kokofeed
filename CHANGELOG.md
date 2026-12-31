# Changelog

## 0.1.24

A second account can be added on Android, and the composer is what the app opens on.

- The sign-in form was drawn only when no account was signed in, so on a phone holding one account the only way to reach another was to remove the first. The chips, the switch and the per-account draft were all built for more than one account and the way in was missing. An `Add account` control beside the chips now opens the same form beside the account that is already signed in, and a finished sign-in or `Cancel` closes it.
- The theme tokens took the whole top of a phone screen, which put the composer, the `Post` button and the `Posting as` line below the fold: the app opened looking like a theme editor. On a phone the panel now sits behind an `Appearance` control that is itself in the first screenful, and opening it shows every token at full size with `Hide appearance` under it. Nothing was removed and nothing was squeezed. A window 600dp or wider keeps the panel visible, because the reason to fold it is space.
- The address the sign-in opens is no longer written to the log. It was there so a harness could drive a sign-in by hand, and the harness reads the started intent instead.
- The one line the app still writes about a failure now names the operation it happened in and cannot carry a credential: anything shaped like a token, a `Bearer` value, or a keyed value for `token`, `code`, `secret`, `password` or `authorization` is replaced before the line is written, and the decision is made by the shape rather than by whoever wrote the message. The function lives in the core with tests, so it runs in the gate on every change instead of needing a device.
- Debug builds trust a certificate installed as a user certificate, and release builds do not. That is what makes a server on a private address walkable on a device at all; the release-side trust decision is still to come.

Not proven in this release:

- The walk of the published binary: the frames for the opening screen, the open appearance panel, and two accounts with the per-account draft are taken after it publishes, on the released build.
- The web and iOS clients still act as one account. Android now adds and switches; those two are next.
- Everything the previous releases listed as not proven still stands.

## 0.1.23

An account chip switches accounts, and a search no longer hides the timeline.

- The label on an account chip was the delete target: every chip was one button whose whole surface removed that account, so pressing a name to use it dropped the sign-in. The label now chooses the account, the chosen chip draws in the primary style so the active account is visible without a press, and removal has its own control beside it that asks before it acts.
- The timeline, the composer and every request follow the chosen account instead of always the first one held. A switch takes the old account's page, timeline, open thread and profile with it, and an unposted draft waits for the account it was written for, so switching back returns it and switching away cannot post it as someone else.
- The choice is written to the preferences file and survives a restart.
- After one search the home timeline never came back: the search page was drawn whenever one was held, the timeline only in the other branch, and nothing ever cleared it. The window now draws the search page only while the field still holds the query that produced it, so emptying the field brings the timeline back.

Not proven in this release:

- The switch, the confirm and the frames for both, until the published binary is walked.
- Android, iOS and the web client still act as their first account and have no switch. They are next in that order: Android, then the web, then iOS when it can be built.
- Everything the previous releases listed as not proven still stands.

## 0.1.22

A follow that is waiting to be approved says so.

- On an account that has to approve followers, a follow becomes a request: the server leaves the follower count alone and answers `following: false, requested: true`. The button already read "cancel request", which only says something to someone who knows how that works, and nothing on the screen said why the count had not moved. The profile now carries one line under the button: "This account has to approve the request before the follow counts."
- The line is drawn only while the request is open, and goes when the account accepts it.

Not proven in this release:

- The line in a window on the published binary, until that frame is taken.
- Everything the previous releases listed as not proven still stands.

## 0.1.21

A profile you already follow opens saying so.

- A Mastodon account answer carries no relationship, so opening a profile this account already followed put the button back to "follow" beside a follower count that said otherwise. The profile now reads the relationship as well and shows what it says, the same rule the press has followed since 0.1.19.
- Seen on the published v0.1.20 binary before this: following a person, pressing Back and opening them again showed "6 followers" with the action reading "follow". The frames for this release are taken after it publishes, on the published binary.

Not proven in this release:

- The reopen case in a window, until the published binary is walked.
- Everything the previous releases listed as not proven still stands.

## 0.1.20

A follow keeps the relationship the press returned, and this release carries the notes it needs.

- The refetch added in 0.1.18 asked the server for the profile again after a follow and then replaced the whole profile with that answer. A Mastodon account answer carries no relationship, so the button went back to reading "follow" beside a follower count that had just moved to 6. The refetched profile now keeps the relationship the press returned, so the count and the button agree with the server after the press.
- 0.1.19 was tagged before a changelog section existed for it, so its release run stopped at the step that reads this file and published nothing. The tag stays where it is, as tags do here; this release carries the same code and the section it needs.

Seen in a window, on the published v0.1.18 binary: 5 followers with the action reading "follow", then 6 followers with the action still reading "follow" (`docs/img/0.1.18-follow-after-count-only.png`). That frame is the defect this release fixes. The stale count it replaced is `docs/img/0.1.17-follow-stale-count.png`, where v0.1.17 flipped the button and left the count at 5 with 6 on the server.

Not proven in this release:

- The button reading "unfollow" beside the new count on a published binary. The rule has a green gate; the frames follow.
- Everything the previous releases listed as not proven still stands.

## 0.1.19

A follow keeps the relationship the press returned.

- The refetch added in 0.1.18 asked the server for the profile again after a follow and then replaced the whole profile with that answer. A Mastodon account answer carries no relationship, so the button went back to reading "follow" beside a follower count that had just moved to 6. The refetched profile now keeps the relationship the press returned, so the count and the button agree with the server after the press.

Seen in a window, on the published v0.1.18 binary: 5 followers with the action reading "follow", then 6 followers with the action still reading "follow" (`docs/img/0.1.18-follow-after-count-only.png`). That frame is the defect this release fixes. The stale count it replaced is `docs/img/0.1.17-follow-stale-count.png`, where v0.1.17 flipped the button and left the count at 5 with 6 on the server.

Not proven in this release:

- The button reading "unfollow" beside the new count on a published binary. The rule has a green gate; the frames follow.
- Everything the previous releases listed as not proven still stands.

## 0.1.18

A follow no longer leaves a count it knows is stale, and three failures that had no line have one.

- Pressing follow on a profile updated the button from the server's answer and left the follower and following counts as they were before the press, so the window showed "unfollow" beside a number it knew the press had just changed. A successful follow now asks the server for the profile again, with the status line saying it is loading while that happens.
- The web page had three places that could fail without saying anything: the notifications tab threw and left the tab saying "Loading…" for ever, removing an account threw and left the chip in place with no word, and saving the look threw after the look had already been applied, so the window looked changed while the file said otherwise. Each now says what happened in the same plain sentence the rest of the page uses.

Decided, not built: no client has a notification badge or an unread count, and that is now written down as deliberate (decision 055) rather than left as a gap. A count that is only true at load time is a number the client cannot keep true, and none of the clients polls in the background.

Not proven in this release:

- **The follow counts in a window.** The rule is in shared code and compiles, but nobody has watched the counts change after a press on a published binary yet; the frames follow.
- Everything the previous releases listed as not proven still stands.

## 0.1.17

Surfaces that show a result no longer claim to know something they do not.

- The web timeline said "Nothing here yet." and the notifications tab said "No notifications." whenever a load finished, including a load that failed. An error line and a claim that the list was empty sat on the same screen. Both now say it only after a load came back with no failures, so a failed load leaves its own sentence standing alone.
- The desktop did the same on two surfaces. The timeline said "Nothing here yet." and an open profile said "No posts here yet." after the fetch that would have filled them failed. Both ask the error line what it is about and stay quiet when the failure was theirs, and the timeline stays quiet when an account reported a problem as well.
- The pair of frames for the desktop side comes from this release's linux binary: a timeline whose fetch failed shows the failure and no empty line.

Not proven in this release:

- **The empty states, in a window.** The rule is proved by unit tests, and the web build, its type check and its 31 tests pass, but the frames for the web side come from the page this release deploys and the desktop pair from its own binary, both taken after publishing rather than before it.
- Everything the previous releases listed as not proven still stands.

## 0.1.16

The window's error line now knows what it is about, and a success clears only its own.

- The desktop window kept one error line and no idea what it was about, so a request that succeeded could not clear it. A failure on a profile stayed on screen after the next request worked, and a successful save of the look left the failed one above it. Clearing on every success instead would have let a timeline refresh wipe the sentence about a post that did not publish.
- The line now carries its kind, taken from the message that raised it, and a success clears the line only when the kind matches: the timeline and its paging, a like or a boost, a thread, a search, a profile and its older posts, the follow button, publishing, and the look. A failure from before the window opened has a kind of its own, so the sign-in form's success cannot clear it.
- The pair of frames for it comes from this release's linux binary: `docs/img/desktop-error-line-failure.png` is an import from a theme file that is not there, and `docs/img/desktop-error-line-cleared.png` is the same window after an export that worked, with that line gone and the standing keystore line above it untouched.

Not proven in this release:

- **The error line on macOS and Windows.** The pair of frames was driven on linux. The rule itself is in shared code with unit tests, but nobody has watched a macOS or Windows window clear the line.
- **iOS on a phone, and iOS sign-in anywhere.** The app runs on a simulator, and a simulator build with signing off has no keychain, so signing in on iOS is untested on every target.
- **An accepted follow on a live server.** The fixture used for the desktop runs makes every account locked, so a follow becomes a request there and the accepted state has only a unit test.
- Everything the previous releases listed as not proven still stands.

## 0.1.15

The file that keeps sign-ins now says what is wrong with it, and the window shows that sentence instead of filing it behind a details button.

- A file that exists and cannot be read is an error that names the file, gives the reason, and says Kokofeed will not replace a file it cannot read. It used to be treated as an empty store, so a permissions problem looked exactly like a fresh install with no accounts.
- A file holding something Kokofeed did not write stops the open at the first such line, with the file and the line number: "line 1 is not something Kokofeed wrote. Move that file aside and sign in again." Lines without a tab used to be skipped, which made a foreign file look empty.
- That sentence is now the one the window shows. It used to be cut at its first colon and pushed behind the details button, so the window said only "The secure store failed" at the moment the file was the whole story.
- The choice of the file store is written down only once the file can actually be used. It used to be saved before the store was opened, so a file that could not be read or written left a preference that sent every later start down the same broken path, with no way back to the button.

Not proven in this release:

- **Windows and macOS behaviour of the file store.** The 0600 calls are `cfg(unix)`, so on Windows the file relies on the account's own folder permissions, and nothing here was run on Windows. The two new file states were proved on Linux.
- **The file store under a real instance.** The session frames still come from a test server over a private address, not mastodon.social or bsky.app.
- Everything the previous releases listed as not proven still stands.

## 0.1.14

The file that keeps sign-ins now says what is wrong with it instead of looking empty.

- A file that exists and cannot be read is an error that names the file, gives the reason, and says Kokofeed will not replace a file it cannot read. It used to be treated as an empty store, so a permissions problem looked exactly like a fresh install with no accounts.
- A file holding something Kokofeed did not write stops the open at the first such line, with the file and the line number: "line 1 is not something Kokofeed wrote. Move that file aside and sign in again." Lines without a tab used to be skipped, which made a foreign file look empty.
- The choice of the file store is written down only once the file can actually be used. It used to be saved before the store was opened, so a file that could not be read or written left a preference that sent every later start down the same broken path, with no way back to the button.

Not proven in this release:

- **Windows and macOS behaviour of the file store.** The 0600 calls are `cfg(unix)`, so on Windows the file relies on the account's own folder permissions, and nothing here was run on Windows. The two new file states were proved on Linux.
- **The file store under a real instance.** The session frames still come from a test server over a private address, not mastodon.social or bsky.app.
- Everything the previous releases listed as not proven still stands.

## 0.1.13

A keystore that does not answer is now a fact the window keeps, and a way out that says what it costs. Two zbus advisories are also cleared.

- Desktop: a keystore failure gets its own standing line instead of sharing the message line, so Refresh can no longer erase it. It reads "Kokofeed keeps sign-ins in the system keyring, and it did not answer, so this sign-in cannot be saved. Start one (gnome-keyring or KWallet on Linux) and try again." The same line is raised when the keystore fails while accounts are being read at boot, which is why the panel no longer promised a keystore that had just failed.
- Desktop: where the person is stuck, the panel offers the way out rather than the promise. When the keystore has failed, the sentence under the field names the file, says only you can read it, and says the key sits in that file in plain text, with one button under it. Once the file store is chosen, the same sentence names the file and the plain-text consequence instead of the keystore. On Windows that file relies on the account's own folder permissions.
- Desktop: the file store is opt-in, off by default, one file at `secrets.kokofeed` in the config folder, created 0600 and re-set 0600 on every write, and written by renaming a temporary file over the real one so a failed write leaves the previous file whole.
- The local gate now runs `cargo deny check` as its fourth step, the same command ci runs, so a fresh advisory goes red on the host instead of on a pushed commit.
- Security: `keyring` moves from 3.6.3 to 4.2.0 with its `v1` feature, which takes `zbus` 4 out of the tree, and `zbus` 5.19.2 with `zvariant` 5.15.2 replace 5.19.1 and 5.15.1. That clears RUSTSEC-2026-0740, one message that can cut a program off from D-Bus or use up its memory, and RUSTSEC-2026-0741, untrusted data that can use up memory or cause a panic. There is no patched `zbus` 4 and `keyring` 3.6.3 requires `zbus ^4`, so the keystore crate had to move; its API calls are unchanged, which the test suite and a sign-in against a test server both show.

Not proven in this release:

- **Windows and macOS behaviour of the file store.** The 0600 calls are `cfg(unix)`, so on Windows the file relies on the account's own folder permissions, and nothing here was run on Windows. The keystore path was exercised on Linux only.
- **The file store under a real instance.** The session behind the 0600 proof ran against a test server over a private address, not against mastodon.social or bsky.app.
- Everything the previous releases listed as not proven still stands.

## 0.1.12

A private address is somewhere the client will go now, and a keystore that stops answering says so.

- Desktop: a sign-in waiting on the system keystore no longer says "Waiting for your browser..." while it is waiting on something else. The wait has a deadline of twenty seconds, and when it passes the window says "The system keystore did not answer within twenty seconds, so nothing was saved."
- A saved sign-in is written beside the old one and the key is pointed at it in one write, so a refresh that fails partway leaves the account as it was rather than half-written.
- Loopback, the three private ranges, link-local addresses and LAN names are accepted. What is still refused is an address that is not a host at all, anything that is not https, and an address carrying a name and password. Decision 053 has the reasoning.
- The post actions have room between them now, so a click that misses one lands on nothing instead of on the one beside it.
- A name that resolves to a private address is followed, loopback included. The client is one person's own program on their own machine, with no other tenant to protect, so a name that points at their own server is the answer they asked for. If a future version ever runs a server of its own, the rule comes back with it.

Not proven in this release:

- **The spacing between the post actions.** The change is in this build, and no frame shows it: the published binary could not be driven to a signed-in timeline on the build host, so this one has no visual proof yet.

- The keystore deadline has a test with a one-second deadline, but nobody has watched it fire against a real locked keystore.
- A whole session over a private address: an account saved and a timeline drawn from a server on one. The connection, the authorization and the token exchange over a private address were run and worked; the account write is what stopped on the machine this was tried on.

## 0.1.11

A sign-in that fails now says what to do about it, not only what went wrong.

- Desktop: a name that does not resolve reads "That address does not exist. Check the server name and try again."; a server that refuses the connection reads "That server refused the connection. It may be down, or the port may be wrong."; and a connection that closed before the request was sent reads "That connection closed before the request was sent, so nothing happened. Try again." The technical text, the resolver's own words or the socket error, stays behind the details button in all three.
- One table in `kokofeed-http` holds those sentences, keyed to the words each error prints, and both the window and the hub read it, so the two cannot drift apart. A test fails the build if a reworded error leaves a key behind.
- Everything 0.1.10 carried stands: the signed Android APK, the Linux build against an older glibc, and the three causes told apart.

Not proven in this release:

- **A refusal and a dropped connection seen on a real server.** The address sentence has a frame from the published binary; the other two have unit tests over the client's own words.
- Everything the previous releases listed as not proven still stands.


## Unreleased

Nothing yet.

## 0.1.10

A connection that fails now says which way it failed, instead of one sentence for three different problems.

- Desktop: the window names the cause in one sentence. A name that does not resolve reads "That address does not exist", a server that refuses the connection reads "That server refused the connection", and a connection that closed before the request was sent reads "The connection closed before the request was sent". The technical text, the resolver's own words or the socket error, stays behind the details button in all three. The window draws the first sentence the client records for each cause; the advice the client also carries, such as "Check the server name and try again", does not reach the screen on the sign-in path yet.
- Proved on the published Linux binary: the released file was downloaded, unpacked and run on an older distribution, and a name that does not resolve drew that first sentence (`docs/img/published-address-does-not-exist.png`, with the resolver's words behind details in `docs/img/published-address-details.png`).
- Checks: three tests pin each cause to its sentence, reading the chain of causes where the HTTP client records the difference.
- The signed Android APK and the Linux build against an older glibc both stand from 0.1.9, and the uninstall sentence still applies to anyone coming from 0.1.7's debug build.

Not proven in this release:

- **A refused connection seen on a real server.** The refusal sentence has a unit test over the client's own words, not a frame from a server that refused.
- Everything the previous releases listed as not proven still stands.
- **No macOS archive is attached.** The macos-latest job was never given a runner: it sat unacquired for fifteen minutes and was cancelled, so this release carries the Linux build, the Windows build, the web bundle and the signed Android APK.

## 0.1.9

The Linux file in this release starts on the distributions people actually run. The two before it did not: they were built on the newest Ubuntu and asked for a glibc newer than Debian 13 has, so the app refused to start there with a loader error.

- Linux: the desktop binary is built on Ubuntu 22.04, which carries glibc 2.35, older than Debian 13's 2.41 and older than most machines this will be tried on. The v0.1.7 and v0.1.8 files asked for `GLIBC_2.43`, and the 0.1.7 one was checked against a Debian 13 host, where it would not start at all.
- Android: the signing from 0.1.8 stands. The APK is signed with the release key, reports its own version, and is not debuggable. **If you installed the Android file from 0.1.7, uninstall it once before installing this one**, because 0.1.7 shipped a debug build under a different key and Android will not replace one key's package with another's.

Not proven in this release:

- **Installing this APK over the 0.1.7 debug build on a device.** The key mismatch that makes the uninstall necessary is a property of Android, and it was not exercised on the emulator.
- Everything the previous releases listed as not proven still stands, including iOS and a Mastodon account that is really the user's.

## 0.1.8

The Android file in this release is signed with a release key, and the APK now reports the version it was built from. Until now every release carried a debug build.

- Android: the release APK is signed with the project's release key, held in the repository secrets, and the workflow refuses to upload it unless `apksigner verify --print-certs` reports the certificate digest the secrets expect. The certificate's SHA-256 digest is 59654b000cf64293974c05722b3a212c80bb9433b987717d651c122b0cbf9218.
- Android: the APK reports `versionName` 0.1.8 and `versionCode` 108, taken from the tag rather than from a number in the source, and the workflow refuses to upload unless `aapt2 dump badging` on the built file agrees with the tag. Before this, every APK said 0.1.0 and code 1.
- Android: the package is no longer debuggable, which the same badging check confirms.
- Checks: a build from source without the keystore stays unsigned instead of failing, so nothing in the ordinary build path needs a secret.

**If you installed the Android file from 0.1.7, uninstall it once before installing this one.** 0.1.7 shipped a debug build, which carries a different signing key, and Android will not replace one key's package with another's. Uninstalling takes the app's saved data with it; there is no way around that except uninstalling once now.

Not proven in this release:

- **Installing this APK over the 0.1.7 debug build on a device.** The key mismatch that makes the uninstall necessary is a property of Android, and it was not exercised on the emulator in this run.
- **The release workflow's signed-APK path end to end.** It runs for the first time on this tag; the local proof and the checks in it are what this release has behind it until the published file is verified.
- Everything the previous release listed as not proven still stands, including iOS and a Mastodon account that is really the user's.

## 0.1.7

The desktop window can find people and posts, open a profile, and say what happened when a follow has not been accepted yet. A failure reads as one sentence with the plumbing behind a button, and a connection that fails is tried again wherever repeating cannot do harm.

- Desktop: a search field asks the server for people and posts and draws both, and a person opens a profile with their name, handle, follower and following counts, follow state and their posts. Frames: `docs/img/desktop-search.png` for the search results and `docs/img/desktop-profile.png` for a profile.
- Desktop and web: a follow the server has not accepted yet reads "cancel request", and pressing it withdraws the request, instead of the button looking like it did nothing at all. `docs/img/desktop-follow-request.png` shows the pending state on a locked account.
- Desktop: a failure draws one sentence and keeps the technical detail behind a details button that starts closed, so a dropped connection no longer prints a rustls documentation URL across the window (`docs/img/desktop-error-sentence.png`, `docs/img/desktop-error-details.png`). Starting another action clears the line, so a stale failure cannot outlive it.
- Every failure sentence in the protocol and core errors now starts with a capital, in the core, so each client gets it without knowing about it.
- Connections: a request whose connection failed before any part of it was written is repeated whatever the method. Mastodon's follow, unfollow, like, boost, mute and block are marked safe to repeat, because sending one twice ends in the same state, and are tried again after a connection failure. Publishing still waits for its idempotency key. Two tests on a loopback socket pin how a dropped pooled connection is classified, and the answer is that it is not told apart from one that arrived, which is why the calls that set a state carry the retry themselves.
- Checks: 21 tests in the http crate including the two socket tests, 71 in the mastodon crate, and clippy with unwrap, expect and panic denied over the whole workspace.
- Kept from 0.1.6: on a machine with no system keyring, signing in says the secure store failed and names the reason in the window rather than doing nothing.

Not proven in this release:

- **The macOS archive attaching to a published release after the fact.** No macOS runner has been granted inside the deadline, so the path that uploads it later has still not run for real.
- **The release gate's deadline branch.** It has not yet had to decide about a build that ran and failed, only about one that never came.
- **iOS.** The first real iOS build passed on 1f3ecfa, after 0.1.6 had already been published, so 0.1.6 carried no iOS binary. This release attaches one if a macOS runner is granted, and the notes say which happened.
- **A Bluesky post that meets a dropped pooled connection.** It fails once and is not repeated, because a repeat would post twice. The failure is visible and can be retried by hand; that trade was taken on purpose rather than building a draft and swap for it.
- **An accepted follow on a live server.** The test server makes every account it creates locked, so a follow there always becomes a request, and the accepted case has only a unit test behind it.
- **Mastodon against a real account.** The desktop and the web were signed in to a throwaway GoToSocial server on the build host, which is a real server but not the account this is for.

## 0.1.6

The desktop client now draws a post as rich text, so a mention, a hashtag and a link read as three different things there, the way they already did on the web. The frame is `docs/img/desktop-rich-text.png`: the signed-in desktop on a throwaway server, one post carrying all three, with the capture path proved against seven known colours first.

- Desktop: a post's mentions and hashtags draw in the design system's mention colour and its links in the accent, instead of the whole body as one colour. Measured in that frame, the mention and the hashtag draw rgb(230, 194, 116), the theme's #e6c274, and the link draws rgb(143, 180, 232), the accent #8fb4e8.
- Desktop: on a machine with no system keyring, signing in says "the secure store failed" and names the reason in the window rather than doing nothing, which is what a person needs to see there. That sentence is the evidence for this one, and it came from running it on a host with no keyring.
- Web: a mention and a hashtag draw in the design system's own colour rather than the link colour, so they read as different things from a link, and the focused post in a thread uses the theme's highlight. This was a call on this side rather than a request, so say if you would rather mentions stayed the same colour as links.
- Checks: a colour token that no client draws now fails the build instead of sitting in the design system looking used.
- Checks: a capture path is validated against blocks of known colour before any screenshot is used to claim something about colour.
- Web: composing, searching, the profile view and notifications were run signed in on the deployed build and each answered 200, with the frames in `docs/img/web-live-*.png`.
- Release: the checksums file is built whatever the desktop jobs do, so a macOS runner that never comes no longer leaves a published release with sums covering one asset and four others uncovered.

Not proven in this release:

- **The macOS archive attaching to a published release after the fact.** No macOS runner has been granted inside the deadline, so the path that uploads it later has still not run for real.
- **The release gate's deadline branch.** It has not yet had to decide about a build that ran and failed, only about one that never came.
- **iOS.** No iOS binary is attached to this release. That build needs a macOS runner.
- **Mastodon against a real account.** The desktop and the web were signed in to a throwaway GoToSocial server, which is a real server but not the account this is for.

## 0.1.5

0.1.4 could not sign in on the deployed site, and this is the fix.

- Web: the service worker was fetching the OAuth callback navigation itself, and a service worker cannot follow a redirect for a navigation, so the browser reported ERR_FAILED and showed no page at all. Every navigation except the app's own address now goes straight to the network; the app's own address stays cache-first so it still opens with no network, and a navigation both the cache and the network fail lands on a short page that says so.
- Local checks: the built client is served the way the site serves it, including the 308 the site gives a path that names a folder, which is the redirect that made the callback fail. The defect reproduces locally now; before this it could not.

- Web: signing in on the deployed site works again. The service worker was fetching the OAuth callback navigation itself, and a worker cannot follow a redirect for a navigation, so the browser reported ERR_FAILED with no page at all; every navigation except the app's own address now goes to the network, and a navigation both the cache and the network fail lands on a short page that says so.
- Release: a check refuses to publish if the release folder holds anything but release files, which is the shape of the defect that stopped 0.1.3.
- Local checks: the built client is served the way the deployed site serves it (only files that exist, the shell only on the app's routes, a 308 where a folder is named), so a path production would refuse cannot pass locally.

## 0.1.4

The same work as 0.1.2 and 0.1.3, plus two defects that only a real release could surface, both found by running it.

- Release: the publish step tried to upload a directory as an asset, because the deploy step unzipped the web bundle inside the folder that then gets attached to the release. The unzip now goes to a temporary folder, so the release carries the zip and the checksums and nothing else. That is why 0.1.3 did not publish; its number stays where it is.
- Web: signing in on the deployed site failed at the callback with the browser reporting ERR_FAILED. The service worker answered a navigation it had no cached page for with nothing at all. It now falls back to the network for any navigation the cache cannot answer, which is what a cache that is still filling needed.

## 0.1.3

Same changes as 0.1.2, which could not be published: its tag went out before the workflow that runs on a tag knew how to stop waiting for an iOS runner that never comes, so its run sat queued and was cancelled rather than left there. The number stays where it is; this is the release that carries the work.

## 0.1.2

Two controls that looked like links and did nothing are links now, and a broken iOS build can hold a release again.

- Web: a mention opens the account it names, in a new tab.
- Web and model: a hashtag opens the page that lists it, in a new tab. `Inline::Hashtag` now carries a target: Mastodon sends the tag anchor, and Bluesky, whose facet has no link of its own, gets `https://bsky.app/hashtag/<tag>`. Both URL shapes were checked in a browser, not with curl: bsky.app answers 200 with the same shell for a real tag and a nonsense one, while the rendered page is titled "Hashtag - Bluesky" and headed "#rust Top Latest", and mastodon.social/tags/rust is titled "#rust - Mastodon.social".
- Release: the release workflow gates on the iOS build failing, not on the macOS runner being missing. A cancelled iOS job means no runner was granted and the release goes ahead; a failed one holds it. The release notes say which happened.

## 0.1.1

The web client signed in to a real server for the first time, and every client now says one plain sentence when a request fails.

What was run, and where: the web client did the whole OAuth flow against a live GoToSocial server reached over a public tunnel, drew a timeline of 28 posts, opened a thread and paged with Older posts, and every request answered 200. The Android app signed in and posted on the emulator. The iOS app has no artifact in this release.

- Android: the sign-in screen scrolls, so a larger text size or a loose line height pushes the hint under Continue below the fold instead of removing it.
- Desktop: a failed fetch says what happened in one sentence, that the server could not be reached, and the account id and status code go to the log instead of the window. The duplicate theme file label is gone.
- Desktop: the appearance controls line up in one grid, a label column beside a control column, so the corner shapes no longer sit on the accent row and the typeface no longer floats at the far right. The theme file path keeps the room it needs.
- Desktop: the first signed-in run. Against a GoToSocial server reached over a Cloudflare tunnel with a real certificate, the iced window completed the Mastodon authorization-code flow in the system browser, kept the token in the system keyring, and drew the timeline with the posts in it.
- Web: the first signed-in run. Against a GoToSocial server on the build host, the client went through the real OAuth flow, posted four statuses through the Mastodon API and drew them in the timeline, and the display panel's line height, text size and spacing were checked against those posts rather than a sign-in screen.
- Android: the appearance row picks the line height (tight, normal, loose), saved with the text size, font and spacing. The three are kept apart: the text size scales the font, the line height scales the space between lines, and the spacing scales the gaps between elements.
- Web: a display panel for the theme, an accent of your own and the corner shape. An accent too faint for the current background is mixed toward black or white until links reach 4.5:1, and the panel says which colour it drew.
- Desktop: the same appearance controls (four themes, an accent, three corner shapes), saved to a small file in the platform config directory and applied at boot. The app was launched for the first time, under Xvfb, and the sign-in screen and the appearance row render.
- Desktop: the window draws at the line height a theme asks for, so a theme file's `line_height` reaches the desktop at last.
- Desktop: the window picks its typeface, the bundled Paper Mono or the platform's own, saved with the rest of the look. An imported theme file's font choice wins while it is in use.
- Desktop: an imported theme's density now sets every gap and padding in the window, so a compact theme fits more on one screen.
- Desktop: import and export theme files. The row under the appearance controls writes the theme the window is showing as a `.kokotheme.json` and reads one back. The design crate checks the file first, an imported theme is kept as its text in `appearance.json` so a moved file cannot change the look behind your back, and its text scale now reaches every label in the window. While an imported theme is in use the row offers Clear, which drops it and goes back to the preset. Checked in the running app under Xvfb: export wrote a version 1 file, a click on Import switched the window to the imported colours, mono font and larger text, and a click on Clear put the preset back.
- Desktop: keystore calls run on a thread of their own. On Linux the Secret Service client blocked inside the tokio runtime and panicked, so the account list never loaded; a machine without a Secret Service now shows the error in the window instead.
- Web: the display panel now has Type (mono, system, code), Text (small, normal, large), Lines (tight, normal, loose) and Spacing (comfortable, compact), saved with the rest of the look and applied at once. An imported theme file still wins over them while it is in use.
- Web: a theme file's font choice and its line height now reach the page. Paper Mono, the system UI font and the system monospace are drawn, and the line height is used when it is between 1.0 and 2.0. A custom font file is still ignored, because the browser has no way to add one yet.
- Web: import and export theme files. The display panel writes the look you are showing as a `.kokotheme.json` and reads one back, checked by the Rust core before anything changes. A file now also sets the text scale, the density, the avatar and media shapes, whether counts show, and reduced motion.
- Android: the appearance row picks the text size (small, normal, large), the font (the bundled Paper Mono or the system's own) and the spacing (comfortable, compact), saved with the theme, the accent and the shape.
- Android: the app now draws with the design system instead of stock Material colours, with the four themes, an accent and three corner shapes picked from a row at the top and saved between launches. A CI check keeps the Kotlin palettes in step with `design/tokens.json`.
- Web: a service worker, so the app opens with no network. It precaches the built shell (page, bundles, wasm, font, icons, manifest) and answers navigations from that cache; nothing from a Bluesky or Mastodon server is ever cached.
- Dependencies: serde_json moved to 1.0.157 for three advisories reported on 2026-12-28 (RUSTSEC-2026-0649, 0650, 0659). RUSTSEC-2026-0724 on zbus is ignored until zbus 6.9 reaches keyring and iced, see decision 028.

- **No iOS binary is attached to this release.** The iOS build passed in this release's workflow run, so the artifact lives on that run, not here; the macOS runner is a capacity lottery on this account, which is why it is not attached.

## 0.1.0

First release that is not marked alpha. It is the full phase list from the brief, with these honest limits:

- Bluesky was exercised live once through the Rust core (sign-in, timeline, paging, token refresh, like and unlike, search, profile, notifications). Posting, follow, mute and block, and Mastodon have only run against scripted responses.
- No client UI has been launched signed in: the web app, the desktop apps, the Android app (debug-signed) and the iOS app (compiles on CI only).
- Audit: 216 tests, ASan and LeakSanitizer clean on the Rust libraries, gitleaks clean over the history, cargo-deny clean with one documented ignore (decision 026).
- Everything in the alpha.4 notes below, plus the app icon and a profile view in the web client.

## 0.1.0-alpha.4

- Web: search for people and posts, a profile view with follow, mute and block, and drafts that survive closing the composer.
- Core: search, profiles and relationship changes for both networks, also available to the Android and iOS bindings.
- iOS CI builds the simulator app for arm64 only, and the app now compiles on CI.
- Web design pass: a welcome line on sign-in, rails in the thread view, notification markers, underline tabs, larger action targets, pressed states for like and boost, skip link, reduced-motion and forced-colors support.

Verified live with a real Bluesky account through the Rust core (scripted run, not the UI): sign-in, home timeline, older page, token refresh, like and unlike, search, profile lookup and notifications. Posting, follow, mute and block, Mastodon, and every client UI are still never run signed in. Search and profile screens are not in the Android and iOS apps yet.

## 0.1.0-alpha.3

- Desktop: post from the home screen.
- Android app (Compose) with sign-in, home, like and boost, and posting. The APK is signed with the debug key for now, so Android will warn about it.

## 0.1.0-alpha.2

- Desktop client (iced) for Linux, Windows and macOS: sign-in, unified home, like and boost. Release builds are produced by the release workflow.
- Web: thread view and notifications.

## 0.1.0-alpha.1

First public build. Only the web client is packaged. The desktop, Android and iOS clients are not built yet, so there are no installers.

- Web client at https://kokofeed.pages.dev/app/: sign in to Bluesky or Mastodon, a home timeline that merges your accounts, like and boost, reply and post, four themes.
- Bluesky sign-in uses OAuth with PKCE, PAR and DPoP. Mastodon registers an app on your instance and uses code flow with PKCE. Tokens are encrypted in the browser and never leave it.
- Protocol crates for Mastodon and Bluesky with tests against recorded responses.

Known limits: the signed-in parts (timeline, likes, posting, token refresh) have only been tested against scripted responses, not a live account. No threads, profiles, search or notifications in the web client yet. No offline mode.
